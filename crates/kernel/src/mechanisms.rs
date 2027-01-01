//! Ready-made mechanisms: cams, ratchets, Geneva drives, planetary gear
//! sets, pin hinges, dovetails and screw bosses. Each comes back as one or
//! more solids with where they go and how they turn.

use std::f64::consts::{PI, TAU};

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::gears::{GearKind, GearSpec, mesh_inside, mesh_pair, ring_shift_for};
use crate::mesh::Solid;
use crate::{KernelError, Result, positive};

/// One part of a mechanism.
pub struct Piece {
    pub name: String,
    pub solid: Solid,
    pub pos: [f64; 3],
    /// Turn about Z before placing, degrees.
    pub turn_deg: f64,
    /// Where it turns or slides: (origin, axis, true for a slider), in the
    /// mechanism's own axes.
    pub joint: Option<([f64; 3], [f64; 3], bool)>,
    /// Movement per unit of movement of the first piece's joint.
    pub ratio: Option<f64>,
    /// With `ratio`: what to add through one turn of the first piece's
    /// joint, for motion that is not a plain ratio (see `Link::curve`).
    pub curve: Vec<f64>,
    /// The piece (by its place in the list) that carries this one.
    pub parent: Option<usize>,
}

impl Piece {
    /// A piece that does not move.
    pub(crate) fn still(name: &str, solid: Solid) -> Piece {
        piece(name, solid)
    }
}

fn piece(name: &str, solid: Solid) -> Piece {
    Piece { name: name.to_string(), solid, pos: [0.0; 3], turn_deg: 0.0, joint: None, ratio: None, curve: Vec::new(), parent: None }
}

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

fn segments(radius: f64) -> i32 {
    ((TAU * radius / 0.8).ceil() as i32).clamp(16, 96)
}

fn disc(radius: f64) -> CrossSection {
    CrossSection::circle(radius, segments(radius))
}

fn disc_at(radius: f64, x: f64, y: f64) -> CrossSection {
    disc(radius).translate(Vec2::new(x, y))
}

fn pull(cs: &CrossSection, height: f64) -> Manifold {
    Manifold::extrude(&cs.to_polygons(), height, 0, 0.0, Vec2::new(1.0, 1.0))
}

fn lift(m: Manifold, z: f64) -> Manifold {
    m.translate(Vec3::new(0.0, 0.0, z))
}

fn bored(cs: CrossSection, bore: f64) -> CrossSection {
    if bore > 0.0 { cs.difference(&disc(bore / 2.0)) } else { cs }
}

/// A plate cam. `kind`: `eccentric` (a round disc off its centre),
/// `harmonic` (smooth rise and fall, `lobes` times a turn) or `snail`
/// (slow rise, sudden drop). The follower rides between `base_radius` and
/// `base_radius + lift`.
pub fn cam(kind: &str, base_radius: f64, lift_mm: f64, lobes: u32, thickness: f64, bore: f64) -> Result<Solid> {
    let (base, rise, t) = (positive("base_radius", base_radius)?, positive("lift", lift_mm)?, positive("thickness", thickness)?);
    if bore >= 2.0 * base - 1.0 {
        return bad("the bore leaves no cam around it");
    }
    let lobes = f64::from(lobes.clamp(1, 12));
    let cs = match kind {
        "eccentric" => disc_at(base + rise / 2.0, rise / 2.0, 0.0),
        "harmonic" | "snail" => {
            let n = 180;
            let pts = (0..n)
                .map(|i| {
                    let a = TAU * f64::from(i) / f64::from(n);
                    let r = if kind == "harmonic" { base + rise * (1.0 - (lobes * a).cos()) / 2.0 } else { base + rise * (lobes * a / TAU).fract() };
                    Vec2::new(r * a.cos(), r * a.sin())
                })
                .collect();
            CrossSection::new(vec![pts])
        }
        other => return bad(format!("`{other}` is not a cam; use eccentric, harmonic or snail")),
    };
    Solid::checked(pull(&bored(cs, bore), t))
}

/// A ratchet wheel with its pawl. The wheel turns freely anticlockwise
/// seen from above; the pawl stops it turning back.
pub fn ratchet(teeth: u32, outer_diameter: f64, tooth_depth: Option<f64>, thickness: f64, bore: f64) -> Result<Vec<Piece>> {
    if !(6..=120).contains(&teeth) {
        return bad("a ratchet needs 6 to 120 teeth");
    }
    let (big, t) = (positive("outer_diameter", outer_diameter)? / 2.0, positive("thickness", thickness)?);
    let pitch = TAU * big / f64::from(teeth);
    let depth = tooth_depth.unwrap_or(pitch * 0.3);
    if !(depth > 0.2 && depth < big * 0.5) || bore / 2.0 >= big - depth - 1.0 {
        return bad("the teeth or the bore are too large for this wheel");
    }
    let small = big - depth;
    let step = TAU / f64::from(teeth);
    let mut pts = Vec::new();
    for i in 0..teeth {
        // Each tooth starts high and falls to the foot of the next wall.
        let (a, b) = (step * f64::from(i), step * f64::from(i + 1));
        pts.push(Vec2::new(big * a.cos(), big * a.sin()));
        pts.push(Vec2::new(small * b.cos(), small * b.sin()));
    }
    // The pawl rests in the gullet beside the wall at angle 0 and leans back.
    let lean = 40.0f64.to_radians();
    let length = (2.5 * depth).max(0.6 * big);
    let tip = Vec2::new(small + 0.2, -0.2);
    let pivot = Vec2::new(tip.x + length * lean.sin(), tip.y - length * lean.cos());
    let boss = (depth * 0.6).max(3.0);
    let mut hull: Vec<Vec2> = vec![tip, Vec2::new(tip.x + depth * 0.8, tip.y)];
    hull.extend((0..24).map(|i| {
        let a = TAU * f64::from(i) / 24.0;
        Vec2::new(pivot.x + boss * a.cos(), pivot.y + boss * a.sin())
    }));
    let pawl_cs = CrossSection::hull_points(&hull).difference(&disc_at((boss * 0.45).min(1.6), pivot.x, pivot.y));
    let ride = pawl_rides(&pts, teeth, &pawl_cs, pivot, (3.0 * depth / length).to_degrees().min(80.0));
    // They begin where the pawl has just fallen in.
    let wheel = Solid::checked(pull(&bored(CrossSection::new(vec![pts]).rotate(ride.start), bore), t))?;
    let pawl = Solid::checked(pull(&lifted(&pawl_cs, pivot, ride.low), t))?;
    let mut wheel = piece("Ratchet wheel", wheel);
    wheel.joint = Some(([0.0; 3], [0.0, 0.0, 1.0], false));
    let mut pawl = piece("Pawl", pawl);
    pawl.joint = Some(([pivot.x, pivot.y, 0.0], [0.0, 0.0, 1.0], false));
    pawl.ratio = Some(0.0);
    pawl.curve = ride.curve;
    Ok(vec![wheel, pawl])
}

/// How a pawl goes on its wheel.
struct Ride {
    /// Where the wheel is when the pawl has just fallen in, degrees.
    start: f64,
    /// How far the pawl is lifted there, degrees.
    low: f64,
    /// How far it turns from there through one turn of the wheel, degrees.
    curve: Vec<f64>,
}

/// A pawl lifted off its wheel by this many degrees.
fn lifted(pawl: &CrossSection, pivot: Vec2, by: f64) -> CrossSection {
    pawl.translate(-pivot).rotate(-by).translate(pivot)
}

/// The pawl climbs the back of each tooth and falls in behind it.
fn pawl_rides(wheel: &[Vec2], teeth: u32, pawl: &CrossSection, pivot: Vec2, most: f64) -> Ride {
    const AIR: f64 = 0.05;
    const TRIES: u32 = 40;
    let steps = (720 / teeth).max(24);
    let turn = 360.0 / f64::from(teeth);
    // The teeth the pawl can reach, held together by the middle.
    let reach = 4.min(teeth as i64 / 2 - 1);
    let mut near = vec![Vec2::new(0.0, 0.0)];
    near.extend((-2 * reach..2 * reach).map(|i| wheel[i.rem_euclid(wheel.len() as i64) as usize]));
    let near = CrossSection::new(vec![near]).offset(AIR);
    let height = |at: f64| {
        let wheel = near.rotate(at);
        let free = |lift: f64| wheel.intersection(&lifted(pawl, pivot, lift)).area() < 1e-6;
        // It comes from above, so what is under something in its way is out
        // of reach.
        let down = |i: u32| most * f64::from(TRIES - i) / f64::from(TRIES);
        let Some(stuck) = (0..=TRIES).find(|i| !free(down(*i))) else { return 0.0 };
        let (mut low, mut high) = (down(stuck), down(stuck.saturating_sub(1)));
        for _ in 0..12 {
            let middle = (low + high) / 2.0;
            if free(middle) { high = middle } else { low = middle }
        }
        high
    };
    // Between two steps the motion is a straight line: each takes the
    // highest of what is beside it, or the pawl would cut a corner.
    let fine: Vec<f64> = (0..2 * steps).map(|i| height(turn * f64::from(i) / f64::from(2 * steps))).collect();
    let one: Vec<f64> = (0..steps as usize).map(|i| {
        let n = fine.len();
        (0..5).map(|k| fine[(2 * i + n + k - 2) % n]).fold(0.0, f64::max)
    }).collect();
    let first = (0..one.len()).min_by(|a, b| one[*a].total_cmp(&one[*b])).unwrap_or(0);
    let low = one[first];
    let curve = (0..one.len() * teeth as usize).map(|i| low - one[(first + i) % one.len()]).collect();
    Ride { start: turn * first as f64 / f64::from(steps), low, curve }
}

/// A Geneva drive: each full turn of the driver moves the wheel on by one
/// of its `slots` and then holds it still.
pub fn geneva(slots: u32, crank_radius: f64, pin_diameter: f64, thickness: f64, bore: f64, clearance: f64) -> Result<Vec<Piece>> {
    if !(3..=12).contains(&slots) {
        return bad("a Geneva wheel has 3 to 12 slots");
    }
    let (a, pin, t) = (positive("crank_radius", crank_radius)?, positive("pin_diameter", pin_diameter)?, positive("thickness", thickness)?);
    let cl = clearance.max(0.0);
    let half = PI / f64::from(slots);
    let c = a / half.sin();
    let b = (c * c - a * a).sqrt();
    let lock = a - 1.5 * pin;
    if lock < pin || c - a - pin / 2.0 - cl < bore / 2.0 + 1.0 {
        return bad("the pin is too thick, or the bore too wide, for this crank radius");
    }
    let mut wheel = disc(b);
    for k in 0..slots {
        let turn = (PI + half + 2.0 * half * f64::from(k)).to_degrees();
        let inner = c - a - pin / 2.0 - cl;
        let slot = CrossSection::square_vec2(Vec2::new(b + 1.0 - inner, pin + 2.0 * cl), true)
            .translate(Vec2::new((inner + b + 1.0) / 2.0, 0.0))
            .union(&disc_at(pin / 2.0 + cl, inner, 0.0));
        wheel = wheel.difference(&slot.rotate(turn));
        let seat = (PI + 2.0 * half * f64::from(k)).to_degrees();
        wheel = wheel.difference(&disc_at(lock + cl, c, 0.0).rotate(seat));
    }
    let wheel = Solid::checked(pull(&bored(wheel, bore), t))?;
    // The driver's pin starts pointing away from the wheel.
    let base = pull(&bored(disc(a + pin), bore), t);
    let locking = lift(pull(&bored(disc(lock).difference(&disc_at(b + cl, -c, 0.0)), bore), t), t);
    let pin_solid = lift(pull(&disc_at(pin / 2.0, -a, 0.0), t), t);
    let driver = Solid::checked(base.union(&locking).union(&pin_solid))?;
    let mut driver = piece("Geneva driver", driver);
    driver.joint = Some(([0.0; 3], [0.0, 0.0, 1.0], false));
    let mut wheel = piece("Geneva wheel", wheel);
    wheel.pos = [c, 0.0, t + cl.max(0.2)];
    wheel.joint = Some(([c, 0.0, 0.0], [0.0, 0.0, 1.0], false));
    // The wheel stands while the pin is outside, and looks at the pin while
    // it is in a slot. The pin comes in square to the slot, at rest.
    let ratio = -1.0 / f64::from(slots);
    let inside = PI / 2.0 - half;
    wheel.ratio = Some(ratio);
    wheel.curve = (0..360).map(|i| {
        let pin = f64::from(i).to_radians() - PI;
        let turned = if pin <= -inside {
            0.0
        } else if pin >= inside {
            -2.0 * half
        } else {
            (-a * pin.sin()).atan2(c - a * pin.cos()) - half
        };
        turned.to_degrees() - ratio * f64::from(i)
    }).collect();
    Ok(vec![driver, wheel])
}

/// A pin hinge that prints in one go, lying flat: two leaves with
/// interleaved knuckles around a pin that is part of the first leaf.
pub fn pin_hinge(length: f64, leaf_width: f64, thickness: f64, knuckles: u32, pin_diameter: f64, clearance: f64) -> Result<Vec<Piece>> {
    let (len, w, t, pin) = (positive("length", length)?, positive("leaf_width", leaf_width)?, positive("thickness", thickness)?, positive("pin_diameter", pin_diameter)?);
    let cl = positive("clearance", clearance)?;
    if knuckles < 3 || knuckles % 2 == 0 || knuckles > 21 {
        return bad("a hinge needs an odd number of knuckles, 3 to 21");
    }
    let k = f64::from(knuckles);
    let seg = (len - (k - 1.0) * cl) / k;
    if seg < 1.5 {
        return bad("the knuckles come out shorter than 1.5 mm; use fewer or a longer hinge");
    }
    let radius = pin / 2.0 + cl + 1.2;
    // A rod along X whose axis is the hinge line.
    let rod = |r: f64, from: f64, long: f64| pull(&disc(r), long).rotate(0.0, 90.0, 0.0).translate(Vec3::new(from, 0.0, radius));
    let block = |x: f64, y: f64, sx: f64, sy: f64| Manifold::cube(Vec3::new(sx, sy, t), false).translate(Vec3::new(x, y, 0.0));
    let edge = radius + cl;
    let mut first = block(0.0, edge, len, w).union(&rod(pin / 2.0, 0.0, len));
    let mut second = block(0.0, -edge - w, len, w);
    for i in 0..knuckles {
        let x = f64::from(i) * (seg + cl);
        if i % 2 == 0 {
            first = first.union(&rod(radius, x, seg)).union(&block(x, 0.0, seg, edge + 0.01));
        } else {
            second = second.union(&rod(radius, x, seg)).union(&block(x, -edge - 0.01, seg, edge + 0.01));
        }
    }
    // The hole is a polygon: size it so its flats, not its corners, keep
    // the clearance.
    let hole = pin / 2.0 + cl;
    second = second.difference(&rod(hole / (PI / f64::from(segments(hole))).cos() + 0.005, -1.0, len + 2.0));
    let first = piece("Hinge leaf with pin", Solid::checked(first)?);
    let mut second = piece("Hinge leaf", Solid::checked(second)?);
    second.joint = Some(([0.0, 0.0, radius], [1.0, 0.0, 0.0], false));
    Ok(vec![first, second])
}

/// A sliding dovetail: a rail with the tail on it, and the block that
/// slides along it, standing on end so both print without supports.
pub fn dovetail(length: f64, width: f64, depth: f64, angle_deg: f64, clearance: f64) -> Result<Vec<Piece>> {
    let (len, w, d) = (positive("length", length)?, positive("width", width)?, positive("depth", depth)?);
    let cl = clearance.max(0.0);
    if !(40.0..=85.0).contains(&angle_deg) {
        return bad("the dovetail angle is 40 to 85 degrees (60 is usual)");
    }
    let neck = w / 2.0 - d / angle_deg.to_radians().tan();
    if neck < 1.0 {
        return bad("the tail is too deep for its width at this angle");
    }
    let plate = 3.0;
    let body = w + 10.0;
    let tail = CrossSection::new(vec![vec![Vec2::new(-neck, plate - 0.01), Vec2::new(neck, plate - 0.01), Vec2::new(w / 2.0, plate + d), Vec2::new(-w / 2.0, plate + d)]]);
    let rail = CrossSection::square_vec2(Vec2::new(body, plate), false).translate(Vec2::new(-body / 2.0, 0.0)).union(&tail);
    let block = CrossSection::square_vec2(Vec2::new(body, d + plate), false)
        .translate(Vec2::new(-body / 2.0, plate + cl))
        .difference(&if cl > 0.0 { tail.offset(cl) } else { tail });
    let rail = piece("Dovetail rail", Solid::checked(pull(&rail, len))?);
    let mut block = piece("Dovetail slider", Solid::checked(pull(&block, len))?);
    block.joint = Some(([0.0; 3], [0.0, 0.0, 1.0], true));
    Ok(vec![rail, block])
}

/// A round post with a hole down its middle from the top, for a screw or
/// a heat-set insert.
pub fn boss(outer_diameter: f64, height: f64, hole_diameter: f64, hole_depth: f64) -> Result<Solid> {
    let (od, h, hole) = (positive("outer diameter", outer_diameter)?, positive("height", height)?, positive("hole diameter", hole_diameter)?);
    if od - hole < 1.6 {
        return bad("the wall around the hole would be thinner than 0.8 mm");
    }
    let deep = hole_depth.clamp(0.5, h);
    let post = pull(&disc(od / 2.0), h);
    Solid::checked(post.difference(&lift(pull(&disc(hole / 2.0), deep + 1.0), h - deep)))
}

/// The gears of a planetary set and how they stand to each other.
#[derive(Clone, Debug)]
pub struct PlanetaryPlan {
    pub sun: GearSpec,
    pub planet: GearSpec,
    pub ring: GearSpec,
    pub planets: u32,
    /// Between the axes of the sun and a planet.
    pub distance: f64,
    /// Turn of the ring that suits the sun at 0, degrees.
    pub ring_turn_deg: f64,
    phase: f64,
}

impl PlanetaryPlan {
    /// Where planet `k` stands, and its turn in degrees.
    pub fn planet_at(&self, k: u32) -> ([f64; 3], f64) {
        let around = TAU * f64::from(k) / f64::from(self.planets);
        let roll = 1.0 + f64::from(self.sun.teeth) / f64::from(self.planet.teeth);
        ([self.distance * around.cos(), self.distance * around.sin(), 0.0], (self.phase + around * roll).to_degrees())
    }

    /// Turns of the carrier for one of the sun while the ring stands still.
    pub fn carrier_ratio(&self) -> f64 {
        f64::from(self.sun.teeth) / f64::from(self.sun.teeth + self.ring.teeth)
    }
}

/// A planetary gear set with the carrier held still: sun in the middle,
/// `planets` around it, ring outside. Pieces come in that order; each
/// piece's `ratio` is its turning per turn of the sun. With them, what each
/// gear is made from.
pub fn planetary(module: f64, sun_teeth: u32, planet_teeth: u32, planets: u32, thickness: f64, bore: f64, rim: f64, backlash: f64) -> Result<(Vec<Piece>, Vec<GearSpec>)> {
    let p = planetary_plan(module, sun_teeth, planet_teeth, planets, thickness, bore, rim, backlash)?;
    let turning = |name: &str, solid: Solid, pos: [f64; 3], turn_deg: f64, ratio: Option<f64>| Piece { pos, turn_deg, joint: Some((pos, [0.0, 0.0, 1.0], false)), ratio, ..piece(name, solid) };
    let mut out = vec![turning("Sun gear", p.sun.build()?, [0.0; 3], 0.0, None)];
    for k in 0..planets {
        let (pos, turn) = p.planet_at(k);
        out.push(turning(&format!("Planet gear {}", k + 1), p.planet.build()?, pos, turn, Some(-f64::from(sun_teeth) / f64::from(planet_teeth))));
    }
    out.push(turning("Ring gear", p.ring.build()?, [0.0; 3], p.ring_turn_deg, Some(-f64::from(sun_teeth) / f64::from(p.ring.teeth))));
    let specs = std::iter::once(p.sun).chain(vec![p.planet; planets as usize]).chain([p.ring]).collect();
    Ok((out, specs))
}

/// The gears of such a set, before any of them is built.
#[allow(clippy::too_many_arguments)]
pub fn planetary_plan(module: f64, sun_teeth: u32, planet_teeth: u32, planets: u32, thickness: f64, bore: f64, rim: f64, backlash: f64) -> Result<PlanetaryPlan> {
    if !(2..=8).contains(&planets) {
        return bad("a planetary set has 2 to 8 planets");
    }
    if rim < 0.8 {
        return bad("the rim around the ring's teeth must be at least 0.8 mm");
    }
    // Before any sum of them: counts from a file can be as large as they like.
    if !(4..=1000).contains(&sun_teeth) || !(4..=1000).contains(&planet_teeth) {
        return bad("the sun and the planets have 4 to 1000 teeth each");
    }
    let ring_teeth = sun_teeth + 2 * planet_teeth;
    let both = sun_teeth + ring_teeth;
    if both % planets != 0 {
        return bad(format!("these tooth counts cannot be assembled with {planets} evenly spaced planets: sun + ring teeth ({both}) must divide by the number of planets"));
    }
    let spec = |teeth: u32, bore: f64| GearSpec { kind: GearKind::Spur, module, teeth, thickness, bore, backlash, ..GearSpec::default() };
    let (sun, planet) = (spec(sun_teeth, bore), spec(planet_teeth, bore.min(module * f64::from(planet_teeth) * 0.4)));
    sun.check_hole()?;
    let mesh = mesh_pair(&sun, &planet)?;
    let c = mesh.center_distance;
    // Planets must not touch each other.
    if 2.0 * c * (PI / f64::from(planets)).sin() <= 2.0 * planet.outer_radius() + 0.3 {
        return bad("the planets would touch each other; use fewer planets or a larger sun");
    }
    // A small sun is cut with shifted teeth, which pushes the planets out;
    // the teeth of the ring are moved out with them.
    let shift = match ring_shift_for(&planet, ring_teeth, c) {
        Some(x) if x.abs() <= 1.2 => x,
        _ => return bad("no ring fits around these gears; use a few more teeth on the sun"),
    };
    let around = GearSpec { kind: GearKind::Ring { rim: positive("rim", rim)?, smallest_mate: planet_teeth }, shift: Some(shift), ..spec(ring_teeth, 0.0) };
    let inside = mesh_inside(&planet, &around)?;
    // The first planet stands on +X, already turned to suit the sun.
    let ring_turn_deg = (inside.phase + mesh.phase * f64::from(planet_teeth) / f64::from(ring_teeth)).to_degrees();
    Ok(PlanetaryPlan { sun, planet, ring: around, planets, distance: c, ring_turn_deg, phase: mesh.phase })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DMat4, DVec3};

    fn placed(p: &Piece) -> Solid {
        p.solid.transformed(&(DMat4::from_translation(DVec3::from_array(p.pos)) * DMat4::from_rotation_z(p.turn_deg.to_radians())))
    }

    fn overlap(pieces: &[Piece]) -> f64 {
        let solids: Vec<Solid> = pieces.iter().map(placed).collect();
        let mut worst = 0.0f64;
        for i in 0..solids.len() {
            for j in i + 1..solids.len() {
                if let Some(common) = solids[i].intersection_opt(&solids[j]) {
                    if common.volume() > 1e-3 {
                        eprintln!("{} x {}: {}", pieces[i].name, pieces[j].name, common.volume());
                    }
                    worst = worst.max(common.volume());
                }
            }
        }
        worst
    }

    fn printable(pieces: &[Piece]) {
        for p in pieces {
            assert!(p.solid.mesh().report().is_printable(), "{} is not a closed solid", p.name);
        }
    }

    #[test]
    fn cams_reach_from_the_base_radius_to_base_plus_lift() {
        for kind in ["eccentric", "harmonic", "snail"] {
            let solid = cam(kind, 10.0, 4.0, 1, 5.0, 3.0).unwrap();
            assert!(solid.mesh().report().is_printable(), "{kind}");
            let far = solid.mesh().positions.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
            assert!((far - 14.0).abs() < 0.05, "{kind}: {far}");
        }
        assert!(cam("square", 10.0, 4.0, 1, 5.0, 3.0).is_err());
    }

    #[test]
    fn ratchet_geneva_hinge_and_dovetail_are_printable_and_do_not_overlap() {
        for (name, pieces) in [
            ("ratchet", ratchet(16, 40.0, None, 5.0, 4.0).unwrap()),
            ("geneva", geneva(6, 15.0, 3.0, 4.0, 3.0, 0.2).unwrap()),
            ("hinge", pin_hinge(40.0, 15.0, 3.0, 5, 3.0, 0.3).unwrap()),
            ("dovetail", dovetail(30.0, 12.0, 5.0, 60.0, 0.2).unwrap()),
        ] {
            printable(&pieces);
            assert_eq!(pieces.len(), 2, "{name}");
            assert!(overlap(&pieces) < 1e-6, "{name}: pieces overlap by {} mm3", overlap(&pieces));
        }
    }

    /// The pawl climbs each tooth and falls in behind it, and is never in
    /// the wheel.
    #[test]
    fn a_pawl_rides_on_its_ratchet() {
        for (teeth, wide, depth, bore) in [(16, 40.0, None, 4.0), (6, 30.0, None, 4.0), (6, 40.0, Some(9.0), 4.0), (40, 60.0, Some(3.0), 5.0), (120, 80.0, None, 8.0), (12, 25.0, Some(1.0), 3.0)] {
            let pieces = ratchet(teeth, wide, depth, 5.0, bore).unwrap();
            let name = format!("{teeth} teeth, {wide} mm, {depth:?}");
            let deep = depth.unwrap_or(PI * wide / f64::from(teeth) * 0.3);
            let (pivot, curve) = (pieces[1].joint.unwrap().0, &pieces[1].curve);
            let link = crate::scene::Link { driver: 1, driven: 2, ratio: 0.0, offset: 0.0, swing: 0.0, cycles: 0.0, phase: 0.0, curve: curve.clone() };
            let (mut lowest, mut highest) = (f64::MAX, 0.0f64);
            let count = 97;
            for i in 0..count {
                let at = 360.0 / f64::from(teeth) * 2.0 * f64::from(i) / f64::from(count);
                let lift = link.at(at);
                let wheel = pieces[0].solid.transformed(&glam::DMat4::from_rotation_z(at.to_radians()));
                let p = glam::DVec3::from_array(pivot);
                let pawl = pieces[1].solid.transformed(&(glam::DMat4::from_translation(p) * glam::DMat4::from_rotation_z(lift.to_radians()) * glam::DMat4::from_translation(-p)));
                let inside = wheel.intersection_opt(&pawl).map_or(0.0, |s| s.volume());
                assert!(inside < 1e-4, "{name}: {inside} mm3 at {at}");
                lowest = lowest.min(-lift);
                highest = highest.max(-lift);
                assert!(wheel.min_gap(&pawl, 5.0) < 0.3 + 0.35 * deep, "{name}: {} mm away at {at}", wheel.min_gap(&pawl, 5.0));
            }
            // It falls most of the way down the wall, all of it unless the teeth are deep and close.
            let far = (pieces[1].solid.bounds().1.y - pivot[1]).hypot(pieces[1].solid.bounds().0.x - pivot[0]);
            assert!(lowest < 1e-9 && highest.to_radians() * far > deep * 0.6 && highest < 60.0, "{name}: {lowest} to {highest}");
        }
    }

    #[test]
    fn hinge_leaves_are_held_together_but_not_fused() {
        let pieces = pin_hinge(40.0, 15.0, 3.0, 5, 3.0, 0.3).unwrap();
        let gap = pieces[0].solid.min_gap(&pieces[1].solid, 5.0);
        assert!((gap - 0.3).abs() < 0.05, "gap {gap}");
    }

    #[test]
    fn a_planetary_set_turns_a_whole_tooth_without_overlap() {
        for (sun, planet, planets, module) in [(12, 18, 3, 1.5), (9, 12, 3, 2.0), (20, 20, 4, 1.0), (30, 15, 5, 1.0), (24, 12, 6, 1.25), (12, 24, 3, 1.0)] {
            let (mut pieces, _) = planetary(module, sun, planet, planets, 6.0, 3.0, 4.0, 0.1).unwrap();
            assert_eq!(pieces.len(), planets as usize + 2);
            printable(&pieces);
            let ring = f64::from(sun + 2 * planet);
            assert!((pieces.last().unwrap().ratio.unwrap() + f64::from(sun) / ring).abs() < 1e-12);
            // The sun through one tooth, every piece following as linked.
            for _ in 0..7 {
                assert!(overlap(&pieces) < 1e-6, "{sun}/{planet}: overlap of {} mm3", overlap(&pieces));
                for p in &mut pieces {
                    p.turn_deg += 360.0 / f64::from(sun) / 6.0 * p.ratio.unwrap_or(1.0);
                }
            }
            // The teeth are in reach of each other all the same.
            let (last, first) = (placed(pieces.last().unwrap()), placed(&pieces[1]));
            let gap = last.min_gap(&first, 5.0);
            assert!(gap < 0.15, "{sun}/{planet}: the ring is {gap} mm away");
        }
        assert!(planetary(1.5, 13, 18, 3, 6.0, 3.0, 4.0, 0.1).is_err(), "13 + 49 does not divide by 3");
    }

    #[test]
    fn a_planetary_set_refuses_tooth_counts_out_of_range() {
        for (sun, planet) in [(u32::MAX, 18), (12, u32::MAX), (u32::MAX - 1, u32::MAX), (3, 18), (12, 1001)] {
            let said = planetary(1.5, sun, planet, 3, 6.0, 3.0, 4.0, 0.1).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(said.contains("4 to 1000 teeth"), "{sun}/{planet}: {said}");
        }
    }
}
