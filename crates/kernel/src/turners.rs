//! Everything that turns on a shaft, as mounting sees it: a gear with its
//! sizes, or any other printed part on a hinge (a belt pulley, a chain wheel,
//! a double gear, a cam), whose hole and outline are measured.

use std::f64::consts::TAU;
use std::ops::{Deref, DerefMut};

use glam::{DMat4, DVec2, DVec3};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::clash::Skin;
use crate::drives::Strand;
use crate::extras::frame;
use crate::gear_train::{Gear, above, train_of};
use crate::gears::GearSpec;
use crate::mesh::{BoolOp, Solid, TriMesh};
use crate::scene::{Document, Id, Joint, JointKind, Part};
use crate::shape::{Fill, Shape, build};
use crate::text::FontProvider;
use crate::{KernelError, Result};

/// What stays between a wider hole and the outside of a wheel, mm.
const WALL: f64 = 1.2;

/// A gear, or a wheel that is described like one: its own Z is its shaft.
/// Of a wheel only the hole of its `spec` means something.
#[derive(Clone)]
pub(crate) struct Runner {
    gear: Gear,
    pub wheel: Option<Wheel>,
}

impl Deref for Runner {
    type Target = Gear;

    fn deref(&self) -> &Gear {
        &self.gear
    }
}

impl DerefMut for Runner {
    fn deref_mut(&mut self) -> &mut Gear {
        &mut self.gear
    }
}

/// What was measured of a part that is no gear.
#[derive(Clone)]
pub(crate) struct Wheel {
    /// In its own axes: Z is the line of its hinge.
    solid: Solid,
    /// Whether the hole is round all along, without a flat or a set screw.
    pub round: bool,
    /// The widest hole there is room for, mm.
    most: f64,
    /// Long and thin and without a hole: a shaft itself.
    pub shaft: bool,
    /// The hole is another one than the part has now.
    pub changed: bool,
}

/// Why a part is no wheel that can be put on a pin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum NoWheel {
    /// It has no hinge of its own, or is not printed.
    Still,
    /// The line of its hinge does not go through it.
    Beside,
}

/// A round bar, or a cone, from one height to another.
pub(crate) fn round(r: f64, top: f64, from: f64, to: f64) -> Manifold {
    let s = top / r;
    Manifold::extrude(&CrossSection::circle(r, segments(r)).to_polygons(), to - from, 0, 0.0, Vec2::new(s, s)).translate(Vec3::new(0.0, 0.0, from))
}

fn segments(r: f64) -> i32 {
    ((TAU * r / 0.5).ceil() as i32).clamp(24, 96)
}

/// The hinge a part that is no gear turns on, when it can go all the way
/// round: what opens and shuts is no wheel.
fn hinge(doc: &Document, part: &Part) -> Option<Joint> {
    let mut own = doc.joints_of(part.id);
    let only = own.next().filter(|_| own.next().is_none())?;
    (only.kind == JointKind::Hinge && !only.limited && !only.opens && part.shape.is_printed() && !matches!(part.shape, Shape::Gear(_))).then(|| only.clone())
}

/// Whether a part can be given something to turn on.
pub fn turns(doc: &Document, id: Id) -> bool {
    doc.part(id).is_some_and(|p| matches!(p.shape, Shape::Gear(_)) || hinge(doc, p).is_some())
}

fn holds_gear(shape: &Shape) -> bool {
    match shape {
        Shape::Gear(_) => true,
        Shape::Group { children, .. } => children.iter().any(|c| holds_gear(&c.shape)),
        _ => false,
    }
}

/// The belts and chains that run on any of these wheels.
pub(crate) fn belts(doc: &Document, wheels: &[Id]) -> Vec<Id> {
    doc.parts.iter().filter(|p| p.belt.as_ref().is_some_and(|b| b.wheels.iter().any(|w| wheels.contains(&w.part)))).map(|p| p.id).collect()
}

/// A belt pulley, a chain wheel, or gears in one piece.
fn is_wheel(doc: &Document, part: &Part) -> bool {
    hinge(doc, part).is_some() && (holds_gear(&part.shape) || !belts(doc, &[part.id]).is_empty())
}

/// Everything that runs with a part and can be put on a pin: its gears, and
/// the wheels that belts, chains or links turn with them.
pub fn company_of(doc: &Document, id: Id) -> Vec<Id> {
    let mut all = train_of(doc, id);
    let carried_by = |mut id: Id| {
        for _ in 0..64 {
            if doc.joint_of(id).is_some() {
                return Some(id);
            }
            id = doc.part(id)?.parent?;
        }
        None
    };
    let mut joints: Vec<Id> = all.iter().filter_map(|id| carried_by(*id)).flat_map(|p| doc.joints_of(p).map(|j| j.id).collect::<Vec<_>>()).collect();
    let mut at = 0;
    while at < joints.len() {
        let now = joints[at];
        for l in &doc.links {
            for (a, b) in [(l.driver, l.driven), (l.driven, l.driver)] {
                if a == now && !joints.contains(&b) {
                    joints.push(b);
                }
            }
        }
        at += 1;
    }
    let linked = |p: &&Part| doc.joints_of(p.id).any(|j| joints.contains(&j.id)) && !all.contains(&p.id);
    let wheels: Vec<Id> = doc.parts.iter().filter(linked).filter(|p| is_wheel(doc, p)).map(|p| p.id).collect();
    // Gears on the other side of a belt belong to it as well.
    if !wheels.is_empty() || doc.part(id).is_some_and(|p| is_wheel(doc, p)) {
        let gears: Vec<Id> = doc.parts.iter().filter(linked).filter(|p| matches!(p.shape, Shape::Gear(_))).map(|p| p.id).collect();
        all.extend(wheels);
        all.extend(gears);
    }
    all
}

/// The axes of a wheel in the world: its hinge is their Z.
fn axes(doc: &Document, part: &Part) -> Option<DMat4> {
    let j = hinge(doc, part)?;
    let turned = above(doc, part.id) * doc.motion_of(part.id);
    Some(turned * frame(DVec3::from_array(j.origin), DVec3::from_array(j.axis)).ok()?)
}

impl From<Gear> for Runner {
    fn from(gear: Gear) -> Runner {
        Runner { gear, wheel: None }
    }
}

impl Runner {
    /// A gear as it is, or a wheel with its hole measured.
    pub fn of(doc: &Document, id: Id, fonts: &dyn FontProvider) -> std::result::Result<Runner, NoWheel> {
        if let Some(gear) = Gear::of(doc, id) {
            return Ok(gear.into());
        }
        let part = doc.part(id).ok_or(NoWheel::Still)?;
        let at = axes(doc, part).ok_or(NoWheel::Still)?;
        let solid = part.solid(fonts).map_err(|_| NoWheel::Still)?.transformed(&(at.inverse() * doc.pose(part)));
        let (wheel, bore) = Wheel::measured(solid).ok_or(NoWheel::Beside)?;
        Ok(Runner { gear: Gear { id, name: part.name.clone(), spec: GearSpec { bore, ..GearSpec::default() }, at }, wheel: Some(wheel) })
    }

    /// Look again where it stands.
    pub fn place(&mut self, doc: &Document) {
        let now = if self.wheel.is_some() { doc.part(self.id).and_then(|p| axes(doc, p)) } else { Gear::of(doc, self.id).map(|g| g.at) };
        self.gear.at = now.unwrap_or(self.gear.at);
    }

    pub fn widest_hole(&self) -> f64 {
        self.wheel.as_ref().map_or_else(|| self.spec.widest_hole(), |w| w.most)
    }

    /// The same with another hole, if it can be built with it.
    pub fn with_hole(&self, hole: f64, fonts: &dyn FontProvider) -> Option<Runner> {
        let mut new = self.clone();
        let Some(w) = &mut new.wheel else {
            new.spec = gear_with_hole(&self.spec, hole, fonts)?;
            return Some(new);
        };
        let was = self.spec.bore;
        // Hardly wider than it has to be: it stays.
        if was > 0.0 && (-0.001..0.15).contains(&(was - hole)) {
            return Some(new);
        }
        let (lo, hi) = w.solid.bounds();
        let mut m = w.solid.0.clone();
        if was > hole {
            m = m.union(&round(was / 2.0 + 0.3, was / 2.0 + 0.3, lo.z, hi.z));
        }
        w.solid = Solid::checked(m.difference(&round(hole / 2.0, hole / 2.0, lo.z - 1.0, hi.z + 1.0))).ok()?;
        w.changed = true;
        new.spec.bore = hole;
        Some(new)
    }

    /// Its solid in its own axes.
    pub fn solid(&self, fonts: &dyn FontProvider) -> Result<Solid> {
        match &self.wheel {
            Some(w) => Ok(w.solid.clone()),
            None => build(&Shape::Gear(self.spec.clone()), &Fill::Solid, fonts),
        }
    }

    /// The room a wheel takes up in a full turn, in its own axes, with its
    /// hole left open, and how far it reaches from its shaft.
    pub fn swept(&self) -> Option<Result<(Solid, f64)>> {
        self.wheel.as_ref().map(|w| swept(&w.solid.mesh(), self.spec.bore))
    }

    /// Keep its new hole in the project. Gears in one piece stay gears.
    pub fn keep(&self, doc: &mut Document, fonts: &dyn FontProvider) {
        let Some(part) = doc.part(self.id) else { return };
        let Some(w) = &self.wheel else {
            if let Some(p) = doc.part_mut(self.id) {
                p.shape = Shape::Gear(self.spec.clone());
            }
            return;
        };
        if !w.changed {
            return;
        }
        let own = w.solid.transformed(&(doc.pose(part).inverse() * self.at));
        let gears = part.form.is_plain().then(|| gears_with_hole(&part.shape, self.spec.bore, fonts)).flatten();
        let bore = self.spec.bore;
        if let Some(p) = doc.part_mut(self.id) {
            match gears {
                Some(shape) => p.shape = shape,
                None => p.become_solid(&own),
            }
        }
        // A belt makes its wheels anew when they get another size.
        for on in doc.parts.iter_mut().filter_map(|p| p.belt.as_mut()).flat_map(|b| &mut b.wheels).filter(|w| w.part == self.id) {
            on.bore = bore;
        }
    }
}

/// A gear with another hole, if it can be built with it.
fn gear_with_hole(spec: &GearSpec, hole: f64, fonts: &dyn FontProvider) -> Option<GearSpec> {
    let mut new = spec.clone();
    new.bore = hole;
    new.shaft.clearance = 0.0;
    new.check_hole().ok()?;
    build(&Shape::Gear(new.clone()), &Fill::Solid, fonts).ok()?;
    Some(new)
}

/// The same for gears in one piece that share a shaft.
fn gears_with_hole(shape: &Shape, hole: f64, fonts: &dyn FontProvider) -> Option<Shape> {
    let Shape::Group { op: BoolOp::Add, children } = shape else { return None };
    let mut children = children.clone();
    for c in &mut children {
        let m = c.transform.matrix();
        let (way, at) = (m.z_axis.truncate(), m.w_axis.truncate());
        let Shape::Gear(spec) = &c.shape else { return None };
        if way.z.abs() < 1.0 - 1e-9 || at.truncate().length() > 1e-6 {
            return None;
        }
        c.shape = Shape::Gear(gear_with_hole(spec, hole, fonts)?);
    }
    Some(Shape::Group { op: BoolOp::Add, children })
}

impl Wheel {
    /// Feel for the hole from the line of the hinge, at many heights and all
    /// round. Gives the wheel and the diameter of its hole, 0 for none.
    fn measured(solid: Solid) -> Option<(Wheel, f64)> {
        const HEIGHTS: usize = 24;
        const WAYS: usize = 36;
        let (lo, hi) = solid.bounds();
        let skin = Skin::new(&solid.mesh());
        let far = 2.0 * lo.abs().max(hi.abs()).length() + 1.0;
        // Of each height where the hole is: its least and its largest radius.
        let mut holes: Vec<(f64, f64)> = Vec::new();
        let (mut closed, mut outside, mut round) = (0, f64::MAX, true);
        for k in 0..HEIGHTS {
            let z = lo.z + (hi.z - lo.z) * (k as f64 + 0.4142) / HEIGHTS as f64;
            let from = DVec3::Z * z;
            let (mut near, mut wide, mut free, mut full, mut edge) = (f64::MAX, 0.0f64, 0, 0, f64::MAX);
            for a in 0..WAYS {
                let way = DVec2::from_angle(TAU * (a as f64 + 0.17) / WAYS as f64).extend(0.0);
                let Some((p, normal)) = skin.hit(from, from + way * far) else { continue };
                let d = (p - from).length();
                if normal.dot(way) < 0.0 {
                    free += 1;
                    (near, wide) = (near.min(d), wide.max(d));
                    if let Some((next, _)) = skin.hit(p + way * 0.01, from + way * far) {
                        edge = edge.min((next - from).length());
                    }
                } else {
                    full += 1;
                    edge = edge.min(d);
                }
            }
            if free + full < WAYS {
                // Open to one side here, as a clip or a bent lever is.
                round &= free == 0;
                continue;
            }
            outside = outside.min(edge);
            if full == WAYS {
                closed += 1;
            } else {
                round &= full == 0 && wide - near <= 0.03 + 0.04 * wide;
                holes.push((near, wide));
            }
        }
        if closed + holes.len() < HEIGHTS / 4 {
            return None;
        }
        // Where it is narrowest it sits on its shaft.
        let bore = holes.iter().copied().min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |h| 2.0 * h.1);
        let shaft = holes.is_empty() && hi.z - lo.z > 6.0 * outside;
        Some((Wheel { solid, round, most: 2.0 * (outside - WALL), shaft, changed: false }, bore))
    }
}

/// The room a body takes up when it goes all the way round Z: one disc for
/// each height at which its outline changes.
fn swept(mesh: &TriMesh, bore: f64) -> Result<(Solid, f64)> {
    const MOST: usize = 40;
    let mut levels: Vec<f64> = mesh.positions.iter().map(|p| p[2]).collect();
    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|a, b| *a - *b < 0.02);
    let (Some(&lo), Some(&hi)) = (levels.first(), levels.last()) else { return Err(KernelError::Empty) };
    if levels.len() > MOST {
        levels = (0..=MOST).map(|i| lo + (hi - lo) * i as f64 / MOST as f64).collect();
    }
    let mut wide = vec![0.0f64; levels.len().saturating_sub(1)];
    for t in &mesh.tris {
        for i in 0..3 {
            let (a, b) = (mesh.p(t[i]), mesh.p(t[(i + 1) % 3]));
            let (a, b) = if a.z <= b.z { (a, b) } else { (b, a) };
            let first = levels.partition_point(|l| *l <= a.z).saturating_sub(1);
            for (k, r) in wide.iter_mut().enumerate().skip(first) {
                // A face that lies just at a level belongs to neither side of
                // it: the upright edges at its rim tell where it goes.
                let air = (levels[k + 1] - levels[k]) * 1e-3;
                let (from, to) = (levels[k] + air, levels[k + 1] - air);
                if from > b.z {
                    break;
                }
                if to < a.z {
                    continue;
                }
                let at = |z: f64| a.lerp(b, if b.z - a.z > 1e-12 { ((z - a.z) / (b.z - a.z)).clamp(0.0, 1.0) } else { 0.0 });
                *r = [at(from), at(to)].iter().map(|p| p.truncate().length()).fold(*r, f64::max);
            }
        }
    }
    let mut m = Manifold::default();
    let mut k = 0;
    while k < wide.len() {
        let mut end = k + 1;
        while end < wide.len() && (wide[end] - wide[k]).abs() < 0.01 {
            end += 1;
        }
        if wide[k] > 1e-3 {
            m = m.union(&round(wide[k], wide[k], levels[k], levels[end]));
        }
        k = end;
    }
    if bore > 0.0 {
        m = m.difference(&round(bore / 2.0, bore / 2.0, lo - 1.0, hi + 1.0));
    }
    Ok((Solid::checked(m)?, wide.iter().copied().fold(0.0, f64::max)))
}

/// The room belts and chains take up while they run, in the world.
pub(crate) fn bands(doc: &Document, wheels: &[Id]) -> Vec<(Id, Solid)> {
    belts(doc, wheels)
        .into_iter()
        .filter_map(|id| {
            let part = doc.part(id).filter(|p| p.visible)?;
            let Shape::Device(key) = &part.shape else { return None };
            Some((id, Strand::from_id(key)?.band().ok()?.transformed(&doc.pose(part))))
        })
        .collect()
}
