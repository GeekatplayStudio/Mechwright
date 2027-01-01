//! Matching gears: a loose handful of gears becomes a train that turns.
//!
//! The first gear stays as it is. Each next one is fitted to the gear it is
//! nearest to touching among those already done: where the two are and how
//! their axes run says what kind of pair they are. The fitted gear keeps its
//! size as near as whole teeth allow, takes over the teeth of its driver,
//! moves the little that is missing to the exact distance and turns until
//! its teeth meet gaps. Hinges, sliders and links are made on the way.
//!
//! Everything is measured where the parts are now, with their joints as they
//! stand, so a train can be matched in the middle of a turn.

use std::f64::consts::{PI, TAU};

use glam::{DMat4, DQuat, DVec3};
use serde::Serialize;

use crate::gears::{GearKind, GearSpec, Meshing, mesh_inside, mesh_pair};
use crate::scene::{Document, Id, Joint, JointKind, Link, to_transform};
use crate::shape::Shape;
use crate::{KernelError, Result};

#[path = "gear_plan.rs"]
mod plan;
pub use plan::{TrainOptions, TrainPlan};

/// Axes this far from parallel or square are taken to be meant so.
const TILT_DEG: f64 = 15.0;
/// A gear that is asked to keep its direction may be turned this much, for
/// what a hand on the mouse leaves over.
const KEPT_DEG: f64 = 0.5;
/// Two gears whose distances to a third differ by less are equally close.
const TIE_MM: f64 = 0.05;

/// Something said about a gear: a short name for it with its values, for
/// translation, and the sentence itself.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Note {
    pub code: &'static str,
    pub args: Vec<String>,
    pub text: String,
}

const NOTES: [(&str, &str); 40] = [
    ("leans", "It leans by {0}° against the gear before it. With these teeth it would have to be turned level."),
    ("not-gear", "This is not a gear."),
    ("combined", "This gear has been joined with other shapes. Separate it first, then its teeth can be changed."),
    ("locked", "This gear is locked. Unlock it to let it be changed."),
    ("same-place", "It stands in the same place as {0}. Move it beside that gear, or above it to share its shaft."),
    ("ring-centred", "It stands in the middle of the ring. Move it to the side until the teeth nearly touch."),
    ("ring-outside", "{0} has its teeth on the inside. Put the smaller gear inside the ring."),
    ("ring-straight", "A ring gear has straight teeth: it needs a spur gear, not leaning teeth."),
    ("ring-jam", "No gear of about this size turns freely in the ring: it takes {0} to {1} teeth."),
    ("rack-double", "A rack cannot follow herringbone teeth. Use a spur or helical gear."),
    ("rack-across", "The gear's axis must lie across the rack, in line with the width of its teeth."),
    ("rack-end", "Two racks cannot drive each other. Put a gear between them."),
    ("rack-back", "It lies behind the rack. Put it on the side with the teeth."),
    ("rack-kind", "Only spur, helical and herringbone gears can be made to run on a rack."),
    ("worm-parallel", "A worm drives gears that lie across it. Turn one of the two by 90°."),
    ("worm-main", "{0} has no teeth for a worm, and the gear before is not changed. Put the worm before it in the list, then the gear becomes its worm wheel."),
    ("worm-worm", "Two worms cannot drive each other."),
    ("worm-kind", "A worm cannot run with a ring or a rack."),
    ("wheel-only", "{0} is a worm wheel: only its worm fits its teeth."),
    ("bevel-main", "{0} is not a bevel gear, and it is not changed. Choose Bevel as its kind first, then this gear can stand square to it."),
    ("bevel-parallel", "{0} is a bevel gear: it drives a gear that stands square to it."),
    ("bevel-kind", "A ring, a rack or a worm wheel cannot run with a bevel gear."),
    ("crown-parallel", "{0} is a crown gear: it drives a spur gear that lies across it."),
    ("crown-spur", "A crown gear runs with straight teeth only. Make {0} a spur gear first, then this one fits it."),
    ("crown-ratio", "A crown gear of this size cannot run with a pinion of {0} teeth: it takes {1} teeth or more."),
    ("skew", "The two axes pass each other {0} mm apart. Bevel gears need axes that meet; for crossing axes use a worm."),
    ("angle", "The axes stand at {0}° to each other. These teeth need parallel axes."),
    ("bevel-angle", "{0} is cut for shafts at {1}° to each other, and these stand at {2}°."),
    ("crossed-light", "Crossed teeth touch in one point only: for light loads."),
    ("worm-leads", "Turn the worm, not the wheel: the wheel can hardly turn the worm."),
    ("ratio-fixed", "The teeth of {0} fit one mating gear only, so the ratio cannot be chosen."),
    ("detached", "It was attached to {0} and now turns on its own shaft."),
    ("joint-replaced", "Its joint was not on its own axis; it has one there now."),
    ("face", "The teeth are only {0} mm wide: wider ones would not reach the other gear."),
    ("few-teeth", "Only {0} teeth: they are weak and run less smoothly. Twelve or more are better."),
    ("also-with", "It also ran with {0}, which is not among these gears. That pair no longer fits."),
    ("worm-short", "The worm is short for this wheel: about {0} mm would let all its teeth carry."),
    ("slid", "It slides along until the teeth meet."),
    ("ratio-far", "This ratio needs {0} teeth here, and {1} to {2} are possible."),
    ("hole", "Its shaft hole is only {0} mm now: a wider one leaves too little around it."),
];

fn note(code: &'static str, args: &[&dyn std::fmt::Display]) -> Note {
    say(&NOTES, code, args)
}

/// A note from a table of sentences.
pub(crate) fn say(table: &[(&'static str, &str)], code: &'static str, args: &[&dyn std::fmt::Display]) -> Note {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let mut text = table.iter().find(|n| n.0 == code).map_or(code, |n| n.1).to_owned();
    for (i, a) in args.iter().enumerate() {
        text = text.replace(&format!("{{{i}}}"), a);
    }
    Note { code, args, text }
}

/// The names of all notes, for the languages of the window.
pub fn note_codes() -> impl Iterator<Item = (&'static str, &'static str)> {
    NOTES.iter().copied()
}

fn short(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// What two gears are to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Situation {
    /// Side by side on parallel shafts.
    Outside,
    /// One inside a ring.
    Inside,
    /// On one shaft.
    Shaft,
    Worm,
    Bevel,
    /// A spur gear lying on the face of a crown gear.
    Crown,
    Rack,
    /// Slanted teeth on shafts that pass each other at an angle.
    Crossed,
}

/// What can be done with two gears whose teeth do not suit the way they
/// stand to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// Both become bevel gears, for the angle they stand at.
    Bevel,
    /// Both get slanted teeth, for axes that pass each other.
    Crossed,
    /// One becomes a worm and the other its wheel.
    Worm,
    /// The second is turned level with the first and gets its teeth.
    Parallel,
}

impl Change {
    pub const ALL: [Change; 4] = [Change::Bevel, Change::Crossed, Change::Worm, Change::Parallel];

    pub fn name(self) -> &'static str {
        match self {
            Change::Bevel => "bevel",
            Change::Crossed => "crossed",
            Change::Worm => "worm",
            Change::Parallel => "parallel",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Teeth {
    pub kind: &'static str,
    pub teeth: u32,
    pub module: f64,
    pub pitch_diameter: f64,
    /// `left` or `right` for leaning teeth and worms.
    pub hand: Option<&'static str>,
}

impl Teeth {
    fn of(s: &GearSpec) -> Teeth {
        let hand = match s.kind {
            GearKind::Helical { helix_deg } if helix_deg != 0.0 => Some(if helix_deg > 0.0 { "left" } else { "right" }),
            GearKind::Worm { .. } | GearKind::WormWheel { .. } => Some(if s.left_hand { "left" } else { "right" }),
            _ => None,
        };
        Teeth { kind: s.kind_name(), teeth: s.teeth, module: s.module, pitch_diameter: 2.0 * s.pitch_radius(), hand }
    }
}

/// What happened, or would happen, to one gear.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Matched {
    pub id: Id,
    pub name: String,
    /// `main`, `matched` or `skipped`.
    pub status: &'static str,
    pub driver: Option<Id>,
    pub situation: Option<Situation>,
    pub old: Option<Teeth>,
    pub new: Option<Teeth>,
    pub moved_mm: f64,
    /// How far its shaft points another way than before, degrees.
    pub turned_deg: f64,
    /// Distance between the two axes; for a rack, from the axis to its pitch
    /// line.
    pub center_distance: f64,
    /// Turns per turn of the driver, without a sign. For a rack millimetres
    /// per turn, and for the gear on a rack turns per millimetre.
    pub ratio: f64,
    /// Turns per turn of the main gear, without a sign.
    pub ratio_to_main: f64,
    /// Against the main gear: `same`, `opposite`, or `across` when the axes
    /// are not parallel.
    pub turns: &'static str,
    pub joint: Option<Id>,
    /// For a gear that is left out: what would let it run, best first.
    pub could_become: Vec<Change>,
    pub notes: Vec<Note>,
}

/// Two gears that touch without being made for it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Trouble {
    pub a: Id,
    pub b: Id,
    /// `locked`: the two would turn against each other, so the loop they
    /// close cannot turn. `touching`: they reach into each other.
    pub kind: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MatchReport {
    pub gears: Vec<Matched>,
    pub trouble: Vec<Trouble>,
}

impl Matched {
    /// Whether it has been put into the train or got other teeth.
    pub fn changed(&self) -> bool {
        self.status == "matched" || self.new.is_some() && self.new != self.old
    }
}

impl MatchReport {
    pub fn matched(&self) -> usize {
        self.gears.iter().filter(|g| g.status == "matched").count()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MatchOptions {
    /// For two gears: turns of the first for one turn of the second.
    pub ratio: Option<f64>,
    /// Keep the pairs that are already linked instead of looking for the
    /// nearest gear: for a train whose numbers have been changed.
    pub as_linked: bool,
    /// What to do with gears whose teeth do not suit the way they stand.
    /// Where this one is not possible, the best that is. None leaves such
    /// gears alone.
    pub change: Option<Change>,
    /// A gear that leans a little keeps its lean when other teeth would let
    /// it run so: that change is then offered. Otherwise a lean of less than
    /// 15 degrees is taken for a mistake and the gear is turned level.
    pub keep_direction: bool,
}

/// A gear where it stands.
#[derive(Clone, Debug)]
pub(crate) struct Gear {
    pub id: Id,
    pub name: String,
    pub spec: GearSpec,
    /// From its own axes to the world.
    pub at: DMat4,
}

impl Gear {
    pub fn of(doc: &Document, id: Id) -> Option<Gear> {
        let part = doc.part(id)?;
        let Shape::Gear(spec) = &part.shape else { return None };
        Some(Gear { id, name: part.name.clone(), spec: spec.clone(), at: doc.pose(part) })
    }

    pub fn axis(&self) -> DVec3 {
        self.at.z_axis.truncate().normalize()
    }

    pub(crate) fn along(&self) -> DVec3 {
        self.at.x_axis.truncate().normalize()
    }

    fn up(&self) -> DVec3 {
        self.at.y_axis.truncate().normalize()
    }

    pub fn base(&self) -> DVec3 {
        self.at.w_axis.truncate()
    }

    /// The middle of the teeth, on the axis.
    fn middle(&self) -> DVec3 {
        self.base() + self.axis() * self.spec.face() / 2.0
    }

    fn radius(&self) -> f64 {
        self.spec.pitch_radius()
    }

    pub fn is_ring(&self) -> bool {
        matches!(self.spec.kind, GearKind::Ring { .. })
    }

    pub fn is_worm(&self) -> bool {
        matches!(self.spec.kind, GearKind::Worm { .. })
    }

    fn is_wheel(&self) -> bool {
        matches!(self.spec.kind, GearKind::WormWheel { .. })
    }

    pub fn is_rack(&self) -> bool {
        self.spec.kind == GearKind::Rack
    }

    pub fn is_bevel(&self) -> bool {
        matches!(self.spec.kind, GearKind::Bevel { .. })
    }

    fn is_crown(&self) -> bool {
        matches!(self.spec.kind, GearKind::Crown { .. })
    }

    /// The stretch along `axis` its teeth cover, with the hub if asked for.
    fn span(&self, axis: DVec3, with_hub: bool) -> (f64, f64) {
        let (mut lo, mut hi) = (0.0, self.spec.face());
        if let (true, Some(h)) = (with_hub, self.spec.hub) {
            if self.is_bevel() || self.is_crown() { lo -= h.height } else { hi += h.height }
        }
        let (a, b) = ((self.base() + self.axis() * lo).dot(axis), (self.base() + self.axis() * hi).dot(axis));
        (a.min(b), a.max(b))
    }

    /// Turn it about its own middle so that its axis becomes `to` or its
    /// opposite, whichever is nearer.
    fn align(&mut self, to: DVec3) {
        let to = if self.axis().dot(to) < 0.0 { -to } else { to };
        self.align_exactly(to);
    }

    fn align_exactly(&mut self, to: DVec3) {
        let turn = DMat4::from_quat(DQuat::from_rotation_arc(self.axis(), to.normalize()));
        let c = self.middle();
        self.at = DMat4::from_translation(c) * turn * DMat4::from_translation(-c) * self.at;
    }

    fn shift(&mut self, by: DVec3) {
        self.at = DMat4::from_translation(by) * self.at;
    }

    fn put_middle(&mut self, to: DVec3) {
        self.shift(to - self.middle());
    }

    /// Turn about its own axis; the angle counts about `axis`.
    fn spin(&mut self, axis: DVec3, angle: f64) {
        let c = self.middle();
        self.at = DMat4::from_translation(c) * DMat4::from_quat(DQuat::from_axis_angle(axis.normalize(), angle)) * DMat4::from_translation(-c) * self.at;
    }

    fn pitch_angle(&self) -> f64 {
        TAU / f64::from(self.spec.teeth)
    }

    /// Angle about `axis` from the direction `toward` to the nearest tooth,
    /// or to the nearest gap, in the plane across the axis through `plane`.
    fn offset(&self, axis: DVec3, toward: DVec3, plane: DVec3, gap: bool) -> f64 {
        let v = self.at.inverse().transform_vector3(toward);
        let z = (plane - self.base()).dot(self.axis());
        let lean = self.spec.helix().tan() / self.radius().max(1e-9);
        let twist = match self.spec.kind {
            GearKind::Helical { .. } => -z * lean,
            GearKind::Herringbone { .. } => -(z.min(self.spec.thickness - z)) * lean,
            _ => 0.0,
        };
        let step = self.pitch_angle();
        let off = near(twist + if gap { step / 2.0 } else { 0.0 } - v.y.atan2(v.x), step);
        if self.axis().dot(axis) < 0.0 { -off } else { off }
    }
}

/// The value nearest to zero that differs from `v` by whole steps.
fn near(v: f64, step: f64) -> f64 {
    v - (v / step).round() * step
}

/// How much two stretches share.
fn shared(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.1.min(b.1) - a.0.max(b.0)
}

/// How far two stretches are from standing level: zero when they share a
/// good part of the narrower one.
fn miss(a: (f64, f64), b: (f64, f64)) -> f64 {
    let enough = 0.3 * (a.1 - a.0).min(b.1 - b.0);
    (enough - shared(a, b)).max(0.0)
}

/// How far to push `b` so that the narrower of the two lies within the other.
fn level(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (lo, hi) = (a.0 - b.0, a.1 - b.1);
    if lo.min(hi) > 0.0 { lo.min(hi) } else if lo.max(hi) < 0.0 { lo.max(hi) } else { 0.0 }
}

/// From the axis of `a` straight out to the middle of `b`.
fn apart(a: &Gear, b: &Gear) -> DVec3 {
    let v = b.middle() - a.base();
    v - a.axis() * v.dot(a.axis())
}

/// Distance between two axes as endless lines.
fn axes_apart(a: &Gear, b: &Gear) -> f64 {
    let n = a.axis().cross(b.axis());
    if n.length() < 1e-6 { apart(a, b).length() } else { (b.base() - a.base()).dot(n.normalize()).abs() }
}

/// The angle between two axes as lines, in degrees.
fn lean(a: DVec3, b: DVec3) -> f64 {
    a.cross(b).length().atan2(a.dot(b).abs()).to_degrees()
}

/// What a gear is to one that has been matched, and how far the two are from
/// touching where they should.
fn relate(d: &Gear, g: &Gear) -> (f64, std::result::Result<Situation, Note>) {
    use Situation::*;
    let angle = d.axis().dot(g.axis()).abs().min(1.0).acos().to_degrees();
    // Teeth can be made for a lean of a few degrees too.
    // Not a gear on the bevel's own shaft: that one is stacked there, not
    // its mate.
    let stacked = angle < KEPT_DEG && apart(d, g).length() < 0.25 * d.radius().min(g.radius());
    let conical = d.is_bevel() && !g.is_rack() && !g.is_ring() && d.spec.axes_deg.min(180.0 - d.spec.axes_deg) < TILT_DEG && !stacked;
    let slanted = angle > KEPT_DEG / 2.0 && axes_apart(d, g) > 0.5 * d.radius().min(g.radius()) && slants(d, g).is_some_and(|(_, off)| off.abs() < 0.2);
    let (parallel, square) = (angle < TILT_DEG && !conical && !slanted, angle > 90.0 - TILT_DEG);
    let far = |e: f64| (e - d.radius() - g.radius()).abs();

    if d.is_rack() || g.is_rack() {
        if d.is_rack() && g.is_rack() {
            return ((d.middle() - g.middle()).length(), Err(note("rack-end", &[])));
        }
        let (rack, gear) = if d.is_rack() { (d, g) } else { (g, d) };
        let v = gear.middle() - rack.middle();
        let high = v.dot(rack.up());
        let long = PI * rack.spec.transverse_module() * f64::from(rack.spec.teeth) / 2.0;
        let gap = (high - gear.radius()).abs() + (v.dot(rack.along()).abs() - long).max(0.0) + miss(rack.span(rack.axis(), false), gear.span(rack.axis(), false));
        if gear.is_worm() || gear.is_wheel() || (gear.is_bevel() || gear.is_crown()) && gear.id == d.id || gear.is_ring() {
            return (gap, Err(note("rack-kind", &[])));
        }
        if !parallel {
            return (gap, Err(note("rack-across", &[])));
        }
        if matches!(gear.spec.kind, GearKind::Herringbone { .. }) && gear.id == d.id {
            return (gap, Err(note("rack-double", &[])));
        }
        // A rack that is fitted can be turned round; the gear stays put.
        if high < 0.0 && d.is_rack() {
            return ((high.abs() - gear.radius()).abs(), Err(note("rack-back", &[])));
        }
        return (gap, Ok(Rack));
    }

    if parallel {
        let e = apart(d, g).length();
        let (a, b) = (d.span(d.axis(), false), g.span(d.axis(), false));
        let low = shared(a, b) < 0.3 * (a.1 - a.0).min(b.1 - b.0);
        // A gear stands on the shaft of another when it is nearer to its
        // middle than a quarter of the smaller one.
        let coaxial = e < 0.25 * d.radius().min(g.radius());
        if coaxial && low {
            return ((-shared(a, b)).max(0.0), Ok(Shaft));
        }
        let miss = miss(a, b);
        if d.is_ring() || g.is_ring() {
            let (ring, other) = if d.is_ring() { (d, g) } else { (g, d) };
            let gap = (e - (ring.radius() - other.radius())).abs() + miss;
            return (gap, if ring.is_ring() && other.is_ring() || e > ring.radius() {
                Err(note("ring-outside", &[&ring.name]))
            } else if e < 0.3 * (ring.radius() - other.radius()) {
                Err(note("ring-centred", &[]))
            } else if other.is_worm() || other.is_wheel() && other.id == d.id {
                Err(note("worm-kind", &[]))
            } else if other.is_bevel() && other.id == d.id {
                Err(note("bevel-parallel", &[&d.name]))
            } else if other.is_crown() && other.id == d.id {
                Err(note("crown-parallel", &[&d.name]))
            } else if other.id == d.id && other.spec.helix() != 0.0 {
                Err(note("ring-straight", &[]))
            } else {
                Ok(Inside)
            });
        }
        if coaxial {
            return ((d.radius() - g.radius()).abs(), Err(note("same-place", &[&d.name])));
        }
        return (far(e) + miss, if d.is_worm() || g.is_worm() {
            Err(note(if d.is_worm() && g.is_worm() { "worm-worm" } else { "worm-parallel" }, &[]))
        } else if d.is_wheel() {
            Err(note("wheel-only", &[&d.name]))
        } else if d.is_bevel() {
            Err(note("bevel-parallel", &[&d.name]))
        } else if d.is_crown() {
            Err(note("crown-parallel", &[&d.name]))
        } else {
            Ok(Outside)
        });
    }

    if square && (d.is_worm() || g.is_worm()) {
        if d.is_worm() && g.is_worm() {
            return (far(axes_apart(d, g)), Err(note("worm-worm", &[])));
        }
        let (worm, wheel) = if d.is_worm() { (d, g) } else { (g, d) };
        // The worm passes over the middle of the wheel, somewhere on its length.
        let v = worm.middle() - wheel.middle();
        let side = (v.dot(wheel.axis()).abs() - wheel.spec.face() / 2.0).max(0.0);
        let past = (v.dot(worm.axis()).abs() - worm.spec.face() / 2.0).max(0.0);
        let gap = far(axes_apart(d, g)) + side + past;
        return (gap, if wheel.is_ring() {
            Err(note("worm-kind", &[]))
        } else if g.is_worm() && !d.is_wheel() {
            Err(note("worm-main", &[&d.name]))
        } else {
            Ok(Worm)
        });
    }
    let loose = (d.middle() - g.middle()).length() - d.radius() - g.radius();
    let loose = loose.max(0.0);
    // A bevel cut for a few degrees was not taken as parallel above; a
    // neighbour whose shaft is parallel all the same is told so.
    if conical && angle < KEPT_DEG {
        return (loose, Err(if g.is_worm() { note("worm-parallel", &[]) } else { note("bevel-angle", &[&d.name, &short(d.spec.axes_deg), &angle.round()]) }));
    }
    let skew = axes_apart(d, g);
    let passing = skew > 0.5 * d.radius().min(g.radius());
    if passing && slants(d, g).is_some_and(|(_, off)| off.abs() < 5.0) {
        // Teeth slanted for just this angle.
        let v = g.middle() - d.middle();
        let past = |a: &Gear| (v.dot(a.axis()).abs() - a.spec.face() / 2.0).max(0.0);
        return (far(skew) + past(d) + past(g), Ok(Crossed));
    }
    if let (true, false, false, false) = (d.is_bevel(), g.is_ring(), g.is_wheel(), g.is_worm()) {
        let made = d.spec.axes_deg.min(180.0 - d.spec.axes_deg);
        if (angle - made).abs() >= TILT_DEG {
            return (loose, Err(note("bevel-angle", &[&d.name, &short(d.spec.axes_deg), &angle.round()])));
        }
        if !passing {
            return (loose, Ok(Bevel));
        }
        if !square {
            return (loose, Err(note("skew", &[&short(skew)])));
        }
    }
    if square {
        if d.is_wheel() {
            return (loose, Err(note("wheel-only", &[&d.name])));
        }
        if g.is_ring() || d.is_ring() || g.is_wheel() {
            return (loose, Err(note("bevel-kind", &[])));
        }
        if passing {
            return (loose, Err(note("skew", &[&short(skew)])));
        }
        if d.is_crown() {
            return (loose, Ok(Crown));
        }
        if g.is_crown() && !d.is_bevel() {
            return (loose, if d.spec.kind == GearKind::Spur { Ok(Crown) } else { Err(note("crown-spur", &[&d.name])) });
        }
        if !d.is_bevel() {
            return (loose, Err(note("bevel-main", &[&d.name])));
        }
        return (loose, Ok(Bevel));
    }
    (loose, Err(note("angle", &[&angle.round()])))
}

/// The slant the second of two crossing gears needs to run with the first,
/// in degrees, and how far its own is from that. None unless both have
/// plain or slanted teeth that are about equally tall: they grow with the
/// slant, and would touch the ground between the other's.
fn slants(d: &Gear, g: &Gear) -> Option<(f64, f64)> {
    let slant = |g: &Gear| match g.spec.kind {
        GearKind::Spur => Some(0.0),
        GearKind::Helical { .. } => Some(g.spec.helix().to_degrees()),
        _ => None,
    };
    let need = half_turn(-slant(d)? - crossing(d, g, facing(d, g)));
    let tall = need.to_radians().cos() / d.spec.helix().cos();
    if need.abs() > SLANT_MOST || !(0.86..=1.0 / 0.86).contains(&tall) {
        return None;
    }
    Some((need, half_turn(slant(g)? - need)))
}

/// An angle between lines, from -90 to 90 degrees.
fn half_turn(v: f64) -> f64 {
    v - (v / 180.0).round() * 180.0
}

/// Square to both axes, from the first gear to the second.
fn facing(d: &Gear, g: &Gear) -> DVec3 {
    let n = d.axis().cross(g.axis()).normalize_or(d.along());
    if (g.middle() - d.middle()).dot(n) < 0.0 { -n } else { n }
}

/// How far the axis of `g` is turned from that of `d`, seen along `n`.
fn crossing(d: &Gear, g: &Gear, n: DVec3) -> f64 {
    g.axis().dot(d.axis().cross(n)).atan2(g.axis().dot(d.axis())).to_degrees()
}

/// Square to the teeth of `d` where they face along `n`, in the plane both
/// gears touch there.
fn push_line(d: &Gear, n: DVec3) -> DVec3 {
    let (sin, cos) = d.spec.helix().sin_cos();
    n.cross(d.axis() * cos - d.axis().cross(n) * sin).normalize()
}

/// What carries a gear round: itself or the part it is fixed to, with the
/// joint that turns it about the gear's own axis (or slides a rack).
pub(crate) fn mover(doc: &Document, g: &Gear) -> Option<(Id, Id)> {
    let mut at = g.id;
    for _ in 0..64 {
        let part = doc.part(at)?;
        if doc.joint_of(at).is_some() {
            // Each joint is carried by those after it; the last is looked at
            // first.
            let mut above = above(doc, at);
            let joints: Vec<_> = doc.joints_of(at).collect();
            for j in joints.into_iter().rev() {
                let axis = above.transform_vector3(DVec3::from_array(j.axis)).normalize_or(DVec3::Z);
                let right = if g.is_rack() {
                    j.kind == JointKind::Slider && axis.dot(g.along()).abs() > 1.0 - 1e-6
                } else {
                    let o = above.transform_point3(DVec3::from_array(j.origin));
                    let off = g.base() - o;
                    j.kind == JointKind::Hinge && axis.dot(g.axis()).abs() > 1.0 - 1e-6 && (off - axis * off.dot(axis)).length() < 0.01
                };
                if right {
                    return Some((at, j.id));
                }
                above *= j.motion();
            }
            return None;
        }
        at = part.parent?;
    }
    None
}

/// What the parts above one do to it: its place in the world without its own
/// joint and transform.
pub(crate) fn above(doc: &Document, id: Id) -> DMat4 {
    let mut m = DMat4::IDENTITY;
    let mut at = doc.part(id).and_then(|p| p.parent);
    for _ in 0..64 {
        let Some(id) = at else { break };
        m = doc.motion_of(id) * m;
        at = doc.part(id).and_then(|p| p.parent);
    }
    m
}

/// Put a part somewhere, with a joint there, and take along everything that
/// is attached to it. The joint keeps its value; the part ends up exactly at
/// `to` all the same. Returns the joint.
pub(crate) fn put(doc: &mut Document, id: Id, to: DMat4, kind: JointKind, axis: DVec3, origin: DVec3) -> Option<Id> {
    let old = doc.part(id)?.transform.matrix();
    let back = above(doc, id).inverse();
    let (axis, origin) = (back.transform_vector3(axis).normalize(), back.transform_point3(origin));
    let own = doc.joints_of(id).find(|j| j.kind == kind).map(|j| j.id);
    let joint = match own {
        Some(joint) => joint,
        None => {
            // A joint of another kind goes, and its links with it.
            let gone: Vec<Id> = doc.joints.iter().filter(|j| j.part == id).map(|j| j.id).collect();
            doc.links.retain(|l| !gone.contains(&l.driver) && !gone.contains(&l.driven));
            doc.add_joint(id, kind, origin.to_array(), axis.to_array())
        }
    };
    let j = doc.joints.iter_mut().find(|j| j.id == joint)?;
    (j.origin, j.axis) = (origin.to_array(), axis.to_array());
    let rest = doc.motion_of(id).inverse() * back * to;
    doc.part_mut(id)?.transform = to_transform(&rest);
    // What is attached is described in the same rest position: it is carried
    // over whole, axes included.
    let carry = rest * old.inverse();
    let below = doc.descendants(id);
    for p in doc.parts.iter_mut().filter(|p| below.contains(&p.id)) {
        p.transform = to_transform(&(carry * p.transform.matrix()));
    }
    for j in doc.joints.iter_mut().filter(|j| below.contains(&j.part)) {
        j.origin = carry.transform_point3(DVec3::from_array(j.origin)).to_array();
        j.axis = carry.transform_vector3(DVec3::from_array(j.axis)).to_array();
    }
    Some(joint)
}

/// A gear that has its place in the train.
struct Done {
    gear: Gear,
    joint: Id,
    /// The joint's axis in the world.
    axis: DVec3,
    /// The part the joint moves.
    body: Id,
    /// Movement of the joint for one degree of the main gear.
    rate: f64,
}

/// The way a hinge or slider points: as before if there is one, else along
/// the axis of the main gear.
fn joint_axis(doc: &Document, body: Id, before: &Gear, after: &Gear, lead: DVec3) -> DVec3 {
    let line = |g: &Gear| if g.is_rack() { g.along() } else { g.axis() };
    let now = line(after);
    let same_kind = before.is_rack() == after.is_rack();
    if let (true, Some(j)) = (same_kind, doc.joint_of(body)) {
        let up = doc.part(body).map_or(DMat4::IDENTITY, |_| above(doc, body));
        let was = up.transform_vector3(DVec3::from_array(j.axis));
        // Counted against the gear's own axis, which has been turned with it.
        let own = was.dot(line(before));
        if own.abs() > 0.5 {
            return now * own.signum();
        }
    }
    if !after.is_rack() && now.dot(lead) < -1e-6 { -now } else { now }
}

fn hand(g: &GearSpec) -> f64 {
    if g.left_hand { -1.0 } else { 1.0 }
}

/// The result of fitting one gear to another.
struct Fit {
    distance: f64,
    /// Where the two touch, seen from the driver's axis and from the axis
    /// of the driven gear.
    toward: (DVec3, DVec3),
    notes: Vec<Note>,
}

/// Teeth that give a gear of module `m` the pitch radius `r`.
fn whole(r: f64, m: f64, from: u32, to: u32) -> u32 {
    ((2.0 * r / m).round().max(0.0) as u32).clamp(from, to)
}

/// Take over what must be alike in two gears that run together.
fn adopt(g: &mut GearSpec, d: &GearSpec, kind: GearKind, teeth: u32) {
    g.kind = kind;
    g.teeth = teeth;
    g.module = d.module;
    g.pressure_angle_deg = d.pressure_angle_deg;
    g.backlash = d.backlash;
    g.shift = None;
    g.slant_deg = 0.0;
    g.left_hand = false;
    g.axes_deg = 90.0;
    g.spiral_deg = 0.0;
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn upside_down(d: &Gear, g: &Gear) -> bool {
    d.axis().dot(g.axis()) < 0.0
}

/// The meshing of two gears side by side as they stand.
fn paired(d: &Gear, g: &Gear) -> Result<Meshing> {
    match g.spec.kind {
        GearKind::Herringbone { helix_deg } if upside_down(d, g) => mesh_pair(&d.spec, &GearSpec { kind: GearKind::Herringbone { helix_deg: -helix_deg }, ..g.spec.clone() }),
        _ => mesh_pair(&d.spec, &g.spec),
    }
}

/// The teeth a ratio needs, when a gear can have that many.
fn for_ratio(teeth: u32, ratio: f64, from: u32, to: u32) -> std::result::Result<u32, Note> {
    let need = (f64::from(teeth) * ratio).round();
    if (f64::from(from)..=f64::from(to)).contains(&need) { Ok(need as u32) } else { Err(note("ratio-far", &[&need, &from, &to])) }
}

fn fit_outside(d: &Gear, g: &mut Gear, ratio: Option<f64>) -> std::result::Result<Fit, Note> {
    // Leaning teeth look the same from both ends, but the arrows of
    // herringbone teeth point the other way on a gear that is upside down.
    let flipped = upside_down(d, g);
    let kind = match d.spec.kind {
        GearKind::Helical { helix_deg } => GearKind::Helical { helix_deg: -helix_deg },
        GearKind::Herringbone { helix_deg } => GearKind::Herringbone { helix_deg: if flipped { helix_deg } else { -helix_deg } },
        _ => GearKind::Spur,
    };
    let fits = ratio.is_none() && std::mem::discriminant(&g.spec.kind) == std::mem::discriminant(&kind) && paired(d, g).is_ok();
    if !fits {
        let teeth = match ratio {
            Some(r) => for_ratio(d.spec.teeth, r, 5, 400)?,
            None => whole(g.radius(), d.spec.transverse_module(), 6, 400),
        };
        adopt(&mut g.spec, &d.spec, kind, teeth);
    }
    let m = paired(d, g).map_err(|e| Note { code: "", args: Vec::new(), text: e.to_string() })?;
    let axis = d.axis();
    let toward = apart(d, g).normalize_or(d.along());
    g.align(axis);
    let up = lift(d, g, matches!(d.spec.kind, GearKind::Herringbone { .. }));
    let height = (g.middle() - d.base()).dot(axis) + up;
    g.put_middle(d.base() + axis * height + toward * m.center_distance);
    // Both are looked at in the middle of what their faces share.
    let (a, b) = (d.span(axis, false), g.span(axis, false));
    let plane = d.base() + axis * ((a.0.max(b.0) + a.1.min(b.1)) / 2.0 - d.base().dot(axis));
    let lead = d.offset(axis, toward, plane, false);
    let want = -lead * f64::from(d.spec.teeth) / f64::from(g.spec.teeth);
    let turn = near(want - g.offset(axis, -toward, plane, true), g.pitch_angle());
    g.spin(axis, turn);
    Ok(Fit { distance: m.center_distance, toward: (toward, -toward), notes: Vec::new() })
}

/// How far to move `g` along the shaft: only when the faces miss each other,
/// or when the two halves of herringbone teeth must meet.
fn lift(d: &Gear, g: &Gear, exact: bool) -> f64 {
    let (a, b) = (d.span(d.axis(), false), g.span(d.axis(), false));
    if exact {
        return (a.0 + a.1 - b.0 - b.1) / 2.0;
    }
    if shared(a, b) >= 0.6 * (a.1 - a.0).min(b.1 - b.0) { 0.0 } else { level(a, b) }
}

fn fit_inside(d: &Gear, g: &mut Gear, ratio: Option<f64>) -> std::result::Result<Fit, Note> {
    let ring_leads = d.is_ring();
    let toward = if ring_leads { apart(d, g) } else { -apart(d, g) }.normalize_or(d.along());
    let ok = |d: &GearSpec, g: &GearSpec| if ring_leads { mesh_inside(g, d) } else { mesh_inside(d, g) };
    if ratio.is_some() || ok(&d.spec, &g.spec).is_err() {
        let m = d.spec.module;
        let wanted = |from: u32, to: u32| ratio.map(|r| for_ratio(d.spec.teeth, r, from, to)).transpose();
        if ring_leads {
            let GearKind::Ring { smallest_mate, .. } = d.spec.kind else { unreachable!() };
            let most = d.spec.largest_mate();
            if most < smallest_mate {
                return Err(note("ring-jam", &[&smallest_mate, &most]));
            }
            let teeth = wanted(smallest_mate, most)?.unwrap_or_else(|| whole(g.radius(), m, smallest_mate, most));
            adopt(&mut g.spec, &d.spec, GearKind::Spur, teeth);
        } else {
            let (rim, z) = (match g.spec.kind { GearKind::Ring { rim, .. } => rim, _ => 4.0 }, d.spec.teeth);
            let mut teeth = wanted(24.max(z + 7), 600)?.unwrap_or_else(|| whole(g.radius(), m, 24, 600)).max(z + 7).max(24);
            loop {
                adopt(&mut g.spec, &d.spec, GearKind::Ring { rim, smallest_mate: z.min(12) }, teeth);
                if mesh_inside(&d.spec, &g.spec).is_ok() || teeth > z + 40 && teeth > 80 {
                    break;
                }
                teeth += 1;
            }
        }
    }
    let m = match ok(&d.spec, &g.spec) {
        Ok(m) => m,
        Err(_) => {
            let ring = if ring_leads { &d.spec } else { &g.spec };
            let GearKind::Ring { smallest_mate, .. } = ring.kind else { unreachable!() };
            return Err(note("ring-jam", &[&smallest_mate, &ring.largest_mate()]));
        }
    };
    let axis = d.axis();
    g.align(axis);
    let height = (g.middle() - d.base()).dot(axis) + lift(d, g, false);
    let side = if ring_leads { 1.0 } else { -1.0 };
    g.put_middle(d.base() + axis * height + toward * m.center_distance * side);
    let lead = d.offset(axis, toward, d.middle(), false);
    let want = lead * f64::from(d.spec.teeth) / f64::from(g.spec.teeth);
    let turn = near(want - g.offset(axis, toward, g.middle(), true), g.pitch_angle());
    g.spin(axis, turn);
    Ok(Fit { distance: m.center_distance, toward: (toward, toward), notes: Vec::new() })
}

fn fit_rack(d: &Gear, g: &mut Gear) -> std::result::Result<Fit, Note> {
    let rack_leads = d.is_rack();
    let mt = d.spec.transverse_module();
    if rack_leads {
        let kind = if d.spec.slant_deg == 0.0 { GearKind::Spur } else { GearKind::Helical { helix_deg: -d.spec.slant_deg } };
        let fits = g.spec.kind == kind && close(g.spec.module, d.spec.module) && close(g.spec.pressure_angle_deg, d.spec.pressure_angle_deg);
        if !fits {
            let teeth = whole(g.radius(), mt, 6, 400);
            adopt(&mut g.spec, &d.spec, kind, teeth);
        }
        g.align(d.axis());
    } else {
        let slant = -d.spec.helix().to_degrees();
        let fits = close(g.spec.slant_deg, slant) && close(g.spec.module, d.spec.module) && close(g.spec.pressure_angle_deg, d.spec.pressure_angle_deg);
        if !fits {
            let long = g.spec.transverse_module() * f64::from(g.spec.teeth);
            adopt(&mut g.spec, &d.spec, GearKind::Rack, (long / mt).round().clamp(4.0, 400.0) as u32);
            g.spec.slant_deg = slant;
        }
        g.align(d.axis());
        if (d.middle() - g.middle()).dot(g.up()) < 0.0 {
            // The teeth face away: turn the rack round.
            g.spin(g.axis(), PI);
        }
    }
    // The height along the gear's axis.
    let up = lift(d, g, false);
    g.shift(d.axis() * up);
    let (rack, gear) = if rack_leads { (d.clone(), g.clone()) } else { (g.clone(), d.clone()) };
    let Some(tooth) = gear.spec.tooth() else { return Err(note("rack-kind", &[])) };
    let distance = tooth.pitch + gear.spec.profile_shift() * mt;
    let v = gear.middle() - rack.middle();
    let mut notes = Vec::new();
    // The gear stands over the toothed length, a tooth from its end.
    let half = (PI * mt * (f64::from(rack.spec.teeth) / 2.0 - 1.0)).max(0.0);
    let (x, high) = (v.dot(rack.along()), v.dot(rack.up()));
    let slide = x.clamp(-half, half) - x;
    if slide.abs() > 0.5 {
        notes.push(note("slid", &[]));
    }
    let sign = if rack_leads { 1.0 } else { -1.0 };
    g.shift(rack.up() * (distance - high) * sign + rack.along() * slide * sign);
    // Where the gear's teeth and the rack's gaps are, measured along the rack.
    let (rack, gear) = if rack_leads { (d.clone(), g.clone()) } else { (g.clone(), d.clone()) };
    let down = -rack.up();
    let axis = gear.axis();
    let way = axis.cross(down).dot(rack.along());
    let (a, b) = (rack.span(rack.axis(), false), gear.span(rack.axis(), false));
    let plane = rack.base() + rack.axis() * ((a.0.max(b.0) + a.1.min(b.1)) / 2.0 - rack.base().dot(rack.axis()));
    let tooth_at = gear.offset(axis, down, plane, false) * tooth.pitch * way;
    let pitch = PI * mt;
    let lean = (plane - rack.base()).dot(rack.axis()) * rack.spec.helix().tan();
    let first = -pitch * f64::from(rack.spec.teeth) / 2.0 + lean;
    let foot = (gear.middle() - rack.base()).dot(rack.along());
    let step = near(foot + tooth_at - first, pitch);
    if rack_leads {
        g.spin(axis, -step / tooth.pitch * way);
    } else {
        g.shift(rack.along() * step);
    }
    let toward = if rack_leads { (rack.up(), down) } else { (down, rack.up()) };
    Ok(Fit { distance, toward, notes })
}

fn fit_worm(d: &Gear, g: &mut Gear, ratio: Option<f64>) -> std::result::Result<Fit, Note> {
    let worm_leads = d.is_worm();
    if worm_leads {
        let (starts, factor) = (d.spec.teeth, d.spec.worm_factor());
        let kind = GearKind::WormWheel { starts, diameter_factor: factor };
        let fits = ratio.is_none() && g.spec.kind == kind && close(g.spec.module, d.spec.module) && close(g.spec.pressure_angle_deg, d.spec.pressure_angle_deg) && g.spec.left_hand == d.spec.left_hand;
        if !fits {
            let teeth = match ratio {
                Some(r) => for_ratio(starts, r, 10, 400)?,
                None => whole(g.radius(), d.spec.module, 10, 400),
            };
            adopt(&mut g.spec, &d.spec, kind, teeth);
            g.spec.left_hand = d.spec.left_hand;
        }
    } else {
        let GearKind::WormWheel { starts, diameter_factor } = d.spec.kind else { return Err(note("worm-main", &[&d.name])) };
        if ratio.is_some() {
            return Err(note("ratio-fixed", &[&d.name]));
        }
        let length = match g.spec.kind { GearKind::Worm { length, .. } => length, _ => 30.0 };
        adopt(&mut g.spec, &d.spec, GearKind::Worm { diameter_factor, length }, starts);
        g.spec.left_hand = d.spec.left_hand;
    }
    let distance = d.radius() + g.radius();
    // The fitted axis square to the other one.
    let across = |a: DVec3, to: DVec3| (a - to * a.dot(to)).normalize_or(to.any_orthonormal_vector());
    let line = across(g.axis(), d.axis());
    g.align(line);
    let side = d.axis().cross(g.axis()).normalize();
    let toward = if (g.middle() - d.middle()).dot(side) < 0.0 { -side } else { side };
    let mut notes = Vec::new();
    let pitch = PI * d.spec.module;
    {
        let (worm, wheel) = if worm_leads { (d.clone(), g.clone()) } else { (g.clone(), d.clone()) };
        // The place on the worm the wheel stands at: not beyond its thread.
        let half = worm.spec.face() / 2.0;
        let x = (wheel.middle() - worm.middle()).dot(worm.axis());
        let limit = (half - 1.5 * pitch).max(0.0);
        let on = x.clamp(-limit, limit);
        if (on - x).abs() > 0.5 {
            notes.push(note("slid", &[]));
        }
        if worm_leads {
            g.put_middle(worm.middle() + worm.axis() * on + toward * distance);
        } else {
            g.put_middle(wheel.middle() + toward * distance - worm.axis() * on);
        }
        if wheel.spec.face() < wheel.spec.thickness - 0.01 {
            notes.push(note("face", &[&short(wheel.spec.face())]));
        }
        // The teeth in contact span about this much of the worm (DIN 3975
        // recommends twice the root of the wheel's tooth count and one).
        let want = 2.0 * worm.spec.module * (f64::from(wheel.spec.teeth) + 1.0).sqrt();
        if want > worm.spec.face() + 0.5 {
            notes.push(note("worm-short", &[&want.ceil()]));
        }
    }
    let (worm, wheel) = if worm_leads { (d.clone(), g.clone()) } else { (g.clone(), d.clone()) };
    // From the wheel to the worm.
    let out = if worm_leads { -toward } else { toward };
    let lead = worm.spec.worm_lead();
    // A thread crest crosses the line between the two axes this far along.
    let v = worm.at.inverse().transform_vector3(-out);
    let crest = hand(&worm.spec) * lead / TAU * v.y.atan2(v.x);
    let foot = (wheel.middle() - worm.base()).dot(worm.axis());
    let crest = near(crest - foot, pitch);
    // The same for the gap of the wheel, along the worm.
    let way = wheel.axis().cross(out).dot(worm.axis());
    let gap = wheel.offset(wheel.axis(), out, wheel.middle(), true) * wheel.radius() * way;
    let step = near(crest - gap, pitch);
    if worm_leads {
        g.spin(wheel.axis(), step / wheel.radius() * way);
    } else {
        g.spin(worm.axis(), step * hand(&worm.spec) * TAU / lead);
    }
    Ok(Fit { distance, toward: (toward, -toward), notes })
}

fn fit_bevel(d: &Gear, g: &mut Gear, ratio: Option<f64>) -> std::result::Result<Fit, Note> {
    let GearKind::Bevel { mate_teeth } = d.spec.kind else { return Err(note("bevel-main", &[&d.name])) };
    let teeth = d.spec.teeth;
    if ratio.is_some_and(|r| !close((f64::from(teeth) * r).round(), f64::from(mate_teeth))) {
        return Err(note("ratio-fixed", &[&d.name]));
    }
    let fits = g.spec.kind == (GearKind::Bevel { mate_teeth: teeth }) && g.spec.teeth == mate_teeth && close(g.spec.module, d.spec.module) && close(g.spec.pressure_angle_deg, d.spec.pressure_angle_deg) && close(g.spec.axes_deg, d.spec.axes_deg) && close(g.spec.spiral_deg, -d.spec.spiral_deg);
    if !fits {
        adopt(&mut g.spec, &d.spec, GearKind::Bevel { mate_teeth: teeth }, mate_teeth);
        g.spec.axes_deg = d.spec.axes_deg;
        g.spec.spiral_deg = -d.spec.spiral_deg;
    }
    let bad = |e: KernelError| Note { code: "", args: Vec::new(), text: e.to_string() };
    let (h1, h2) = (d.spec.bevel().map_err(bad)?.height, g.spec.bevel().map_err(bad)?.height);
    let tip = d.base() + d.axis() * h1;
    let v = g.middle() - tip;
    let out = (v - d.axis() * v.dot(d.axis())).normalize_or(d.along());
    // Both cones have their tip in one point; this gear looks at it.
    let (sin, cos) = d.spec.axes_deg.to_radians().sin_cos();
    let look = d.axis() * cos - out * sin;
    g.align_exactly(look);
    g.shift(tip - look * h2 - g.base());
    // From its axis to the line both cones touch in.
    let (s1, c1) = d.spec.bevel().map_err(bad)?.delta.sin_cos();
    let touch = out * s1 - d.axis() * c1;
    let back = (touch - look * touch.dot(look)).normalize();
    let lead = d.offset(d.axis(), out, d.base(), false);
    let way = d.axis().cross(out).dot(g.axis().cross(back));
    let want = lead * f64::from(teeth) / f64::from(mate_teeth) * way;
    let turn = near(want - g.offset(g.axis(), back, g.base(), true), g.pitch_angle());
    g.spin(g.axis(), turn);
    let mut notes = Vec::new();
    let width = g.spec.bevel().map_err(bad)?.face;
    if width < g.spec.thickness - 0.01 {
        notes.push(note("face", &[&short(width)]));
    }
    Ok(Fit { distance: 0.0, toward: (out, back), notes })
}

/// A crown gear and the spur gear that lies across it. The crown gear is cut
/// for one count of teeth, so the spur gear takes that; a spur gear that
/// leads gets a crown gear cut for it.
fn fit_crown(d: &Gear, g: &mut Gear, ratio: Option<f64>) -> std::result::Result<Fit, Note> {
    let crown_leads = d.is_crown();
    if let GearKind::Crown { mate_teeth } = d.spec.kind {
        if ratio.is_some_and(|r| !close((f64::from(d.spec.teeth) * r).round(), f64::from(mate_teeth))) {
            return Err(note("ratio-fixed", &[&d.name]));
        }
        let fits = g.spec.kind == GearKind::Spur && g.spec.teeth == mate_teeth && close(g.spec.module, d.spec.module) && close(g.spec.pressure_angle_deg, d.spec.pressure_angle_deg) && close(g.spec.profile_shift(), d.spec.profile_shift());
        if !fits {
            adopt(&mut g.spec, &d.spec, GearKind::Spur, mate_teeth);
            g.spec.shift = d.spec.shift;
        }
    } else {
        let kind = GearKind::Crown { mate_teeth: d.spec.teeth };
        let cut = |g: &GearSpec| g.crown().is_ok();
        let fits = ratio.is_none() && g.spec.kind == kind && close(g.spec.module, d.spec.module) && close(g.spec.pressure_angle_deg, d.spec.pressure_angle_deg) && close(g.spec.profile_shift(), d.spec.profile_shift()) && cut(&g.spec);
        if !fits {
            let teeth = match ratio {
                Some(r) => for_ratio(d.spec.teeth, r, 12, 400)?,
                None => whole(g.radius(), d.spec.module, 12, 400),
            };
            adopt(&mut g.spec, &d.spec, kind, teeth);
            g.spec.shift = d.spec.shift;
            // Thick enough for the taller teeth of a larger module.
            g.spec.thickness = g.spec.thickness.max((4.0 * g.spec.module).max(2.5 * g.spec.module + 1.5));
            if !cut(&g.spec) {
                let more = (g.spec.teeth + 1..=400).find(|z| cut(&GearSpec { teeth: *z, ..g.spec.clone() }));
                match more {
                    Some(z) if ratio.is_some() => return Err(note("crown-ratio", &[&d.spec.teeth, &z])),
                    Some(z) => g.spec.teeth = z,
                    None => return Err(note("crown-ratio", &[&d.spec.teeth, &400])),
                }
            }
        }
    }
    let place = |g: &Gear| g.spec.crown_place().ok_or_else(|| note("crown-ratio", &[&if crown_leads { g.spec.teeth } else { d.spec.teeth }, &g.spec.teeth]));
    let (out, down);
    if crown_leads {
        let (height, far) = place(d)?;
        // Straight out from the crown gear's axis, to where the other is.
        let side = d.base() + d.axis() * height;
        let v = g.middle() - side;
        let v = v - d.axis() * v.dot(d.axis());
        let along = g.axis() - d.axis() * g.axis().dot(d.axis());
        let along = along.normalize_or(d.along());
        out = if along.dot(v) < 0.0 { -along } else { along };
        g.align(out);
        g.put_middle(side + out * far);
        down = -d.axis();
    } else {
        // It stands on the side it is on, and looks at the pinion.
        let look = d.middle() - g.middle();
        let look = (look - d.axis() * look.dot(d.axis())).normalize_or(d.along());
        let up = (g.axis() - d.axis() * g.axis().dot(d.axis())).normalize_or(look);
        // Its own direction counts, unless the teeth would face away.
        let up = if up.dot(look) < 0.0 { -up } else { up };
        g.align_exactly(up);
        let (height, far) = place(g)?;
        let side = if (g.middle() - d.middle()).dot(d.axis()) < 0.0 { -d.axis() } else { d.axis() };
        g.shift(d.middle() + side * far - up * height - g.base());
        out = -side;
        down = -up;
    }
    // Teeth of one in the gaps of the other, seen where the pinion lies on
    // the disc.
    let (from, to) = if crown_leads { (out, down) } else { (down, out) };
    let way = d.axis().cross(from).dot(g.axis().cross(to));
    let lead = d.offset(d.axis(), from, d.middle(), false);
    let want = lead * f64::from(d.spec.teeth) / f64::from(g.spec.teeth) * way;
    let turn = near(want - g.offset(g.axis(), to, g.middle(), true), g.pitch_angle());
    g.spin(g.axis(), turn);
    Ok(Fit { distance: 0.0, toward: (from, to), notes: Vec::new() })
}

/// Slanted teeth on shafts that pass each other. Both are pressed against
/// the same flat rack from two sides, each turned its own way, so they touch
/// in one point and turn evenly.
fn fit_crossed(d: &Gear, g: &mut Gear, ratio: Option<f64>) -> std::result::Result<Fit, Note> {
    let Some((need, off)) = slants(d, g) else { return Err(note("angle", &[&0])) };
    let shift = -d.spec.profile_shift();
    let slant = if off.abs() < 5.0 { g.spec.helix().to_degrees() } else { need };
    let press = press_for(&d.spec, slant);
    let fits = ratio.is_none() && off.abs() < 5.0 && close(g.spec.module, d.spec.module) && close(g.spec.pressure_angle_deg, press) && close(g.spec.profile_shift(), shift);
    if !fits {
        let teeth = match ratio {
            Some(r) => for_ratio(d.spec.teeth, r, 5, 400)?,
            None => whole(g.radius(), d.spec.module / slant.to_radians().cos(), 6, 400),
        };
        adopt(&mut g.spec, &d.spec, slanted(slant), teeth);
        g.spec.shift = Some(shift);
        g.spec.pressure_angle_deg = press;
    }
    let n = facing(d, g);
    let turn = half_turn(-(d.spec.helix() + g.spec.helix()).to_degrees()).to_radians();
    g.align(d.axis() * turn.cos() + d.axis().cross(n) * turn.sin());
    let distance = d.radius() + g.radius();
    g.put_middle(d.middle() + n * distance);
    // Both teeth move along this line where they touch.
    let line = push_line(d, n);
    let (a, b) = (d.axis().cross(n).dot(line) * d.radius(), g.axis().cross(-n).dot(line) * g.radius());
    let want = d.offset(d.axis(), n, d.middle(), false) * a / b;
    let spin = near(want - g.offset(g.axis(), -n, g.middle(), true), g.pitch_angle());
    g.spin(g.axis(), spin);
    Ok(Fit { distance, toward: (n, -n), notes: vec![note("crossed-light", &[])] })
}

/// The pressure angle of a gear with another slant than `d` that is pressed
/// against the same rack. It counts in the plane of rotation, where a
/// slanted tooth looks flatter than it is.
fn press_for(d: &GearSpec, slant_deg: f64) -> f64 {
    (d.pressure_angle_deg.to_radians().tan() * d.helix().cos() / slant_deg.to_radians().cos()).atan().to_degrees()
}

fn slanted(helix_deg: f64) -> GearKind {
    if helix_deg.abs() < 1e-9 { GearKind::Spur } else { GearKind::Helical { helix_deg } }
}

/// The steepest slant that still runs well.
const SLANT_MOST: f64 = 45.0 + 1e-6;

/// Other teeth for two gears that cannot run as they are. `free` tells
/// whether the first may be changed as well, `flip` whether it may also be
/// turned over. The second comes out roughly in its place.
fn convert(change: Change, d: &Gear, g: &Gear, free: bool, flip: bool, ratio: Option<f64>) -> Option<(Gear, Gear)> {
    let round = |g: &Gear| !g.is_ring() && !g.is_rack();
    let (mut a, mut b) = (d.clone(), g.clone());
    // Take on another kind without leaving the place.
    let become_kind = |g: &mut Gear, kind: GearKind, teeth: u32| {
        let (middle, like) = (g.middle(), g.spec.clone());
        adopt(&mut g.spec, &like, kind, teeth);
        g.put_middle(middle);
    };
    match change {
        Change::Parallel => {
            if d.is_worm() || d.is_wheel() || d.is_bevel() || d.is_crown() {
                if !free {
                    return None;
                }
                let teeth = whole(d.radius(), d.spec.module, 8, 400);
                become_kind(&mut a, GearKind::Spur, teeth);
            }
            if g.is_worm() || g.is_wheel() || g.is_bevel() || g.is_crown() {
                let teeth = whole(g.radius(), g.spec.module, 8, 400);
                become_kind(&mut b, GearKind::Spur, teeth);
            }
            b.align(d.axis());
        }
        Change::Crossed => {
            if !round(d) || !round(g) || lean(d.axis(), g.axis()) < KEPT_DEG {
                return None;
            }
            let plain = |g: &Gear| matches!(g.spec.kind, GearKind::Spur | GearKind::Helical { .. });
            if !plain(&b) {
                let teeth = whole(g.radius(), g.spec.module, 8, 400);
                become_kind(&mut b, GearKind::Spur, teeth);
            }
            if !plain(d) || slants(d, &b).is_none() {
                if !free {
                    return None;
                }
                let half = -half_turn(crossing(d, g, facing(d, g))) / 2.0;
                let teeth = whole(d.radius(), d.spec.module / half.to_radians().cos(), 6, 400);
                become_kind(&mut a, slanted(half), teeth);
                a.spec.shift = Some(0.0);
            }
            let (need, _) = slants(&a, &b)?;
            let teeth = match ratio {
                Some(r) => for_ratio(a.spec.teeth, r, 5, 400).ok()?,
                None => whole(g.radius(), a.spec.module / need.to_radians().cos(), 6, 400),
            };
            adopt(&mut b.spec, &a.spec, slanted(need), teeth);
            b.spec.shift = Some(-a.spec.profile_shift());
            b.spec.pressure_angle_deg = press_for(&a.spec, need);
        }
        Change::Worm => {
            if !round(d) || !round(g) {
                return None;
            }
            // A square neighbour keeps its axis when the two pass each other;
            // else it is laid across.
            let square = d.axis().dot(g.axis()).abs() < TILT_DEG.to_radians().sin();
            if !(square && axes_apart(d, g) > 0.5 * d.radius().min(g.radius())) {
                let across = d.axis().cross(apart(d, g).normalize_or(d.along()));
                b.align(across);
            }
            let thick = |g: &Gear| (2.0 * g.radius() / g.spec.module).round().clamp(8.0, 16.0);
            let worm = |diameter_factor: f64, wheel: u32, m: f64| GearKind::Worm { diameter_factor, length: (2.0 * m * (f64::from(wheel) + 1.0).sqrt()).ceil().max(20.0) };
            let m = d.spec.module;
            if d.is_worm() {
                if g.is_worm() {
                    let teeth = whole(g.radius(), g.spec.module, 20, 400);
                    become_kind(&mut b, GearKind::Spur, teeth);
                }
            } else if d.is_wheel() {
                let kind = worm(d.spec.worm_factor(), d.spec.teeth, m);
                become_kind(&mut b, kind, 1);
            } else if !free {
                return None;
            } else if g.is_worm() || g.radius() < 0.8 * d.radius() {
                // The smaller one becomes the worm.
                let wheel = whole(d.radius(), m, 10, 400);
                let (starts, factor) = if g.is_worm() { (g.spec.teeth, g.spec.worm_factor()) } else { (1, thick(g)) };
                if !g.is_worm() {
                    become_kind(&mut b, worm(factor, wheel, m), 1);
                }
                become_kind(&mut a, GearKind::WormWheel { starts, diameter_factor: factor }, wheel);
            } else {
                let wheel = ratio.map_or_else(|| whole(g.radius(), m, 10, 400), |r| r.round().clamp(10.0, 400.0) as u32);
                become_kind(&mut a, worm(thick(d), wheel, m), 1);
            }
        }
        Change::Bevel => {
            if !round(d) || !round(g) {
                return None;
            }
            let angle = d.axis().dot(g.axis()).abs().min(1.0).acos().to_degrees();
            let made = d.spec.axes_deg.min(180.0 - d.spec.axes_deg);
            let stays = d.is_bevel() && (angle - made).abs() < TILT_DEG;
            if !stays && !free {
                return None;
            }
            // The tip both cones share can lie on either side of each gear:
            // take the way that moves the second one least.
            let mut best: Option<(f64, Gear, Gear)> = None;
            for (over, look) in [(false, g.axis()), (false, -g.axis()), (true, g.axis()), (true, -g.axis())] {
                if over && (stays || !flip) {
                    continue;
                }
                let up = if over { -d.axis() } else { d.axis() };
                let axes = if stays { d.spec.axes_deg } else { up.dot(look).clamp(-1.0, 1.0).acos().to_degrees() };
                if !(KEPT_DEG..=180.0 - KEPT_DEG).contains(&axes) {
                    continue;
                }
                let (mut p, mut q) = (d.clone(), g.clone());
                if !stays {
                    let z = if d.is_worm() { whole(d.radius(), d.spec.module, 12, 400) } else { d.spec.teeth };
                    let mut mate = match ratio {
                        Some(r) => for_ratio(z, r, 6, 400).ok()?,
                        None => whole(g.radius(), d.spec.module, 6, 400),
                    };
                    // Nearer to equal until neither is too flat.
                    let ok = loop {
                        let cone = |teeth: u32, mate_teeth: u32| GearSpec { kind: GearKind::Bevel { mate_teeth }, teeth, axes_deg: axes, ..d.spec.clone() }.bevel().is_ok();
                        if cone(z, mate) && cone(mate, z) {
                            break true;
                        }
                        if ratio.is_some() || mate == z {
                            break false;
                        }
                        mate = if mate > z { mate - 1 } else { mate + 1 };
                    };
                    if !ok {
                        continue;
                    }
                    let middle = d.middle();
                    let like = d.spec.clone();
                    adopt(&mut p.spec, &like, GearKind::Bevel { mate_teeth: mate }, z);
                    p.spec.axes_deg = axes;
                    if over {
                        p.align_exactly(up);
                    }
                    p.put_middle(middle);
                }
                let GearKind::Bevel { mate_teeth } = p.spec.kind else { return None };
                adopt(&mut q.spec, &p.spec, GearKind::Bevel { mate_teeth: p.spec.teeth }, mate_teeth);
                q.spec.axes_deg = axes;
                let (h1, h2) = (p.spec.bevel().ok()?.height, q.spec.bevel().ok()?.height);
                q.align_exactly(look);
                q.shift(p.base() + up * h1 - look * h2 - q.base());
                let far = (q.middle() - g.middle()).length() + if over { 1e-3 } else { 0.0 };
                if best.as_ref().is_none_or(|b| far < b.0) {
                    best = Some((far, p, q));
                }
            }
            (_, a, b) = best?;
        }
    }
    Some((a, b))
}

/// What would make two gears run that do not, best first: the first gear,
/// the second one fitted to it, what they are then and how they touch.
fn remedies(d: &Gear, g: &Gear, free: bool, flip: bool, ratio: Option<f64>) -> Vec<(Change, Gear, Gear, Situation, Fit)> {
    let angle = d.axis().dot(g.axis()).abs().min(1.0).acos().to_degrees();
    let passing = axes_apart(d, g) > 0.5 * d.radius().min(g.radius());
    let square = angle > 90.0 - TILT_DEG;
    use Change::*;
    let order: &[Change] = if d.is_rack() || g.is_rack() || d.is_ring() || g.is_ring() {
        &[Parallel]
    } else if angle < TILT_DEG {
        if d.is_worm() || g.is_worm() || d.is_wheel() {
            &[Worm, Parallel]
        } else if angle < KEPT_DEG {
            &[Parallel, Worm]
        } else if passing {
            &[Crossed, Bevel, Parallel]
        } else {
            &[Bevel, Parallel]
        }
    } else if d.is_worm() || g.is_worm() || d.is_wheel() {
        &[Worm, Crossed, Bevel, Parallel]
    } else {
        match (passing, square) {
            (true, true) => &[Worm, Crossed, Bevel, Parallel],
            (true, false) => &[Crossed, Bevel, Parallel],
            (false, true) => &[Bevel, Worm, Parallel],
            (false, false) => &[Bevel, Parallel],
        }
    };
    let made = |change: Change| {
        let (a, mut b) = convert(change, d, g, free, flip, ratio)?;
        let how = relate(&a, &b).1.ok()?;
        let right = match change {
            Bevel => how == Situation::Bevel,
            Crossed => how == Situation::Crossed,
            Worm => how == Situation::Worm,
            Parallel => matches!(how, Situation::Outside | Situation::Inside | Situation::Rack),
        };
        let fit = if right { fit_as(how, &a, &mut b, ratio).ok()? } else { return None };
        Some((change, a, b, how, fit))
    };
    let mut ways: Vec<_> = order.iter().filter_map(|c| made(*c)).collect();
    // First those that leave the gear pointing as it does.
    ways.sort_by_key(|w| lean(w.2.axis(), g.axis()) > KEPT_DEG);
    ways
}

fn fit_as(how: Situation, d: &Gear, g: &mut Gear, ratio: Option<f64>) -> std::result::Result<Fit, Note> {
    match how {
        Situation::Outside => fit_outside(d, g, ratio),
        Situation::Inside => fit_inside(d, g, ratio),
        Situation::Worm => fit_worm(d, g, ratio),
        Situation::Bevel => fit_bevel(d, g, ratio),
        Situation::Crown => fit_crown(d, g, ratio),
        Situation::Crossed => fit_crossed(d, g, ratio),
        Situation::Rack => fit_rack(d, g),
        Situation::Shaft => Ok(fit_shaft(d, g)),
    }
}

fn fit_shaft(d: &Gear, g: &mut Gear) -> Fit {
    let axis = d.axis();
    g.align(axis);
    let off = apart(d, g);
    g.shift(-off);
    // Faces and hubs side by side, not in one another.
    let (a, b) = (d.span(axis, true), g.span(axis, true));
    if shared(a, b) > 0.0 {
        let above = g.middle().dot(axis) >= d.middle().dot(axis);
        g.shift(axis * if above { a.1 - b.0 } else { a.0 - b.1 });
    }
    Fit { distance: 0.0, toward: (d.along(), d.along()), notes: Vec::new() }
}

/// Movement of the driven joint for a movement of the driver's: degrees, or
/// millimetres for a rack.
fn ratio_of(how: Situation, d: &Gear, d_axis: DVec3, g: &Gear, g_axis: DVec3, toward: (DVec3, DVec3)) -> f64 {
    if how == Situation::Shaft {
        return d_axis.dot(g_axis).signum();
    }
    // Speed of the teeth where they meet, along the driven gear's own way.
    let turn = |axis: DVec3, out: DVec3| axis.cross(out);
    let z = |g: &Gear| f64::from(g.spec.teeth);
    match how {
        Situation::Rack if d.is_rack() => {
            let r = z(g) * g.spec.transverse_module() / 2.0;
            d_axis.dot(turn(g_axis, toward.1)) / r * 180.0 / PI
        }
        Situation::Rack => {
            let r = z(d) * d.spec.transverse_module() / 2.0;
            turn(d_axis, toward.0).dot(g_axis) * r * PI / 180.0
        }
        Situation::Worm => {
            // A right-hand thread that turns forwards draws the wheel back.
            let (worm, wheel, w_axis, out) = if d.is_worm() { (d, g, d_axis, toward.1) } else { (g, d, g_axis, toward.0) };
            let own = w_axis.dot(worm.axis());
            let wheel_axis = if d.is_worm() { g_axis } else { d_axis };
            let r = -hand(&worm.spec) * own * worm.axis().dot(turn(wheel_axis, out)) * z(worm) / z(wheel);
            if d.is_worm() { r } else { 1.0 / r }
        }
        Situation::Crossed => {
            let line = push_line(d, toward.0);
            z(d) / z(g) * (turn(d_axis, toward.0).dot(line) * turn(g_axis, toward.1).dot(line)).signum()
        }
        _ => z(d) / z(g) * turn(d_axis, toward.0).dot(turn(g_axis, toward.1)).signum(),
    }
}

/// The gears that run together through a link: driver, driven, the link's
/// place in the document and what they are to each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub driver: Id,
    pub driven: Id,
    pub link: usize,
    pub situation: Situation,
}

/// The gears a joint turns, in the document's order.
fn carried(doc: &Document) -> Vec<(Id, Gear)> {
    doc.parts.iter().filter_map(|p| Gear::of(doc, p.id)).filter_map(|g| Some((mover(doc, &g)?.1, g))).collect()
}

/// Two gears that turn each other, for working out what goes through them.
pub(crate) struct Run {
    pub a: Id,
    pub b: Id,
    /// Movement of the second for a movement of the first, without a sign.
    pub ratio: f64,
    pub situation: Situation,
}

/// Every two gears whose teeth meet or that share a shaft, with the speeds
/// the links give them, and all joints that turn together with a gear.
/// Links alone do not tell: several shafts can hang on one of them.
pub(crate) fn running(doc: &Document, with: Id) -> (Vec<Run>, Vec<(Id, Vec<Id>)>) {
    let gears = carried(doc);
    let Some(first) = gears.iter().find(|g| g.1.id == with).map(|g| g.0) else { return Default::default() };
    // How far each joint moves while the first moves by one.
    let mut rates = vec![(first, 1.0f64)];
    let mut at = 0;
    while at < rates.len() {
        let (joint, rate) = rates[at];
        for l in doc.links.iter().filter(|l| l.swing == 0.0 && l.curve.is_empty() && l.ratio.abs() > 1e-12) {
            let next = if l.driver == joint { (l.driven, rate * l.ratio.abs()) } else if l.driven == joint { (l.driver, rate / l.ratio.abs()) } else { continue };
            if !rates.iter().any(|r| r.0 == next.0) {
                rates.push(next);
            }
        }
        at += 1;
    }
    let speed = |joint: Id| rates.iter().find(|r| r.0 == joint).map(|r| r.1);
    let moving: Vec<(f64, &(Id, Gear))> = gears.iter().filter_map(|g| Some((speed(g.0)?, g))).collect();
    let mut runs = Vec::new();
    for (i, (fast, (on, a))) in moving.iter().enumerate() {
        for (slow, (other, b)) in &moving[i + 1..] {
            let ratio = slow / fast;
            if on == other {
                runs.push(Run { a: a.id, b: b.id, ratio: 1.0, situation: Situation::Shaft });
                continue;
            }
            let (far, how) = match relate(a, b) {
                (far, Ok(how)) => (far, how),
                _ => match relate(b, a) {
                    (far, Ok(how)) => (far, how),
                    _ => continue,
                },
            };
            let teeth = f64::from(a.spec.teeth) / f64::from(b.spec.teeth);
            let right = match how {
                Situation::Shaft => (ratio - 1.0).abs() < 1e-3,
                Situation::Rack => true,
                _ => (ratio / teeth - 1.0).abs() < 0.12,
            };
            if right && far < 1.5 * a.spec.module.max(b.spec.module) {
                runs.push(Run { a: a.id, b: b.id, ratio, situation: how });
            }
        }
    }
    let joints = rates.iter().map(|r| (r.0, gears.iter().filter(|g| g.0 == r.0).map(|g| g.1.id).collect())).collect();
    (runs, joints)
}

/// Every pair of gears joined by a link.
pub fn pairs(doc: &Document) -> Vec<Pair> {
    let gears = carried(doc);
    let mut out = Vec::new();
    for (link, l) in doc.links.iter().enumerate().filter(|(_, l)| l.swing == 0.0 && l.curve.is_empty()) {
        // A shaft can carry several gears: the two that are nearest to
        // touching are those that run together.
        let mut best: Option<(f64, Pair)> = None;
        for (_, a) in gears.iter().filter(|g| g.0 == l.driver) {
            for (_, b) in gears.iter().filter(|g| g.0 == l.driven) {
                let (far, how) = relate(a, b);
                // Gears that no longer fit are still a pair.
                let how = how.unwrap_or(Situation::Outside);
                if best.as_ref().is_none_or(|x| far < x.0) {
                    best = Some((far, Pair { driver: a.id, driven: b.id, link, situation: how }));
                }
            }
        }
        out.extend(best.map(|b| b.1));
    }
    out
}

/// Whether two linked gears still fit: teeth, distance, turn and ratio.
pub fn fits(doc: &Document, pair: &Pair) -> bool {
    let mut copy = doc.clone();
    // A lock does not keep the teeth from fitting.
    for p in &mut copy.parts {
        p.locked = false;
    }
    let (Some(link), Some(old)) = (doc.links.get(pair.link), Gear::of(doc, pair.driven)) else { return false };
    let Ok(report) = copy.match_gears(&[pair.driver, pair.driven], &MatchOptions::default()) else { return false };
    let Some(new) = Gear::of(&copy, pair.driven).filter(|_| report.matched() == 1) else { return false };
    let reach = if old.is_rack() { 1.0 } else { old.radius() };
    let slack = 0.02 + old.spec.backlash / 4.0;
    let made = report.gears[1].joint.and_then(|j| copy.links.iter().find(|l| l.driven == j));
    new.spec == old.spec
        && (new.middle() - old.middle()).length() < slack
        && (new.along() - old.along()).length() * reach < slack
        && made.is_some_and(|l| (l.ratio.abs() - link.ratio.abs()).abs() < 1e-6 * link.ratio.abs().max(1.0))
}

/// The whole train a gear belongs to, in the order it is driven, the gear
/// that drives all others first.
pub fn train_of(doc: &Document, id: Id) -> Vec<Id> {
    let all = pairs(doc);
    // Up to the first driver, then down through everything it drives.
    let mut first = id;
    for _ in 0..all.len() {
        match all.iter().find(|p| p.driven == first) {
            Some(p) if p.driver != id => first = p.driver,
            _ => break,
        }
    }
    let mut out = vec![first];
    let mut at = 0;
    while at < out.len() {
        let now = out[at];
        for p in all.iter().filter(|p| p.driver == now) {
            if !out.contains(&p.driven) {
                out.push(p.driven);
            }
        }
        at += 1;
    }
    if out.contains(&id) { out } else { vec![id] }
}

impl Document {
    /// Fit gears to each other, in the order given: the first is the main
    /// one and stays as it is. Gears that cannot be matched are left alone
    /// and named in the report. Fails, changing nothing, when there is no
    /// main gear to start from.
    pub fn match_gears(&mut self, ids: &[Id], options: &MatchOptions) -> Result<MatchReport> {
        let bad = |s: &str| Err(KernelError::InvalidDimension(s.into()));
        let mut order: Vec<Id> = Vec::new();
        for id in ids {
            if self.part(*id).is_none() {
                return Err(KernelError::InvalidDimension(format!("there is no part with id {id}")));
            }
            if !order.contains(id) {
                order.push(*id);
            }
        }
        let [first, rest @ ..] = &order[..] else { return bad("select the main gear first, then the gears to match to it") };
        if rest.is_empty() {
            return bad("select at least two gears: the first is the main one, the others are matched to it");
        }
        if let Some(r) = options.ratio {
            if rest.len() != 1 {
                return bad("a ratio can be set for two gears only");
            }
            if !(r.is_finite() && (0.01..=400.0).contains(&r)) {
                return bad("the ratio must be between 0.01 and 400");
            }
        }
        let mut doc = self.clone();
        let Some(main) = Gear::of(&doc, *first) else {
            return bad("the first part must be a gear; the others are matched to it");
        };
        let mut old_pairs = pairs(&doc);
        let old_driver: Vec<(Id, Id)> = old_pairs.iter().map(|p| (p.driven, p.driver)).collect();
        old_pairs.retain(|p| order.contains(&p.driver) != order.contains(&p.driven));

        // A gear fixed to another gear would be swung round it.
        let mut freed: Vec<(Id, Note)> = Vec::new();
        for id in &order {
            let Some(g) = Gear::of(&doc, *id) else { continue };
            let body = mover(&doc, &g).map_or(*id, |m| m.0);
            let mut up = doc.part(body).and_then(|p| p.parent);
            let mut over = None;
            for _ in 0..64 {
                let Some(at) = up else { break };
                if order.contains(&at) && Gear::of(&doc, at).is_some() {
                    over = Some(at);
                }
                up = doc.part(at).and_then(|p| p.parent);
            }
            let Some(over) = over else { continue };
            let name = doc.part(over).map_or_else(String::new, |p| p.name.clone());
            let parent = doc.part(over).and_then(|p| p.parent);
            let Some(world) = doc.part(body).map(|p| doc.pose(p)) else { continue };
            let has = doc.joint_of(body).map(|j| {
                let m = above(&doc, body);
                (j.kind, m.transform_vector3(DVec3::from_array(j.axis)), m.transform_point3(DVec3::from_array(j.origin)))
            });
            if let Some(p) = doc.part_mut(body) {
                p.parent = parent;
            }
            let (kind, axis, origin) = has.unwrap_or(if g.is_rack() { (JointKind::Slider, g.along(), g.base()) } else { (JointKind::Hinge, g.axis(), g.base()) });
            put(&mut doc, body, world, kind, axis, origin);
            freed.push((*id, note("detached", &[&name])));
        }
        let was_with = |id: Id| old_pairs.iter().find_map(|p| if p.driver == id { Some(p.driven) } else if p.driven == id { Some(p.driver) } else { None });

        let blank = |id: Id, status: &'static str| Matched {
            id,
            name: self.part(id).map_or_else(String::new, |p| p.name.clone()),
            status,
            driver: None,
            situation: None,
            old: None,
            new: None,
            moved_mm: 0.0,
            turned_deg: 0.0,
            center_distance: 0.0,
            ratio: 1.0,
            ratio_to_main: 1.0,
            turns: "same",
            joint: None,
            could_become: Vec::new(),
            notes: freed.iter().filter(|f| f.0 == id).map(|f| f.1.clone()).collect(),
        };

        // The main gear only gets what it needs to turn.
        let mut head = blank(*first, "main");
        let main = Gear::of(&doc, *first).unwrap_or(main);
        let (body, joint) = match mover(&doc, &main) {
            Some(m) => m,
            None => {
                let kind = if main.is_rack() { JointKind::Slider } else { JointKind::Hinge };
                if doc.joint_of(*first).is_some() {
                    head.notes.push(note("joint-replaced", &[]));
                }
                let axis = if main.is_rack() { main.along() } else { main.axis() };
                let Some(j) = put(&mut doc, *first, main.at, kind, axis, main.base()) else { return bad("the main gear cannot be given a joint") };
                (*first, j)
            }
        };
        let axis_of = |doc: &Document, joint: Id, body: Id| {
            let j = doc.joints.iter().find(|j| j.id == joint);
            j.map_or(DVec3::Z, |j| above(doc, body).transform_vector3(DVec3::from_array(j.axis)).normalize_or(DVec3::Z))
        };
        let axis = axis_of(&doc, joint, body);
        let own: Vec<Id> = order.iter().filter_map(|id| Gear::of(&doc, *id)).filter_map(|g| mover(&doc, &g)).map(|m| m.1).collect();
        doc.links.retain(|l| !(l.driven == joint && own.contains(&l.driver)));
        head.old = Some(Teeth::of(&main.spec));
        head.new = head.old.clone();
        head.joint = Some(joint);
        let mut report = MatchReport { gears: vec![head], trouble: Vec::new() };
        let mut done = vec![Done { gear: main, joint, axis, body, rate: 1.0 }];

        for id in rest {
            let skip = |why: Note, g: Option<&Gear>| {
                let mut m = blank(*id, "skipped");
                m.old = g.map(|g| Teeth::of(&g.spec));
                m.notes = vec![why];
                m
            };
            let Some(before) = Gear::of(&doc, *id) else {
                fn holds(shape: &Shape) -> bool {
                    match shape {
                        Shape::Gear(_) => true,
                        Shape::Group { children, .. } => children.iter().any(|c| holds(&c.shape)),
                        _ => false,
                    }
                }
                let inside = doc.part(*id).is_some_and(|p| holds(&p.shape));
                report.gears.push(skip(note(if inside { "combined" } else { "not-gear" }, &[]), None));
                continue;
            };
            if doc.part(*id).is_some_and(|p| p.locked) {
                report.gears.push(skip(note("locked", &[]), Some(&before)));
                continue;
            }
            // The nearest gear leads; of two equally near ones the later.
            let linked = old_driver.iter().find(|l| l.0 == *id).map(|l| l.1).filter(|_| options.as_linked);
            let mut best: Option<(f64, usize, Situation)> = None;
            let mut worst: Option<(f64, Note, usize)> = None;
            for (i, d) in done.iter().enumerate() {
                if linked.is_some_and(|l| l != d.gear.id && done.iter().any(|d| d.gear.id == l)) {
                    continue;
                }
                match relate(&d.gear, &before) {
                    (far, Ok(how)) => {
                        if best.as_ref().is_none_or(|b| far <= b.0 + TIE_MM) {
                            best = Some((far.min(best.as_ref().map_or(far, |b| b.0)), i, how));
                        }
                    }
                    (far, Err(why)) => {
                        if worst.as_ref().is_none_or(|w| far < w.0) {
                            worst = Some((far, why, i));
                        }
                    }
                }
            }
            // A gear that nearly touches one it cannot run with was not
            // meant for another at the far end.
            if let (Some((near, ..)), Some((far, ..))) = (&best, &worst) {
                let size = if before.is_rack() { before.spec.module * 10.0 } else { before.radius() };
                if *near > far + size {
                    best = None;
                }
            }
            // Before a gear is turned level, see whether other teeth suit it
            // as it stands.
            if let (true, Some((_, i, how))) = (options.keep_direction, &best) {
                let (lead, how) = (&done[*i], *how);
                let mut level = before.clone();
                let turns = how != Situation::Shaft && fit_as(how, &lead.gear, &mut level, options.ratio).is_ok() && lean(level.axis(), before.axis()) > KEPT_DEG;
                if turns {
                    let (free, flip) = may_change(&doc, &report, lead);
                    let kept = remedies(&lead.gear, &before, free, flip, options.ratio).iter().any(|w| lean(w.2.axis(), before.axis()) <= KEPT_DEG);
                    if kept && options.change != Some(Change::Parallel) {
                        worst = Some((0.0, note("leans", &[&short(lean(lead.gear.axis(), before.axis()))]), *i));
                        best = None;
                    }
                }
            }
            let mut made = None;
            if best.is_none() {
                let Some((_, why, i)) = worst else {
                    report.gears.push(skip(note("angle", &[&0]), Some(&before)));
                    continue;
                };
                // The gear before may get other teeth as long as nothing
                // else runs with them.
                let lead = &done[i];
                let (free, flip) = may_change(&doc, &report, lead);
                let mut ways = remedies(&lead.gear, &before, free, flip, options.ratio);
                let Some(want) = options.change.filter(|_| !ways.is_empty()) else {
                    let mut m = skip(why, Some(&before));
                    m.could_become = ways.iter().map(|w| w.0).collect();
                    report.gears.push(m);
                    continue;
                };
                let (_, a, b, how, fit) = ways.remove(ways.iter().position(|w| w.0 == want).unwrap_or(0));
                if a.spec != lead.gear.spec {
                    let (old, body, joint, axis) = (lead.gear.clone(), lead.body, lead.joint, lead.axis);
                    if let Some(p) = doc.part_mut(old.id) {
                        p.shape = Shape::Gear(a.spec.clone());
                    }
                    if let Some(world) = doc.part(body).map(|p| doc.pose(p)) {
                        put(&mut doc, body, a.at * old.at.inverse() * world, JointKind::Hinge, axis, a.middle());
                        // The joint stays the same one: only its place moved.
                        debug_assert!(doc.joints.iter().any(|j| j.id == joint));
                    }
                    let at = i_of(&report, old.id);
                    let row = &mut report.gears[at];
                    row.new = Some(Teeth::of(&a.spec));
                    if a.spec.check_hole().is_err() {
                        row.notes.push(note("hole", &[&short(a.spec.widest_hole())]));
                    }
                    if let Some(other) = was_with(old.id).and_then(|o| self.part(o)) {
                        row.notes.push(note("also-with", &[&other.name]));
                    }
                    done[i].gear = a;
                }
                best = Some((0.0, i, how));
                made = Some((b, fit));
            }
            let Some((_, i, how)) = best else { continue };
            let lead = &done[i];
            let carrier = mover(&doc, &before);
            // Already one body with its driver: nothing to do.
            if how == Situation::Shaft && carrier.is_some_and(|c| c.0 == lead.body) {
                let mut m = blank(*id, "matched");
                (m.driver, m.situation, m.joint) = (Some(lead.gear.id), Some(how), Some(lead.joint));
                m.old = Some(Teeth::of(&before.spec));
                m.new = m.old.clone();
                m.ratio_to_main = lead.rate.abs();
                m.turns = turning(&done[0], &before, lead.axis, lead.rate);
                report.gears.push(m);
                let (joint, axis, body, rate) = (lead.joint, lead.axis, lead.body, lead.rate);
                done.push(Done { gear: before, joint, axis, body, rate });
                continue;
            }
            let (mut g, fitted) = match made {
                Some((g, fit)) => (g, Some(fit)),
                None => (before.clone(), None),
            };
            let fit = match fitted.map_or_else(|| fit_as(how, &lead.gear, &mut g, options.ratio), Ok) {
                Ok(f) => f,
                Err(why) => {
                    report.gears.push(skip(why, Some(&before)));
                    continue;
                }
            };
            let mut m = blank(*id, "matched");
            m.notes.extend(fit.notes);
            if how == Situation::Worm && g.is_worm() {
                m.notes.push(note("worm-leads", &[]));
            }
            if how != Situation::Shaft && g.spec.teeth < 9 && !g.is_worm() && g.spec != before.spec {
                m.notes.push(note("few-teeth", &[&g.spec.teeth]));
            }
            if g.spec.check_hole().is_err() {
                m.notes.push(note("hole", &[&short(g.spec.widest_hole())]));
            }
            if let Some(other) = was_with(*id).and_then(|o| self.part(o)) {
                m.notes.push(note("also-with", &[&other.name]));
            }

            // Put it there, with what carries it and what it carries.
            let body = carrier.map_or(*id, |c| c.0);
            if carrier.is_none() && doc.joint_of(*id).is_some() {
                m.notes.push(note("joint-replaced", &[]));
            }
            let axis = joint_axis(&doc, body, &before, &g, done[0].axis);
            let kind = if g.is_rack() { JointKind::Slider } else { JointKind::Hinge };
            if let Some(p) = doc.part_mut(*id) {
                p.shape = Shape::Gear(g.spec.clone());
            }
            let Some(world) = doc.part(body).map(|p| doc.pose(p)) else { continue };
            let to = g.at * before.at.inverse() * world;
            let Some(joint) = put(&mut doc, body, to, kind, axis, g.middle()) else { continue };

            // One driver for this gear, and none of the others behind it.
            let ratio = ratio_of(how, &lead.gear, lead.axis, &g, axis, fit.toward);
            doc.links.retain(|l| l.driven != joint && !(l.driver == joint && done.iter().any(|d| d.joint == l.driven)));
            break_circle(&mut doc, joint, lead.joint);
            let value = |doc: &Document, id: Id| doc.joints.iter().find(|j| j.id == id).map_or(0.0, |j| j.value);
            let offset = value(&doc, joint) - ratio * value(&doc, lead.joint);
            doc.links.push(Link { offset: if offset.abs() < 1e-12 { 0.0 } else { offset }, ..Link::plain(lead.joint, joint, ratio) });
            for j in doc.joints.iter_mut().filter(|j| j.id == joint) {
                free(j, how);
            }

            let rate = lead.rate * ratio;
            (m.driver, m.situation, m.joint) = (Some(lead.gear.id), Some(how), Some(joint));
            (m.old, m.new) = (Some(Teeth::of(&before.spec)), Some(Teeth::of(&g.spec)));
            m.moved_mm = (g.middle() - before.middle()).length();
            m.turned_deg = lean(g.axis(), before.axis());
            m.center_distance = fit.distance;
            // Per turn for a rack that is driven, and turns for one that drives.
            let unit = |g: &Gear| if g.is_rack() { 1.0 } else { 360.0 };
            m.ratio = (ratio * unit(&lead.gear) / unit(&g)).abs();
            m.ratio_to_main = (rate * unit(&done[0].gear) / unit(&g)).abs();
            m.turns = turning(&done[0], &g, axis, rate);
            report.gears.push(m);
            done.push(Done { gear: g, joint, axis, body, rate });
        }
        report.trouble = trouble(&done, &doc);
        *self = doc;
        Ok(report)
    }

    /// The changes that would let gears run that are left out as they stand,
    /// those first that bring the most gears together.
    pub fn suggest_changes(&self, ids: &[Id], options: &MatchOptions) -> Result<Vec<Change>> {
        let plain = self.clone().match_gears(ids, &MatchOptions { change: None, ..*options })?;
        let mut all: Vec<Change> = Vec::new();
        for c in plain.gears.iter().flat_map(|g| &g.could_become) {
            if !all.contains(c) {
                all.push(*c);
            }
        }
        let with = |c: Change| self.clone().match_gears(ids, &MatchOptions { change: Some(c), ..*options }).map_or(0, |r| r.matched());
        let mut rated: Vec<(usize, Change)> = all.into_iter().map(|c| (with(c), c)).collect();
        rated.sort_by_key(|r| std::cmp::Reverse(r.0));
        Ok(rated.into_iter().map(|r| r.1).collect())
    }
}

/// Whether a gear that has been matched may still get other teeth, and
/// whether it may be turned over.
fn may_change(doc: &Document, report: &MatchReport, lead: &Done) -> (bool, bool) {
    let row = &report.gears[i_of(report, lead.gear.id)];
    let alone = matches!(row.situation, None | Some(Situation::Shaft)) && !report.gears.iter().any(|m| m.driver == Some(lead.gear.id) && m.situation != Some(Situation::Shaft));
    (alone && !doc.part(lead.gear.id).is_some_and(|p| p.locked), lead.body == lead.gear.id && doc.descendants(lead.body).is_empty())
}

/// Where a gear stands in the report.
fn i_of(report: &MatchReport, id: Id) -> usize {
    report.gears.iter().position(|g| g.id == id).unwrap_or(0)
}

/// A gear that is driven turns as far as its driver makes it.
fn free(j: &mut Joint, how: Situation) {
    if how != Situation::Rack {
        j.limited = false;
    }
}

/// Which way a gear turns against the main one.
fn turning(main: &Done, g: &Gear, axis: DVec3, rate: f64) -> &'static str {
    let along = main.axis.dot(axis) * rate;
    if g.is_rack() || main.gear.is_rack() || along.abs() < 1e-3 * rate.abs() {
        "across"
    } else if along > 0.0 {
        "same"
    } else {
        "opposite"
    }
}

/// Take out the link that would let a joint drive itself through others.
fn break_circle(doc: &mut Document, driven: Id, driver: Id) {
    for _ in 0..doc.links.len() {
        let mut seen = vec![driven];
        let mut at = 0;
        let mut close = None;
        while at < seen.len() && close.is_none() {
            let now = seen[at];
            for (i, l) in doc.links.iter().enumerate().filter(|(_, l)| l.driver == now) {
                if l.driven == driver {
                    close = Some(i);
                    break;
                }
                if !seen.contains(&l.driven) {
                    seen.push(l.driven);
                }
            }
            at += 1;
        }
        match close {
            Some(i) => drop(doc.links.remove(i)),
            None => return,
        }
    }
}

/// The same for a ring and a gear inside it.
fn ring_trouble(a: &Done, b: &Done) -> Option<Trouble> {
    let (ring, inner) = if a.gear.is_ring() { (a, b) } else { (b, a) };
    let (r, g) = (&ring.gear, &inner.gear);
    let axis = r.axis();
    let e = apart(r, g);
    let tip = r.spec.tooth().map_or(0.0, |t| t.tip);
    if axis.dot(g.axis()).abs() < 1.0 - 1e-6 || shared(r.span(axis, false), g.span(axis, false)) < 0.05 || e.length() + g.spec.outer_radius() < tip + 0.01 || e.length() > r.spec.outer_radius() + g.spec.outer_radius() {
        return None;
    }
    let turns = |d: &Done| d.axis.dot(axis) * d.rate;
    let agree = (turns(ring) * r.radius() - turns(inner) * g.radius()).abs() < 1e-6 * r.radius() * turns(ring).abs().max(1e-9);
    // The planets of a set are all right wherever they stand.
    let exact = mesh_inside(&g.spec, &r.spec).is_ok_and(|m| (m.center_distance - e.length()).abs() < 0.03);
    if agree && exact {
        let u = e.normalize_or(r.along());
        let want = r.offset(axis, u, r.middle(), true) * f64::from(r.spec.teeth) / f64::from(g.spec.teeth);
        let off = near(want - g.offset(axis, u, g.middle(), false), g.pitch_angle()) * g.radius();
        if off.abs() < 0.02 + r.spec.backlash / 4.0 {
            return None;
        }
    }
    Some(Trouble { a: a.gear.id, b: b.gear.id, kind: if agree { "touching" } else { "locked" } })
}

/// Gears on parallel shafts that reach into each other without being a pair.
fn trouble(done: &[Done], doc: &Document) -> Vec<Trouble> {
    let mut out = Vec::new();
    let linked = |a: &Done, b: &Done| a.joint == b.joint || doc.links.iter().any(|l| l.driver == a.joint && l.driven == b.joint || l.driver == b.joint && l.driven == a.joint);
    for (i, a) in done.iter().enumerate() {
        for b in &done[i + 1..] {
            let (p, q) = (&a.gear, &b.gear);
            let flat = |g: &Gear| g.spec.is_cylindrical() || g.is_wheel();
            if !linked(a, b) && (p.is_ring() && q.spec.is_cylindrical() || q.is_ring() && p.spec.is_cylindrical()) {
                out.extend(ring_trouble(a, b));
                continue;
            }
            if linked(a, b) || !flat(p) || !flat(q) || p.axis().dot(q.axis()).abs() < 1.0 - 1e-6 {
                continue;
            }
            let axis = p.axis();
            let e = apart(p, q);
            if shared(p.span(axis, false), q.span(axis, false)) < 0.05 || e.length() >= p.spec.outer_radius() + q.spec.outer_radius() - 0.01 {
                continue;
            }
            // Two gears that happen to be a perfect pair may stay.
            let turns = |d: &Done| d.axis.dot(axis) * d.rate;
            let agree = (turns(a) * p.radius() + turns(b) * q.radius()).abs() < 1e-6 * p.radius() * turns(a).abs().max(1e-9);
            let exact = paired(p, q).is_ok_and(|m| (m.center_distance - e.length()).abs() < 0.02);
            if agree && exact {
                let (u, plane) = (e.normalize(), p.middle());
                let want = -p.offset(axis, u, plane, false) * f64::from(p.spec.teeth) / f64::from(q.spec.teeth);
                let off = near(want - q.offset(axis, -u, plane, true), q.pitch_angle()) * q.radius();
                if off.abs() < 0.02 + p.spec.backlash / 4.0 {
                    continue;
                }
            }
            out.push(Trouble { a: p.id, b: q.id, kind: if agree { "touching" } else { "locked" } });
        }
    }
    out
}
