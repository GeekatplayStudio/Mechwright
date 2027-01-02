//! Parts that go along with others: a belt is led round its wheels again
//! when one of them was moved or has another size, and the seat of a bought
//! part is cut again where that part stands now.

use glam::{DMat4, DVec2, DVec3, DVec4};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::f64::consts::TAU;

use crate::drives::{self, Kind, Strand};
use crate::fits::{CutShape, How, build_cuts, measure, measured};
use crate::scene::{Document, Id, JointKind, Part, to_transform};
use crate::shape::{Fill, Shape, build};
use crate::text::FontProvider;
use crate::{KernelError, Result};

/// The wheels a belt or chain runs on, in its order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnWheels {
    pub wheels: Vec<OnWheel>,
    pub rims: bool,
    /// Room on each side of a tooth, mm.
    pub play: f64,
    /// The same belt as a part to print.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub printed: Option<Id>,
    /// It stays as it is when the wheels move.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub loose: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnWheel {
    pub part: Id,
    /// Teeth, or for a round belt the diameter, mm.
    pub size: f64,
    /// Height of the middle of the belt over the wheel's own origin.
    pub middle: f64,
    pub bore: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub idler: bool,
}

/// Why something could not go along.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// The wheels are no longer parallel.
    Tilted,
    /// A wheel stands this far beside the line of the belt, mm.
    Beside(f64),
    /// Two wheels touch each other.
    Close,
    /// The belt cannot go round them all.
    Inside,
    /// A wheel was scaled or bent: its teeth suit no belt.
    Formed,
    /// The bought part no longer stands in the part that held it.
    Away,
    /// The part with the seat was changed since the seat was cut.
    Changed,
    /// The outline that was followed is no longer there.
    Gone,
    /// The outline cannot follow: why not.
    Outline(String),
    Failed(String),
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Why::Tilted => write!(f, "the wheels are no longer parallel"),
            Why::Beside(mm) => write!(f, "one wheel stands {mm:.1} mm out of line with the belt"),
            Why::Close => write!(f, "two of the wheels are in each other's way"),
            Why::Inside => write!(f, "one wheel stands inside the loop, where the belt does not touch it"),
            Why::Formed => write!(f, "a wheel was scaled or bent, and its teeth no longer suit a belt: give it another size with change_belt"),
            Why::Away => write!(f, "it no longer stands in the part that held it, so its seat stayed where it was"),
            Why::Changed => write!(f, "the part with the seat was changed since the seat was cut, so the seat stayed where it was"),
            Why::Gone => write!(f, "the outline it followed is gone, so it stays as it is"),
            Why::Outline(text) | Why::Failed(text) => write!(f, "{text}"),
        }
    }
}

/// What happened to a part because of another one.
#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    /// The belt runs another way: what to buy now, and how much longer its
    /// way is than the belt, mm.
    Belt { strand: Strand, off: f64 },
    /// Its seat for this part was cut again.
    Seat { of: Id },
    /// Its outline followed that of this part.
    Outline { of: Id },
    /// So many linked copies were changed in the same way.
    Linked { copies: usize },
    /// It stays as it was.
    Not { of: Id, why: Why },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Followed {
    pub part: Id,
    pub did: Did,
}

/// How far a belt can be stretched or a chain can hang through, mm of its
/// length.
pub fn slack(kind: &Kind) -> f64 {
    if matches!(kind, Kind::Chain(_)) { 0.8 } else { 0.5 }
}

/// Farther beside the line than this, and a belt runs off its wheel.
const IN_LINE: f64 = 0.5;

fn near(a: &DMat4, b: &DMat4) -> bool {
    a.abs_diff_eq(*b, 1e-6)
}

/// A belt on its wheels as they stand now.
pub struct Laid {
    pub strand: Strand,
    /// For each wheel, its place in the list before.
    pub order: Vec<usize>,
    pub place: DMat4,
    /// Length of the way round the wheels, mm.
    pub way: f64,
    /// Between the first two shafts.
    pub distance: f64,
    /// The distance that suits the belt exactly, when there are two.
    pub right: Option<f64>,
}

/// Where a wheel stands: the middle of the belt on it, and its axis.
fn stands(doc: &Document, w: &OnWheel) -> Option<(DVec3, DVec3)> {
    let m = doc.part(w.part)?.transform.matrix();
    Some((m.transform_point3(DVec3::Z * w.middle), m.transform_vector3(DVec3::Z).normalize_or(DVec3::Z)))
}

/// Lead a belt round its wheels. `None` when the part is no belt that knows
/// its wheels.
pub fn lay(doc: &Document, belt: &Part) -> Option<std::result::Result<Laid, Why>> {
    let (on, Shape::Device(id)) = (belt.belt.as_ref()?, &belt.shape) else { return None };
    let old = Strand::from_id(id).filter(|s| s.wheels.len() == on.wheels.len() && s.wheels.len() > 1)?;
    let places = on.wheels.iter().map(|w| stands(doc, w)).collect::<Option<Vec<_>>>()?;
    if on.wheels.iter().any(|w| doc.part(w.part).is_some_and(|p| !p.form.is_plain())) {
        return Some(Err(Why::Formed));
    }
    Some(lead(belt, on, &old, &places))
}

fn lead(belt: &Part, on: &OnWheels, old: &Strand, places: &[(DVec3, DVec3)]) -> std::result::Result<Laid, Why> {
    let failed = |e: KernelError| Why::Failed(e.to_string());
    let kind = old.kind().map_err(failed)?;
    let (origin, first) = places[0];
    // The same side is up as before, so that the belt keeps its sense.
    let z = if first.dot(belt.transform.matrix().transform_vector3(DVec3::Z)) < 0.0 { -first } else { first };
    if places.iter().any(|p| p.1.cross(z).length() > 1e-3) {
        return Err(Why::Tilted);
    }
    let beside = places.iter().map(|p| (p.0 - origin).dot(z).abs()).fold(0.0, f64::max);
    if beside > IN_LINE {
        return Err(Why::Beside(beside));
    }
    let way = places[1].0 - origin;
    let x = (way - z * way.dot(z)).normalize_or_zero();
    if x == DVec3::ZERO {
        return Err(Why::Close);
    }
    let place = DMat4::from_cols(x.extend(0.0), z.cross(x).extend(0.0), z.extend(0.0), DVec4::new(origin.x, origin.y, origin.z, 1.0));
    let seen = place.inverse();
    let at: Vec<DVec2> = places.iter().map(|p| seen.transform_point3(p.0).truncate()).collect();
    let has_idler = on.wheels.iter().any(|w| w.idler);
    for i in 0..at.len() {
        for j in i + 1..at.len() {
            if at[i].distance(at[j]) < old.wheels[i][4] + old.wheels[j][4] {
                return Err(Why::Close);
            }
        }
    }
    let order: Vec<usize> = if at.len() > 2 && !has_idler { drives::order(&at) } else { (0..at.len()).collect() };
    let wheels: Vec<[f64; 5]> = order.iter().map(|i| [at[*i].x, at[*i].y, old.wheels[*i][2], old.wheels[*i][3], old.wheels[*i][4]]).collect();
    let round = Strand { wheels, ..old.clone() };
    let way = round.way().map_err(|_| Why::Inside)?;
    let length = match drives::step_of(kind) {
        Some(step) => (way / step).round().max(1.0) * step,
        None => way,
    };
    let right = (at.len() == 2 && drives::step_of(kind).is_some()).then(|| drives::distance_for(kind, on.wheels[0].size, on.wheels[1].size, length).ok()).flatten();
    Ok(Laid { strand: Strand { length, ..round }, order, place, way, distance: at[0].distance(at[1]), right })
}

fn same_strand(a: &Strand, b: &Strand) -> bool {
    a.belt == b.belt && a.width == b.width && (a.length - b.length).abs() < 1e-6 && a.wheels.len() == b.wheels.len() && a.wheels.iter().flatten().zip(b.wheels.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-6)
}

/// Turn each wheel, by less than a tooth, until its gaps meet the teeth of
/// the belt.
fn mesh_teeth(doc: &mut Document, on: &OnWheels, laid: &Laid, kind: Kind) {
    if matches!(kind, Kind::Round(_)) {
        return;
    }
    let Ok(phases) = laid.strand.phases() else { return };
    for (w, phase) in on.wheels.iter().zip(phases) {
        if w.idler && matches!(kind, Kind::Toothed(_)) || w.size < 1.0 || !doc.descendants(w.part).is_empty() {
            continue;
        }
        let Some(part) = doc.part_mut(w.part) else { continue };
        let m = part.transform.matrix();
        let x = laid.place.inverse().transform_vector3(m.transform_vector3(DVec3::X)).truncate();
        let pitch = TAU / w.size;
        let turn = (phase - x.to_angle() + pitch / 2.0).rem_euclid(pitch) - pitch / 2.0;
        if turn.abs() > 1e-7 {
            let up = laid.place.transform_vector3(DVec3::Z);
            let own = DVec3::from_array(part.transform.pos);
            let about = DMat4::from_translation(own) * DMat4::from_axis_angle(up, turn) * DMat4::from_translation(-own);
            part.transform = to_transform(&(about * m));
        }
    }
}

/// Lead one belt round its wheels again. `None` when nothing is different.
pub fn refit(doc: &mut Document, belt: Id) -> Option<Did> {
    let part = doc.part(belt)?;
    let on = part.belt.clone()?;
    let Shape::Device(id) = &part.shape else { return None };
    let old = Strand::from_id(id)?;
    let not = |why| Some(Did::Not { of: on.wheels[0].part, why });
    let laid = match lay(doc, part)? {
        Ok(l) => l,
        Err(why) => return not(why),
    };
    if same_strand(&old, &laid.strand) && near(&part.transform.matrix(), &laid.place) {
        return None;
    }
    let solid = match (Strand { moved: 0.0, ..laid.strand.clone() }).solid() {
        Ok(s) => s,
        Err(e) => return not(Why::Failed(e.to_string())),
    };
    let on = OnWheels { wheels: laid.order.iter().map(|i| on.wheels[*i].clone()).collect(), ..on };
    let (count, was) = (laid.strand.count(), old.count());
    let kind = laid.strand.kind().ok()?;
    mesh_teeth(doc, &on, &laid, kind);
    if let (Some(printed), Kind::Toothed(b), Some(teeth)) = (on.printed.filter(|_| count != was), kind, count) {
        // The one to print has as many teeth as the one that is shown.
        if let (Ok(fresh), Some(p)) = (drives::printed_belt(b, teeth, laid.strand.width), doc.part_mut(printed)) {
            p.become_solid(&fresh);
            p.made.iter_mut().for_each(|m| m.was = measure(&fresh));
        }
    }
    let part = doc.part_mut(belt)?;
    part.shape = Shape::Device(laid.strand.id());
    part.transform = to_transform(&laid.place);
    part.belt = Some(on);
    part.made.iter_mut().for_each(|m| m.was = measure(&solid));
    doc.run_belts();
    Some(Did::Belt { off: laid.way - laid.strand.length, strand: laid.strand })
}

/// Whether a part was moved or has another shape than before.
fn touched(before: &Document, after: &Document, id: Id) -> bool {
    match (before.part(id), after.part(id)) {
        (Some(a), Some(b)) => a.transform != b.transform || a.shape != b.shape || a.form != b.form,
        _ => false,
    }
}

/// Laid out on the plate for printing, away from where it works.
fn laid_out(doc: &Document, id: Id) -> bool {
    doc.part(id).and_then(|p| p.home).is_some_and(|h| !h.together)
}

/// After a change from `before`: lead belts round wheels that were moved,
/// and cut seats where their parts stand now. What cannot go along stays as
/// it was, and says why.
pub fn follow(before: &Document, doc: &mut Document, fonts: &dyn FontProvider) -> Vec<Followed> {
    let alike = |all: Vec<(Id, usize)>| all.into_iter().map(|(part, copies)| Followed { part, did: Did::Linked { copies } });
    let mut out: Vec<Followed> = alike(crate::linked::follow(before, doc)).collect();
    let linked = doc.clone();
    let outlines = crate::outlines::follow(before, doc, fonts);
    if !outlines.is_empty() {
        out.extend(outlines);
        out.extend(alike(crate::linked::follow(&linked, doc)));
    }
    let belts: Vec<Id> = doc
        .parts
        .iter()
        .filter(|p| p.belt.as_ref().is_some_and(|b| !b.loose && b.wheels.iter().any(|w| touched(before, doc, w.part)) && !b.wheels.iter().any(|w| laid_out(doc, w.part))))
        .map(|p| p.id)
        .collect();
    for part in belts {
        out.extend(refit(doc, part).map(|did| Followed { part, did }));
    }
    let holders: Vec<Id> = doc.parts.iter().filter(|p| seats(p).any(|(of, loose)| !loose && touched(before, doc, of))).map(|p| p.id).collect();
    if !holders.is_empty() {
        // A seat that was cut again is cut again in the copies too.
        let between = doc.clone();
        for part in holders {
            out.extend(recut(before, doc, part, fonts).into_iter().map(|did| Followed { part, did }));
        }
        out.extend(alike(crate::linked::follow(&between, doc)));
    }
    crate::surfaces::settle(before, doc, fonts);
    out
}

/// The bought parts a part has seats for, and whether those stay.
pub fn seats(p: &Part) -> impl Iterator<Item = (Id, bool)> + '_ {
    let cuts = match p.made.as_ref().map(|m| &m.how) {
        Some(How::Cuts { cuts, .. }) => &cuts[..],
        _ => &[],
    };
    cuts.iter().filter_map(|c| match &c.shape {
        CutShape::Seat { from: Some(id), loose, .. } => Some((*id, *loose)),
        _ => None,
    })
}

fn recut(before: &Document, doc: &mut Document, holder: Id, fonts: &dyn FontProvider) -> Vec<Did> {
    let (Some(part), Some(old)) = (doc.part(holder), before.part(holder)) else { return Vec::new() };
    let Some(made) = part.made.clone() else { return Vec::new() };
    let How::Cuts { body, cuts } = &made.how else { return Vec::new() };
    let inward = doc.pose(part).inverse();
    let inward_before = before.pose(old).inverse();
    // What moved against the part that holds it, and what is another size.
    let mut fresh = cuts.clone();
    let mut moved = Vec::new();
    for (i, cut) in fresh.iter_mut().enumerate() {
        let CutShape::Seat { of, at, from: Some(id), loose: false, .. } = &mut cut.shape else { continue };
        let (Some(now), Some(then)) = (doc.part(*id).filter(|_| touched(before, doc, *id)), before.part(*id)) else { continue };
        let (is, was) = (inward * doc.pose(now), inward_before * before.pose(then));
        let there = near(&is, &at.matrix()) && now.shape == **of;
        if there || near(&is, &was) && now.shape == then.shape {
            continue;
        }
        **of = now.shape.clone();
        *at = to_transform(&is);
        moved.push((i, *id));
    }
    if moved.is_empty() || laid_out(doc, holder) {
        return Vec::new();
    }
    let all = |why: Why| moved.iter().map(|(_, of)| Did::Not { of: *of, why: why.clone() }).collect::<Vec<_>>();
    if !part.form.is_plain() || !build(&part.shape, &part.fill, fonts).is_ok_and(|s| measured(&s, &made)) {
        return all(Why::Changed);
    }
    // A part that was taken out leaves its seat behind.
    let mut did = Vec::new();
    for (i, of) in &moved {
        match takes_away(body, &fresh, *i, fonts) {
            Ok(true) => did.push(Did::Seat { of: *of }),
            Ok(false) => {
                fresh[*i] = cuts[*i].clone();
                did.push(Did::Not { of: *of, why: Why::Away });
            }
            Err(e) => {
                fresh[*i] = cuts[*i].clone();
                did.push(Did::Not { of: *of, why: Why::Failed(e.to_string()) });
            }
        }
    }
    if !did.iter().any(|d| matches!(d, Did::Seat { .. })) {
        return did;
    }
    let solid = match crate::guarded(|| build_cuts(body, &fresh, fonts)) {
        Ok(s) => s,
        Err(e) => return all(Why::Failed(e.to_string())),
    };
    let shape = Shape::from_solid(&solid);
    let Ok(now) = build(&shape, &part.fill, fonts) else { return all(Why::Failed(String::new())) };
    let was = measure(&now);
    if let Some(p) = doc.part_mut(holder) {
        p.shape = shape;
        p.made = Some(crate::fits::Made { how: How::Cuts { body: body.clone(), cuts: fresh }, was });
    }
    did
}

/// Whether a seat meets the body at all.
fn takes_away(body: &crate::shape::Child, cuts: &[crate::fits::Cut], i: usize, fonts: &dyn FontProvider) -> Result<bool> {
    crate::guarded(|| {
        let whole = build(&body.shape, &body.fill, fonts)?;
        if let CutShape::Seat { of, at, .. } = &cuts[i].shape {
            let part = build(of, &Fill::Solid, fonts)?.transformed(&at.matrix());
            if part.intersection_opt(&whole).is_none_or(|x| x.volume() < 1e-3) {
                return Ok(false);
            }
        }
        let cut = build_cuts(body, &cuts[i..=i], fonts)?;
        Ok(whole.volume() - cut.volume() > 1e-3)
    })
}

/// Move a part with everything that is attached to it, and the hinges of
/// all of them.
pub fn shift(doc: &mut Document, id: Id, by: DVec3) {
    let mut all = doc.descendants(id);
    all.push(id);
    for part in doc.parts.iter_mut().filter(|p| all.contains(&p.id)) {
        part.transform.pos = (DVec3::from_array(part.transform.pos) + by).to_array();
    }
    for j in doc.joints.iter_mut().filter(|j| all.contains(&j.part)) {
        j.origin = (DVec3::from_array(j.origin) + by).to_array();
    }
}

/// The belt that `id` is, or that runs on it, and which of its wheels it is.
pub fn belt_of(doc: &Document, id: Id) -> Option<(Id, Option<usize>)> {
    if let Some(p) = doc.part(id).filter(|p| p.belt.is_some()) {
        return Some((p.id, None));
    }
    doc.parts.iter().find_map(|p| p.belt.as_ref()?.wheels.iter().position(|w| w.part == id).map(|i| (p.id, Some(i))))
}

/// How far a part is turned about `z` by the hinges it hangs on, degrees.
fn turned(doc: &Document, part: Id, z: DVec3) -> f64 {
    let (mut sum, mut at) = (0.0, Some(part));
    for _ in 0..64 {
        let Some(id) = at else { break };
        for j in doc.joints_of(id).filter(|j| j.kind == JointKind::Hinge) {
            let along = DVec3::from_array(j.axis).normalize_or_zero().dot(z);
            if along.abs() > 0.99 {
                sum += j.value * along.signum();
            }
        }
        at = doc.part(id).and_then(|p| p.parent);
    }
    sum
}

/// The belt or chain that a part is.
fn strand_of(part: &Part) -> Option<Strand> {
    let Shape::Device(id) = &part.shape else { return None };
    Strand::from_id(id)
}

/// The wheels of a belt: which of its turns, and the part. One that does not
/// know them, from an older version or after a wheel was deleted, has the
/// turning parts that stand in the middle of its turns.
fn wheels_of(doc: &Document, belt: &Part, strand: &Strand) -> Vec<(usize, Id)> {
    if let Some(on) = belt.belt.as_ref().filter(|b| b.wheels.len() == strand.wheels.len()) {
        return on.wheels.iter().map(|w| w.part).enumerate().collect();
    }
    let seen = belt.transform.matrix().inverse();
    let near = |w: &[f64; 5], p: &Part| {
        let at = seen.transform_point3(DVec3::from_array(p.transform.pos));
        at.truncate().distance(DVec2::new(w[0], w[1])) < 0.5 && at.z.abs() < 50.0
    };
    strand.wheels.iter().enumerate().flat_map(|(i, w)| doc.parts.iter().filter(move |p| p.id != belt.id && near(w, p) && hinge(doc, p.id).is_some()).map(move |p| (i, p.id))).collect()
}

impl Document {
    /// Let every belt and chain run as far as its wheels have turned.
    pub(crate) fn run_belts(&mut self) {
        let mut moved = Vec::new();
        for part in &self.parts {
            let Some(strand) = strand_of(part) else { continue };
            let z = part.transform.matrix().transform_vector3(DVec3::Z).normalize_or(DVec3::Z);
            let own = turned(self, part.id, z);
            let far = wheels_of(self, part, &strand).into_iter().map(|(i, id)| (i, turned(self, id, z) - own)).find(|w| w.1.abs() > 1e-9).map_or(0.0, |(i, by)| strand.run_by(i, by));
            if let Some(now) = strand.moved_to(far).ok().filter(|s| s.moved != strand.moved) {
                moved.push((part.id, now));
            }
        }
        for (id, strand) in moved {
            if let Some(part) = self.part_mut(id) {
                part.shape = Shape::Device(strand.id());
            }
        }
    }

    /// Belts and chains with the wheels they run on. They reach into each
    /// other, and that is no collision.
    pub fn on_wheels(&self) -> Vec<[Id; 2]> {
        self.parts.iter().filter_map(|p| Some((p, strand_of(p)?))).flat_map(|(p, s)| wheels_of(self, p, &s).into_iter().map(|w| [p.id, w.1])).collect()
    }

    /// For the hinge of each wheel: how many times its belt or chain looks
    /// the same again while the wheel turns once.
    pub fn belt_repeats(&self) -> Vec<(Id, f64)> {
        let times = |s: &Strand, i: usize| Some(s.run_by(i, 360.0) / s.repeats().ok()?);
        self.parts.iter().filter_map(|p| Some((p, strand_of(p)?))).flat_map(|(p, s)| wheels_of(self, p, &s).into_iter().filter_map(|(i, id)| Some((hinge(self, id)?, times(&s, i)?))).collect::<Vec<_>>()).collect()
    }
}

/// The hinge a wheel turns on: its own, or that of its shaft.
fn hinge(doc: &Document, wheel: Id) -> Option<Id> {
    let own = |id| doc.joint_of(id).filter(|j| j.kind == JointKind::Hinge).map(|j| j.id);
    own(wheel).or_else(|| own(doc.part(wheel)?.parent?))
}

fn size_text(size: f64) -> String {
    if size.fract() == 0.0 { format!("{size:.0}") } else { format!("{size:.1}") }
}

/// The sizes a wheel can have: teeth, or the diameter for a round belt, mm.
pub fn sizes(kind: Kind, bore: f64, play: f64) -> [f64; 2] {
    let [mut least, most] = match kind {
        Kind::Toothed(b) => [f64::from(b.min_teeth), 400.0],
        Kind::Round(cord) => [4.0 * cord, 1000.0],
        Kind::Chain(_) => [9.0, 150.0],
    };
    // Room for the shaft.
    while least < most && drives::largest_bore(kind, least, play) < bore {
        least += 1.0;
    }
    [least, most]
}

/// Give a wheel another number of teeth, or another diameter for a round
/// belt. The wheels stay where they are; the belt is led round them again.
pub fn resize_wheel(doc: &mut Document, belt: Id, i: usize, size: f64) -> std::result::Result<(), Why> {
    let gone = || Why::Failed("this belt does not know its wheels".into());
    let failed = |e: KernelError| Why::Failed(e.to_string());
    let part = doc.part(belt).ok_or_else(gone)?;
    let (mut on, Shape::Device(id)) = (part.belt.clone().ok_or_else(gone)?, &part.shape) else { return Err(gone()) };
    let mut strand = Strand::from_id(id).filter(|s| s.wheels.len() == on.wheels.len()).ok_or_else(gone)?;
    let kind = strand.kind().map_err(failed)?;
    let w = on.wheels.get(i).cloned().ok_or_else(gone)?;
    if w.idler {
        return Err(Why::Failed("the idler takes up the slack: move it instead of giving it another size".into()));
    }
    if !matches!(kind, Kind::Round(_)) && (size.fract() != 0.0 || size < 1.0) {
        return Err(Why::Failed("a wheel has a whole number of teeth".into()));
    }
    let old = doc.part(w.part).ok_or_else(gone)?;
    // The gap may have been set again since.
    let args = match old.made.as_ref().map(|m| &m.how) {
        Some(How::Piece { args, set, .. }) => Some((*set, args.clone())),
        _ => None,
    };
    let play = args.as_ref().and_then(|a| a.1.get("clearance")?.as_f64()).unwrap_or(on.play);
    let fresh = drives::one_wheel(kind, size, w.bore, strand.width, on.rims, play).map_err(failed)?;
    let turn = drives::turn_of(kind, size, DVec2::ZERO);
    let (was, now) = (strand.wheels[i][3], turn.around);
    strand.wheels[i] = [strand.wheels[i][0], strand.wheels[i][1], turn.radius * strand.wheels[i][2].signum(), now, fresh.reach];
    let (from, to) = (size_text(w.size), size_text(size));
    let m = old.transform.matrix();
    let lift = DMat4::from_translation(m.transform_vector3(DVec3::Z) * (w.middle - fresh.middle));
    on.wheels[i] = OnWheel { size, middle: fresh.middle, ..w.clone() };
    let count = on.wheels.len();
    if let Some(p) = doc.part_mut(w.part) {
        p.become_solid(&fresh.solid);
        p.transform = to_transform(&(lift * m));
        if let Some(start) = p.name.strip_suffix(&from).filter(|s| s.ends_with(' ')) {
            p.name = format!("{start}{to}");
        }
    }
    let joints: Vec<Option<Id>> = on.wheels.iter().map(|w| hinge(doc, w.part)).collect();
    if let Some(p) = doc.part_mut(belt) {
        p.shape = Shape::Device(strand.id());
        p.belt = Some(on);
    }
    let laid = lay(doc, doc.part(belt).ok_or_else(gone)?).ok_or_else(gone)??;
    refit(doc, belt);
    // Every other wheel of this belt turns at its new speed.
    for l in &mut doc.links {
        let (driver, driven) = (joints.iter().position(|j| *j == Some(l.driver)), joints.iter().position(|j| *j == Some(l.driven)));
        if let (Some(a), Some(b)) = (driver, driven) {
            if a == i {
                l.ratio *= now / was;
            } else if b == i {
                l.ratio *= was / now;
            }
        }
    }
    if let Some((set, mut args)) = args.filter(|a| a.1.get("shafts").is_none() && a.1.is_object() && count <= 3) {
        let end = if i == 0 { "driver" } else { "driven" };
        let name = format!("{end}_{}", if matches!(kind, Kind::Round(_)) { "diameter" } else { "teeth" });
        args[name] = if matches!(kind, Kind::Round(_)) { json!(size) } else { json!(size as u64) };
        args["center_distance"] = json!(laid.distance);
        keep_recipe(doc, set, &args);
        if let Some(m) = doc.part_mut(w.part).and_then(|p| p.made.as_mut()) {
            m.was = measure(&fresh.solid);
        }
    }
    Ok(())
}

/// All parts of a set are made anew from these inputs from now on.
fn keep_recipe(doc: &mut Document, set: Id, fresh: &Value) {
    for m in doc.parts.iter_mut().filter_map(|p| p.made.as_mut()) {
        if let How::Piece { set: s, args, .. } = &mut m.how {
            if *s == set {
                *args = fresh.clone();
            }
        }
    }
}

/// Move one of two wheels, with its shaft, until the belt fits exactly.
/// Returns how far it went, mm.
pub fn fit_distance(doc: &mut Document, belt: Id, wheel: usize) -> std::result::Result<f64, Why> {
    let gone = || Why::Failed("this belt does not know its wheels".into());
    let part = doc.part(belt).ok_or_else(gone)?;
    let on = part.belt.clone().ok_or_else(gone)?;
    let laid = lay(doc, part).ok_or_else(gone)??;
    if on.wheels.len() != 2 {
        return Err(Why::Failed("only a belt on two wheels can be fitted this way; with more, move the idler".into()));
    }
    let kind = laid.strand.kind().map_err(|e| Why::Failed(e.to_string()))?;
    let Some(step) = drives::step_of(kind) else { return Ok(0.0) };
    let least = laid.strand.wheels[0][4] + laid.strand.wheels[1][4] + 1.0;
    let mut length = laid.strand.length;
    let right = loop {
        match drives::distance_for(kind, on.wheels[0].size, on.wheels[1].size, length) {
            Ok(c) if c >= least => break c,
            _ if length > laid.way + 50.0 * step => return Err(Why::Failed("no belt suits these two wheels here".into())),
            _ => length += step,
        }
    };
    let way = laid.place.transform_vector3(DVec3::X) * (right - laid.distance) * if wheel == 0 { -1.0 } else { 1.0 };
    let id = on.wheels[wheel.min(1)].part;
    // A wheel on a shaft takes its shaft along.
    let own = doc.joint_of(id).is_some();
    let root = doc.part(id).and_then(|p| p.parent).filter(|up| !own && doc.joint_of(*up).is_some()).unwrap_or(id);
    shift(doc, root, way);
    refit(doc, belt);
    Ok(right - laid.distance)
}

/// Let a belt or the seats of a bought part go along, or stay. Returns how
/// many things that was.
pub fn set_loose(doc: &mut Document, id: Id, loose: bool) -> usize {
    let mut n = 0;
    for p in &mut doc.parts {
        if let Some(b) = p.belt.as_mut().filter(|_| p.id == id) {
            b.loose = loose;
            n += 1;
        }
        if let Some(How::Cuts { cuts, .. }) = p.made.as_mut().map(|m| &mut m.how) {
            for cut in cuts {
                if let CutShape::Seat { from: Some(of), loose: l, .. } = &mut cut.shape {
                    if *of == id {
                        *l = loose;
                        n += 1;
                    }
                }
            }
        }
    }
    n
}

/// Copies go along with the copies of what the originals went along with.
/// What was not copied with them is forgotten.
pub fn copied(part: &mut Part, twin: impl Fn(Id) -> Option<Id>) {
    crate::outlines::copied(part, &twin);
    if let Some(b) = &mut part.belt {
        b.printed = b.printed.and_then(&twin);
        let wheels: Option<Vec<OnWheel>> = b.wheels.iter().map(|w| twin(w.part).map(|part| OnWheel { part, ..w.clone() })).collect();
        match wheels {
            Some(w) => b.wheels = w,
            None => part.belt = None,
        }
    }
    if let Some(How::Cuts { cuts, .. }) = part.made.as_mut().map(|m| &mut m.how) {
        for cut in cuts {
            if let CutShape::Seat { from, .. } = &mut cut.shape {
                *from = from.and_then(&twin);
            }
        }
    }
}
