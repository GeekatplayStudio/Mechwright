//! Fits: how much room two parts need between them on this printer and in
//! this material, and which places of a design have such a room.
//!
//! All gaps are millimetres per side. The numbers for PLA, a 0.4 nozzle and
//! 0.2 mm layers are the usual makers' values; what is added for other
//! nozzles, layers and materials is a rule of thumb, meant to be corrected
//! by the printed test piece (`test_piece`).

use glam::DVec3;
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::fasteners::{FastenerKind, HoleKind};
use crate::gears::{GearKind, GearSpec};
use crate::materials::{self, Material, Process};
use crate::mesh::{BoolOp, Solid};
use crate::scene::{Document, Id, Part};
use crate::shape::{Child, Fill, Shape, Transform, build};
use crate::text::FontProvider;
use crate::{KernelError, Result};

pub fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// The kinds of fit, from the tightest to the one with the most room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Pushed together with force, and stays.
    Press,
    /// Goes together by hand and does not rattle.
    Snug,
    /// Moves freely without play.
    Slide,
    /// Drops in with visible play.
    Loose,
    /// Printed already assembled, and must come free.
    #[serde(rename = "print_in_place")]
    PrintedInPlace,
}

impl Fit {
    pub const ALL: [Fit; 5] = [Fit::Press, Fit::Snug, Fit::Slide, Fit::Loose, Fit::PrintedInPlace];

    /// The name the tools and files use.
    pub fn id(self) -> &'static str {
        match self {
            Fit::Press => "press",
            Fit::Snug => "snug",
            Fit::Slide => "slide",
            Fit::Loose => "loose",
            Fit::PrintedInPlace => "print_in_place",
        }
    }

    pub fn parse(s: &str) -> Result<Fit> {
        Fit::ALL.into_iter().find(|f| f.id() == s.trim()).ok_or_else(|| KernelError::InvalidDimension(format!("`{s}` is not a fit; use press, snug, slide, loose or print_in_place")))
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// What the gaps depend on: the printer, the material and the person's own
/// correction from a test print.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conditions {
    pub nozzle: f64,
    pub layer: f64,
    /// Material of the parts that have none of their own.
    pub material: String,
    /// Added to every gap, mm per side; negative for a printer that is
    /// more exact than most.
    pub correction: f64,
}

impl Default for Conditions {
    fn default() -> Self {
        Conditions { nozzle: 0.4, layer: 0.2, material: "pla".into(), correction: 0.0 }
    }
}

impl Conditions {
    pub fn validate(&self) -> Result<()> {
        let bad = |s: &str| Err(KernelError::InvalidDimension(s.into()));
        if !(0.05..=3.0).contains(&self.nozzle) {
            return bad("the nozzle must be 0.05 to 3 mm");
        }
        if !(0.02..=2.0).contains(&self.layer) {
            return bad("the layer height must be 0.02 to 2 mm");
        }
        if !(-0.3..=0.5).contains(&self.correction) {
            return bad("the correction must be -0.3 to 0.5 mm");
        }
        materials::require(&self.material).map(|_| ())
    }

    /// The same printer with the material of one part.
    pub fn for_part(&self, material: Option<&str>) -> Conditions {
        Conditions { material: material.unwrap_or(&self.material).to_owned(), ..self.clone() }
    }

    fn material(&self) -> Option<&'static Material> {
        materials::find(&self.material)
    }

    fn process(&self) -> Process {
        self.material().map_or(Process::Fdm, |m| m.process)
    }
}

/// Shrinkage of a material, percent. Materials without a figure (a file of
/// the user's own) are taken to be like PLA; resin and powder are scaled by
/// their makers' software.
pub fn shrinkage(m: &Material) -> f64 {
    m.shrinkage_percent.unwrap_or(if m.process == Process::Fdm { 0.3 } else { 0.0 })
}

/// From here on the size of a print is visibly off without a correction.
pub const HIGH_SHRINKAGE: f64 = 0.7;

fn tidy(v: f64) -> f64 {
    // Steps of 0.005 mm: finer than any printer, and short to read.
    ((v * 200.0).round() / 200.0).max(0.0)
}

/// The room per side for a fit. Never smaller for a kind with more room,
/// a wider nozzle, thicker layers or a larger correction.
pub fn gap(fit: Fit, c: &Conditions) -> f64 {
    let i = fit.index();
    match c.process() {
        Process::Fdm => {}
        // Resin needs little room, but parts printed assembled fuse below
        // 0.5 mm (Formlabs design guide). Powder: 0.3 mm (Ricoh 3D). The
        // rest is estimated. Nozzle and layers play no part in either.
        Process::Resin => return tidy([0.0, 0.05, 0.1, 0.2, 0.5][i] + c.correction),
        Process::Sls => return tidy([0.05, 0.1, 0.2, 0.3, 0.3][i] + c.correction),
    }
    let k = c.nozzle / 0.4;
    let base = [0.05, 0.1, 0.2, 0.3, 0.3][i] * k;
    // Thicker layers are squeezed out wider at the edge (estimated).
    let layer = (0.25 * (c.layer - 0.2)).max(-0.025);
    let m = c.material();
    let extra = m.map_or(0.0, |m| m.gap_extra_mm.unwrap_or(if m.flexible { 0.1 } else { 0.0 }));
    let mut room = base + layer;
    match fit {
        // Soft plastic is squeezed together, so it holds with less room.
        Fit::Press if m.is_some_and(|m| m.flexible) => room -= 0.05 * k + extra,
        // Gaps that lie flat are bridged: a layer must stay empty, and the
        // one above it sags (estimated at 0.1 mm).
        Fit::PrintedInPlace => room = room.max(c.layer + 0.1),
        _ => {}
    }
    tidy(room + extra + c.correction)
}

/// What to add to the diameter of a round hole that stands upright: small
/// holes come out too small, the more the smaller they are. That they do is
/// common knowledge (Hubs and Stratasys design guides), the amount is an
/// estimate: 0.2 mm up to 3 mm, falling to 0.05 mm at 20 mm and above.
pub fn hole_extra(diameter: f64, c: &Conditions) -> f64 {
    if c.process() != Process::Fdm {
        return 0.0;
    }
    let t = ((diameter - 3.0) / 17.0).clamp(0.0, 1.0);
    (0.2 - 0.15 * t) * (c.nozzle / 0.4)
}

/// The room per side to draw between a round hole and a bought part of this
/// diameter: the fit, what the hole loses, and what it shrinks. Between two
/// printed parts shrinkage cancels out; against a steel shaft it does not.
pub fn gap_around_bought(fit: Fit, diameter: f64, c: &Conditions) -> f64 {
    let shrunk = c.material().map_or(0.3, shrinkage) / 100.0 * diameter;
    tidy(gap(fit, c) + (hole_extra(diameter, c) + shrunk) / 2.0)
}

/// How a number came to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    /// A kind of fit was chosen, and the number follows from it.
    #[default]
    Named,
    /// Nobody chose: the program's usual number.
    Usual,
    /// Somebody typed the number.
    Typed,
}

/// The fit of one place of a part. `gap` is the number that went with it:
/// when the part has another one now, that was typed afterwards.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FitNote {
    pub place: String,
    pub fit: Fit,
    pub gap: f64,
    #[serde(default)]
    pub by: By,
    /// Diameter of what goes in, where the shape does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<f64>,
}

/// The recipe of a plain solid whose gaps can be set again by making it anew.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Made {
    pub how: How,
    /// What it measured when made; another measure means that it was
    /// changed since, and making it anew would undo that.
    pub was: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum How {
    /// One of the parts a tool made together. All of them have the same
    /// `set`, so that they are made anew together.
    Piece { set: Id, tool: String, args: Value, piece: usize },
    /// A body with pockets and openings cut into it, in its own axes.
    Cuts { body: Box<Child>, cuts: Vec<Cut> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    pub gap: f64,
    pub shape: CutShape,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CutShape {
    /// The shapes of other parts, with room around them.
    Around(Vec<Child>),
    Connector { kind: String, depth: f64, position: [f64; 3], direction: [f64; 3] },
    /// The seat of a bought part or a nut that stands `at` this place.
    /// `from` is that part in the project: its seat goes along with it,
    /// unless it is `loose`.
    Seat {
        of: Box<Shape>,
        at: Transform,
        slit: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<Id>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        loose: bool,
    },
}

/// What tells one solid from another, well enough to notice any change made
/// by hand.
pub fn measure(s: &Solid) -> Vec<f64> {
    let (lo, hi) = s.bounds();
    vec![s.volume(), s.surface_area(), lo.x, lo.y, lo.z, hi.x, hi.y, hi.z]
}

fn same_measure(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1e-5 * a.abs().max(1.0))
}

/// Whether a solid is still what it was when it was made.
pub fn measured(s: &Solid, made: &Made) -> bool {
    same_measure(&measure(s), &made.was)
}

/// A body with its cuts, in its own axes.
pub fn build_cuts(body: &Child, cuts: &[Cut], fonts: &dyn FontProvider) -> Result<Solid> {
    let mut out = build(&body.shape, &body.fill, fonts)?;
    for cut in cuts {
        match &cut.shape {
            CutShape::Around(tools) => {
                for t in tools {
                    let tool = build(&t.shape, &t.fill, fonts)?.transformed(&t.transform.matrix());
                    out = out.boolean(&tool.grown(cut.gap)?, BoolOp::Subtract)?;
                }
            }
            CutShape::Connector { kind, depth, position, direction } => {
                let tool = crate::extras::connector_cutter(kind, cut.gap, *depth, DVec3::from_array(*position), DVec3::from_array(*direction))?;
                out = out.boolean(&tool, BoolOp::Subtract)?;
            }
            CutShape::Seat { of, at, slit, .. } => {
                let (tool, _) = crate::components::seat_tool(of, &out, &at.matrix(), cut.gap, *slit)?;
                out = out.boolean(&tool, BoolOp::Subtract)?;
            }
        }
    }
    Ok(out)
}

/// Tools whose parts can be made anew with another gap: the tool, the name
/// of its gap (per side) and the fit and number it has when nobody says
/// otherwise. `None` as place: every part the tool makes belongs to it.
/// A new mechanism with moving parts only needs a row here.
pub const PIECE_TOOLS: [(&str, &str, Kind, Fit, f64, Option<usize>); 25] = [
    ("add_geneva", "clearance", Kind::Moving, Fit::Slide, 0.2, None),
    ("add_pin_hinge", "clearance", Kind::Moving, Fit::PrintedInPlace, 0.3, None),
    ("add_dovetail", "clearance", Kind::Moving, Fit::Slide, 0.2, None),
    ("add_box_with_lid", "clearance", Kind::Lid, Fit::Slide, 0.2, Some(1)),
    ("add_container", "clearance", Kind::Lid, Fit::Slide, 0.2, None),
    ("add_case", "clearance", Kind::Moving, Fit::Slide, 0.2, None),
    ("add_join_test", "clearance", Kind::Moving, Fit::Snug, 0.1, None),
    ("add_nozzle", "clearance", Kind::Pocket, Fit::Slide, 0.2, None),
    ("add_hose_branch", "clearance", Kind::Pocket, Fit::Slide, 0.2, None),
    ("add_hose_coupling", "clearance", Kind::Pocket, Fit::Slide, 0.2, None),
    ("add_holder", "clearance", Kind::Pocket, Fit::Slide, 0.2, None),
    ("add_light_channel", "clearance", Kind::Lid, Fit::Slide, 0.2, None),
    // Parts on a bought shaft; their usual gap depends on its diameter.
    ("add_pulley", "clearance", Kind::Bore, Fit::Snug, 0.2, None),
    ("add_knob", "clearance", Kind::Bore, Fit::Snug, 0.2, None),
    ("add_shaft_collar", "clearance", Kind::Bore, Fit::Snug, 0.2, None),
    ("add_coupler", "clearance", Kind::Bore, Fit::Snug, 0.2, None),
    ("add_hub", "clearance", Kind::Bore, Fit::Snug, 0.2, None),
    ("add_belt_drive", "clearance", Kind::Moving, Fit::Snug, 0.1, None),
    ("add_chain_drive", "clearance", Kind::Moving, Fit::Snug, 0.1, None),
    ("add_cycloidal_drive", "clearance", Kind::Moving, Fit::Slide, 0.15, None),
    ("add_strain_wave_drive", "clearance", Kind::Moving, Fit::Snug, 0.1, None),
    ("add_crank", "clearance", Kind::Moving, Fit::Slide, 0.2, None),
    ("add_planetary_gearbox", "clearance", Kind::Moving, Fit::Slide, 0.2, None),
    // Only the roller has a gap, round its pin.
    ("add_curve_cam", "clearance", Kind::Moving, Fit::Slide, 0.2, Some(2)),
    ("add_snap_hook", "clearance", Kind::Moving, Fit::Slide, 0.2, Some(1)),
];

/// The widest gap a tool can make: more, and the teeth of a strain-wave
/// drive no longer reach each other.
fn most(tool: &str) -> f64 {
    if tool == "add_strain_wave_drive" { crate::reducers::MOST_WAVE_PLAY } else { f64::INFINITY }
}

/// The inputs of those tools that say how thick the shaft is.
const SHAFTS: [&str; 2] = ["bore", "bore_1"];

/// The kinds of place that have a fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Between the teeth of two gears.
    Teeth,
    /// A gear on its shaft.
    Bore,
    /// A printed thread.
    Thread,
    /// A hole a bolt passes through.
    ScrewHole,
    /// The socket of a ball joint.
    Socket,
    /// Between the parts of a mechanism.
    Moving,
    Lid,
    /// Cut around another part.
    Pocket,
    /// For a plug.
    Opening,
    /// A case around its board.
    Case,
}

impl Kind {
    pub const ALL: [Kind; 10] = [Kind::Teeth, Kind::Bore, Kind::Thread, Kind::ScrewHole, Kind::Socket, Kind::Moving, Kind::Lid, Kind::Pocket, Kind::Opening, Kind::Case];

    pub fn id(self) -> &'static str {
        match self {
            Kind::Teeth => "teeth",
            Kind::Bore => "bore",
            Kind::Thread => "thread",
            Kind::ScrewHole => "screw_hole",
            Kind::Socket => "socket",
            Kind::Moving => "moving",
            Kind::Lid => "lid",
            Kind::Pocket => "pocket",
            Kind::Opening => "opening",
            Kind::Case => "case",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Suits,
    Tight,
    Roomy,
    /// A shaft hole: nobody said what goes in.
    Unknown,
}

impl State {
    pub fn id(self) -> &'static str {
        match self {
            State::Suits => "suits",
            State::Tight => "tight",
            State::Roomy => "roomy",
            State::Unknown => "unknown",
        }
    }
}

/// One place with a fit, as `report` finds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Names the place: the part, the way to it through combined shapes,
    /// and what it is, as in `12/1:screw_hole`.
    pub id: String,
    pub kind: Kind,
    /// The parts it belongs to.
    pub parts: Vec<Id>,
    pub fit: Fit,
    pub by: By,
    /// Gap per side, mm. `None` when it is not known what goes in.
    pub gap: Option<f64>,
    /// What this printer and material need.
    pub wanted: f64,
    /// Diameter of what goes in, where that is known.
    pub inside: Option<f64>,
    pub state: State,
    pub adjustable: bool,
    /// The solid was changed after it was made, so it is not made anew.
    pub changed: bool,
    /// The teeth are too small for the room the printer needs.
    pub too_fine: bool,
}

/// How far a gap may be off before it matters: about what one print
/// differs from the next.
const TOO_TIGHT: f64 = 0.03;
const TOO_ROOMY: f64 = 0.055;

/// The most play teeth can lose on each flank: with more they get too thin
/// and stop overlapping. In modules; a tooth is 1.57 modules thick.
const TEETH_LIMIT: f64 = 0.12;

/// Everything about a place that its shape alone tells.
struct Raw {
    key: String,
    kind: Kind,
    gap: Option<f64>,
    fit: Fit,
    usual: f64,
    inside: Option<f64>,
    /// More room than needed does no harm.
    least: bool,
    module: f64,
    /// The widest gap the mechanism can be made with.
    most: f64,
}

fn note<'a>(notes: &'a [FitNote], key: &str) -> Option<&'a FitNote> {
    notes.iter().find(|n| n.place == key)
}

fn places_of(shape: &Shape, notes: &[FitNote], made: Option<&Made>) -> Vec<Raw> {
    let raw = |kind: Kind, gap: f64, fit: Fit, usual: f64| Raw { key: kind.id().into(), kind, gap: Some(gap), fit, usual, inside: None, least: false, module: 0.0, most: f64::INFINITY };
    let mut out = Vec::new();
    match shape {
        Shape::Gear(g) => {
            // Half of the play between two gears is taken from each, so a
            // gear with this play leaves half of it on either flank.
            out.push(Raw { module: g.module, ..raw(Kind::Teeth, g.backlash / 2.0, Fit::Snug, GearSpec::default().backlash / 2.0) });
            let on_shaft = g.bore > 0.0 && !matches!(g.kind, GearKind::Rack | GearKind::Ring { .. });
            if on_shaft && !g.shaft.is_plain() {
                // The hole was made for a shaft of this size, with its own
                // room around it.
                out.push(Raw { inside: Some(g.bore), ..raw(Kind::Bore, g.shaft.clearance, Fit::Slide, 0.0) });
            } else if on_shaft {
                let inside = note(notes, "bore").and_then(|n| n.inside);
                out.push(Raw { gap: inside.map(|d| (g.bore - d) / 2.0), inside, ..raw(Kind::Bore, 0.0, Fit::Slide, f64::NAN) });
            }
        }
        // A bolt is cut to size; the room is in what goes on it.
        Shape::Fastener(f) if matches!(f.kind, FastenerKind::Nut | FastenerKind::Standoff { .. }) && !f.simplified => {
            out.push(Raw { inside: Some(f.size.diameter()), ..raw(Kind::Thread, f.clearance / 2.0, Fit::Snug, 0.1) });
        }
        Shape::Hole { spec, .. } => match spec.kind {
            HoleKind::Threaded if !spec.simplified => out.push(Raw { inside: Some(spec.size.diameter()), ..raw(Kind::Thread, spec.clearance / 2.0, Fit::Snug, 0.1) }),
            HoleKind::Clearance(_) => {
                let d = spec.size.diameter();
                let hole = spec.diameter().unwrap_or(d);
                out.push(Raw { inside: Some(d), least: true, ..raw(Kind::ScrewHole, (hole - d) / 2.0, Fit::Snug, (hole - spec.oversize - d) / 2.0) });
            }
            _ => {}
        },
        Shape::Sphere { radius, .. } => {
            if let Some(d) = note(notes, "socket").and_then(|n| n.inside) {
                out.push(Raw { inside: Some(d), ..raw(Kind::Socket, radius - d / 2.0, Fit::Snug, 0.15) });
            }
        }
        Shape::Mesh(_) | Shape::Fixed(_) => match made.map(|m| &m.how) {
            Some(How::Piece { tool, args, .. }) => {
                if let Some((_, name, kind, fit, usual, _)) = PIECE_TOOLS.iter().find(|t| t.0 == tool) {
                    let inside = if *kind == Kind::Bore { SHAFTS.iter().find_map(|n| args.get(*n)).and_then(Value::as_f64) } else { None };
                    out.push(Raw { inside, most: most(tool), ..raw(*kind, args.get(*name).and_then(Value::as_f64).unwrap_or(*usual), *fit, *usual) });
                }
            }
            Some(How::Cuts { cuts, .. }) => {
                for (i, cut) in cuts.iter().enumerate() {
                    let mut inside = None;
                    let (kind, fit, usual) = match &cut.shape {
                        CutShape::Around(_) => (Kind::Pocket, Fit::Slide, 0.2),
                        CutShape::Connector { .. } => (Kind::Opening, Fit::Loose, 0.3),
                        CutShape::Seat { of, .. } => {
                            inside = crate::components::around(of);
                            let usual = crate::components::seat_kind(of).map(crate::components::usual_fit).and_then(|f| Fit::parse(f).ok());
                            (Kind::Pocket, usual.unwrap_or(Fit::Slide), 0.2)
                        }
                    };
                    out.push(Raw { key: format!("{}-{}", kind.id(), i + 1), inside, ..raw(kind, cut.gap, fit, usual) });
                }
            }
            None => {
                if let Some(n) = note(notes, "case") {
                    out.push(Raw { least: true, ..raw(Kind::Case, n.gap, Fit::Loose, 0.5) });
                }
            }
        },
        _ => {}
    }
    out
}

/// The gap on each flank for a fit: less than it asks for when the teeth
/// are too small to give that much.
pub fn teeth_gap(fit: Fit, module: f64, c: &Conditions) -> f64 {
    tidy(gap(fit, c).min(TEETH_LIMIT * module))
}

fn wanted(r: &Raw, fit: Fit, c: &Conditions) -> (f64, bool) {
    match r.kind {
        Kind::Bore | Kind::ScrewHole | Kind::Pocket => (r.inside.map_or(gap(fit, c), |d| gap_around_bought(fit, d, c)), false),
        Kind::Teeth => {
            (teeth_gap(fit, r.module, c), gap(fit, c) > TEETH_LIMIT * r.module + 1e-9)
        }
        _ => (gap(fit, c).min(r.most), gap(fit, c) > r.most + 1e-9),
    }
}

/// What a place of the design needs with this kind of fit.
pub fn wanted_at(doc: &Document, place: &Place, fit: Fit, c: &Conditions) -> f64 {
    let module = || {
        let (part, path, _) = parse_id(&place.id)?;
        match nodes(doc.part(part)?).into_iter().find(|n| n.path == path)?.shape {
            Shape::Gear(g) => Some(g.module),
            _ => None,
        }
    };
    let made_with = || {
        let (part, path, _) = parse_id(&place.id)?;
        match &nodes(doc.part(part)?).into_iter().find(|n| n.path == path)?.made?.how {
            How::Piece { tool, .. } => Some(most(tool)),
            _ => None,
        }
    };
    let raw = Raw { most: made_with().unwrap_or(f64::INFINITY), key: String::new(), kind: place.kind, gap: place.gap, fit, usual: 0.0, inside: place.inside, least: false, module: module().unwrap_or(f64::INFINITY) };
    wanted(&raw, fit, c).0
}

/// One shape of a part, reached through the combined shapes it is in.
struct Node<'a> {
    path: Vec<usize>,
    shape: &'a Shape,
    fill: Fill,
    fits: &'a [FitNote],
    made: Option<&'a Made>,
}

fn nodes(part: &Part) -> Vec<Node<'_>> {
    fn walk<'a>(n: Node<'a>, out: &mut Vec<Node<'a>>) {
        if let Shape::Group { children, .. } = n.shape {
            for (i, c) in children.iter().enumerate() {
                let mut path = n.path.clone();
                path.push(i);
                walk(Node { path, shape: &c.shape, fill: c.fill, fits: &c.fits, made: c.made.as_ref() }, out);
            }
        }
        out.push(n);
    }
    let mut out = Vec::new();
    walk(Node { path: Vec::new(), shape: &part.shape, fill: part.fill, fits: &part.fits, made: part.made.as_ref() }, &mut out);
    out
}

struct NodeMut<'a> {
    shape: &'a mut Shape,
    transform: &'a mut Transform,
    fits: &'a mut Vec<FitNote>,
    made: &'a mut Option<Made>,
}

fn node_mut<'a>(part: &'a mut Part, path: &[usize]) -> Option<NodeMut<'a>> {
    let mut at = NodeMut { shape: &mut part.shape, transform: &mut part.transform, fits: &mut part.fits, made: &mut part.made };
    for i in path {
        let Shape::Group { children, .. } = at.shape else { return None };
        let c = children.get_mut(*i)?;
        at = NodeMut { shape: &mut c.shape, transform: &mut c.transform, fits: &mut c.fits, made: &mut c.made };
    }
    Some(at)
}

fn place_id(part: Id, path: &[usize], key: &str) -> String {
    let mut s = part.to_string();
    for i in path {
        s.push_str(&format!("/{i}"));
    }
    format!("{s}:{key}")
}

fn parse_id(id: &str) -> Option<(Id, Vec<usize>, &str)> {
    let (at, key) = id.split_once(':')?;
    let mut at = at.split('/');
    let part = at.next()?.parse().ok()?;
    let path = at.map(|s| s.parse().ok()).collect::<Option<Vec<usize>>>()?;
    Some((part, path, key))
}

/// Every place with a fit in these parts (all of them without `ids`).
pub fn report(doc: &Document, ids: Option<&[Id]>, c: &Conditions, fonts: &dyn FontProvider) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    // Parts made together are one place: the set, and where it is in `out`.
    let mut sets: Vec<(Id, usize)> = Vec::new();
    for part in doc.parts.iter().filter(|p| ids.is_none_or(|ids| ids.contains(&p.id))) {
        let c = c.for_part(part.material.as_deref());
        for n in nodes(part) {
            let changed = n.made.is_some_and(|m| !build(n.shape, &n.fill, fonts).is_ok_and(|s| measured(&s, m)));
            for r in places_of(n.shape, n.fits, n.made) {
                let known = note(n.fits, &r.key);
                let fit = known.map_or(r.fit, |k| k.fit);
                let by = match (known, r.gap) {
                    (Some(k), Some(g)) if (k.gap - g).abs() < 1e-6 => k.by,
                    (None, Some(g)) if (r.usual - g).abs() < 1e-6 => By::Usual,
                    (None, None) => By::Usual,
                    _ => By::Typed,
                };
                let (want, too_fine) = wanted(&r, fit, &c);
                let state = match r.gap {
                    None => State::Unknown,
                    Some(g) if g < want - TOO_TIGHT => State::Tight,
                    // A tight hole for a bolt never does, but one with
                    // more room than needed is only wrong if asked for.
                    Some(g) if g > want + TOO_ROOMY && !(r.least && by != By::Named) => State::Roomy,
                    Some(_) => State::Suits,
                };
                let place = Place { id: place_id(part.id, &n.path, &r.key), kind: r.kind, parts: vec![part.id], fit, by, gap: r.gap, wanted: want, inside: r.inside, state, adjustable: !changed && r.kind != Kind::Case, changed, too_fine };
                if let Some(How::Piece { set, .. }) = n.made.map(|m| &m.how) {
                    if let Some((_, at)) = sets.iter().find(|s| s.0 == *set) {
                        let first = &mut out[*at];
                        if !first.parts.contains(&part.id) {
                            first.parts.push(part.id);
                        }
                        // Both sides need the larger of the two gaps.
                        first.wanted = first.wanted.max(place.wanted);
                        first.changed |= changed;
                        first.adjustable &= !changed;
                        if first.gap.is_some_and(|g| g < first.wanted - TOO_TIGHT) {
                            first.state = State::Tight;
                        }
                        continue;
                    }
                    sets.push((*set, out.len()));
                }
                out.push(place);
            }
        }
    }
    out
}

/// Printed parts that are only triangles: whatever gaps they have, nobody
/// knows about them.
pub fn plain_parts(doc: &Document) -> Vec<Id> {
    doc.parts.iter().filter(|p| p.visible && matches!(p.shape, Shape::Mesh(_) | Shape::Fixed(_)) && p.made.is_none() && p.fits.is_empty()).map(|p| p.id).collect()
}

/// Makes a set of parts anew: the tool with its arguments, as a document of
/// its own. Needed here as a function because the tools are in `api`.
pub type Remake<'a> = &'a dyn Fn(&str, &Value) -> Result<Document>;

/// Set the gap of one place and write down which fit it has. `inside` is
/// the shaft of a bore that has not said it yet.
pub fn set(doc: &mut Document, place: &Place, fit: Fit, gap: f64, by: By, inside: Option<f64>, fonts: &dyn FontProvider, remake: Remake) -> Result<()> {
    let bad = |s: String| KernelError::InvalidDimension(s);
    let (part, path, key) = parse_id(&place.id).ok_or_else(|| bad(format!("`{}` is not a place; call fit_report", place.id)))?;
    if !(0.0..=5.0).contains(&gap) {
        return Err(bad("a gap is 0 to 5 mm per side".into()));
    }
    let inside = inside.or(place.inside);
    let written = FitNote { place: key.to_owned(), fit, gap, by, inside: if matches!(place.kind, Kind::Bore | Kind::Socket) { inside } else { None } };
    let write = |fits: &mut Vec<FitNote>| {
        fits.retain(|n| n.place != written.place);
        fits.push(written.clone());
    };
    let gone = || bad(format!("there is no place `{}` any more; call fit_report", place.id));
    let p = doc.part_mut(part).ok_or_else(gone)?;
    let fill = p.fill;
    let NodeMut { shape, transform, fits, made } = node_mut(p, &path).ok_or_else(gone)?;
    match (shape, place.kind) {
        (Shape::Gear(g), Kind::Teeth) => g.backlash = 2.0 * gap,
        (Shape::Gear(g), Kind::Bore) if !g.shaft.is_plain() => {
            g.bore = inside.unwrap_or(g.bore);
            g.shaft.clearance = gap;
        }
        (Shape::Gear(g), Kind::Bore) => g.bore = inside.ok_or_else(|| bad("say the diameter of the shaft first".into()))? + 2.0 * gap,
        (Shape::Fastener(f), _) => f.clearance = 2.0 * gap,
        (Shape::Hole { spec, .. }, Kind::Thread) => spec.clearance = 2.0 * gap,
        (Shape::Hole { spec, .. }, _) => {
            spec.oversize = 0.0;
            spec.oversize = spec.size.diameter() + 2.0 * gap - spec.diameter()?;
            // Dust, so that the table size stays exactly that.
            spec.oversize = (spec.oversize * 1e6).round() / 1e6;
        }
        (Shape::Sphere { radius, .. }, _) => {
            // It rests on its lowest point; its middle must stay.
            let new = inside.ok_or_else(gone)? / 2.0 + gap;
            let up = transform.rotation() * DVec3::Z;
            transform.pos = (DVec3::from_array(transform.pos) + up * (*radius - new)).to_array();
            *radius = new;
        }
        (shape, _) => match made.as_mut() {
            Some(m) => match &mut m.how {
                How::Cuts { body, cuts } => {
                    let i = key.rsplit('-').next().and_then(|n| n.parse::<usize>().ok()).and_then(|n| n.checked_sub(1)).filter(|i| *i < cuts.len()).ok_or_else(gone)?;
                    cuts[i].gap = gap;
                    let made_shape = Shape::from_solid(&build_cuts(body, cuts, fonts)?);
                    m.was = measure(&build(&made_shape, &fill, fonts)?);
                    *shape = made_shape;
                }
                How::Piece { set, tool, args, .. } => {
                    let (set, tool, args) = (*set, tool.clone(), args.clone());
                    return again(doc, set, &tool, &args, gap, &written, fonts, remake);
                }
            },
            None => return Err(bad("this part is a plain solid: its gaps cannot be set again, make it anew".into())),
        },
    }
    write(fits);
    Ok(())
}

/// Make all parts of a set anew with another gap, where they are now.
#[allow(clippy::too_many_arguments)]
fn again(doc: &mut Document, set: Id, tool: &str, args: &Value, gap: f64, written: &FitNote, fonts: &dyn FontProvider, remake: Remake) -> Result<()> {
    let name = PIECE_TOOLS.iter().find(|t| t.0 == tool).map(|t| t.1).ok_or_else(|| KernelError::InvalidDimension(format!("`{tool}` cannot be made anew by this version")))?;
    // From a file: indexing anything but an object would panic.
    if !args.is_object() {
        return Err(KernelError::InvalidDimension(format!("`{tool}` cannot be made anew: what it was made from was not kept")));
    }
    let mut fresh = args.clone();
    fresh[name] = Value::from(gap);
    if let (Some(shaft), Some(name)) = (written.inside, SHAFTS.iter().find(|n| args.get(**n).is_some())) {
        fresh[*name] = Value::from(shaft);
    }
    let (old, new) = (remake(tool, args)?, remake(tool, &fresh)?);
    let mut joints = doc.joints.clone();
    let mut parts = Vec::new();
    for part in &mut doc.parts {
        let paths: Vec<Vec<usize>> = nodes(part).into_iter().filter(|n| matches!(n.made.map(|m| &m.how), Some(How::Piece { set: s, .. }) if *s == set)).map(|n| n.path).collect();
        if !paths.is_empty() {
            parts.push(part.id);
        }
        for path in paths {
            let whole = path.is_empty();
            let Some(NodeMut { shape, transform, fits, made: Some(made) }) = node_mut(part, &path) else { continue };
            let How::Piece { args, piece, .. } = &mut made.how else { continue };
            let (Some(a), Some(b)) = (old.parts.get(*piece), new.parts.get(*piece)) else { continue };
            // Where the mechanism itself is now, seen from this piece.
            let frame = transform.matrix() * a.transform.matrix().inverse();
            *transform = crate::scene::to_transform(&(frame * b.transform.matrix()));
            *shape = b.shape.clone();
            *args = fresh.clone();
            made.was = measure(&build(shape, &Fill::Solid, fonts)?);
            fits.retain(|n| n.place != written.place);
            fits.push(written.clone());
            if let (true, Some(ja), Some(jb)) = (whole, old.joint_of(a.id), new.joint_of(b.id)) {
                for j in joints.iter_mut().filter(|j| j.part == part.id) {
                    // A pivot that is still where it was made goes along.
                    let was = frame.transform_point3(DVec3::from_array(ja.origin));
                    if was.distance(DVec3::from_array(j.origin)) < 1e-4 {
                        j.origin = frame.transform_point3(DVec3::from_array(jb.origin)).to_array();
                    }
                }
            }
        }
    }
    doc.joints = joints;
    let mut told: serde_json::Map<String, Value> = [(name.to_owned(), Value::from(gap)), ("fit".to_owned(), Value::from(written.fit.id()))].into_iter().collect();
    told.extend(SHAFTS.iter().filter_map(|n| Some(((*n).to_owned(), fresh.get(*n)?.clone()))));
    doc.gap_changed(tool, &parts, (&old, &new), &told);
    Ok(())
}

// ---- the test piece ---------------------------------------------------------

/// The gaps of the test piece, mm per side.
pub const TEST_GAPS: [f64; 8] = [0.10, 0.15, 0.20, 0.25, 0.30, 0.35, 0.40, 0.50];

/// Diameter of its pins and width of its tongue, mm.
pub const TEST_SIZE: f64 = 8.0;
/// Distance from one gap to the next, mm.
pub const TEST_STEP: f64 = 13.0;
const TEST_THICK: f64 = 5.0;

pub(crate) fn pull(cs: &CrossSection, height: f64, z: f64) -> Manifold {
    Manifold::extrude(&cs.to_polygons(), height, 0, 0.0, Vec2::new(1.0, 1.0)).translate(Vec3::new(0.0, 0.0, z))
}

pub(crate) fn plate(x: f64, y: f64, w: f64, d: f64) -> CrossSection {
    CrossSection::square_vec2(Vec2::new(w, d), true).translate(Vec2::new(x, y))
}

/// A digit from seven bars, 3 mm wide and 5 mm high, middle at the origin:
/// needs no font, and its strokes suit a 0.8 nozzle too.
fn digit(d: u32) -> CrossSection {
    // Top, upper right, lower right, bottom, lower left, upper left, middle.
    const ON: [u8; 10] = [0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111, 0b1111111, 0b1101111];
    let bars = [plate(0.0, 2.05, 3.0, 0.9), plate(1.05, 1.025, 0.9, 2.95), plate(1.05, -1.025, 0.9, 2.95), plate(0.0, -2.05, 3.0, 0.9), plate(-1.05, -1.025, 0.9, 2.95), plate(-1.05, 1.025, 0.9, 2.95), plate(0.0, 0.0, 3.0, 0.9)];
    let mask = ON[d as usize % 10];
    bars.into_iter().enumerate().filter(|(i, _)| mask >> i & 1 == 1).map(|(_, b)| b).reduce(|a, b| a.union(&b)).unwrap_or_else(|| plate(0.0, 0.0, 1.0, 1.0))
}

/// Where the pin of one gap stands, from the middle of the plate.
pub fn test_pin_at(i: usize) -> [f64; 2] {
    [(i as f64 - 3.5) * TEST_STEP, 6.0]
}

/// Parts to find out which gap works: a plate with a hole and a slot for
/// each gap, pins that are printed in the holes, and a tongue that is tried
/// in the slots. The numbers beside them are hundredths of a millimetre.
pub fn test_piece() -> Result<[(&'static str, Solid); 3]> {
    crate::guarded(|| {
        let (r, half) = (TEST_SIZE / 2.0, TEST_SIZE / 2.0);
        let round = |r: f64| CrossSection::circle(r, 96);
        let wide = TEST_STEP * TEST_GAPS.len() as f64 + 3.0;
        // From the slots in front to the holes behind.
        let (front, back) = (-20.0, 14.0);
        let mut face = plate(0.0, (front + back) / 2.0, wide, back - front);
        let (mut numbers, mut relief, mut pins) = (Vec::new(), Vec::new(), Vec::new());
        for (i, g) in TEST_GAPS.iter().enumerate() {
            let [x, y] = test_pin_at(i);
            let hole = r + g;
            face = face.difference(&round(hole).translate(Vec2::new(x, y)));
            // The slot is open in front, so the tongue slides in from there.
            face = face.difference(&plate(x, front + 5.0 - 1.0, 2.0 * (half + g), 12.0));
            let hundredths = (g * 100.0).round() as u32;
            for (d, dx) in [(hundredths / 10, -2.0), (hundredths % 10, 2.0)] {
                numbers.push(pull(&digit(d).translate(Vec2::new(x + dx, -5.0)), 0.8, TEST_THICK - 0.2));
            }
            // The first layer is pressed wide and would close the gap: a
            // cone of half a millimetre keeps it open.
            relief.push(Manifold::cylinder(0.5, hole + 0.5, hole, 96).translate(Vec3::new(x, y, 0.0)));
            let stem = pull(&round(r).translate(Vec2::new(x, y)), TEST_THICK + 0.5, 0.0);
            // Flat above the plate, to turn it by.
            let grip = pull(&round(r).intersection(&plate(0.0, 0.0, 2.0 * r + 1.0, 4.0)).translate(Vec2::new(x, y)), 6.5, TEST_THICK + 0.4);
            pins.push(stem.union(&grip));
        }
        let mut body = pull(&face, TEST_THICK, 0.0);
        for m in relief {
            body = body.difference(&m);
        }
        for m in numbers {
            body = body.union(&m);
        }
        let pins = pins.into_iter().reduce(|a, b| a.union(&b)).ok_or(KernelError::Empty)?;
        // The tongue lies beside the plate; its handle is wider than any slot.
        let tongue = pull(&plate(0.0, front - 14.0, 24.0, TEST_SIZE).union(&plate(17.0, front - 14.0, 12.0, 14.0)), TEST_THICK, 0.0);
        Ok([("Fit test plate", Solid::checked(body)?), ("Fit test pins", Solid::checked(pins)?), ("Fit test tongue", Solid::checked(tongue)?)])
    })
}

/// The own correction that follows from the test piece: the smallest gap
/// whose pin turned and whose slot let the tongue slide, against what this
/// printer and material should need for that.
pub fn correction_from(smallest_free: f64, c: &Conditions) -> f64 {
    let plain = Conditions { correction: 0.0, ..c.clone() };
    // Within what a printer's settings may hold.
    (((smallest_free - gap(Fit::Slide, &plain)) * 1000.0).round() / 1000.0).clamp(-0.3, 0.5)
}
