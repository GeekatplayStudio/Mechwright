//! Laying a train out again between two gears that stay.
//!
//! The first gear drives and the last is driven: both keep their place,
//! their direction, their teeth, and how fast and which way the last turns
//! for a turn of the first. Only the gears between them are given other
//! teeth and other places.
//!
//! The shafts between stand on a zigzag: every second step leans one way and
//! the others lean back, which closes for any step lengths whose two sums
//! and the distance make a triangle. Idlers do not change the rate, only
//! the direction, so their number is chosen by the direction and their size
//! by the distance. A rate other than that of the two end gears needs two
//! gears on one shaft, which is possible when the end gears stand on
//! different levels.
//!
//! Each layout is then handed to the matching of gears, which sets teeth
//! into gaps and makes joints and links, and is kept only when the report
//! shows the driven gear unmoved with the rate and direction asked for.

use std::collections::HashMap;

use glam::DVec3;
use serde::Serialize;

use super::{Gear, MatchOptions, MatchReport, mover, paired, put};
use crate::gears::{GearKind, GearSpec};
use crate::scene::{Document, Id, JointKind};
use crate::shape::Shape;
use crate::{KernelError, Result};

/// Teeth an idler may get.
const FEWEST: u32 = 12;
const MOST: u32 = 120;
/// Layouts handed to the matching before giving up.
const TRIES: usize = 24;
/// The driven gear may be told to move this far by rounding alone.
const STILL_MM: f64 = 0.01;

#[derive(Clone, Copy, Debug, Default)]
pub struct TrainOptions {
    /// Turns of the driven gear for one turn of the driver. Default: as the
    /// links say now, or else as the teeth of the two say.
    pub ratio: Option<f64>,
    /// Whether the driven gear turns the same way as the driver. Default: as
    /// now, or else whichever needs fewer gears.
    pub same_direction: Option<bool>,
    /// Use every gear given, where the direction allows it. Default: as few
    /// as do the work; the others are left where they are.
    pub keep_all: bool,
}

/// What was done between the two gears.
#[derive(Clone, Debug, Serialize)]
pub struct TrainPlan {
    /// The gears that now carry the motion, driver first.
    pub order: Vec<Id>,
    /// Gears between that are no longer needed. They stay where they were,
    /// without their links.
    pub spare: Vec<Id>,
    /// Turns of the driven gear for one turn of the driver.
    pub ratio: f64,
    pub same_direction: bool,
    /// How far the shafts between lean off the straight line, degrees.
    pub bend_deg: f64,
    /// Layouts that were looked at, and those that were tried in full.
    pub considered: usize,
    pub tried: usize,
    pub report: MatchReport,
}

/// One shaft between the two ends: one gear, or two that turn together.
#[derive(Clone, Debug)]
struct Layout {
    /// Teeth of the idlers on the driver's side and on the driven side.
    idler: (u32, u32),
    /// How many idlers stand before and after the shaft with two gears, or
    /// all of them in `before` when there is no such shaft.
    before: usize,
    after: usize,
    /// Teeth of the two gears on one shaft.
    pair: Option<(u32, u32)>,
    /// Distance from each shaft to the next.
    steps: Vec<f64>,
    /// The angles of the zigzag at the two ends, radians.
    lean: (f64, f64),
    cost: f64,
}

impl Layout {
    fn gears(&self) -> usize {
        self.before + self.after + if self.pair.is_some() { 2 } else { 0 }
    }
}

fn bad<T>(s: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(s.into()))
}

fn plain(g: &Gear) -> bool {
    matches!(g.spec.kind, GearKind::Spur | GearKind::Helical { .. } | GearKind::Herringbone { .. })
}

/// The teeth of a gear `steps` meshes away from `end` in a row of gears.
fn mate(end: &GearSpec, teeth: u32, steps: usize) -> GearSpec {
    let turn = if steps % 2 == 1 { -1.0 } else { 1.0 };
    let kind = match end.kind {
        GearKind::Helical { helix_deg } => GearKind::Helical { helix_deg: helix_deg * turn },
        GearKind::Herringbone { helix_deg } => GearKind::Herringbone { helix_deg: helix_deg * turn },
        _ => GearKind::Spur,
    };
    GearSpec { kind, teeth, shift: None, hub: None, slant_deg: 0.0, left_hand: false, axes_deg: 90.0, ..end.clone() }
}

/// Distances between shafts, remembered: the same pairs come up many times.
struct Reach<'a> {
    ends: [&'a Gear; 2],
    known: HashMap<(usize, u32, u32), Option<f64>>,
}

impl Reach<'_> {
    /// Between gears of `a` and `b` teeth cut like end `side`; 0 teeth
    /// stands for the end gear itself.
    fn of(&mut self, side: usize, a: u32, b: u32) -> Option<f64> {
        let end = self.ends[side];
        *self.known.entry((side, a, b)).or_insert_with(|| {
            let gear = |teeth: u32, steps: usize| if teeth == 0 { end.clone() } else { Gear { spec: mate(&end.spec, teeth, steps), ..end.clone() } };
            let (d, g) = (gear(a, 0), gear(b, 1));
            paired(&d, &g).ok().map(|m| m.center_distance)
        })
    }
}

/// The two angles of a zigzag whose odd and even steps add up to `a` and
/// `b`, over the distance `d`.
fn zigzag(a: f64, b: f64, d: f64) -> Option<(f64, f64)> {
    if b < 1e-9 {
        return ((a - d).abs() < 1e-6).then_some((0.0, 0.0));
    }
    if a + b < d - 1e-9 || (a - b).abs() > d + 1e-9 {
        return None;
    }
    let at = |near: f64, far: f64| ((near * near + d * d - far * far) / (2.0 * near * d)).clamp(-1.0, 1.0).acos();
    Some((at(a, b), at(b, a)))
}

/// Where the shafts stand in the plane across the axes: along the line from
/// the driver to the driven gear, and to the side of it.
fn places(steps: &[f64], lean: (f64, f64), side: f64) -> Vec<(f64, f64)> {
    let mut at = (0.0, 0.0);
    let mut out = vec![at];
    for (i, step) in steps.iter().enumerate() {
        let angle = if i % 2 == 0 { lean.0 } else { -lean.1 } * side;
        at = (at.0 + step * angle.cos(), at.1 + step * angle.sin());
        out.push(at);
    }
    out
}

impl Document {
    /// Lay out the gears between `input` and `output` again. Fails, changing
    /// nothing, when no layout keeps the two as they are.
    pub fn plan_train(&mut self, input: Id, output: Id, between: &[Id], options: &TrainOptions) -> Result<TrainPlan> {
        let (Some(first), Some(last)) = (Gear::of(self, input), Gear::of(self, output)) else {
            return bad("the first and the last part must be gears: the one that drives and the one that is driven");
        };
        if input == output {
            return bad("the gear that drives and the gear that is driven must be two gears");
        }
        if !plain(&first) || !plain(&last) {
            return bad("a train is laid out between spur, helical or herringbone gears; for a worm, a bevel gear, a ring or a rack use match_gears");
        }
        let axis = first.axis();
        if axis.dot(last.axis()).abs() < 1.0 - 1e-6 {
            return bad("the two gears must stand on parallel shafts; shafts at an angle need a bevel, worm or crossed pair, which match_gears makes");
        }
        let mut free: Vec<Id> = Vec::new();
        for id in between {
            let usable = *id != input && *id != output && !free.contains(id) && Gear::of(self, *id).is_some() && self.part(*id).is_some_and(|p| !p.locked);
            if usable {
                free.push(*id);
            }
        }

        // The rate and direction there are now, when the two are linked.
        let now = self.rate_between(&first, &last);
        let by_teeth = f64::from(first.spec.teeth) / f64::from(last.spec.teeth);
        let ratio = options.ratio.or(now.map(|n| n.0)).unwrap_or(by_teeth);
        if !(ratio.is_finite() && (0.001..=1000.0).contains(&ratio)) {
            return bad("the ratio must be between 0.001 and 1000");
        }
        let same = options.same_direction.or(now.map(|n| n.1));

        let line = last.middle() - first.middle();
        let level = line.dot(axis);
        let flat = line - axis * level;
        let far = flat.length();
        if far < 1e-6 {
            return bad("the two gears stand on one shaft: there is no room for gears between them");
        }
        let (along, across) = (flat / far, axis.cross(flat / far));
        // Faces that pass each other: gears on one level cannot share a shaft
        // with gears on the other without a gear standing in both.
        let apart = level.abs() >= (first.spec.face() + last.spec.face()) / 2.0 - 1e-6;

        let mut reach = Reach { ends: [&first, &last], known: HashMap::new() };
        let mut found: Vec<Layout> = Vec::new();
        let mut considered = 0usize;
        let odd = |meshes: usize| meshes % 2 == 1;
        // Leaning teeth fix the number of meshes: each mesh turns the lean
        // over, and the two ends lean as they are.
        let hands = match (first.spec.kind, last.spec.kind) {
            (GearKind::Helical { helix_deg: a }, GearKind::Helical { helix_deg: b }) if a != 0.0 && b != 0.0 => Some((a > 0.0) != (b > 0.0)),
            // The arrows of herringbone teeth point the other way on a gear
            // that stands upside down.
            (GearKind::Herringbone { helix_deg: a }, GearKind::Herringbone { helix_deg: b }) if a != 0.0 && b != 0.0 => Some(((a > 0.0) != (b > 0.0)) != (axis.dot(last.axis()) < 0.0)),
            _ => None,
        };
        if let (Some(opposite), Some(s)) = (hands, same) {
            if opposite == s {
                return bad(if s {
                    "the teeth of these two gears lean opposite ways, so they can only turn against each other: an even number of gears fits between them. Give the driven gear the other hand to turn it the same way"
                } else {
                    "the teeth of these two gears lean the same way, so they can only turn the same way: an odd number of gears fits between them. Give the driven gear the other hand to turn it the other way"
                });
            }
        }
        let suits = |meshes: usize| same.is_none_or(|s| s != odd(meshes)) && hands.is_none_or(|opposite| opposite == odd(meshes));
        let mut keep = |mut l: Layout, has: &[u32]| {
            let (a, b): (f64, f64) = (l.steps.iter().step_by(2).sum(), l.steps.iter().skip(1).step_by(2).sum());
            let Some(lean) = zigzag(a, b, far) else { return };
            l.lean = lean;
            // Fewer gears first, then teeth that are there already, then the
            // straighter line.
            let n = l.gears();
            let teeth: Vec<u32> = (0..l.before).map(|_| l.idler.0).chain(l.pair.into_iter().flat_map(|p| [p.0, p.1])).chain((0..l.after).map(|_| l.idler.1)).collect();
            let changed: f64 = teeth.iter().zip(has).map(|(t, h)| if t == h { 0.0 } else { 4.0 + (f64::from(*t) - f64::from(*h)).abs() * 0.05 }).sum();
            let weight = if options.keep_all { -200.0 } else { 100.0 };
            l.cost = n as f64 * weight + changed + (lean.0 + lean.1).to_degrees() * 0.08;
            found.push(l);
        };
        let has: Vec<u32> = free.iter().filter_map(|id| Gear::of(self, *id)).map(|g| g.spec.teeth).collect();

        // Idlers only: the rate is that of the two end gears.
        let alike = (ratio - by_teeth).abs() <= 1e-9 * by_teeth && (first.spec.transverse_module() - last.spec.transverse_module()).abs() < 1e-9;
        if alike && !apart {
            for n in 0..=free.len().min(8) {
                if !suits(n + 1) {
                    continue;
                }
                if n == 0 {
                    considered += 1;
                    if let Ok(d) = paired(&first, &last).map(|m| m.center_distance) {
                        keep(Layout { idler: (0, 0), before: 0, after: 0, pair: None, steps: vec![d], lean: (0.0, 0.0), cost: 0.0 }, &has);
                    }
                    continue;
                }
                for z in FEWEST..=MOST {
                    considered += 1;
                    let (Some(a), Some(b)) = (reach.of(0, 0, z), reach.of(1, 0, z)) else { continue };
                    let Some(c) = (if n > 1 { reach.of(0, z, z) } else { Some(0.0) }) else { continue };
                    let mut steps = vec![a];
                    steps.extend(std::iter::repeat_n(c, n - 1));
                    steps.push(b);
                    keep(Layout { idler: (z, z), before: n, after: 0, pair: None, steps, lean: (0.0, 0.0), cost: 0.0 }, &has);
                }
            }
        }
        // Two gears on one shaft, with up to one idler on each side.
        if apart && free.len() >= 2 {
            let (zi, zo) = (f64::from(first.spec.teeth), f64::from(last.spec.teeth));
            for (before, after) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                if before + after + 2 > free.len() || !suits(before + after + 2) {
                    continue;
                }
                for za in FEWEST..=MOST {
                    let want = ratio * f64::from(za) * zo / zi;
                    let zb = want.round();
                    if (want - zb).abs() > 1e-9 * want.max(1.0) || !(f64::from(FEWEST)..=f64::from(MOST)).contains(&zb) {
                        continue;
                    }
                    let zb = zb as u32;
                    let firsts: Vec<u32> = if before == 0 { vec![0] } else { (FEWEST..=60).collect() };
                    let lasts: Vec<u32> = if after == 0 { vec![0] } else { (FEWEST..=60).collect() };
                    for z1 in &firsts {
                        // Up to the shaft with two gears, on the driver's level.
                        let mut head = Vec::new();
                        if *z1 > 0 {
                            let (Some(a), Some(b)) = (reach.of(0, 0, *z1), reach.of(0, *z1, za)) else { continue };
                            head.extend([a, b]);
                        } else {
                            let Some(a) = reach.of(0, 0, za) else { continue };
                            head.push(a);
                        }
                        for z2 in &lasts {
                            considered += 1;
                            let mut steps = head.clone();
                            if *z2 > 0 {
                                let (Some(a), Some(b)) = (reach.of(1, *z2, zb), reach.of(1, 0, *z2)) else { continue };
                                steps.extend([a, b]);
                            } else {
                                let Some(a) = reach.of(1, 0, zb) else { continue };
                                steps.push(a);
                            }
                            keep(Layout { idler: (*z1, *z2), before, after, pair: Some((za, zb)), steps, lean: (0.0, 0.0), cost: 0.0 }, &has);
                        }
                    }
                }
            }
        }
        if found.is_empty() {
            return bad(self.why_no_train(&first, &last, free.len(), ratio, by_teeth, same, apart, alike, far));
        }
        found.sort_by(|a, b| a.cost.total_cmp(&b.cost));

        // The side the gears between stand on now is tried first.
        let lies: f64 = free.iter().filter_map(|id| Gear::of(self, *id)).map(|g| (g.middle() - first.middle()).dot(across)).sum();
        let sides = if lies < 0.0 { [-1.0, 1.0] } else { [1.0, -1.0] };
        let mut tried = 0;
        // Where each gear between stands now, seen from the driver: along,
        // across, level, half its width and its outer radius.
        let stands: Vec<(f64, f64, f64, f64, f64)> = free
            .iter()
            .filter_map(|id| Gear::of(self, *id))
            .map(|g| {
                let v = g.middle() - first.middle();
                (v.dot(along), v.dot(across), v.dot(axis), g.spec.face() / 2.0, g.spec.outer_radius())
            })
            .collect();
        // First with the gears that are left out kept clear of; if they
        // leave no room, without minding them.
        for heed in [true, false] {
            for layout in found.iter() {
                for side in sides {
                    if tried >= if heed { TRIES } else { 2 * TRIES } {
                        break;
                    }
                    let others = if heed { stands.get(layout.gears()..).unwrap_or(&[]) } else { &[] };
                    if !heed && others.is_empty() && stands.len() <= layout.gears() {
                        continue;
                    }
                    let Some(shafts) = self.clear(layout, side, &first, &last, level, others) else { continue };
                    tried += 1;
                    let mut doc = self.clone();
                    let Some(order) = doc.lay(layout, &shafts, &first, &last, &free, (axis, along, across)) else { continue };
                    let spare: Vec<Id> = free.iter().copied().filter(|id| !order.contains(id)).collect();
                    doc.unlink(&spare);
                    let Ok(report) = doc.match_gears(&order, &MatchOptions::default()) else { continue };
                    let Some(end) = report.gears.last().filter(|g| g.id == output && g.status == "matched") else { continue };
                    let turns_same = end.turns == "same";
                    let kept = report.gears.iter().skip(1).all(|g| g.status == "matched")
                        && report.trouble.is_empty()
                        && end.moved_mm < STILL_MM
                        && end.turned_deg < 0.01
                        && Gear::of(&doc, output).is_some_and(|g| g.spec == last.spec)
                        && Gear::of(&doc, input).is_some_and(|g| g.spec == first.spec && (g.middle() - first.middle()).length() < 1e-9)
                        && (end.ratio_to_main - ratio).abs() <= 1e-9 * ratio.max(1.0)
                        && same.is_none_or(|s| s == turns_same);
                    if !kept {
                        continue;
                    }
                    *self = doc;
                    return Ok(TrainPlan { order, spare, ratio: end.ratio_to_main, same_direction: turns_same, bend_deg: (layout.lean.0 + layout.lean.1).to_degrees(), considered, tried, report });
                }
            }
        }
        bad("no layout was found in which the gears between clear each other and the driven gear stays as it is: give the two gears more room, or more gears between them")
    }

    /// Turns of `last` for a turn of `first` as the links say now, and
    /// whether the two turn the same way.
    fn rate_between(&self, first: &Gear, last: &Gear) -> Option<(f64, bool)> {
        let (a, b) = (mover(self, first)?.1, mover(self, last)?.1);
        let axis = |joint: Id| self.joints.iter().find(|j| j.id == joint).and_then(|j| self.part(j.part).map(|p| super::above(self, p.id).transform_vector3(DVec3::from_array(j.axis)).normalize_or(DVec3::Z)));
        // Up from the driven joint to the one that drives it.
        let up = |from: Id, to: Id| {
            let (mut at, mut rate) = (from, 1.0);
            for _ in 0..=self.links.len() {
                if at == to {
                    return Some(rate);
                }
                let link = self.links.iter().find(|l| l.driven == at && l.swing == 0.0 && l.curve.is_empty())?;
                rate *= link.ratio;
                at = link.driver;
            }
            None
        };
        let rate = up(b, a).or_else(|| up(a, b).filter(|r| r.abs() > 1e-12).map(|r| 1.0 / r))?;
        if !(rate.is_finite() && rate.abs() > 1e-12) {
            return None;
        }
        Some((rate.abs(), rate * axis(a)?.dot(axis(b)?) > 0.0))
    }

    /// The shafts of a layout, when no two gears that do not run together
    /// reach into each other.
    fn clear(&self, layout: &Layout, side: f64, first: &Gear, last: &Gear, level: f64, others: &[(f64, f64, f64, f64, f64)]) -> Option<Vec<(f64, f64)>> {
        let shafts = places(&layout.steps, layout.lean, side);
        let end = shafts.last()?;
        let far: f64 = (last.middle() - first.middle()).length_squared() - level * level;
        if (end.0 - far.max(0.0).sqrt()).abs() > 1e-6 || end.1.abs() > 1e-6 {
            return None;
        }
        // Each gear: its shaft, its level along the axis, half its width and
        // its outer radius.
        let mut gears: Vec<(usize, f64, f64, f64)> = vec![(0, 0.0, first.spec.face() / 2.0, first.spec.outer_radius())];
        let room = |spec: &GearSpec, teeth: u32, steps: usize| {
            let s = mate(spec, teeth, steps);
            (s.face() / 2.0, s.outer_radius())
        };
        let n = shafts.len() - 1;
        let split = layout.pair.is_some();
        for i in 1..n {
            let ramp = if split { 0.0 } else { level * i as f64 / n as f64 };
            if split && i == layout.before + 1 {
                let (a, b) = layout.pair?;
                let (ra, rb) = (room(&first.spec, a, i), room(&last.spec, b, n - i));
                gears.push((i, 0.0, ra.0, ra.1));
                gears.push((i, level, rb.0, rb.1));
            } else if split && i > layout.before + 1 {
                let r = room(&last.spec, layout.idler.1, n - i);
                gears.push((i, level, r.0, r.1));
            } else {
                let r = room(&first.spec, layout.idler.0, i);
                gears.push((i, ramp, r.0, r.1));
            }
        }
        gears.push((n, level, last.spec.face() / 2.0, last.spec.outer_radius()));
        let gap = 0.25 * first.spec.module.max(last.spec.module);
        for (i, a) in gears.iter().enumerate() {
            for b in &gears[i + 1..] {
                let (pa, pb) = (shafts[a.0], shafts[b.0]);
                let between = ((pa.0 - pb.0).powi(2) + (pa.1 - pb.1).powi(2)).sqrt();
                let level_with = (a.1 - b.1).abs() < a.2 + b.2 - 1e-6;
                // Neighbours on one level run together; others must pass.
                let run = b.0 == a.0 + 1 && level_with;
                if b.0 != a.0 && !run && level_with && between < a.3 + b.3 + gap {
                    return None;
                }
            }
        }
        // Gears that are left out stand where they stood: not in their way.
        for o in others {
            for g in &gears[1..gears.len() - 1] {
                let at = shafts[g.0];
                if (o.2 - g.1).abs() < o.3 + g.2 - 1e-6 && ((o.0 - at.0).powi(2) + (o.1 - at.1).powi(2)).sqrt() < o.4 + g.3 + gap {
                    return None;
                }
            }
        }
        Some(shafts)
    }

    /// Give the gears between their teeth and places. Returns the order in
    /// which they are matched.
    fn lay(&mut self, layout: &Layout, shafts: &[(f64, f64)], first: &Gear, last: &Gear, free: &[Id], frame: (DVec3, DVec3, DVec3)) -> Option<Vec<Id>> {
        let (axis, along, across) = frame;
        let level = (last.middle() - first.middle()).dot(axis);
        let n = shafts.len() - 1;
        let mut parts = free.iter().copied();
        let mut order = vec![first.id];
        let mut set = |doc: &mut Document, shaft: usize, spec: GearSpec, up: f64| -> Option<Id> {
            let id = parts.next()?;
            let mut g = Gear::of(doc, id)?;
            // Its own hole, hub and width stay: only the teeth are new.
            g.spec = GearSpec { kind: spec.kind, teeth: spec.teeth, module: spec.module, pressure_angle_deg: spec.pressure_angle_deg, backlash: spec.backlash, shift: None, slant_deg: 0.0, left_hand: false, axes_deg: 90.0, ..g.spec };
            if g.spec.check_hole().is_err() {
                g.spec.bore = spec.bore.min(g.spec.bore);
                g.spec.hub = None;
            }
            g.align(axis);
            let at = shafts[shaft];
            g.put_middle(first.middle() + along * at.0 + across * at.1 + axis * up);
            doc.part_mut(id)?.shape = Shape::Gear(g.spec.clone());
            if let Some(p) = doc.part_mut(id) {
                p.parent = None;
            }
            put(doc, id, g.at, JointKind::Hinge, g.axis(), g.base())?;
            Some(id)
        };
        let split = layout.pair.is_some();
        for i in 1..n {
            if split && i == layout.before + 1 {
                let (a, b) = layout.pair?;
                order.push(set(self, i, mate(&first.spec, a, i), 0.0)?);
                order.push(set(self, i, mate(&last.spec, b, n - i), level)?);
            } else if split && i > layout.before + 1 {
                order.push(set(self, i, mate(&last.spec, layout.idler.1, n - i), level)?);
            } else {
                let ramp = if split { 0.0 } else { level * i as f64 / n as f64 };
                order.push(set(self, i, mate(&first.spec, layout.idler.0, i), ramp)?);
            }
        }
        order.push(last.id);
        Some(order)
    }

    /// Gears that are left out no longer drive or follow anything.
    fn unlink(&mut self, spare: &[Id]) {
        let joints: Vec<Id> = spare.iter().filter_map(|id| Gear::of(self, *id)).filter_map(|g| mover(self, &g)).map(|m| m.1).collect();
        self.links.retain(|l| !joints.contains(&l.driver) && !joints.contains(&l.driven));
    }

    /// Why nothing can be laid out, in words that say what to change.
    #[allow(clippy::too_many_arguments)]
    fn why_no_train(&self, first: &Gear, last: &Gear, free: usize, ratio: f64, by_teeth: f64, same: Option<bool>, apart: bool, alike: bool, far: f64) -> String {
        let touch = first.spec.outer_radius() + last.spec.outer_radius();
        if !alike && !apart {
            return format!(
                "the teeth of the two gears give a ratio of {:.4}, and {:.4} is asked for. Gears between cannot change that unless two of them share a shaft, and for that the driven gear must stand a gear's width higher or lower than the driver. Change the teeth of one of the two, or move one along its shaft",
                by_teeth, ratio
            );
        }
        if apart && free < 2 {
            return "the two gears stand on different levels: two gears on one shaft are needed between them, so give at least two gears".into();
        }
        if !apart && far < touch && same != Some(false) {
            return format!("the two gears reach into each other: their shafts are {:.2} mm apart and need more than {:.2} mm for a gear between them", far, touch);
        }
        match same {
            Some(true) if free == 0 => "to turn the same way the two gears need a gear between them: give one".into(),
            Some(true) => "to turn the same way an odd number of gears between is needed, and none of the sizes possible fits this distance: give one gear more, or move the two".into(),
            Some(false) => "to turn against each other the two gears must touch, or have an even number of gears between them: give two, or move the two".into(),
            None => "no gears of 12 to 120 teeth bridge this distance: give more gears, or move the two nearer".into(),
        }
    }
}

