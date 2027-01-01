//! What a motor does to a train of gears: speed, torque and the load on the
//! teeth of every gear.
//!
//! The strength of a tooth is that of a short beam (the Lewis formula),
//! with the thickness of the tooth as it is really cut. It is a quick
//! estimate and leans to the safe side: one pair of teeth carries all, at
//! its tips, and where the load splits every branch is worked out as if it
//! carried the whole. Wear, heat and creep are not in it.

use std::f64::consts::PI;

use serde::Serialize;

use crate::gear_train::{Situation, running};
use crate::gears::{GearKind, GearSpec};
use crate::materials::{self, Material};
use crate::mesh::BoolOp;
use crate::scene::{Document, Id, to_transform};
use crate::shape::Shape;
use crate::{KernelError, Result, positive};

/// Part of the power that goes on in each kind of mesh. Rule-of-thumb
/// values for printed plastic running dry; metal in oil does better.
pub const OUTSIDE: f64 = 0.96;
const INSIDE: f64 = 0.97;
const BEVEL: f64 = 0.95;
/// Crossed teeth slide along each other as they turn.
const CROSSED: f64 = 0.7;
const RACK: f64 = 0.95;
/// Friction of plastic on plastic, dry, for worms.
const FRICTION: f64 = 0.2;

/// What the answer rests on, for the reports.
pub const ASSUMPTIONS: [&str; 7] = [
    "Teeth are calculated as short beams (Lewis) with one pair carrying the whole load at its tips. Rounded corners at the foot are not counted.",
    "Strength is the short-time tensile strength of the material at room temperature. For gears that run for hours, get warm or take knocks aim for a safety of 4 or more.",
    "Gears are printed lying flat and solid, so that the teeth bend along the layers. A worm bends across its layers and gets less.",
    "Where the load splits between several gears, each is calculated as if it carried all of it.",
    "Losses: 4 % in each pair of spur or helical gears, 3 % in a ring, 5 % in bevel gears and racks, and for worms the friction of dry plastic (0.2). Bearings are not counted.",
    "Hammering of the teeth is added with speed (Barth). Wear and heat are not calculated.",
    "The motor gives its full torque at this speed. Many motors do not.",
];

pub fn verdict(safety: f64) -> &'static str {
    match safety {
        s if s < 1.0 => "The weakest teeth break.",
        s if s < 2.0 => "The weakest teeth hold for now, with little in reserve.",
        s if s < 4.0 => "The teeth hold for occasional use. For long running aim for 4 or more.",
        _ => "The teeth hold with a good reserve.",
    }
}

#[derive(Clone, Debug)]
pub struct Drive {
    /// The gear on the motor's shaft.
    pub gear: Id,
    /// Turns per minute; for a rack that drives, mm per second.
    pub speed: f64,
    /// N·mm; for a rack that drives, its push in N.
    pub torque: f64,
    /// Material of the gears that have none of their own.
    pub material: String,
}

/// One gear of the train under load.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Load {
    /// The part, which can hold several gears.
    pub id: Id,
    pub name: String,
    pub teeth: u32,
    /// Its part has other gears too.
    pub one_of_several: bool,
    /// It has holes or spokes, whose strength is not worked out.
    pub open_body: bool,
    pub driver: Option<Id>,
    pub situation: Option<Situation>,
    /// Turns per minute, without a sign; for a rack mm per second.
    pub speed: f64,
    /// N·mm; for a rack the force along it, N.
    pub torque: f64,
    /// Largest force between its teeth and those of a neighbour, along the
    /// pitch line, N. Zero for a gear that only shares a shaft.
    pub tooth_force: f64,
    pub material: String,
    /// Bending stress at the foot of a tooth, MPa.
    pub stress: f64,
    /// What the material takes, MPa.
    pub strength: f64,
    /// `strength` over `stress`; none without a load.
    pub safety: Option<f64>,
    /// Part of the power that reached it from its driver.
    pub efficiency: f64,
    /// A worm that its wheel cannot turn back.
    pub self_locking: bool,
}

/// Form factor of a tooth: its foot as a beam loaded at the tip. With `s`
/// the thickness and `y` the depth below the point where the line of the
/// force meets the middle of the tooth, stress = force / (width x module x Y)
/// with Y = s² / (6 y module), at the place where that is least.
fn form(points: impl Iterator<Item = (f64, f64)>, module: f64) -> f64 {
    points.filter(|(y, s)| *y > 1e-6 && *s > 0.0).map(|(y, s)| s * s / (6.0 * y * module)).fold(f64::INFINITY, f64::min)
}

/// A straight rack tooth, which is also what the thread of a worm and the
/// teeth of very large gears look like.
fn rack_form(alpha: f64) -> f64 {
    let tip = PI / 4.0 - alpha.tan();
    let start = tip * alpha.tan();
    form((0..=20).map(|i| 2.25 * f64::from(i) / 20.0).map(|d| (d - start, 2.0 * (tip + d * alpha.tan()))), 1.0)
}

/// Form factor of a gear's own teeth.
pub fn form_factor(spec: &GearSpec) -> f64 {
    let alpha = spec.pressure_angle_deg.to_radians();
    let teeth = match spec.kind {
        // Across its width a crown gear's tooth is cut like that of a rack.
        GearKind::Rack | GearKind::Worm { .. } | GearKind::Crown { .. } => return rack_form(alpha),
        // The leaning tooth of a gear is that of a larger straight one.
        GearKind::Helical { helix_deg } | GearKind::Herringbone { helix_deg } => f64::from(spec.teeth) / helix_deg.to_radians().cos().powi(3),
        GearKind::Bevel { .. } => f64::from(spec.teeth) / spec.bevel().map_or(1.0, |b| b.delta.cos()),
        _ => f64::from(spec.teeth),
    };
    let straight = match spec.kind {
        GearKind::Ring { .. } => spec.clone(),
        GearKind::Bevel { .. } | GearKind::WormWheel { .. } => GearSpec { kind: GearKind::Spur, teeth: teeth.round() as u32, shift: Some(0.0), ..spec.clone() },
        _ => GearSpec { kind: GearKind::Spur, teeth: teeth.round() as u32, shift: Some(spec.profile_shift()), ..spec.clone() },
    };
    let Some(t) = straight.tooth() else { return rack_form(alpha) };
    let ring = matches!(spec.kind, GearKind::Ring { .. });
    let step = PI / t.teeth;
    let half = |rho: f64| if ring { step - t.half_at(rho) } else { t.half_at(rho).min(step) };
    // The force stands square on the flank at the tip.
    let lean = (t.base / t.tip).clamp(-1.0, 1.0).acos() + if ring { half(t.tip) } else { -half(t.tip) };
    let start = t.base / lean.cos();
    let (from, to) = (t.tip, t.root);
    form((0..=40).map(|i| from + (to - from) * f64::from(i) / 40.0).map(|rho| ((start - rho) * if ring { -1.0 } else { 1.0 }, 2.0 * rho * half(rho).sin())), spec.module)
}

/// Radius at which the force between the teeth is counted.
fn working_radius(spec: &GearSpec) -> f64 {
    let r = spec.pitch_radius();
    match spec.kind {
        // The middle of the teeth, which get smaller towards the cone tip.
        GearKind::Bevel { .. } => spec.bevel().map_or(r, |b| r * (1.0 + b.shrink()) / 2.0),
        _ => r,
    }
}

/// Bending stress in the teeth under a force along the pitch line, MPa.
fn stress(spec: &GearSpec, force: f64, width: f64, speed_m_s: f64) -> f64 {
    let module = match spec.kind {
        GearKind::Bevel { .. } => spec.module * working_radius(spec) / spec.pitch_radius(),
        _ => spec.module,
    };
    // Teeth hit each other harder the faster they run (Barth).
    let dynamic = (6.1 + speed_m_s) / 6.1;
    force * dynamic / (width * module * form_factor(spec))
}

/// The larger stress in the teeth of two spur gears, MPa: torque on the
/// first in N·mm, and its turns per minute.
pub fn pair_stress(a: &GearSpec, b: &GearSpec, torque: f64, rpm: f64) -> f64 {
    let force = torque / working_radius(a).max(1e-9);
    let speed = rpm / 60.0 * 2.0 * PI * working_radius(a) / 1000.0;
    let wide = a.face().min(b.face());
    stress(a, force, wide, speed).max(stress(b, force, wide, speed))
}

/// What reaches the driven side of a worm, and whether it locks.
fn worm_efficiency(worm: &GearSpec, wheel_drives: bool) -> (f64, bool) {
    let lead = worm.lead_angle_deg().to_radians();
    // The friction acts on a flank that leans by the pressure angle.
    let rub = (FRICTION / worm.pressure_angle_deg.to_radians().cos()).atan();
    let locks = lead <= rub;
    if wheel_drives {
        (if locks { 0.0 } else { (lead - rub).tan() / lead.tan() }, locks)
    } else {
        (lead.tan() / (lead + rub).tan(), locks)
    }
}

fn gear(doc: &Document, id: Id) -> Option<(&GearSpec, &crate::scene::Part)> {
    let p = doc.part(id)?;
    if let Shape::Gear(g) = &p.shape { Some((g, p)) } else { None }
}

/// The gears in a shape that is one or is put together from some, with
/// their place in it. Those something was cut from after they were joined
/// still count.
fn inside(shape: &Shape, at: glam::DMat4, out: &mut Vec<(GearSpec, glam::DMat4)>) {
    match shape {
        Shape::Gear(g) => out.push((g.clone(), at)),
        Shape::Group { op, children } => {
            for c in children.iter().take(if *op == BoolOp::Add { usize::MAX } else { 1 }).filter(|c| !c.off) {
                inside(&c.shape, at * c.transform.matrix(), out);
            }
        }
        _ => {}
    }
}

/// A copy of the project in which every gear is a part of its own, and which
/// part each of the added ones was.
fn opened(doc: &Document) -> (Document, Vec<(Id, Id)>) {
    let mut copy = doc.clone();
    let mut from = Vec::new();
    for part in doc.parts.iter().filter(|p| matches!(p.shape, Shape::Group { .. })) {
        let mut gears = Vec::new();
        inside(&part.shape, part.transform.matrix(), &mut gears);
        for (i, (g, at)) in gears.into_iter().enumerate() {
            let place = to_transform(&at);
            let id = if i == 0 { part.id } else { copy.add(Shape::Gear(g.clone()), part.fill, place) };
            let Some(p) = copy.part_mut(id) else { continue };
            (p.shape, p.transform) = (Shape::Gear(g), place);
            if i > 0 {
                (p.name, p.material, p.parent) = (part.name.clone(), part.material.clone(), Some(part.id));
                from.push((id, part.id));
            }
        }
    }
    (copy, from)
}

/// Two joints whose gears run together.
pub(crate) struct Contact {
    pub joints: [Id; 2],
    /// Radius of each at the teeth, mm; none for a rack.
    pub radii: [Option<f64>; 2],
    /// Part of the power that gets through from the first to the second,
    /// and the other way.
    pub gains: [f64; 2],
}

/// Everything that is geared to the first of these joints with a gear on
/// it, found by where the gears are.
pub(crate) fn contacts(doc: &Document, among: &[Id]) -> Vec<Contact> {
    let (doc, _) = opened(doc);
    let of = |id: Id| crate::gear_train::Gear::of(&doc, id).and_then(|g| crate::gear_train::mover(&doc, &g)).map(|m| m.1);
    let Some(first) = doc.parts.iter().filter(|p| matches!(p.shape, Shape::Gear(_))).map(|p| p.id).find(|id| of(*id).is_some_and(|j| among.contains(&j))) else { return Vec::new() };
    let mut out = Vec::new();
    for r in running(&doc, first).0 {
        let (Some(ja), Some(jb), Some((a, _)), Some((b, _))) = (of(r.a), of(r.b), gear(&doc, r.a), gear(&doc, r.b)) else { continue };
        if ja == jb {
            continue;
        }
        let gains = match r.situation {
            Situation::Shaft => [1.0; 2],
            Situation::Outside => [OUTSIDE; 2],
            Situation::Inside => [INSIDE; 2],
            Situation::Bevel | Situation::Crown => [BEVEL; 2],
            Situation::Crossed => [CROSSED; 2],
            Situation::Rack => [RACK; 2],
            Situation::Worm => {
                let first = matches!(a.kind, GearKind::Worm { .. });
                let worm = if first { a } else { b };
                [worm_efficiency(worm, !first).0, worm_efficiency(worm, first).0]
            }
        };
        let radius = |g: &GearSpec| (g.kind != GearKind::Rack).then(|| working_radius(g));
        out.push(Contact { joints: [ja, jb], radii: [radius(a), radius(b)], gains });
    }
    out
}

/// Whether this gear turns another one.
pub fn drives(doc: &Document, id: Id) -> bool {
    let (doc, _) = opened(doc);
    running(&doc, id).0.iter().any(|r| r.a == id || r.b == id)
}

/// Speed, torque and tooth load of every gear that turns with this one.
pub fn loads(doc: &Document, drive: &Drive) -> Result<Vec<Load>> {
    survey(doc, drive).map(|s| s.0)
}

/// The same, with the parts that turn along but whose teeth, if they have
/// any, are not known: what goes through them is not worked out.
pub fn survey(doc: &Document, drive: &Drive) -> Result<(Vec<Load>, Vec<Id>)> {
    let (doc, from) = opened(doc);
    let doc = &doc;
    let bad = |s: &str| Err(KernelError::InvalidDimension(s.into()));
    let (speed, torque) = (positive("the speed", drive.speed)?, positive("the torque", drive.torque)?);
    materials::require(&drive.material)?;
    if gear(doc, drive.gear).is_none() { return bad("choose the gear on the motor's shaft"); }
    let (all, joints) = running(doc, drive.gear);
    if all.is_empty() {
        return bad("this gear does not drive another one. Match it with a gear first");
    }
    let material = |p: &crate::scene::Part| -> Result<&'static Material> { materials::require(p.material.as_deref().unwrap_or(&drive.material)) };
    let blank = |id: Id, speed: f64, torque: f64| -> Result<Load> {
        let (spec, part) = gear(doc, id).ok_or(KernelError::Empty)?;
        let m = material(part)?;
        // The thread of a worm is printed layer on layer, and bends across
        // them; the teeth of a gear printed flat bend along them.
        let along = if matches!(spec.kind, GearKind::Worm { .. }) { m.layer_adhesion_factor } else { 1.0 };
        Ok(Load { id, name: part.name.clone(), teeth: spec.teeth, one_of_several: from.iter().any(|f| f.0 == id || f.1 == id), open_body: spec.web != crate::shaft_bore::Web::Solid, driver: None, situation: None, speed, torque, tooth_force: 0.0, material: m.id.clone(), stress: 0.0, strength: m.tensile_strength_mpa * along, safety: None, efficiency: 1.0, self_locking: false })
    };

    let mut out = vec![blank(drive.gear, speed, torque)?];
    let mut at = 0;
    while at < out.len() {
        let (id, now, push) = (out[at].id, out[at].speed, out[at].torque);
        let Some((a, _)) = gear(doc, id) else { break };
        // Gears on the same shaft first: they turn as one.
        let near = all.iter().filter(|p| p.a == id || p.b == id);
        let (shaft, mesh): (Vec<_>, Vec<_>) = near.partition(|p| p.situation == Situation::Shaft);
        for p in shaft.into_iter().chain(mesh) {
            let (other, back) = if p.a == id { (p.b, false) } else { (p.a, true) };
            if out.iter().any(|l| l.id == other) {
                continue;
            }
            let Some((b, _)) = gear(doc, other) else { continue };
            let ratio = if back { 1.0 / p.ratio } else { p.ratio };
            let rack = |g: &GearSpec| g.kind == GearKind::Rack;
            // Links count in degrees and mm, speeds in turns a minute and
            // mm a second: one turn a minute is six degrees a second.
            let rate = ratio * if rack(b) { 6.0 } else if rack(a) { 1.0 / 6.0 } else { 1.0 };
            let (gain, locks) = match p.situation {
                Situation::Shaft => (1.0, false),
                Situation::Outside => (OUTSIDE, false),
                Situation::Inside => (INSIDE, false),
                Situation::Bevel | Situation::Crown => (BEVEL, false),
                Situation::Crossed => (CROSSED, false),
                Situation::Rack => (RACK, false),
                Situation::Worm => {
                    let wheel_drives = matches!(b.kind, GearKind::Worm { .. });
                    worm_efficiency(if wheel_drives { b } else { a }, wheel_drives)
                }
            };
            // The force where the teeth meet, from the slower side of a worm.
            let force = |g: &GearSpec, torque: f64| if rack(g) { torque } else { torque / working_radius(g).max(1e-9) };
            let mut load = blank(other, now * rate, 0.0)?;
            (load.driver, load.situation, load.efficiency, load.self_locking) = (Some(id), Some(p.situation), gain, locks);
            load.torque = match (rack(a), rack(b)) {
                (_, true) => force(a, push) * gain,
                (true, _) => push * working_radius(b) * gain,
                _ => push * gain / ratio,
            };
            if p.situation != Situation::Shaft {
                let push = match p.situation {
                    // On a worm it is the wheel that shows the force.
                    Situation::Worm => if matches!(a.kind, GearKind::Worm { .. }) { force(b, load.torque) } else { force(a, push) },
                    _ => force(a, push),
                };
                let sliding = |g: &GearSpec, speed: f64| if rack(g) { speed / 1000.0 } else { speed / 60.0 * 2.0 * PI * working_radius(g) / 1000.0 };
                let v = sliding(a, now).max(sliding(b, load.speed));
                let width = |g: &GearSpec| match g.kind {
                    GearKind::Worm { .. } => f64::INFINITY,
                    GearKind::Bevel { .. } => g.bevel().map_or(g.thickness, |b| b.face),
                    GearKind::Crown { .. } => g.crown().map_or(g.thickness, |c| c.outer - c.inner),
                    _ => g.face(),
                };
                let wide = width(a).min(width(b));
                for (i, g) in [(at, a), (usize::MAX, b)] {
                    let s = stress(g, push, wide, v);
                    let l = if i == usize::MAX { &mut load } else { &mut out[i] };
                    l.tooth_force = l.tooth_force.max(push);
                    if s > l.stress {
                        l.stress = s;
                        l.safety = Some(l.strength / s);
                    }
                }
            }
            out.push(load);
        }
        at += 1;
    }
    let unknown = joints.iter().filter(|(_, gears)| !gears.iter().any(|g| out.iter().any(|l| l.id == *g))).filter_map(|(j, _)| doc.joints.iter().find(|x| x.id == *j)).map(|j| j.part).collect();
    // Back to the parts they are in.
    let whole = |id: Id| from.iter().find(|f| f.0 == id).map_or(id, |f| f.1);
    for l in &mut out {
        (l.id, l.driver) = (whole(l.id), l.driver.map(whole));
    }
    Ok((out, unknown))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gear_train::MatchOptions;
    use crate::shape::{Fill, Transform};

    fn spur(teeth: u32) -> GearSpec {
        GearSpec { teeth, backlash: 0.0, shift: Some(0.0), ..Default::default() }
    }

    #[test]
    fn form_factors_are_those_of_the_textbook() {
        // Lewis factors for 20 degree full-depth teeth (Shigley, table 14-2).
        // The feet of small gears are cut straight in here, without the
        // round corner of a milled gear, so they come out weaker.
        for (teeth, book, least) in [(20, 0.322, 0.65), (30, 0.359, 0.7), (50, 0.409, 0.85), (100, 0.447, 0.95), (300, 0.472, 0.95)] {
            let y = form_factor(&spur(teeth));
            assert!(y / book < 1.05 && y / book > least, "{teeth}: {y} against {book}");
        }
        let rack = form_factor(&GearSpec { kind: GearKind::Rack, ..spur(20) });
        assert!((rack / 0.485 - 1.0).abs() < 0.06, "{rack}");
        let r = GearSpec { kind: GearKind::Ring { rim: 4.0, smallest_mate: 20 }, ..spur(60) };
        // The teeth of a ring are thicker at the foot.
        assert!(form_factor(&r) > form_factor(&spur(60)));
        // Teeth moved out are stronger.
        assert!(form_factor(&GearSpec { shift: Some(0.4), ..spur(20) }) > form_factor(&spur(20)) * 1.1);
    }

    fn train(specs: &[(GearSpec, [f64; 3], [f64; 3])]) -> (Document, Vec<Id>) {
        let mut doc = Document::default();
        let ids: Vec<Id> = specs.iter().map(|(s, pos, rot)| doc.add(Shape::Gear(s.clone()), Fill::Solid, Transform { pos: *pos, rot_deg: *rot })).collect();
        let r = doc.match_gears(&ids, &MatchOptions::default()).unwrap();
        assert_eq!(r.matched(), ids.len() - 1, "{:?}", r.gears);
        (doc, ids)
    }

    #[test]
    fn a_reduction_trades_speed_for_torque() {
        let (doc, ids) = train(&[(spur(20), [0.0; 3], [0.0; 3]), (spur(60), [80.0, 0.0, 0.0], [0.0; 3])]);
        let l = loads(&doc, &Drive { gear: ids[0], speed: 300.0, torque: 400.0, material: "pla".into() }).unwrap();
        assert!((l[1].speed - 100.0).abs() < 1e-9 && (l[1].torque - 400.0 * 3.0 * 0.96).abs() < 1e-9);
        // 400 N·mm on a pitch radius of 20 mm.
        assert!((l[0].tooth_force - 20.0).abs() < 1e-9 && (l[1].tooth_force - 20.0).abs() < 1e-9);
        // By hand: 20 N / (8 mm x 2 mm x 0.217), times 1.10 for the speed.
        assert!((l[0].stress - 5.76 * 1.103).abs() < 0.05, "{}", l[0].stress);
        assert!(l[0].stress > l[1].stress, "the small gear has the weaker teeth");
        assert!((l[0].safety.unwrap() - 51.0 / l[0].stress).abs() < 1e-9);
        // The same train with the motor on the large gear.
        let l = loads(&doc, &Drive { gear: ids[1], speed: 100.0, torque: 1200.0, material: "pla".into() }).unwrap();
        assert!((l[1].speed - 300.0).abs() < 1e-9 && (l[1].torque - 400.0 * 0.96).abs() < 1e-9);
        assert!(loads(&doc, &Drive { gear: 99, speed: 1.0, torque: 1.0, material: "pla".into() }).is_err());
    }

    #[test]
    fn worms_racks_and_bevels_carry_the_right_force() {
        let worm = GearSpec { kind: GearKind::Worm { diameter_factor: 10.0, length: 40.0 }, teeth: 1, ..Default::default() };
        let (doc, ids) = train(&[(worm, [0.0; 3], [0.0; 3]), (spur(30), [0.0, 40.0, 16.0], [0.0, 90.0, 0.0])]);
        let l = loads(&doc, &Drive { gear: ids[0], speed: 300.0, torque: 100.0, material: "petg".into() }).unwrap();
        // tan(5.7) / tan(5.7 + 12) = 0.31, and it does not turn back.
        assert!((l[1].speed - 10.0).abs() < 1e-9 && (l[1].efficiency - 0.31).abs() < 0.02 && l[1].self_locking, "{:?}", l[1]);
        assert!((l[1].torque - 100.0 * 30.0 * l[1].efficiency).abs() < 1e-6);
        assert!((l[1].tooth_force - l[1].torque / 30.0).abs() < 1e-6);
        // Turned from the wheel, nothing comes out.
        let l = loads(&doc, &Drive { gear: ids[1], speed: 10.0, torque: 100.0, material: "petg".into() }).unwrap();
        assert_eq!(l[1].torque, 0.0);

        let rack = GearSpec { kind: GearKind::Rack, teeth: 20, ..Default::default() };
        let (doc, ids) = train(&[(spur(20), [0.0; 3], [0.0; 3]), (rack, [0.0, -22.0, 0.0], [0.0; 3])]);
        let l = loads(&doc, &Drive { gear: ids[0], speed: 60.0, torque: 200.0, material: "pla".into() }).unwrap();
        // One turn a second moves the rack by its pitch circle.
        assert!((l[1].speed - PI * 40.0).abs() < 1e-6 && (l[1].torque - 10.0 * 0.95).abs() < 1e-9, "{:?}", l[1]);
    }
}
