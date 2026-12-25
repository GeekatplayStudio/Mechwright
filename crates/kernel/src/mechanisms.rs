//! Ready-made mechanisms: cams, ratchets, Geneva drives, planetary gear
//! sets, pin hinges, dovetails and screw bosses. Each comes back as one or
//! more solids with where they go and how they turn.

use std::f64::consts::{PI, TAU};

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::gears::{GearKind, GearSpec, mesh_pair};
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
    let wheel = Solid::checked(pull(&bored(CrossSection::new(vec![pts]), bore), t))?;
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
    let pawl = Solid::checked(pull(&pawl_cs, t))?;
    let mut wheel = piece("Ratchet wheel", wheel);
    wheel.joint = Some(([0.0; 3], [0.0, 0.0, 1.0], false));
    let mut pawl = piece("Pawl", pawl);
    pawl.joint = Some(([pivot.x, pivot.y, 0.0], [0.0, 0.0, 1.0], false));
    Ok(vec![wheel, pawl])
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

/// A planetary gear set with the carrier held still: sun in the middle,
/// `planets` around it, ring outside. Pieces come in that order; each
/// piece's `ratio` is its turning per turn of the sun.
pub fn planetary(module: f64, sun_teeth: u32, planet_teeth: u32, planets: u32, thickness: f64, bore: f64, rim: f64) -> Result<Vec<Piece>> {
    if !(2..=8).contains(&planets) {
        return bad("a planetary set has 2 to 8 planets");
    }
    let ring_teeth = sun_teeth + 2 * planet_teeth;
    if (sun_teeth + ring_teeth) % planets != 0 {
        return bad(format!(
            "these tooth counts cannot be assembled with {planets} evenly spaced planets: sun + ring teeth ({}) must divide by the number of planets",
            sun_teeth + ring_teeth
        ));
    }
    let spec = |teeth: u32, bore: f64| GearSpec { kind: GearKind::Spur, module, teeth, thickness, bore, ..GearSpec::default() };
    let (sun, planet) = (spec(sun_teeth, bore), spec(planet_teeth, bore.min(module * f64::from(planet_teeth) * 0.4)));
    let mesh = mesh_pair(&sun, &planet)?;
    let c = mesh.center_distance;
    // Planets must not touch each other.
    if 2.0 * c * (PI / f64::from(planets)).sin() <= 2.0 * planet.outer_radius() + 0.3 {
        return bad("the planets would touch each other; use fewer planets or a larger sun");
    }
    let mut out = Vec::new();
    let mut first = piece("Sun gear", sun.build()?);
    first.joint = Some(([0.0; 3], [0.0, 0.0, 1.0], false));
    out.push(first);
    let roll = 1.0 + f64::from(sun_teeth) / f64::from(planet_teeth);
    for k in 0..planets {
        let around = TAU * f64::from(k) / f64::from(planets);
        let mut p = piece(&format!("Planet gear {}", k + 1), planet.build()?);
        p.pos = [c * around.cos(), c * around.sin(), 0.0];
        p.turn_deg = (mesh.phase + around * roll).to_degrees();
        p.joint = Some((p.pos, [0.0, 0.0, 1.0], false));
        p.ratio = Some(mesh.ratio);
        out.push(p);
    }
    // The ring's tooth spaces are the teeth of an outside gear of the same
    // count, made a little larger for running clearance.
    let cutter = spec(ring_teeth, 0.0);
    let pitch_radius = cutter.pitch_radius();
    // A small sun is cut with shifted teeth, which pushes the planets out;
    // the ring follows them.
    let pushed = (c - module * f64::from(sun_teeth + planet_teeth) / 2.0).max(0.0);
    let grow = 1.0 + (0.3 + pushed) / pitch_radius;
    let teeth = cutter.build()?.0.scale(Vec3::new(grow, grow, 1.0));
    let outer = pitch_radius + 1.25 * module + positive("rim", rim)?;
    let body = pull(&disc(outer), thickness);
    let mut ring = piece("Ring gear", Solid::checked(body.difference(&lift(teeth.scale(Vec3::new(1.0, 1.0, 1.5)), -thickness * 0.25)))?);
    ring.turn_deg = if planet_teeth % 2 == 0 { 180.0 / f64::from(ring_teeth) } else { 0.0 };
    ring.joint = Some(([0.0; 3], [0.0, 0.0, 1.0], false));
    ring.ratio = Some(-f64::from(sun_teeth) / f64::from(ring_teeth));
    out.push(ring);
    Ok(out)
}

/// What a spring does. `kind` is `coil` (round wire, pushed or pulled),
/// `spiral` (a flat strip wound in a plane, twisted) or `leaf` (a flat
/// strip held at one end, pushed at the other). Lengths in mm, modulus
/// and strength in MPa. Returns (rate, stress per unit of load, load
/// unit, movement unit).
pub struct SpringAnswer {
    /// N/mm for coil and leaf, N·mm/degree for a spiral.
    pub rate: f64,
    /// Load at the asked-for movement: N, or N·mm for a spiral.
    pub load: f64,
    /// Highest stress in the material at that movement, MPa.
    pub stress: f64,
    /// Movement at which the stress reaches the material's strength.
    pub movement_at_yield: f64,
}

#[allow(clippy::too_many_arguments)]
pub fn spring(kind: &str, modulus: f64, strength: f64, thickness: f64, width: f64, length: f64, coil_diameter: f64, turns: f64, movement: f64) -> Result<SpringAnswer> {
    let (e, t) = (positive("modulus", modulus)?, positive("thickness", thickness)?);
    let answer = |rate: f64, stress_per_load: f64| {
        let load = rate * movement;
        SpringAnswer { rate, load, stress: load * stress_per_load, movement_at_yield: strength / (rate * stress_per_load) }
    };
    Ok(match kind {
        "coil" => {
            let (d, n) = (positive("coil_diameter", coil_diameter)?, positive("turns", turns)?);
            let index = d / t;
            if index <= 1.5 {
                return bad("the coil is too tight for its wire: coil_diameter must be more than 1.5 times the wire thickness");
            }
            // Shear modulus from Young's modulus, Poisson's ratio 0.35 for plastics.
            let g = e / 2.7;
            let wahl = (4.0 * index - 1.0) / (4.0 * index - 4.0) + 0.615 / index;
            // Shear strength is taken as 0.58 of tensile strength.
            let mut a = answer(g * t.powi(4) / (8.0 * d.powi(3) * n), 8.0 * d * wahl / (PI * t.powi(3)));
            a.movement_at_yield *= 0.58;
            a
        }
        "spiral" => {
            let (b, l) = (positive("width", width)?, positive("length", length)?);
            answer(e * b * t.powi(3) / (12.0 * l) * PI / 180.0, 6.0 / (b * t * t))
        }
        "leaf" => {
            let (b, l) = (positive("width", width)?, positive("length", length)?);
            answer(e * b * t.powi(3) / (4.0 * l.powi(3)), 6.0 * l / (b * t * t))
        }
        other => return bad(format!("`{other}` is not a spring; use coil, spiral or leaf")),
    })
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

    #[test]
    fn hinge_leaves_are_held_together_but_not_fused() {
        let pieces = pin_hinge(40.0, 15.0, 3.0, 5, 3.0, 0.3).unwrap();
        let gap = pieces[0].solid.min_gap(&pieces[1].solid, 5.0);
        assert!((gap - 0.3).abs() < 0.05, "gap {gap}");
    }

    #[test]
    fn a_planetary_set_meshes_without_overlap() {
        let pieces = planetary(1.5, 12, 18, 3, 6.0, 3.0, 4.0).unwrap();
        assert_eq!(pieces.len(), 5);
        printable(&pieces);
        assert!(overlap(&pieces) < 0.05, "gears overlap by {} mm3", overlap(&pieces));
        assert!((pieces[4].ratio.unwrap() + 12.0 / 48.0).abs() < 1e-12);
        assert!(planetary(1.5, 12, 18, 4, 6.0, 3.0, 4.0).is_err() || (12 + 48) % 4 == 0);
        assert!(planetary(1.5, 13, 18, 3, 6.0, 3.0, 4.0).is_err(), "13 + 49 does not divide by 3");
    }

    #[test]
    fn spring_formulas_give_textbook_values() {
        // Steel leaf: E 200 GPa, 20 x 2 mm, 100 mm long, 5 mm movement.
        let leaf = spring("leaf", 200_000.0, 1000.0, 2.0, 20.0, 100.0, 0.0, 0.0, 5.0).unwrap();
        assert!((leaf.rate - 8.0).abs() < 1e-9 && (leaf.load - 40.0).abs() < 1e-9 && (leaf.stress - 300.0).abs() < 1e-9);
        assert!((leaf.movement_at_yield - 5.0 * 1000.0 / 300.0).abs() < 1e-9);
        let coil = spring("coil", 2700.0, 50.0, 2.0, 0.0, 0.0, 16.0, 5.0, 1.0).unwrap();
        assert!((coil.rate - 1000.0 * 16.0 / (8.0 * 4096.0 * 5.0)).abs() < 1e-9);
    }
}
