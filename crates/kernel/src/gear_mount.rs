//! Mounting gears: pins for them to turn on, and something that holds the
//! pins where the gears stand.
//!
//! Without a board a frame is made: a pad under every shaft, bars between
//! the pads, and posts for shafts that do not stand upright on it. With a
//! board the pins grow out of it. The pins are printed, or steel rods that
//! are pressed in; either way pin and hole are sized together, for the
//! printer and its material.
//!
//! Gears are not the only thing that turns: belt pulleys, chain wheels,
//! double gears and every other printed part on a hinge get their pins in the
//! same way, once their hole has been measured (see `turners`).
//!
//! What has no shaft is held by its outside, by round posts: three about a
//! ring, two behind the back of a rack. Each has a shelf it lies on and a
//! cap that reaches over its rim. Two more stand at the ends of the way of a
//! rack and stop it there.
//!
//! Everything is worked out in the axes of the frame: Z is the way most of
//! the shafts point, and the frame lies under all gears.

use std::f64::consts::TAU;

use glam::{DMat4, DQuat, DVec2, DVec3};
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use serde::Serialize;

use crate::components::{Component, Geometry, library};
use crate::extras::frame;
use crate::fits::{By, Conditions, Fit, FitNote, gap, gap_around_bought, hole_extra};
use crate::gear_train::{Gear, Note, above, mover, put, say, train_of};
use crate::gears::GearKind;
use crate::mesh::Solid;
use crate::scene::{Document, Id, JointKind, find_clashes, to_transform};
use crate::shaft_bore::BoreShape;
use crate::shape::{Fill, Shape, build};
use crate::text::FontProvider;
use crate::turners::{NoWheel, Runner, bands, belts, company_of, round};
pub use crate::turners::{company_of as runs_with, turns};
use crate::{KernelError, Result};

/// Between the turning gears and the frame, mm.
const AIR: f64 = 1.0;
/// Play of a gear along its pin, at each end, mm.
const PLAY: f64 = 0.2;
/// The thinnest pin that is printed, and the one that is printed gladly.
const THIN: f64 = 2.5;
const STURDY: f64 = 4.0;
/// Roof of a cap, and how far a cap or a shoulder stands out past the pin.
const ROOF: f64 = 1.2;
const LEDGE: f64 = 2.0;
/// What the frame is called in the list of parts.
const FRAME: &str = "Support frame";

const NOTES: [(&str, &str); 25] = [
    ("not-gear", "This is no gear, and it has no hinge to turn on all the way round."),
    ("beside", "The line of its hinge does not go through it."),
    ("shaft", "This is a shaft itself: a pin has no room in it."),
    ("combined", "This gear has been joined with other shapes. Give it a hinge on its axis, or separate it first."),
    ("locked", "It is locked. Unlock it to let its hole be changed."),
    ("no-partner", "Match this rack with its gear first: that gear is what keeps it against its posts."),
    ("leans", "A ring or a rack is held only when it lies flat on the frame or the board."),
    ("travel", "Its posts hold it while it slides up to {0} mm one way and {1} mm the other."),
    ("stops", "It slides {0} mm one way and {1} mm the other, and a post stops it at each end."),
    ("no-stop", "There is no room for a post at the end of its way: nothing stops it there."),
    ("no-clip", "There is no room for caps on its posts: nothing keeps it from lifting."),
    ("carried", "Another part carries it round. Choose that part as the board, and the pin stands on it."),
    ("board-moves", "The board turns and does not take this part along, so its pin belongs on something else."),
    ("fixed-shaft", "Its hole is made for a shaft that turns with it, such as a motor's. Give it a plain round hole without a set screw to let it turn on a pin."),
    ("too-small", "It is too small for a pin of this kind: a hole of {0} mm is the most it has room for."),
    ("no-board", "The board does not reach behind it."),
    ("tilted", "It does not lie flat against the board."),
    ("hole", "Its hole is now {0} mm; it was {1} mm."),
    ("thin-pin", "The pin is only {0} mm thick: for light loads. A steel pin is stronger."),
    ("long-pin", "The pin is long and thin and will bend. Steel or a thicker pin is better."),
    ("same-shaft", "It shares its pin with {0}. To turn each other, the two must be fixed together or printed as one."),
    ("no-shoulder", "There is no room for a shoulder under it, so it can slide down the pin."),
    ("no-cap", "There is no room for a cap: nothing keeps it on the pin."),
    ("short-hold", "The board holds the pin over {0} mm only. A thicker board holds it better."),
    ("rubs", "It touches the board. Move the parts a little away from it."),
];

/// The names of all notes, for the languages of the window.
pub fn note_codes() -> impl Iterator<Item = (&'static str, &'static str)> {
    NOTES.iter().copied()
}

fn note(code: &'static str, args: &[&dyn std::fmt::Display]) -> Note {
    say(&NOTES, code, args)
}

fn bad(text: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(text.into())
}

fn short(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Pins {
    #[default]
    Printed,
    /// Bought steel rods, pressed into the frame.
    Metal,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MountOptions {
    pub pins: Pins,
    /// The part the pins stand on. None: a frame is made.
    pub board: Option<Id>,
    /// Diameter of the pins; None: what suits the holes.
    pub pin: Option<f64>,
    /// Something at the end of every pin that keeps the gear on.
    pub caps: bool,
    /// Posts at both ends of the way of a rack.
    pub stops: bool,
    /// Of the bars of the frame; None: what suits the pins.
    pub thickness: Option<f64>,
    /// Room round the pin, mm per side; None: what the printer needs.
    pub clearance: Option<f64>,
    /// The frame goes on the other side of the gears.
    pub other_side: bool,
}

impl Default for MountOptions {
    fn default() -> Self {
        MountOptions { pins: Pins::Printed, board: None, pin: None, caps: true, stops: true, thickness: None, clearance: None, other_side: false }
    }
}

/// What became of one gear.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Held {
    pub id: Id,
    pub name: String,
    pub mounted: bool,
    /// Diameters of its pin and its hole, mm; 0 when it was left alone.
    pub pin_mm: f64,
    pub hole_mm: f64,
    /// Posts that hold a ring or a rack by its outside.
    pub posts: usize,
    pub notes: Vec<Note>,
}

/// Two parts that are in each other's way.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Touch {
    pub part: Id,
    pub with: Id,
    /// In a full turn of the gears, mm³.
    pub volume: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MountReport {
    /// The frame, or the board.
    pub base: Id,
    /// Everything new.
    pub parts: Vec<Id>,
    pub gears: Vec<Held>,
    /// How far everything that runs together was moved to make room, mm.
    pub moved: [f64; 3],
    pub touching: Vec<Touch>,
}

/// Gears on one shaft, in the axes of the frame.
struct Shaft {
    /// Places in the list of gears.
    gears: Vec<usize>,
    /// A point on the shaft, and its way.
    at: DVec3,
    way: DVec3,
    pin: f64,
    hole: f64,
    rod: Option<&'static Component>,
}

impl Shaft {
    /// How far a gear reaches along the shaft.
    fn stretch(&self, g: &Turning) -> (f64, f64) {
        let ends = [g.low, g.high].map(|z| (g.at.transform_point3(DVec3::Z * z) - self.at).dot(self.way));
        (ends[0].min(ends[1]), ends[0].max(ends[1]))
    }

    fn reach(&self, all: &[Turning]) -> (f64, f64) {
        self.gears.iter().map(|i| self.stretch(&all[*i])).fold((f64::MAX, f64::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)))
    }
}

/// A ring or a rack, and the posts that hold it by its outside.
struct Outer {
    gear: Runner,
    /// How far it reaches along its axis.
    low: f64,
    high: f64,
    /// A rack: half its length, its back, and where its gear meets it.
    half: f64,
    back: f64,
    meets: f64,
    /// The posts, and the shelves that reach under the rim.
    post: f64,
    shelf: f64,
    /// Between a post and the rim.
    gap: f64,
    /// The face of the board under it, and the places where posts can stand
    /// on it. Without a board all can.
    face: Option<Face>,
    open: Vec<usize>,
}

impl Outer {
    fn new(doc: &Document, gear: Runner, o: &MountOptions, c: &Conditions, fonts: &dyn FontProvider) -> Result<Outer> {
        let (lo, hi) = build(&Shape::Gear(gear.spec.clone()), &Fill::Solid, fonts)?.bounds();
        // Solid all round behind the teeth; of a rack, behind their feet.
        let solid = if let GearKind::Ring { rim, .. } = gear.spec.kind { rim } else { -1.25 * gear.spec.transverse_module() - lo.y };
        let gap = o.clearance.unwrap_or_else(|| gap(Fit::Slide, c));
        let post = (0.3 * (hi.z - lo.z)).clamp(4.0, 9.0);
        let meets = if gear.is_rack() { partner(doc, &gear).unwrap_or(0.0) } else { 0.0 };
        let shelf = post + gap + (0.7 * solid).min(3.0);
        let mut out = Outer { gear, low: lo.z, high: hi.z, half: hi.x, back: lo.y, meets, post, shelf, gap, face: None, open: Vec::new() };
        out.open = (0..out.sets().len()).collect();
        Ok(out)
    }

    /// Half the distance between the two posts of a rack, and their middle.
    fn two(&self, part: f64) -> (f64, f64) {
        let apart = self.half * part;
        (apart, self.meets.clamp(apart - self.half, self.half - apart))
    }

    /// Where its posts can stand, in the order they are tried.
    fn sets(&self) -> Vec<Vec<DVec3>> {
        if self.gear.is_rack() {
            return RACK_POSTS
                .map(|part| {
                    let (apart, mid) = self.two(part);
                    [mid - apart, mid + apart].map(|x| self.gear.at.transform_point3(DVec3::new(x, self.back - self.gap - self.post, 0.0))).to_vec()
                })
                .to_vec();
        }
        let way = self.gear.axis();
        let first = if way.x.abs() < 0.9 { DVec3::X } else { DVec3::Y }.reject_from_normalized(way).normalize();
        let far = self.gear.spec.outer_radius() + self.gap + self.post;
        (0..12)
            .map(|turn| {
                let at = |k: i32| self.gear.base() + DQuat::from_axis_angle(way, f64::from(10 * turn + 120 * k).to_radians()) * first * far;
                (0..3).map(at).collect()
            })
            .collect()
    }

    /// How far it reaches along `out`, from the plane of its base.
    fn reach(&self, out: DVec3) -> (f64, f64) {
        if out.dot(self.gear.axis()) > 0.0 { (self.low, self.high) } else { (-self.high, -self.low) }
    }

    /// Look for the board under every place where posts could stand.
    fn stand_on(&mut self, board: &Solid) -> std::result::Result<(), Note> {
        let way = self.gear.axis();
        let mut why = None;
        self.open.clear();
        for (k, set) in self.sets().iter().enumerate() {
            let side = way.any_orthonormal_vector() * 0.9 * self.shelf;
            let ring = (0..4).map(|q| DQuat::from_axis_angle(way, f64::from(q) * TAU / 4.0) * side);
            let feet: Vec<DVec3> = set.iter().flat_map(|p| std::iter::once(*p).chain(ring.clone().map(|r| *p + r))).collect();
            let mut all = true;
            for p in feet {
                match face(board, p, way, &[(self.low, self.high)]) {
                    Ok(f) => {
                        let on = self.face.get_or_insert(f.clone());
                        all &= on.out.dot(f.out) > 0.0 && (on.height - f.height).abs() < 1e-4;
                    }
                    Err(n) => {
                        why.get_or_insert(n);
                        all = false;
                    }
                }
            }
            if all {
                self.open.push(k);
            }
        }
        if self.open.is_empty() { Err(why.unwrap_or_else(|| note("no-board", &[]))) } else { Ok(()) }
    }
}

/// How far apart the two posts of a rack stand, as a part of its length. The
/// nearer they are, the farther it can slide.
const RACK_POSTS: [f64; 4] = [0.35, 0.45, 0.25, 0.55];

/// Where along a rack the gear that runs with it meets it.
fn partner(doc: &Document, rack: &Gear) -> Option<f64> {
    let own = mover(doc, rack)?.1;
    let with: Vec<Id> = doc.links.iter().filter_map(|l| if l.driver == own { Some(l.driven) } else { (l.driven == own).then_some(l.driver) }).collect();
    let back = rack.at.inverse();
    let gears = train_of(doc, rack.id).into_iter().filter_map(|id| Gear::of(doc, id));
    let meets = gears.filter(|g| mover(doc, g).is_some_and(|m| with.contains(&m.1))).map(|g| back.transform_point3(g.base()));
    meets.min_by(|a, b| a.y.abs().total_cmp(&b.y.abs())).map(|p| p.x)
}

/// The room a gear takes up in a full turn.
struct Turning {
    /// From the gear's axes to those of the frame.
    at: DMat4,
    low: f64,
    high: f64,
    radius: f64,
    /// In the axes of the frame.
    space: Solid,
}

fn placed(m: &Manifold, at: &DMat4) -> Manifold {
    Solid(m.clone()).transformed(at).0
}

fn turning(g: &Runner, to_frame: &DMat4, fonts: &dyn FontProvider) -> Result<Turning> {
    if let Some(swept) = g.swept() {
        let ((space, radius), at) = (swept?, *to_frame * g.at);
        let (lo, hi) = space.bounds();
        return Ok(Turning { at, low: lo.z, high: hi.z, radius, space: space.transformed(&at) });
    }
    let solid = build(&Shape::Gear(g.spec.clone()), &Fill::Solid, fonts)?;
    let at = *to_frame * g.at;
    let mesh = solid.mesh();
    let points: Vec<DVec3> = mesh.tris.iter().flatten().map(|i| mesh.p(*i)).collect();
    let far = |from: f64, to: f64| points.iter().filter(|p| p.z >= from - 1e-6 && p.z <= to + 1e-6).map(|p| p.x.hypot(p.y)).fold(0.0, f64::max);
    let (lo, hi) = solid.bounds();
    let radius = far(lo.z, hi.z);
    // A hole through it, wide enough for any pin, would hide a pin in the
    // wrong place: only what is really open is left open.
    let hole = |m: Manifold| if g.spec.bore > 0.0 { m.difference(&round(g.spec.bore / 2.0, g.spec.bore / 2.0, lo.z - 1.0, hi.z + 1.0)) } else { m };
    let space = if g.is_rack() {
        solid
    } else if g.is_ring() {
        let near = points.iter().map(|p| p.x.hypot(p.y)).fold(radius, f64::min);
        Solid::checked(round(radius, radius, lo.z, hi.z).difference(&round(near, near, lo.z - 1.0, hi.z + 1.0)))?
    } else {
        // Teeth and hub each have their own width; the teeth of a bevel
        // gear get smaller towards their tip.
        let face = g.spec.face();
        let (top, foot) = (hi.z.min(face.max(lo.z + 0.01)), lo.z.max(0.0).min(face));
        let mut m = if g.is_bevel() { round(far(foot, top), far(top - 0.01, top).max(0.1), foot, top) } else { let r = far(foot, top); round(r, r, foot, top) };
        for (a, b) in [(lo.z, foot), (top, hi.z)] {
            if b - a > 0.05 {
                let r = g.spec.hub.map_or(radius, |h| h.diameter / 2.0);
                m = m.union(&round(r, r, a, b));
            }
        }
        Solid::checked(hole(m))?
    };
    Ok(Turning { at, low: lo.z, high: hi.z, radius, space: space.transformed(&at) })
}

/// The steel rods of the library, thin ones first.
fn rods() -> Vec<(&'static Component, f64)> {
    let mut all: Vec<_> = library().iter().filter_map(|c| if let Geometry::Shaft { diameter, flat } = c.geometry { (flat == 0.0).then_some((c, diameter)) } else { None }).collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all
}

/// Pin, hole and rod for gears on one shaft: `have` is the smallest hole
/// there is, `most` the widest there is room for.
fn size(have: Option<f64>, most: f64, o: &MountOptions, c: &Conditions) -> Option<(f64, f64, Option<&'static Component>)> {
    match o.pins {
        Pins::Printed => {
            let room = |d: f64| o.clearance.unwrap_or_else(|| gap(Fit::Slide, c) + hole_extra(d, c) / 2.0);
            let down = |d: f64| (d * 10.0 + 1e-6).floor() / 10.0;
            let within = |hole: f64| down(hole - 2.0 * room(hole));
            if let Some(d) = o.pin {
                let hole = short(d + 2.0 * room(d));
                return (hole <= most).then_some((d, hole, None));
            }
            // A hole that is there stays, unless its pin would be weak.
            let pin = have.map_or(5.0, within);
            let pin = if pin < STURDY { STURDY.min(within(most)).max(pin) } else { pin };
            let hole = match have {
                Some(h) if (within(h) - pin).abs() < 1e-9 => h,
                _ => short(pin + 2.0 * room(pin)),
            };
            (pin >= THIN && hole <= most + 1e-6).then_some((pin, hole, None))
        }
        Pins::Metal => {
            let hole = |d: f64| short(d + 2.0 * o.clearance.unwrap_or_else(|| gap_around_bought(Fit::Slide, d, c)));
            let fits: Vec<_> = rods().into_iter().filter(|r| hole(r.1) <= most + 1e-6).collect();
            // A hole of 5 mm is meant for a rod of 5 mm, not of 4.
            let want = o.pin.or(have).unwrap_or(5.0) + 0.3;
            let rod = fits.iter().rev().find(|r| r.1 <= want).or(fits.first())?;
            Some((rod.1, hole(rod.1), Some(rod.0)))
        }
    }
}

/// The hole a pin is pressed into.
fn tight(pin: f64, metal: bool, c: &Conditions) -> f64 {
    pin + 2.0 * if metal { gap_around_bought(Fit::Press, pin, c) } else { gap(Fit::Press, c) + hole_extra(pin, c) / 2.0 }
}

/// Everything that moves along when some gears are moved: whatever runs with
/// them, what carries them and what is attached to them, but not the board.
fn company(doc: &Document, ids: &[Id], board: Option<Id>) -> Vec<Id> {
    let top = |mut id: Id| {
        for _ in 0..64 {
            match doc.part(id).and_then(|p| p.parent).filter(|p| Some(*p) != board) {
                Some(p) => id = p,
                None => break,
            }
        }
        id
    };
    let mut tops: Vec<Id> = Vec::new();
    let mut wait: Vec<Id> = ids.to_vec();
    while let Some(id) = wait.pop() {
        let t = top(id);
        if Some(t) == board || tops.contains(&t) {
            continue;
        }
        tops.push(t);
        let mut all = doc.descendants(t);
        all.push(t);
        let own = |j: Id| doc.joints.iter().any(|x| x.id == j && all.contains(&x.part));
        let part = |j: Id| doc.joints.iter().find(|x| x.id == j).map(|x| x.part);
        for l in &doc.links {
            if own(l.driver) {
                wait.extend(part(l.driven));
            } else if own(l.driven) {
                wait.extend(part(l.driver));
            }
        }
    }
    tops
}

/// Move parts, with their joints and all that is attached to them.
fn shift(doc: &mut Document, tops: &[Id], by: DVec3) {
    for &top in tops {
        let own = above(doc, top).inverse().transform_vector3(by);
        let mut all = doc.descendants(top);
        all.push(top);
        let add = |p: &mut [f64; 3]| *p = (DVec3::from_array(*p) + own).to_array();
        doc.parts.iter_mut().filter(|p| all.contains(&p.id)).for_each(|p| add(&mut p.transform.pos));
        doc.joints.iter_mut().filter(|j| all.contains(&j.part)).for_each(|j| add(&mut j.origin));
    }
}

/// A board that is moved by a joint of its own, or of what it is fixed to.
struct Moving {
    body: Id,
    /// The line it turns about; None when it slides or has several joints.
    line: Option<(DVec3, DVec3)>,
}

impl Moving {
    fn of(doc: &Document, board: Id) -> Option<Moving> {
        let (body, moves) = doc.body_of(board);
        if !moves {
            return None;
        }
        let mut joints = doc.joints_of(body);
        let only = joints.next().filter(|j| j.kind == JointKind::Hinge && joints.next().is_none());
        let up = above(doc, body);
        Some(Moving { body, line: only.map(|j| (up.transform_point3(DVec3::from_array(j.origin)), up.transform_vector3(DVec3::from_array(j.axis)).normalize())) })
    }

    /// Whether a gear stays in its place on the board while it moves.
    fn keeps(&self, doc: &Document, g: &Gear) -> bool {
        doc.descendants(self.body).contains(&g.id)
            || self.line.is_some_and(|(at, way)| {
                let off = g.base() - at;
                !g.is_rack() && way.dot(g.axis()).abs() > 1.0 - 1e-6 && off.reject_from_normalized(way).length() < 0.05
            })
    }
}

/// Why something cannot be put on a pin, or held by posts.
fn refuse(doc: &Document, id: Id, board: Option<Id>, moving: Option<&Moving>, fonts: &dyn FontProvider) -> std::result::Result<Runner, Note> {
    let holds = |s: &Shape| matches!(s, Shape::Group { children, .. } if children.iter().any(|c| matches!(c.shape, Shape::Gear(_))));
    let part = doc.part(id);
    let g = Runner::of(doc, id, fonts).map_err(|why| {
        let code = match why {
            NoWheel::Beside => "beside",
            NoWheel::Still if part.is_some_and(|p| holds(&p.shape)) => "combined",
            NoWheel::Still => "not-gear",
        };
        note(code, &[])
    })?;
    let outside = g.is_ring() || g.is_rack();
    // Nothing is changed about what is held by its outside.
    if !outside && part.is_some_and(|p| p.locked) {
        return Err(note("locked", &[]));
    }
    if g.is_rack() && partner(doc, &g).is_none() {
        return Err(note("no-partner", &[]));
    }
    if g.wheel.as_ref().is_some_and(|w| w.shaft) {
        return Err(note("shaft", &[]));
    }
    if g.wheel.as_ref().is_some_and(|w| !w.round) || !outside && (g.spec.shaft.shape != BoreShape::Round || g.spec.hub.is_some_and(|h| h.screw > 0.0)) {
        return Err(note("fixed-shaft", &[]));
    }
    // Only its own joint may move it, and the board it stands on.
    let own = mover(doc, &g).map(|m| m.1);
    let mut at = Some(id);
    for _ in 0..64 {
        let Some(now) = at.filter(|p| Some(*p) != board) else { break };
        if doc.joints_of(now).any(|j| Some(j.id) != own) {
            return Err(note("carried", &[]));
        }
        at = doc.part(now).and_then(|p| p.parent);
    }
    if moving.is_some_and(|m| !m.keeps(doc, &g)) {
        return Err(note("board-moves", &[]));
    }
    Ok(g)
}

/// The straight bars between the pads: every two pads with no third one
/// between them. That joins all, without bars that cross.
fn bars(pads: &[DVec2]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for i in 0..pads.len() {
        for j in i + 1..pads.len() {
            let (m, r) = ((pads[i] + pads[j]) / 2.0, pads[i].distance(pads[j]) / 2.0);
            if r > 1e-3 && !pads.iter().enumerate().any(|(k, p)| k != i && k != j && p.distance(m) < r - 1e-6) {
                out.push((i, j));
            }
        }
    }
    out
}

/// A flat bar with round ends.
fn bar(a: DVec2, b: DVec2, width: f64, from: f64, to: f64) -> Manifold {
    let way = (b - a).normalize_or(DVec2::X) * width / 2.0;
    let half = |c: DVec2, way: DVec2| (0..=16).map(move |i| c + DVec2::from_angle(-std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * f64::from(i) / 16.0).rotate(way));
    let points: Vec<Vec2> = half(b, way).chain(half(a, -way)).map(|p| Vec2::new(p.x, p.y)).collect();
    Manifold::extrude(&vec![points], to - from, 0, 0.0, Vec2::new(1.0, 1.0)).translate(Vec3::new(0.0, 0.0, from))
}

/// What is made for one mounting, in the axes of the frame.
struct Maker<'a> {
    o: &'a MountOptions,
    c: &'a Conditions,
    all: &'a [Turning],
    fonts: &'a dyn FontProvider,
    base: Manifold,
    /// Loose parts: name, shape and place.
    loose: Vec<(String, Shape, DMat4, Option<[u8; 3]>)>,
    notes: Vec<(usize, Note)>,
    /// Pins and caps that are there already, with the first gear on them.
    taken: Vec<(usize, Solid)>,
    /// The board, if there is one.
    board: Option<&'a Solid>,
    /// How far each rack can slide, towards its start and its end, mm.
    ways: Vec<(usize, [f64; 2])>,
    /// Holes for the pins of leaning shafts, and the flats their heads lie
    /// in: what is added to the frame later must leave them open.
    open: Vec<Manifold>,
}

impl Maker<'_> {
    fn metal(&self) -> bool {
        self.o.pins == Pins::Metal
    }

    /// How wide something round about a shaft can be between two heights
    /// before it meets a gear on another shaft, or that shaft's pin.
    fn room(&self, s: &Shaft, axes: &DMat4, from: f64, to: f64) -> f64 {
        let r = s.pin / 2.0;
        let core = Solid(placed(&round(r, r, from, to), axes));
        let gears = self.all.iter().enumerate().filter(|(i, _)| !s.gears.contains(i)).map(|(_, t)| &t.space);
        let pins = self.taken.iter().filter(|t| !s.gears.contains(&t.0)).map(|t| &t.1);
        let near = gears.chain(pins).map(|x| core.min_gap(x, 30.0)).fold(30.0, f64::min);
        r + near - 0.5
    }

    fn take(&mut self, s: &Shaft, axes: &DMat4, r: f64, from: f64, to: f64) {
        self.taken.push((s.gears[0], Solid(placed(&round(r, r, from, to), axes))));
    }

    /// How deep a cap holds the pin, and how wide it can be: less deep where
    /// there is little room. `at` gives its two ends for a depth.
    fn cap(&self, s: &Shaft, axes: &DMat4, at: impl Fn(f64) -> (f64, f64)) -> Option<(f64, f64)> {
        let least = tight(s.pin, self.metal(), self.c) / 2.0 + 0.8;
        [(0.8 * s.pin).clamp(3.0, 8.0), 2.0].into_iter().filter(|_| self.o.caps).find_map(|grip| {
            let (from, to) = at(grip);
            let wide = (s.hole / 2.0 + LEDGE).min(self.room(s, axes, from, to));
            (wide >= least.max(s.hole / 2.0 + 0.8)).then_some((grip, wide))
        })
    }

    fn rod(&mut self, s: &Shaft, axes: &DMat4, from: f64, to: f64) {
        if let Some(rod) = s.rod {
            let length = short(to - from);
            self.loose.push((rod.label(length), Shape::Device(rod.key(length)), *axes * DMat4::from_translation(DVec3::Z * from), Some(rod.color())));
        }
    }

    fn add(&mut self, name: &str, m: Manifold, at: DMat4) -> Result<()> {
        self.loose.push((name.into(), Shape::from_solid(&Solid::checked(m)?), at, None));
        Ok(())
    }

    /// A pin that stands on a face at height `floor` of `axes`, whose Z is
    /// the shaft: its shoulder, the pin itself or its hole, spacers and cap.
    /// `depth` is how far it goes into what holds it.
    fn stand(&mut self, s: &Shaft, axes: &DMat4, floor: f64, depth: f64) -> Result<f64> {
        let (low, high) = s.reach(self.all);
        let r = s.pin / 2.0;
        let last = *s.gears.last().unwrap_or(&0);
        // The shoulder the gear runs on, wider at its foot.
        let top = low - PLAY;
        let least = s.hole / 2.0 + 0.8;
        let limit = self.room(s, axes, floor, top);
        let mut foot = r;
        if limit < least {
            self.notes.push((s.gears[0], note("no-shoulder", &[])));
        } else {
            let ledge = (s.hole / 2.0 + LEDGE).min(limit);
            foot = (ledge + 0.12 * (top - floor)).min(limit);
            self.base = self.base.union(&placed(&round(foot, ledge, floor - 0.5, top), axes));
        }
        // How far the pin goes on past the gears, into its cap.
        let mut end = high + PLAY;
        let cap = self.cap(s, axes, |grip| (end, end + grip + ROOF + 1.0));
        if let Some((grip, _)) = cap {
            end += grip;
        } else if self.o.caps {
            self.notes.push((last, note("no-cap", &[])));
        }
        if self.metal() {
            // A whole number of millimetres is easier to saw.
            let from = floor - depth;
            end = from + (end - from).ceil();
            let hole = tight(s.pin, true, self.c) / 2.0;
            self.base = self.base.difference(&placed(&round(hole, hole, from - 0.01, top + 1.0), axes));
            self.rod(s, axes, from, end);
        } else {
            self.base = self.base.union(&placed(&round(r, r, floor - depth, end), axes));
        }
        self.take(s, axes, r, floor, end);
        if let Some((_, wide)) = cap {
            let hole = tight(s.pin, self.metal(), self.c) / 2.0;
            let foot = high + PLAY;
            let cap = round(wide, wide, 0.0, end - foot + 0.2 + ROOF).difference(&round(hole, hole, -1.0, end - foot + 0.2));
            self.add("Cap", cap, *axes * DMat4::from_translation(DVec3::Z * foot))?;
            self.take(s, axes, wide, foot, end + 0.2 + ROOF);
        }
        // Gears one above the other keep their distance.
        let mut spans: Vec<(f64, f64, usize)> = s.gears.iter().map(|i| (s.stretch(&self.all[*i]).0, s.stretch(&self.all[*i]).1, *i)).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        for w in spans.windows(2) {
            let (from, to) = (w[0].1 + PLAY / 2.0, w[1].0 - PLAY / 2.0);
            if to - from >= 0.8 {
                let wide = (s.hole / 2.0 + LEDGE).min(self.room(s, axes, from, to));
                if wide >= least {
                    let ring = round(wide, wide, 0.0, to - from).difference(&round(s.hole / 2.0, s.hole / 2.0, -1.0, to - from + 1.0));
                    self.add("Spacer", ring, *axes * DMat4::from_translation(DVec3::Z * from))?;
                } else {
                    self.notes.push((w[1].2, note("no-shoulder", &[])));
                }
            }
        }
        if end - top > 10.0 * s.pin || !self.metal() && end - top > 7.0 * s.pin {
            self.notes.push((s.gears[0], note("long-pin", &[])));
        }
        Ok(foot)
    }

    /// The post at one end of a shaft that lies across the frame: the solid,
    /// where its foot stands, and the distances along the shaft where it
    /// begins and ends. `way` is 1 or -1.
    fn post(&self, s: &Shaft, way: f64, level: f64, thick: f64, width: f64, begin: f64) -> Result<(Solid, DVec2, f64, f64)> {
        let out = s.way * way;
        let (low, high) = s.reach(self.all);
        let edge = s.at + s.way * if way > 0.0 { high } else { low };
        let wide = s.hole / 2.0 + LEDGE;
        let deep = (1.2 * s.pin).max(6.0);
        let r = wide + 1.0;
        let axes = frame(edge, out)?;
        let across = DVec2::new(out.x, out.y).normalize_or(DVec2::X);
        let side = across.perp();
        let mid = edge + out * (begin + deep / 2.0);
        // The foot stands clear of the plane the gear turns in.
        let long = deep.max(width + 0.5);
        let corners = |c: DVec2| {
            let mut all = Vec::new();
            for (a, b) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)] {
                let p = c + across * a * long / 2.0 + side * b * (r + 2.0);
                all.extend([level, level - thick].map(|z| DVec3::new(p.x, p.y, z)));
            }
            all
        };
        let mut foot = DVec2::new(mid.x, mid.y);
        let clear = corners(foot).iter().map(|p| (*p - edge).dot(out)).fold(f64::MAX, f64::min);
        let slope = DVec2::new(out.x, out.y).length();
        if clear < begin && slope > 0.05 {
            foot += across * (begin - clear) / slope;
        }
        let mut points = corners(foot);
        for i in 0..32 {
            let (sin, cos) = (TAU * f64::from(i) / 32.0).sin_cos();
            points.extend([begin, begin + deep].map(|z| axes.transform_point3(DVec3::new(r * cos, r * sin, z))));
        }
        let hull = build(&Shape::Hull { points: points.iter().map(|p| p.to_array()).collect() }, &Fill::Solid, self.fonts)?;
        let boss = placed(&round(wide, wide, PLAY, begin + 0.5), &axes);
        // Nothing hangs out under the frame.
        let m = hull.0.union(&boss);
        let (up, _) = Solid::checked(m)?.split(DVec3::Z, level - thick);
        Ok((up.ok_or(KernelError::Empty)?, foot, begin, begin + deep))
    }

    /// Posts for a shaft that does not stand upright, and its pin.
    fn across(&mut self, s: &Shaft, level: f64, thick: f64, width: f64) -> Result<Vec<DVec2>> {
        let mut ends = Vec::new();
        for way in [1.0, -1.0] {
            // As near as it can be: teeth of the next gear may reach past
            // this one.
            let mut best = None;
            for step in 0..14 {
                let post = self.post(s, way, level, thick, width, AIR + f64::from(step))?;
                let pins = self.taken.iter().map(|t| &t.1);
                let hit: f64 = self.all.iter().map(|t| &t.space).chain(pins).filter_map(|x| post.0.intersection_opt(x)).map(|x| x.volume()).sum();
                if best.as_ref().is_none_or(|b: &(f64, _)| hit < b.0 - 1e-9) {
                    best = Some((hit, post));
                }
                if hit < 1e-3 {
                    break;
                }
            }
            let Some((hit, (solid, foot, begin, end))) = best else { continue };
            ends.push((hit, solid.volume(), way, solid, foot, begin, end));
        }
        ends.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap_or(std::cmp::Ordering::Equal));
        let (low, high) = s.reach(self.all);
        // A long shaft is held at both ends when there is room.
        let both = ends[1].0 < 0.05 && ends[0].0 < 0.05 && high - low > 2.5 * s.pin && s.way.z.abs() < 0.2;
        let hole = tight(s.pin, self.metal(), self.c) / 2.0;
        let mut feet = Vec::new();
        for e in ends.iter().take(if both { 2 } else { 1 }) {
            self.base = self.base.union(&e.3.0);
            feet.push(e.4);
        }
        // From here on the first post is at the far end of the shaft.
        let first = &ends[0];
        let out = s.way * first.2;
        let near = if first.2 > 0.0 { low } else { -high };
        let far = if first.2 > 0.0 { high } else { -low } + first.6;
        let axes = frame(s.at, out)?;
        let bore = placed(&round(hole, hole, near - if both { ends[1].6 + 1.0 } else { 0.0 }, far + 1.0), &axes);
        self.base = self.base.difference(&bore);
        self.open.push(bore);
        let mut start = if both { near - ends[1].6 } else { near - PLAY };
        if self.metal() {
            let cap = if both { None } else { self.cap(s, &axes, |grip| (start - grip - ROOF - 1.0, start)) };
            if let Some((grip, _)) = cap {
                start -= grip;
            } else if self.o.caps && !both {
                self.notes.push((s.gears[0], note("no-cap", &[])));
            }
            let long = far - start;
            start = far - if both { long.floor() } else { long.ceil() };
            self.rod(s, &axes, start, far);
            if let Some((_, wide)) = cap {
                let deep = near - PLAY - start + 0.2;
                let cap = round(wide, wide, 0.0, deep + ROOF).difference(&round(hole, hole, ROOF, deep + ROOF + 1.0));
                self.add("Cap", cap, axes * DMat4::from_translation(DVec3::Z * (near - PLAY - deep - ROOF)))?;
                self.take(s, &axes, wide, near - PLAY - deep - ROOF, near - PLAY);
            }
        } else {
            // A printed pin has its head on, and is pushed in from there.
            let head = (s.hole / 2.0 + LEDGE).min(if both { f64::MAX } else { self.room(s, &axes, start - 2.0, start) });
            let r = s.pin / 2.0;
            let mut pin = round(r, r, 1.99, far - start + 2.0);
            if self.o.caps && head > s.hole / 2.0 + 0.5 {
                pin = pin.union(&round(head, head, 0.0, 2.0));
                self.take(s, &axes, head, start - 2.0, start);
                // The post is wider at its foot: the head lies in a flat.
                let flat = placed(&round(head + 0.3, head + 0.3, start - 4.0, start), &axes);
                self.base = self.base.difference(&flat);
                self.open.push(flat);
            } else if self.o.caps {
                self.notes.push((s.gears[0], note("no-cap", &[])));
            }
            self.add("Pin", pin, axes * DMat4::from_translation(DVec3::Z * (start - 2.0)))?;
        }
        self.take(s, &axes, s.pin / 2.0, start, far);
        if !both && far - start > if self.metal() { 10.0 } else { 7.0 } * s.pin {
            self.notes.push((s.gears[0], note("long-pin", &[])));
        }
        Ok(feet)
    }

    /// The posts for a ring or a rack, on a face at height `floor` along
    /// `out`. Places are in the axes of the frame; `i` is its number in the
    /// list. Gives the posts and where they stand.
    fn posts(&mut self, x: &Outer, i: usize, to_frame: &DMat4, floor: impl Fn(DVec3) -> f64) -> Result<(Manifold, Vec<DVec3>)> {
        let out = match &x.face {
            Some(f) => f.out,
            None => DVec3::Z,
        };
        let way = if x.face.is_some() { out } else { to_frame.inverse().transform_vector3(DVec3::Z) };
        let (low, high) = x.reach(way);
        let peg = (2.0 * x.post - 3.0).min(8.0);
        let grip = (0.8 * peg).clamp(3.0, 8.0);
        let (shelf, top) = (low - PLAY, high + PLAY);
        let hole = tight(peg, false, self.c) / 2.0;
        // The first place where nothing is in the way, or the best there is.
        let mut best: Option<(f64, usize, bool)> = None;
        let sets = x.sets();
        'places: for caps in [true, false] {
            if caps != self.o.caps && caps {
                continue;
            }
            for &k in &x.open {
                let mut hit = 0.0;
                for p in &sets[k] {
                    let at = to_frame.transform_point3(*p);
                    let axes = frame(at, out)?;
                    let end = if caps { top + grip + ROOF + 0.2 } else { top };
                    let mut m = round(x.shelf, x.shelf, floor(at), shelf).union(&round(x.post, x.post, floor(at), top));
                    if caps {
                        m = m.union(&round(x.shelf, x.shelf, top, end));
                    }
                    let m = Solid(placed(&m, &axes));
                    let others = self.all.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, t)| &t.space).chain(self.taken.iter().map(|t| &t.1));
                    hit += others.filter_map(|o| m.intersection_opt(o)).map(|m| m.volume()).sum::<f64>();
                }
                if best.is_none_or(|b| hit < b.0 - 1e-6) {
                    best = Some((hit, k, caps));
                }
                if hit < 1e-3 {
                    break 'places;
                }
            }
        }
        let Some((_, k, caps)) = best else { return Ok((Manifold::default(), Vec::new())) };
        if self.o.caps && !caps {
            self.notes.push((i, note("no-clip", &[])));
        }
        let mut travel = [0.0; 2];
        if x.gear.is_rack() {
            let (apart, mid) = x.two(RACK_POSTS[k]);
            let far = |v: f64| (v - 1.0).floor().max(0.0);
            travel = [far(x.half - apart + mid), far(x.half - apart - mid)];
        }
        let mut made = Manifold::default();
        let mut feet = Vec::new();
        let mut stopped = 0;
        for (way, sign) in travel.iter().zip([1.0, -1.0]).filter(|(way, _)| self.o.stops && **way >= 1.0) {
            // In the middle of the end of the rack, where it is solid.
            let feet_of_teeth = -1.25 * x.gear.spec.transverse_module();
            let p = x.gear.at.transform_point3(DVec3::new(sign * (x.half + way + PLAY + x.post), (x.back + feet_of_teeth) / 2.0, 0.0));
            let at = to_frame.transform_point3(p);
            let axes = frame(at, out)?;
            let ground = self.board.is_none_or(|b| (0..8).all(|q| {
                let p = p + DQuat::from_axis_angle(x.gear.axis(), f64::from(q) * TAU / 8.0) * x.gear.at.transform_vector3(DVec3::X).normalize() * x.post;
                face(b, p, x.gear.axis(), &[(x.low, x.high)]).is_ok_and(|f| f.out.dot(out) > 0.0 && (f.height - floor(at)).abs() < 1e-4)
            }));
            let post = |from: f64| Solid(placed(&round(x.post, x.post, from, high), &axes));
            let clear = {
                let m = post(floor(at));
                self.all.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, t)| &t.space).chain(self.taken.iter().map(|t| &t.1)).filter_map(|o| m.intersection_opt(o)).map(|m| m.volume()).sum::<f64>() < 1e-3
            };
            if ground && clear {
                made = made.union(&post(floor(at) - 0.5).0);
                self.taken.push((i, post(floor(at))));
                feet.push(at);
                stopped += 1;
            }
        }
        if x.gear.is_rack() {
            self.notes.push((i, note(if stopped == 2 { "stops" } else { "travel" }, &[&travel[0], &travel[1]])));
            if self.o.stops && stopped < 2 {
                self.notes.push((i, note("no-stop", &[])));
            }
            if self.o.stops {
                self.ways.push((i, travel));
            }
        }
        for p in &sets[k] {
            let at = to_frame.transform_point3(*p);
            let (axes, foot) = (frame(at, out)?, floor(at));
            let mut m = round(x.shelf, x.shelf, foot - 0.5, shelf).union(&round(x.post, x.post, foot - 0.5, top));
            if caps {
                let r = peg / 2.0;
                m = m.union(&round(r, r, top - 0.5, top + grip));
                let cap = round(x.shelf, x.shelf, 0.0, grip + 0.2 + ROOF).difference(&round(hole, hole, -1.0, grip + 0.2));
                self.add("Cap", cap, axes * DMat4::from_translation(DVec3::Z * top))?;
            }
            self.taken.push((i, Solid(placed(&round(x.shelf, x.shelf, foot, if caps { top + grip + ROOF + 0.2 } else { top }), &axes))));
            made = made.union(&placed(&m, &axes));
            feet.push(at);
        }
        Ok((made, feet))
    }

    /// The whole frame. `first` is the place of the first of `outer` in the
    /// list of gears.
    fn skeleton(&mut self, shafts: &[Shaft], outer: &[Outer], first: usize, to_frame: &DMat4, level: f64) -> Result<()> {
        let most = shafts.iter().map(|s| s.pin).fold(0.0, f64::max);
        let thick = self.o.thickness.unwrap_or(most.clamp(5.0, 8.0));
        let width = (1.4 * most).clamp(7.0, 14.0);
        let mut pads: Vec<DVec2> = Vec::new();
        for s in shafts {
            if s.way.z > 1.0 - 1e-6 {
                let axes = DMat4::from_translation(DVec3::new(s.at.x, s.at.y, 0.0));
                let on = Shaft { at: DVec3::new(s.at.x, s.at.y, 0.0), way: DVec3::Z, gears: s.gears.clone(), ..*s };
                // The pad first: the hole of a rod goes through it too.
                let r = (s.hole / 2.0 + LEDGE + 2.0).max(width / 2.0 + 1.0);
                self.base = self.base.union(&placed(&round(r, r, level - thick, level), &axes));
                let foot = self.stand(&on, &axes, level, thick)?;
                if foot + 1.0 > r {
                    let ring = round(foot + 1.0, foot + 1.0, level - thick, level);
                    let ring = if self.metal() { ring.difference(&round(r - 0.5, r - 0.5, level - thick - 1.0, level + 1.0)) } else { ring };
                    self.base = self.base.union(&placed(&ring, &axes));
                }
                pads.push(DVec2::new(s.at.x, s.at.y));
            } else {
                pads.extend(self.across(s, level, thick, width)?);
            }
        }
        let mut net = Manifold::default();
        for (k, x) in outer.iter().enumerate() {
            let (posts, feet) = self.posts(x, first + k, to_frame, |at| level - at.z)?;
            net = net.union(&posts);
            let r = (x.shelf + 1.0).max(width / 2.0 + 1.0);
            for p in feet {
                net = net.union(&round(r, r, level - thick, level).translate(Vec3::new(p.x, p.y, 0.0)));
                pads.push(DVec2::new(p.x, p.y));
            }
        }
        let mut lines: Vec<(DVec2, DVec2)> = bars(&pads).iter().map(|(a, b)| (pads[*a], pads[*b])).collect();
        lines.extend(feet(&pads, self.all.iter().map(|t| t.radius).fold(0.0, f64::max)));
        for (a, b) in lines {
            net = net.union(&bar(a, b, width, level - thick, level));
        }
        // A bar that crosses a pad leaves the hole for its rod open.
        if self.metal() {
            for s in shafts.iter().filter(|s| s.way.z > 1.0 - 1e-6) {
                let r = tight(s.pin, true, self.c) / 2.0;
                net = net.difference(&round(r, r, level - thick - 1.0, level + 1.0).translate(Vec3::new(s.at.x, s.at.y, 0.0)));
            }
        }
        self.base = self.base.union(&net);
        // A bar under a shaft that leans only a little would fill its hole.
        for hole in &self.open {
            self.base = self.base.difference(hole);
        }
        Ok(())
    }
}

/// Give a rack the limits of its way, counted from where it is: `travel` is
/// how far it can go along its own X and back. The joints that drive it get
/// the same limits, in their own measure. Limits that are there stay.
fn limit(doc: &mut Document, rack: &Gear, travel: [f64; 2]) {
    let Some((_, own)) = mover(doc, rack) else { return };
    let Some(j) = doc.joints.iter().find(|j| j.id == own) else { return };
    let along = above(doc, j.part).transform_vector3(DVec3::from_array(j.axis)).dot(rack.along());
    let [on, back] = if along > 0.0 { travel } else { [travel[1], travel[0]] };
    let mut range = (j.value - back, j.value + on);
    let mut at = own;
    for _ in 0..64 {
        if let Some(j) = doc.joints.iter_mut().find(|j| j.id == at && !j.limited) {
            (j.limited, j.min, j.max) = (true, range.0.min(range.1), range.0.max(range.1));
        }
        let Some(l) = doc.links.iter().find(|l| l.driven == at && l.curve.is_empty() && l.swing == 0.0 && l.ratio.abs() > 1e-9) else { return };
        range = ((range.0 - l.offset) / l.ratio, (range.1 - l.offset) / l.ratio);
        at = l.driver;
    }
}

/// Bars across the ends of a frame that is only a line, so that it stands.
fn feet(pads: &[DVec2], radius: f64) -> Vec<(DVec2, DVec2)> {
    let half = (0.6 * radius).clamp(8.0, 60.0);
    let far = pads.iter().enumerate().flat_map(|(i, a)| pads[i + 1..].iter().map(move |b| (*a, *b))).max_by(|x, y| x.0.distance(x.1).total_cmp(&y.0.distance(y.1)));
    let Some((a, b)) = far.filter(|(a, b)| a.distance(*b) > half) else {
        return pads.first().map(|p| [DVec2::X, DVec2::Y].map(|w| (*p - w * half, *p + w * half)).to_vec()).unwrap_or_default();
    };
    let side = (b - a).normalize().perp();
    let off = pads.iter().map(|p| (*p - a).dot(side));
    let wide = off.clone().fold(0.0, f64::max) - off.fold(0.0, f64::min);
    if wide > half { Vec::new() } else { [a, b].map(|p| (p - side * half, p + side * half)).to_vec() }
}

/// The face of a board under a gear.
#[derive(Clone)]
struct Face {
    /// Away from the board, along the gear's shaft.
    out: DVec3,
    /// Along `out`, for a point on the shaft.
    height: f64,
    thick: f64,
}

/// The face of the board that a shaft stands on.
fn face(board: &Solid, at: DVec3, way: DVec3, all: &[(f64, f64)]) -> std::result::Result<Face, Note> {
    let (lo, hi) = board.bounds();
    let far = (hi - lo).length() + ((lo + hi) / 2.0 - at).length() + 10.0;
    let mut best: Option<(f64, Face)> = None;
    let mut tilted = false;
    for out in [way, -way] {
        let from = at + out * far;
        let (Some((p, n)), Some((q, _))) = (board.ray_cast(from, at - out * far), board.ray_cast(at - out * far, from)) else { continue };
        // The gears count along `way`.
        let sign = out.dot(way);
        let low = all.iter().map(|s| (s.0 * sign).min(s.1 * sign)).fold(f64::MAX, f64::min);
        let high = all.iter().map(|s| (s.0 * sign).max(s.1 * sign)).fold(f64::MIN, f64::max);
        let height = (p - at).dot(out);
        if high <= height + 1e-6 {
            continue;
        }
        if n.dot(out) < 0.9999 {
            tilted = true;
            continue;
        }
        let away = (low - height).abs();
        if best.as_ref().is_none_or(|b| away < b.0) {
            best = Some((away, Face { out, height, thick: (p - q).dot(out) }));
        }
    }
    best.map(|b| b.1).ok_or_else(|| note(if tilted { "tilted" } else { "no-board" }, &[]))
}

impl Document {
    /// Put gears, and whatever else turns on a hinge, on pins, and hold the
    /// pins with a frame or a board. One stands for all that run with it. Holes and pins are matched to each
    /// other; the gears keep their places, unless the frame would lie under
    /// the plate or the gears lie against the board: then all of them, with
    /// everything they run with, are moved by the same distance.
    pub fn mount_gears(&mut self, ids: &[Id], o: &MountOptions, c: &Conditions, fonts: &dyn FontProvider) -> Result<MountReport> {
        for (name, v, lo, hi) in [("pin_diameter", o.pin, 2.0, 50.0), ("thickness", o.thickness, 2.0, 50.0), ("clearance", o.clearance, 0.0, 2.0)] {
            if v.is_some_and(|v| !(lo..=hi).contains(&v)) {
                return Err(bad(format!("`{name}` is {lo} to {hi} mm")));
            }
        }
        let mut list: Vec<Id> = Vec::new();
        for id in if let [one] = ids { company_of(self, *one) } else { ids.to_vec() } {
            if self.part(id).is_none() {
                return Err(bad(format!("there is no part {id}")));
            }
            if Some(id) != o.board && !list.contains(&id) {
                list.push(id);
            }
        }
        if let Some(b) = o.board {
            let part = self.part(b).ok_or_else(|| bad("the board does not exist"))?;
            if !part.shape.is_printed() || matches!(part.shape, Shape::Gear(_)) {
                return Err(bad("choose a printed part as the board, not a gear or something bought"));
            }
            if part.locked {
                return Err(bad("the board is locked: unlock it, so that pins can be put on it"));
            }
        }
        let moving = o.board.and_then(|b| Moving::of(self, b));
        // Who can be mounted.
        let mut held: Vec<Held> = Vec::new();
        let mut gears: Vec<Runner> = Vec::new();
        let mut outer: Vec<Outer> = Vec::new();
        let mut around: Vec<Runner> = Vec::new();
        for id in list {
            let name = self.part(id).map_or(String::new(), |p| p.name.clone());
            let mut h = Held { id, name, mounted: false, pin_mm: 0.0, hole_mm: 0.0, posts: 0, notes: Vec::new() };
            match refuse(self, id, o.board, moving.as_ref(), fonts) {
                Ok(g) if g.is_ring() || g.is_rack() => outer.push(Outer::new(self, g, o, c, fonts)?),
                Ok(g) => gears.push(g),
                Err(n) => {
                    h.notes.push(n);
                    around.extend(Runner::of(self, id, fonts).ok().filter(|_| Some(id) != o.board));
                }
            }
            held.push(h);
        }
        // What runs with these turns in the same space.
        for id in gears.iter().chain(outer.iter().map(|x| &x.gear)).map(|g| g.id).collect::<Vec<_>>() {
            for id in company_of(self, id) {
                if Some(id) != o.board && !gears.iter().chain(outer.iter().map(|x| &x.gear)).chain(&around).any(|x| x.id == id) {
                    around.extend(Runner::of(self, id, fonts).ok());
                }
            }
        }
        // Which of them share a shaft.
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (i, g) in gears.iter().enumerate() {
            let same = groups.iter_mut().find(|s| {
                let a = &gears[s[0]];
                let off = g.base() - a.base();
                a.axis().dot(g.axis()).abs() > 1.0 - 1e-6 && (off - a.axis() * off.dot(a.axis())).length() < 0.05
            });
            match same {
                Some(s) => s.push(i),
                None => groups.push(vec![i]),
            }
        }
        // Pins and holes.
        let tell = |held: &mut Vec<Held>, id: Id, n: Note| {
            if let Some(h) = held.iter_mut().find(|h| h.id == id) {
                h.notes.push(n);
            }
        };
        let mut sized: Vec<(Vec<usize>, f64, f64, Option<&'static Component>)> = Vec::new();
        for s in groups {
            let bores = s.iter().map(|i| gears[*i].spec.bore + 2.0 * gears[*i].spec.shaft.clearance).filter(|b| *b > 0.0);
            let have = bores.fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.min(b))));
            let most = s.iter().map(|i| gears[*i].widest_hole()).fold(f64::INFINITY, f64::min);
            let found = size(have, most, o, c).and_then(|(pin, hole, rod)| {
                let new: Option<Vec<Runner>> = s.iter().map(|i| gears[*i].with_hole(hole, fonts)).collect();
                Some((pin, hole, rod, new?))
            });
            let Some((pin, hole, rod, new)) = found else {
                for i in s {
                    let most = if most.is_finite() { most } else { have.unwrap_or(0.0) };
                    tell(&mut held, gears[i].id, note("too-small", &[&((most * 10.0).floor() / 10.0)]));
                    around.push(gears[i].clone());
                }
                continue;
            };
            for (i, new) in s.iter().zip(new) {
                let g = &mut gears[*i];
                let was = g.spec.bore + 2.0 * g.spec.shaft.clearance;
                *g = new;
                // The hole of a wheel may stay a little wider.
                let hole = g.spec.bore;
                if (was - hole).abs() > 0.005 {
                    tell(&mut held, g.id, note("hole", &[&short(hole), &short(was)]));
                }
                if let Some(h) = held.iter_mut().find(|h| h.id == g.id) {
                    (h.pin_mm, h.hole_mm) = (pin, hole);
                }
                if pin < 3.5 && rod.is_none() {
                    tell(&mut held, g.id, note("thin-pin", &[&pin]));
                }
            }
            for i in &s[1..] {
                let other = gears[s[0]].name.clone();
                tell(&mut held, gears[*i].id, note("same-shaft", &[&other]));
            }
            sized.push((s, pin, hole, rod));
        }
        let board = match o.board {
            Some(b) => {
                let part = self.part(b).ok_or(KernelError::Empty)?;
                Some(part.solid(fonts)?.transformed(&self.pose(part)))
            }
            None => None,
        };
        // Belts and chains can be wider than their wheels.
        let wheels: Vec<Id> = gears.iter().filter(|g| g.wheel.is_some()).map(|g| g.id).collect();
        let strands = bands(self, &wheels);
        let strand_along = |id: Id, at: DVec3, way: DVec3| -> Result<Vec<(f64, f64)>> {
            let back = frame(at, way)?.inverse();
            let on = belts(self, &[id]);
            Ok(strands.iter().filter(|s| on.contains(&s.0)).map(|s| s.1.transformed(&back).bounds()).map(|(lo, hi)| (lo.z, hi.z)).collect())
        };
        let mut moved = DVec3::ZERO;
        // Where each shaft stands on the board.
        let mut faces: Vec<Face> = Vec::new();
        if let Some(board) = &board {
            // All gears move the same way, or none does.
            let mut make_room = |f: &Face, spans: &[(f64, f64)]| {
                let sign = f.out;
                let low = spans.iter().map(|x| x.0.min(x.1)).fold(f64::MAX, f64::min);
                let need = AIR - (low - f.height);
                if need > 1e-6 && (moved == DVec3::ZERO || moved.normalize().dot(sign) > 0.9999) && moved.length() < need {
                    moved = sign * need;
                }
                need <= 1e-6 || moved.normalize_or_zero().dot(sign) > 0.9999
            };
            let mut kept = Vec::new();
            for s in sized {
                let (at, way) = (gears[s.0[0]].base(), gears[s.0[0]].axis());
                let mut spans: Vec<(f64, f64)> = s.0.iter().map(|i| span(&gears[*i], at, way, fonts)).collect::<Result<_>>()?;
                for i in &s.0 {
                    spans.extend(strand_along(gears[*i].id, at, way)?);
                }
                match face(board, at, way, &spans) {
                    Ok(f) => {
                        let sign = f.out.dot(way);
                        let along: Vec<(f64, f64)> = spans.iter().map(|x| (x.0 * sign, x.1 * sign)).collect();
                        if !make_room(&f, &along) {
                            for i in &s.0 {
                                tell(&mut held, gears[*i].id, note("rubs", &[]));
                            }
                        }
                        faces.push(f);
                        kept.push(s);
                    }
                    Err(n) => {
                        for i in s.0 {
                            tell(&mut held, gears[i].id, n.clone());
                            for h in held.iter_mut().filter(|h| h.id == gears[i].id) {
                                (h.pin_mm, h.hole_mm) = (0.0, 0.0);
                                h.notes.retain(|n| n.code != "hole" && n.code != "thin-pin");
                            }
                            around.push(gears[i].clone());
                        }
                    }
                }
            }
            sized = kept;
            let mut kept = Vec::new();
            for mut x in outer {
                match x.stand_on(board) {
                    Ok(()) => {
                        if x.face.as_ref().is_some_and(|f| !make_room(f, &[x.reach(f.out)])) {
                            tell(&mut held, x.gear.id, note("rubs", &[]));
                        }
                        kept.push(x);
                    }
                    Err(n) => {
                        tell(&mut held, x.gear.id, n);
                        around.push(x.gear);
                    }
                }
            }
            outer = kept;
        }
        // The axes of the frame: the way most shafts point.
        let way = if board.is_some() {
            None
        } else {
            let like = |i: usize| sized.iter().filter(|s| gears[s.0[0]].axis().dot(gears[i].axis()).abs() > 1.0 - 1e-6).count();
            // Equally many: gears rather than worms, and what lies flat.
            let rank = |i: &usize| (like(*i), !gears[*i].is_worm(), (gears[*i].axis().z.abs() * 100.0).round() as i32);
            let main = sized.iter().map(|s| s.0[0]).rev().max_by_key(rank).map(|i| &gears[i]).or(outer.first().map(|x| &x.gear));
            // Under the gears, or behind them.
            main.map(|g| (g.id, if g.axis().dot(DVec3::new(0.1, -0.5, 1.0)) < 0.0 { -g.axis() } else { g.axis() }))
        };
        if let Some((_, way)) = way {
            let (flat, leaning): (Vec<Outer>, Vec<Outer>) = outer.into_iter().partition(|x| x.gear.axis().dot(way).abs() > 1.0 - 1e-6);
            outer = flat;
            for x in leaning {
                tell(&mut held, x.gear.id, note("leans", &[]));
                around.push(x.gear);
            }
        }
        if sized.is_empty() && outer.is_empty() {
            let why = held.iter().flat_map(|h| h.notes.first().map(|n| format!("{}: {}", h.name, n.text))).collect::<Vec<_>>().join(" ");
            return Err(bad(format!("none of these parts can be mounted. {why}")));
        }
        let on: Vec<usize> = sized.iter().flat_map(|s| s.0.clone()).collect();
        let who: Vec<Id> = on.iter().map(|i| gears[*i].id).chain(outer.iter().map(|x| x.gear.id)).collect();
        if moved != DVec3::ZERO {
            let all = with_belts(self, company(self, &who, o.board));
            shift(self, &all, moved);
            for g in gears.iter_mut().chain(outer.iter_mut().map(|x| &mut x.gear)).chain(&mut around) {
                g.place(self);
            }
            for f in faces.iter_mut().chain(outer.iter_mut().filter_map(|x| x.face.as_mut())) {
                f.height -= moved.dot(f.out);
            }
        }
        let axes = match way {
            Some((id, up)) => {
                let at = gears.iter().chain(outer.iter().map(|x| &x.gear)).find(|g| g.id == id).map_or(DVec3::ZERO, |g| g.base());
                frame(at, if o.other_side { -up } else { up })?
            }
            None => DMat4::IDENTITY,
        };
        let to_frame = axes.inverse();
        // Every gear that is mounted, then those that only turn nearby.
        let mut all: Vec<Turning> = gears.iter().chain(outer.iter().map(|x| &x.gear)).chain(&around).map(|g| turning(g, &to_frame, fonts)).collect::<Result<_>>()?;
        let strands = bands(self, &wheels);
        all.extend(strands.iter().map(|s| Turning { at: to_frame, low: 0.0, high: 0.0, radius: 0.0, space: s.1.transformed(&to_frame) }));
        let shafts: Vec<Shaft> = sized
            .iter()
            .map(|(s, pin, hole, rod)| {
                let g = &gears[s[0]];
                let mut way = to_frame.transform_vector3(g.axis()).normalize();
                if way.z < 0.0 {
                    way = -way;
                }
                Shaft { gears: s.clone(), at: to_frame.transform_point3(g.base()), way, pin: *pin, hole: *hole, rod: *rod }
            })
            .collect();
        let start = match &board {
            Some(b) => b.0.clone(),
            None => Manifold::default(),
        };
        let mut make = Maker { o, c, all: &all, fonts, base: start, loose: Vec::new(), notes: Vec::new(), taken: Vec::new(), board: board.as_ref(), ways: Vec::new(), open: Vec::new() };
        if board.is_some() {
            for (s, f) in shafts.iter().zip(&faces) {
                let axes = frame(s.at, f.out)?;
                let turned = Shaft { way: f.out, gears: s.gears.clone(), ..*s };
                let through = f.thick <= 3.0 * s.pin;
                let depth = match o.pins {
                    Pins::Metal => if through { f.thick } else { 2.5 * s.pin },
                    Pins::Printed => (f.thick / 2.0).min(2.0),
                };
                make.stand(&turned, &axes, f.height, depth)?;
                let hold = depth + turned.reach(&all).0 - PLAY - f.height;
                if o.pins == Pins::Metal && hold < 1.5 * s.pin {
                    make.notes.push((s.gears[0], note("short-hold", &[&short(hold)])));
                }
            }
            for (k, x) in outer.iter().enumerate() {
                let height = x.face.as_ref().map_or(0.0, |f| f.height);
                let posts = make.posts(x, gears.len() + k, &to_frame, |_| height)?.0;
                make.base = make.base.union(&posts);
            }
        } else {
            let lowest = all.iter().map(|t| t.space.bounds().0.z).fold(f64::MAX, f64::min);
            make.skeleton(&shafts, &outer, gears.len(), &to_frame, lowest - AIR)?;
        }
        let Maker { base, loose, notes, ways, .. } = make;
        for (i, n) in notes {
            let id = gears.get(i).or_else(|| outer.get(i - gears.len()).map(|x| &x.gear)).map_or(0, |g| g.id);
            tell(&mut held, id, n);
        }
        // Into the project.
        for i in &on {
            let g = &gears[*i];
            g.keep(self, fonts);
            if let Some(p) = self.part_mut(g.id) {
                p.fits.retain(|n| n.place != "bore");
                if let Some(h) = held.iter_mut().find(|h| h.id == g.id) {
                    h.mounted = true;
                    p.fits.push(FitNote { place: "bore".into(), fit: Fit::Slide, gap: (h.hole_mm - h.pin_mm) / 2.0, by: if o.clearance.is_some() { By::Typed } else { By::Named }, inside: Some(h.pin_mm) });
                }
            }
            if mover(self, g).is_none() {
                put(self, g.id, g.at, JointKind::Hinge, g.axis(), g.base());
            }
        }
        for x in &outer {
            if let Some(h) = held.iter_mut().find(|h| h.id == x.gear.id) {
                (h.mounted, h.posts) = (true, if x.gear.is_rack() { 2 } else { 3 });
            }
            if mover(self, &x.gear).is_none() {
                put(self, x.gear.id, x.gear.at, JointKind::Hinge, x.gear.axis(), x.gear.base());
            }
        }
        // What is stopped has its limits, and so has what moves it.
        for (i, travel) in ways {
            if let Some(x) = i.checked_sub(gears.len()).and_then(|i| outer.get(i)) {
                limit(self, &x.gear, travel);
            }
        }
        let mut parts: Vec<Id> = Vec::new();
        let base = match o.board {
            Some(b) => {
                let back = self.part(b).map(|p| self.pose(p)).ok_or(KernelError::Empty)?.inverse();
                let solid = Solid::checked(base)?.transformed(&back);
                if let Some(p) = self.part_mut(b) {
                    p.become_solid(&solid);
                    p.made = None;
                }
                b
            }
            None => {
                let solid = Solid::checked(base)?;
                let id = self.add(Shape::from_solid(&solid), Fill::Solid, to_transform(&axes));
                if let Some(p) = self.part_mut(id) {
                    p.name = FRAME.into();
                }
                parts.push(id);
                id
            }
        };
        for (name, shape, at, color) in loose {
            let id = self.add(shape, Fill::Solid, to_transform(&(axes * at)));
            if let Some(p) = self.part_mut(id) {
                p.name = name;
                p.color = color.unwrap_or(p.color);
            }
            // Caps go round with a board that turns.
            if moving.is_some() {
                self.set_parent(id, o.board)?;
                let back = above(self, id).inverse();
                if let Some(p) = self.part_mut(id) {
                    p.transform = to_transform(&(back * axes * at));
                }
            }
            parts.push(id);
        }
        if parts.len() > 1 {
            self.group_parts(&parts, FRAME);
        }
        // Up from under the plate, with all that runs together.
        if board.is_none() {
            let low = |doc: &Document, ids: &[Id]| -> f64 {
                ids.iter().filter_map(|id| doc.part(*id)).filter_map(|p| Some(p.solid(fonts).ok()?.transformed(&doc.pose(p)).bounds().0.z)).fold(f64::MAX, f64::min)
            };
            let (under, stood) = (low(self, &parts), low(self, &who));
            if under < -1e-6 && stood > -1e-3 {
                moved = DVec3::Z * -under;
                let mut tops = with_belts(self, company(self, &who, None));
                tops.extend(parts.iter().copied());
                shift(self, &tops, moved);
            }
        }
        let touching = self.in_the_way(base, &parts, &who, fonts)?;
        Ok(MountReport { base, parts, gears: held, moved: moved.to_array(), touching })
    }

    /// What the new parts would meet: gears in a full turn, and other parts.
    fn in_the_way(&self, base: Id, new: &[Id], mounted: &[Id], fonts: &dyn FontProvider) -> Result<Vec<Touch>> {
        let world = |id: Id| -> Option<(Id, Solid)> {
            let p = self.part(id).filter(|p| p.visible)?;
            Some((id, p.solid(fonts).ok()?.transformed(&self.pose(p))))
        };
        let mut own: Vec<Id> = new.to_vec();
        if !own.contains(&base) {
            own.push(base);
        }
        let own: Vec<(Id, Solid)> = own.into_iter().filter_map(world).collect();
        let mut others: Vec<(Id, Solid)> = Vec::new();
        for p in self.parts.iter().filter(|p| p.visible && !own.iter().any(|o| o.0 == p.id)) {
            // What a mounted gear carries turns with it, and was there before.
            let turner = Gear::of(self, p.id).map(Runner::from).or_else(|| mounted.contains(&p.id).then(|| Runner::of(self, p.id, fonts).ok()).flatten());
            match turner {
                Some(g) => others.push((p.id, turning(&g, &DMat4::IDENTITY, fonts)?.space)),
                None => others.extend(world(p.id)),
            }
        }
        let board = !new.contains(&base);
        let mut out = Vec::new();
        for (i, a) in own.iter().enumerate() {
            for b in own[i + 1..].iter().chain(&others) {
                // A board may have touched its neighbours all along.
                if board && a.0 == base && !mounted.contains(&b.0) && !new.contains(&b.0) {
                    continue;
                }
                if let Some(hit) = find_clashes(&[a.clone(), b.clone()], 0.05).first() {
                    out.push(Touch { part: a.0, with: b.0, volume: short(hit.volume) });
                }
            }
        }
        Ok(out)
    }
}

/// The same parts, and the belts that run on them.
fn with_belts(doc: &Document, mut tops: Vec<Id>) -> Vec<Id> {
    let more: Vec<Id> = belts(doc, &tops).into_iter().filter(|b| !tops.contains(b)).collect();
    tops.extend(more);
    tops
}

/// How far a gear reaches along a line, from a point on it.
fn span(g: &Runner, at: DVec3, way: DVec3, fonts: &dyn FontProvider) -> Result<(f64, f64)> {
    let (lo, hi) = g.solid(fonts)?.bounds();
    let ends = [lo.z, hi.z].map(|z| (g.at.transform_point3(DVec3::Z * z) - at).dot(way));
    Ok((ends[0].min(ends[1]), ends[0].max(ends[1])))
}
