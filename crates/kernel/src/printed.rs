//! Parts to print that go with bought ones: belt pulleys, knobs, collars,
//! couplers, hubs, feet, handles, cable clips and corner brackets.
//!
//! Each is built standing or lying as it prints, on Z = 0.

use std::f64::consts::{PI, TAU};

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::bought::{self, Bought, set_screw};
use crate::components::{bore_shape, boxy, circle_of, disc, pull, rod, rounded};
use crate::drives::{GT2, pulley_profile, pulley_radius};
use crate::fasteners::{MetricSize, info};
use crate::mesh::Solid;
use crate::shaft_bore::{BoreShape, Shaft};
use crate::{KernelError, Result, positive};

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

fn check(name: &str, v: f64, lo: f64, hi: f64) -> Result<f64> {
    if v.is_finite() && v >= lo - 1e-9 && v <= hi + 1e-9 { Ok(v) } else { bad(format!("`{name}` is {} to {} mm", r(lo), r(hi))) }
}

fn r(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

// ---------------------------------------------------------------------------
// The hole for a shaft
// ---------------------------------------------------------------------------

/// The shaft hole of a printed part, with the set screw towards +Y.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bore {
    /// Diameter of the shaft itself; from flat to flat for hex and square.
    pub shaft: f64,
    /// Its shape, and the space around it.
    pub how: Shaft,
}

impl Bore {
    /// `flat` is measured as on [`Shaft`]. Without it a D shaft is taken to
    /// be half a millimetre flatter than round, as the common 3, 5 and 6 mm
    /// motor shafts are.
    pub fn parse(kind: &str, shaft: f64, flat: Option<f64>, gap: f64) -> Result<Bore> {
        check("bore", shaft, 1.0, 60.0)?;
        let Some(shape) = BoreShape::parse(kind) else {
            return bad(format!("`{kind}` is not a kind of shaft hole; use {}", BoreShape::ALL.map(|b| b.name()).join(", ")));
        };
        let flat = match shape {
            BoreShape::D => Some(flat.unwrap_or(crate::shaft_bore::usual_flat(shaft))),
            BoreShape::DoubleD => flat,
            _ => None,
        };
        let bore = Bore { shaft, how: Shaft { shape, flat, clearance: gap } };
        bore.how.section(shaft)?;
        Ok(bore)
    }

    pub fn gap(&self) -> f64 {
        self.how.clearance
    }

    /// The circle the hole fits into.
    pub fn size(&self) -> f64 {
        2.0 * self.how.reach(self.shaft)
    }

    /// From the middle to where the set screw meets the shaft.
    fn towards_screw(&self) -> f64 {
        crate::shaft_bore::reach_along(&self.shape(), 90.0)
    }

    pub fn shape(&self) -> CrossSection {
        // Checked when it was made.
        self.how.section(self.shaft).unwrap_or_default().rotate(90.0)
    }
}

/// A hole across the axis at height `z`, from the middle out along `turn`
/// degrees from +X. For set screws.
fn radial(d: f64, out: f64, z: f64, turn: f64) -> Manifold {
    pull(&bore_shape(d, 0.0, false), 0.0, out).rotate(0.0, 90.0, turn).translate(Vec3::new(0.0, 0.0, z))
}

pub(crate) fn metric(size: &str) -> Result<crate::fasteners::FastenerInfo> {
    Ok(info(MetricSize::parse(size)?))
}

fn done(m: Manifold) -> Result<Solid> {
    Solid::checked(m)
}

// ---------------------------------------------------------------------------
// Belts and pulleys
// ---------------------------------------------------------------------------

/// Pitch diameter of a toothed pulley.
pub fn pitch_diameter(teeth: u32, pitch: f64) -> f64 {
    f64::from(teeth) * pitch / PI
}

#[derive(Clone, Debug)]
pub struct Pulley {
    /// `gt2`, `v` or `round`.
    pub kind: String,
    /// GT2 only.
    pub teeth: u32,
    /// V and round belts: outside diameter.
    pub diameter: f64,
    /// Width of a GT2 belt, top width of a V-belt, thickness of a round one.
    pub belt: f64,
    pub flanges: bool,
    pub bore: Bore,
    /// Height of the hub with the set screw; 0 for none.
    pub hub: f64,
    pub screw: String,
    /// Extra room in the tooth grooves, mm per side.
    pub ease: f64,
}

/// A pulley, the diameter its belt runs at, and its set screw.
pub fn pulley(p: &Pulley) -> Result<(Solid, f64, Option<Bought>)> {
    let screw = metric(&p.screw)?;
    check("hub", p.hub, 0.0, 60.0)?;
    if p.hub > 0.0 && p.hub < screw.diameter + 2.0 {
        return bad(format!("the hub has to be at least {} mm high for an {} set screw, or 0 for none", r(screw.diameter + 2.0), screw.name));
    }
    let (body, rim, runs_at, height) = match p.kind.as_str() {
        "gt2" => {
            if !(GT2.min_teeth..=200).contains(&p.teeth) {
                return bad(format!("a GT2 pulley has {} to 200 teeth", GT2.min_teeth));
            }
            let belt = check("belt_width", p.belt, 2.0, 50.0)?;
            check("ease", p.ease, 0.0, 0.3)?;
            let out = 2.0 * pulley_radius(&GT2, p.teeth);
            let root = out - 2.0 * (GT2.tooth_depth + p.ease);
            room_for_bore(&p.bore, root)?;
            let rim = pulley_profile(&GT2, p.teeth, p.ease)?;
            // Half a millimetre of room on each side of the belt.
            let run = belt + 1.0;
            let (mut body, mut z) = (None, 0.0);
            let lip = out + 2.0 * (GT2.height - GT2.tooth_depth + 0.9);
            if p.flanges {
                body = Some(rod(lip, 0.0, 1.0));
                z = 1.0;
            }
            let teeth = pull(&rim, if p.flanges { z - 0.01 } else { z }, z + run);
            let mut body = body.map_or(teeth.clone(), |b: Manifold| b.union(&teeth));
            z += run;
            if p.flanges {
                // The upper flange widens at 45° so that it prints without
                // supports.
                let rise = (lip - root) / 2.0;
                body = body.union(&cone(root, lip, z - 0.01, z + rise)).union(&rod(lip, z + rise - 0.01, z + rise + 0.6));
                z += rise + 0.6;
            }
            (body, root, pitch_diameter(p.teeth, GT2.pitch), z)
        }
        "v" => {
            let (d, top) = (check("diameter", p.diameter, 12.0, 400.0)?, check("belt_width", p.belt, 3.0, 25.0)?);
            // The groove of a small V-belt wheel: 38° between its sides,
            // a little deeper than the belt. It runs on past the rim, so that
            // no skin is left over it.
            let depth = 0.75 * top + 1.0;
            let bottom = top - 2.0 * depth * 19f64.to_radians().tan();
            let wall = (0.25 * top).max(1.6);
            let root = d - 2.0 * depth;
            room_for_bore(&p.bore, root)?;
            let w = top + 2.0 * wall;
            let (z0, z1) = (wall + (top - bottom) / 2.0, wall + (top + bottom) / 2.0);
            let ring = [Vec2::new(root / 2.0, z0), Vec2::new(d / 2.0, wall), Vec2::new(d / 2.0 + 1.0, wall), Vec2::new(d / 2.0 + 1.0, wall + top), Vec2::new(d / 2.0, wall + top), Vec2::new(root / 2.0, z1)];
            let body = rod(d, 0.0, w).difference(&around(&ring, d));
            (body, root, d - 0.75 * top, w)
        }
        "round" => {
            let (d, belt) = (check("diameter", p.diameter, 8.0, 400.0)?, check("belt_width", p.belt, 1.0, 15.0)?);
            let half = belt * 0.55;
            let wall = (0.3 * belt).max(1.2);
            let root = d - 2.0 * half;
            room_for_bore(&p.bore, root)?;
            let w = 2.0 * (half + wall);
            // Half-round groove that opens a little towards the rim.
            let mut ring: Vec<Vec2> = (0..=16)
                .map(|i| {
                    let a = PI * f64::from(i) / 16.0;
                    Vec2::new(d / 2.0 - half * a.sin(), w / 2.0 - half * a.cos())
                })
                .collect();
            ring.extend([Vec2::new(d / 2.0 + 1.0, w / 2.0 + half), Vec2::new(d / 2.0 + 1.0, w / 2.0 - half)]);
            (rod(d, 0.0, w).difference(&around(&ring, d)), root, d - 2.0 * half + belt, w)
        }
        other => return bad(format!("`{other}` is not a kind of pulley; use gt2, v or round")),
    };
    let mut body = body;
    let mut top = height;
    let mut buy = None;
    if p.hub > 0.0 {
        let wide = (p.bore.size() + 2.0 * (screw.diameter * 1.3).max(3.0)).max(rim.min(p.bore.size() * 2.2));
        body = body.union(&rod(wide, height - 0.01, height + p.hub));
        top += p.hub;
        body = body.difference(&pull(&p.bore.shape(), -1.0, top + 1.0));
        body = body.difference(&radial(screw.tap_drill, wide, height + p.hub / 2.0, 90.0));
        buy = Some(set_screw(screw.diameter, wide / 2.0 - p.bore.towards_screw(), 1));
    } else {
        body = body.difference(&pull(&p.bore.shape(), -1.0, top + 1.0));
    }
    Ok((done(body)?, runs_at, buy))
}

/// Refuse a hole that leaves less than 1.2 mm of material.
fn room_for_bore(b: &Bore, inside: f64) -> Result<()> {
    // How much wider than the shaft its hole reaches: more for one with corners.
    let wide = 2.0 * Shaft { clearance: 0.0, ..b.how }.reach(b.shaft) / b.shaft;
    let most = (inside - 2.4 - (b.size() - wide * b.shaft)) / wide;
    if b.shaft > most { bad(format!("the shaft hole leaves too little material: at most {} mm fits here", r(most.max(0.0).floor_to(0.1)))) } else { Ok(()) }
}

trait FloorTo {
    fn floor_to(self, step: f64) -> f64;
}

impl FloorTo for f64 {
    fn floor_to(self, step: f64) -> f64 {
        (self / step + 1e-9).floor() * step
    }
}

fn cone(d0: f64, d1: f64, z0: f64, z1: f64) -> Manifold {
    let k = ((TAU * d0.max(d1) / 1.0).ceil() as i32 / 4 * 4).clamp(24, 128);
    Manifold::cylinder(z1 - z0, d0 / 2.0, d1 / 2.0, k).translate(Vec3::new(0.0, 0.0, z0))
}

/// A ring with the given cut face (radius, height).
fn around(face: &[Vec2], d: f64) -> Manifold {
    let k = ((TAU * d / 2.0 / 0.5).ceil() as i32 / 4 * 4).clamp(48, 180);
    let cs = CrossSection::new(vec![face.to_vec()]);
    let cs = if cs.area() < 0.0 || cs.is_empty() { CrossSection::new(vec![face.iter().rev().copied().collect()]) } else { cs };
    Manifold::revolve(&cs.to_polygons(), k, 360.0)
}

/// A belt around two pulleys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Belt {
    /// Length along the pitch line for the asked centre distance.
    pub length: f64,
    /// The belt to buy, in teeth, and the distance it sets.
    pub teeth: u32,
    pub centre: f64,
    /// Teeth of the smaller pulley the belt lies on.
    pub in_mesh: f64,
    /// Turns of the second pulley for one of the first.
    pub ratio: f64,
}

/// Exact length of an open belt around two circles.
pub fn open_belt(d1: f64, d2: f64, centre: f64) -> f64 {
    let (r1, r2) = (d1 / 2.0, d2 / 2.0);
    let lean = ((r2 - r1).abs() / centre).clamp(0.0, 1.0).asin();
    2.0 * centre * lean.cos() + PI * (r1 + r2) + 2.0 * lean * (r2 - r1).abs()
}

pub fn belt(teeth1: u32, teeth2: u32, centre: f64, pitch: f64) -> Result<Belt> {
    if !(8..=400).contains(&teeth1) || !(8..=400).contains(&teeth2) {
        return bad("a pulley has 8 to 400 teeth");
    }
    check("pitch", pitch, 0.5, 100.0)?;
    let (d1, d2) = (pitch_diameter(teeth1, positive("pitch", pitch)?), pitch_diameter(teeth2, pitch));
    let least = (d1 + d2) / 2.0 + 1.0;
    if !(centre.is_finite() && centre >= least && centre <= 20_000.0) {
        return bad(format!("the pulleys would touch: their shafts have to be at least {} mm apart", r((least * 10.0).ceil() / 10.0)));
    }
    let length = open_belt(d1, d2, centre);
    let mut teeth = (length / pitch).round() as u32;
    // The nearest belt may be too short for pulleys that almost touch.
    while f64::from(teeth) * pitch < open_belt(d1, d2, least) {
        teeth += 1;
    }
    let want = f64::from(teeth) * pitch;
    let (mut lo, mut hi) = (least, want);
    for _ in 0..80 {
        let mid = (lo + hi) / 2.0;
        if open_belt(d1, d2, mid) < want { lo = mid } else { hi = mid }
    }
    let exact = (lo + hi) / 2.0;
    let lean = ((d2 - d1).abs() / 2.0 / exact).asin();
    let in_mesh = f64::from(teeth1.min(teeth2)) * (PI - 2.0 * lean) / TAU;
    Ok(Belt { length, teeth, centre: exact, in_mesh, ratio: f64::from(teeth1) / f64::from(teeth2) })
}

// ---------------------------------------------------------------------------
// Knob, collar, coupler, hub
// ---------------------------------------------------------------------------

/// How a knob is held.
pub enum Hold {
    /// A nut pressed in from below, for a screw.
    Nut(String),
    /// A shaft with a set screw or a flat.
    Shaft(Bore),
}

/// The narrowest way across a knob between its grips.
fn knob_inside(d: f64, edge: f64, grips: u32) -> f64 {
    if grips > 0 { d - (PI * d / f64::from(grips) * 0.55).min(d * 0.3) } else { d - 2.0 * edge }
}

/// The width of the round edge of a knob.
fn knob_edge(d: f64, h: f64) -> f64 {
    (d * 0.04).clamp(0.6, 2.0).min(h / 4.0)
}

/// What a knob of these sizes takes: its nut, or the set screw that holds it
/// on a shaft without a flat.
pub fn knob_takes(diameter: f64, height: f64, grips: u32, hold: &Hold) -> Result<Option<Bought>> {
    Ok(match hold {
        Hold::Nut(size) => Some(Bought::new(bought::Kind::Nut, metric(size)?.diameter, 0.0, 1)),
        Hold::Shaft(b) if matches!(b.how.shape, BoreShape::Round | BoreShape::Keyway) => Some(set_screw(3.0, knob_inside(diameter, knob_edge(diameter, height), grips) / 2.0 - b.towards_screw(), 1)),
        Hold::Shaft(_) => None,
    })
}

pub fn knob(diameter: f64, height: f64, grips: u32, hold: &Hold) -> Result<Solid> {
    let (d, h) = (check("diameter", diameter, 10.0, 150.0)?, check("height", height, 5.0, 100.0)?);
    if grips != 0 && !(3..=40).contains(&grips) {
        return bad("`grips` is 3 to 40, or 0 for a round knob");
    }
    let mut face = disc(d);
    if grips > 0 {
        // Hollows for the fingers: as wide as the ridges between them.
        let step = PI * d / f64::from(grips);
        let hollow = (step * 0.55).min(d * 0.3);
        let at = d + hollow * 0.55;
        face = face.difference(&circle_of(&disc(hollow), at, grips));
    }
    let edge = knob_edge(d, h);
    let small = |by: f64| face.offset_with_params(-by, 1, 2.0, 16);
    let mut body = pull(&face, edge, h - edge);
    for (z0, z1, by) in [(0.0, edge / 2.0, edge), (edge / 2.0, edge, edge / 2.0), (h - edge, h - edge / 2.0, edge / 2.0), (h - edge / 2.0, h, edge)] {
        body = body.union(&pull(&small(by), z0 - if z0 > 0.0 { 0.01 } else { 0.0 }, z1 + if z1 < h { 0.01 } else { 0.0 }));
    }
    let inside = knob_inside(d, edge, grips);
    match hold {
        Hold::Nut(size) => {
            let i = metric(size)?;
            let across = i.nut_across_flats + 0.2;
            let corner = across / 3f64.sqrt() * 2.0;
            if corner + 2.4 > inside || i.nut_thickness + 3.0 > h {
                return bad(format!("this knob is too small for an {} nut: make it at least {} mm wide and {} mm high", i.name, r((corner + 2.4 + d - inside).ceil()), r((i.nut_thickness + 3.0).ceil())));
            }
            let hex = CrossSection::circle(corner / 2.0, 6);
            body = body.difference(&pull(&hex, -1.0, i.nut_thickness + 0.3));
            body = body.difference(&pull(&bore_shape(i.clearance_normal, 0.0, false), -1.0, h - 1.6));
        }
        Hold::Shaft(b) => {
            room_for_bore(b, inside)?;
            let deep = h - 1.6;
            body = body.difference(&pull(&b.shape(), -1.0, deep));
            if matches!(b.how.shape, BoreShape::Round | BoreShape::Keyway) {
                body = body.difference(&radial(info(MetricSize::M3).tap_drill, d, deep.min(8.0) / 2.0 + edge / 2.0, 90.0));
            }
        }
    }
    done(body)
}

fn tenth_up(v: f64) -> f64 {
    r((v * 10.0 - 1e-6).ceil() / 10.0)
}

/// The smallest outside diameter and width of a collar, mm.
pub fn collar_least(bore: &Bore, clamp: bool, screw: &str) -> Result<(f64, f64)> {
    let i = metric(screw)?;
    let wall = if clamp { 2.4 } else { (i.diameter * 1.2).max(2.4) };
    let slim = if clamp { i.nut_across_flats / 3f64.sqrt() * 2.0 + 1.6 } else { i.diameter + 2.0 };
    Ok((tenth_up(bore.size() + 2.0 * wall), tenth_up(slim)))
}

/// The smallest outside diameter and length of a coupler, mm.
pub fn coupler_least(first: &Bore, second: &Bore, flexible: bool, screw: &str) -> Result<(f64, f64)> {
    let i = metric(screw)?;
    let outer = first.size().max(second.size()) + 2.0 * (i.diameter * 1.2).max(2.4);
    Ok((tenth_up(outer), (2.0 * (i.diameter * 2.0 + 2.0) + if flexible { 14.0 } else { 0.0 }).ceil()))
}

/// What holds a collar: a screw and nut across its slit, or a set screw.
pub fn collar_takes(bore: &Bore, outer: f64, clamp: bool, screw: &str) -> Result<Vec<Bought>> {
    let i = metric(screw)?;
    Ok(if clamp { bought::bolted(i.diameter, 2.0 * ear_thick(&i) + SLIT, 1).to_vec() } else { vec![set_screw(i.diameter, outer / 2.0 - bore.towards_screw(), 1)] })
}

/// The thickness of each ear beside the slit of a collar.
fn ear_thick(i: &crate::fasteners::FastenerInfo) -> f64 {
    i.nut_thickness + 2.4
}

/// The set screws of a coupler: two at each end.
pub fn coupler_takes(first: &Bore, second: &Bore, outer: f64, screw: &str) -> Result<Vec<Bought>> {
    let i = metric(screw)?;
    let mut all = Vec::new();
    for bore in [first, second] {
        for turn in [90.0, 180.0] {
            bought::add(&mut all, &[set_screw(i.diameter, outer / 2.0 - crate::shaft_bore::reach_along(&bore.shape(), turn), 1)]);
        }
    }
    Ok(all)
}

/// A ring held on a shaft: by a set screw, or slit and clamped with a screw
/// and nut.
pub fn collar(bore: &Bore, outer: f64, width: f64, clamp: bool, screw: &str) -> Result<Solid> {
    let i = metric(screw)?;
    let ear = if clamp { i.nut_across_flats / 3f64.sqrt() * 2.0 + 1.6 } else { 0.0 };
    let (least, slim) = collar_least(bore, clamp, screw)?;
    if !(outer.is_finite() && outer >= least - 1e-9 && outer <= 200.0) {
        return bad(format!("the collar has to be at least {least} mm wide outside"));
    }
    if !(width.is_finite() && width >= slim - 1e-9 && width <= 100.0) {
        return bad(format!("an {} screw needs a collar at least {slim} mm long", i.name));
    }
    let mut body = disc(outer);
    if clamp {
        // Two ears beside a slit, with the screw across them.
        let out = outer / 2.0 + ear;
        let thick = ear_thick(&i);
        let across = 2.0 * thick + SLIT;
        body = body.union(&boxy(out, across).translate(Vec2::new(out / 2.0, 0.0)));
        body = body.difference(&boxy(out + 1.0, SLIT).translate(Vec2::new((out + 1.0) / 2.0, 0.0)));
        let solid = pull(&body.difference(&bore.shape().rotate(180.0)), 0.0, width);
        let (x, z) = (outer / 2.0 + ear / 2.0, width / 2.0);
        let through = pull(&bore_shape(i.clearance_normal, 0.0, false), -across, across).rotate(90.0, 0.0, 0.0).translate(Vec3::new(x, 0.0, z));
        let hex = CrossSection::circle((i.nut_across_flats + 0.2) / 3f64.sqrt(), 6).rotate(30.0);
        let trap = pull(&hex, across / 2.0 - i.nut_thickness, across).rotate(90.0, 0.0, 0.0).translate(Vec3::new(x, 0.0, z));
        return done(solid.difference(&through).difference(&trap));
    }
    let solid = pull(&body.difference(&bore.shape()), 0.0, width);
    done(solid.difference(&radial(i.tap_drill, outer, width / 2.0, 90.0)))
}

const SLIT: f64 = 2.0;

/// Joins two shafts end to end. A flexible one has slits that let it bend
/// where the shafts do not quite line up.
pub fn coupler(first: &Bore, second: &Bore, outer: f64, length: f64, flexible: bool, screw: &str) -> Result<Solid> {
    let i = metric(screw)?;
    let (least, short) = coupler_least(first, second, flexible, screw)?;
    if !(outer.is_finite() && outer >= least - 1e-9 && outer <= 150.0) {
        return bad(format!("the coupler has to be at least {} mm wide outside for its set screws", least));
    }
    let end = i.diameter * 2.0 + 2.0;
    let bend = if flexible { 14.0 } else { 0.0 };
    if !(length.is_finite() && length >= short - 1e-9 && length <= 300.0) {
        return bad(format!("the coupler has to be at least {} mm long", short));
    }
    let mut body = rod(outer, 0.0, length);
    // The wider hole runs through all the slits, so that the step between the
    // two leaves no thin rim beside one.
    let step = length / 2.0 + if first.size() > second.size() { bend / 2.0 } else { -bend / 2.0 };
    body = body.difference(&pull(&first.shape(), -1.0, step)).difference(&pull(&second.shape(), step - 0.01, length + 1.0));
    for (z, turn) in [(end / 2.0, 90.0), (end / 2.0, 180.0), (length - end / 2.0, 90.0), (length - end / 2.0, 180.0)] {
        body = body.difference(&radial(i.tap_drill, outer, z, turn));
    }
    if flexible {
        // Six slits; each leaves two bridges, a quarter turn from the last.
        let from = length / 2.0 - bend / 2.0;
        let bridge = (outer * 0.2).max(2.0);
        for k in 0..6 {
            let z = from + 1.0 + 2.2 * f64::from(k);
            let half = boxy(outer * 1.2, outer * 1.2).difference(&boxy(outer * 1.3, bridge)).rotate(90.0 * f64::from(k % 2));
            body = body.difference(&pull(&half, z, z + 1.0));
        }
    }
    done(body)
}

pub struct Hub {
    pub flange: f64,
    pub thickness: f64,
    pub hub: f64,
    pub height: f64,
    pub bore: Bore,
    pub screws: u32,
    pub screw: String,
}

impl Hub {
    /// The set screw in its neck.
    pub fn set_screw(&self) -> Bought {
        set_screw(3.0, self.hub / 2.0 - self.bore.towards_screw(), 1)
    }
}

/// A hub with a flange to screw a wheel or an arm to. Returns the solid and
/// the diameter of the screw circle.
pub fn hub(h: &Hub) -> Result<(Solid, f64)> {
    let i = metric(&h.screw)?;
    check("thickness", h.thickness, 1.2, 30.0)?;
    check("height", h.height, h.thickness + 5.0, 150.0)?;
    room_for_bore(&h.bore, h.hub)?;
    if !(2..=12).contains(&h.screws) {
        return bad("a hub has 2 to 12 screws");
    }
    let head = i.socket_head_diameter + 1.0;
    let least = h.hub + 2.0 * head + 2.0;
    if !(h.flange.is_finite() && h.flange >= least - 1e-9 && h.flange <= 300.0) {
        return bad(format!("the flange has to be at least {} mm wide for the screw heads beside the hub", r(least.ceil())));
    }
    let circle = (h.hub + h.flange) / 2.0;
    if PI * circle < f64::from(h.screws) * (head + 0.5) {
        return bad("the screws do not fit beside each other on this flange");
    }
    let plate = disc(h.flange).difference(&circle_of(&bore_shape(i.clearance_normal, 0.0, false), circle, h.screws));
    let body = pull(&plate, 0.0, h.thickness).union(&rod(h.hub, 0.0, h.height)).difference(&pull(&h.bore.shape(), -1.0, h.height + 1.0));
    let set = info(MetricSize::M3);
    let z = h.thickness + (h.height - h.thickness) / 2.0;
    Ok((done(body.difference(&radial(set.tap_drill, h.hub, z, 90.0)))?, circle))
}

// ---------------------------------------------------------------------------
// Foot, handle, clip, bracket
// ---------------------------------------------------------------------------

/// A round foot that narrows upward, with a sunk hole for its screw. It
/// prints on its sole, which is the wide side.
pub fn foot(diameter: f64, height: f64, screw: &str) -> Result<Solid> {
    let i = metric(screw)?;
    let (d, h) = (check("diameter", diameter, 8.0, 100.0)?, check("height", height, 4.0, 100.0)?);
    let head = i.socket_head_diameter + 1.0;
    let top = d * 0.8;
    if top < head + 2.4 || h < i.socket_head_height + 3.0 {
        return bad(format!("an {} screw needs a foot at least {} mm wide and {} mm high", i.name, r(((head + 2.4) / 0.8).ceil()), r((i.socket_head_height + 3.0).ceil())));
    }
    let edge = 0.8;
    let body = cone(d - 2.0 * edge, d, 0.0, edge).union(&cone(d, top, edge - 0.001, h));
    let sunk = h - 2.0_f64.max(h * 0.3).min(h - i.socket_head_height - 0.5);
    done(body.difference(&pull(&bore_shape(i.clearance_normal, 0.0, false), -1.0, h + 1.0)).difference(&rod(head, -1.0, sunk)))
}

/// A bow handle lying on its side, as it prints. `span` is between its two
/// screws, which go up into the legs.
pub fn handle(span: f64, height: f64, thick: f64, wide: f64, screw: &str) -> Result<Solid> {
    let i = metric(screw)?;
    let (t, w) = (check("thickness", thick, i.diameter + 2.4, 40.0)?, check("width", wide, i.diameter + 2.4, 60.0)?);
    let (s, h) = (check("span", span, 2.0 * t + 15.0, 400.0)?, check("height", height, t + 15.0, 150.0)?);
    let whole = rounded(s + t, 2.0 * h, (h * 0.5).min(s * 0.25)).difference(&rounded(s - t, 2.0 * (h - t), ((h * 0.5).min(s * 0.25) - t).max(1.0)));
    let upper = whole.intersection(&boxy(s + 2.0 * t, 2.0 * h).translate(Vec2::new(0.0, h)));
    let edge = 1.0_f64.min(w / 5.0);
    let slim = upper.offset_with_params(-edge / 2.0, 1, 2.0, 12).intersection(&boxy(s + 2.0 * t, 2.0 * h).translate(Vec2::new(0.0, h)));
    let body = pull(&slim, 0.0, edge).union(&pull(&upper, edge / 2.0, w - edge / 2.0)).union(&pull(&slim, w - edge, w));
    let deep = (4.0 * i.diameter).min(h - t / 2.0);
    let hole = pull(&bore_shape(i.tap_drill, 0.0, false), -1.0, deep).rotate(-90.0, 0.0, 0.0);
    let at = |x: f64| hole.translate(Vec3::new(x, 0.0, w / 2.0));
    done(body.difference(&at(s / 2.0)).difference(&at(-s / 2.0)))
}

/// A clip for a cable or a pipe, screwed down beside it. It lies on its
/// side, as it prints.
pub fn clip(cable: f64, width: f64, wall: f64, screw: &str) -> Result<Solid> {
    let i = metric(screw)?;
    let (c, wall) = (check("cable", cable, 2.0, 60.0)?, check("wall", wall, 1.2, 8.0)?);
    let washer = i.washer_outer;
    let w = check("width", width, i.washer_outer + 1.0, 80.0)?;
    let inner = c + 0.4;
    let ring = inner / 2.0 + wall;
    // The ring stands on the ground (Y = 0) and opens at the top: the mouth
    // is narrower than the cable, so it snaps in.
    let middle = Vec2::new(0.0, ring);
    let mut face = disc(2.0 * ring).translate(middle);
    let lug = washer + 1.5;
    face = face.union(&boxy(ring + lug, wall).translate(Vec2::new((ring + lug) / 2.0, wall / 2.0)));
    let mouth = 0.78 * c;
    face = face.difference(&disc(inner).translate(middle)).difference(&boxy(mouth, 2.0 * ring).translate(Vec2::new(0.0, 2.0 * ring)));
    let body = pull(&face, 0.0, w);
    let hole = pull(&bore_shape(i.clearance_normal, 0.0, false), -1.0, wall + 1.0).rotate(-90.0, 0.0, 0.0).translate(Vec3::new(ring + lug / 2.0, 0.0, w / 2.0));
    done(body.difference(&hole))
}

/// The thickest a corner bracket for a profile of this size can be, and how
/// much longer than it is thick its legs have to be.
pub fn bracket_limits(size: f64, screw: &str) -> Result<(f64, f64)> {
    let head = metric(screw)?.washer_outer + 0.6;
    Ok((((size - head) / 1.2).min(15.0), head + 1.0))
}

/// A corner bracket between two aluminium profiles: two plates at a right
/// angle with a rib on each side. Prints standing on one plate.
pub fn bracket(size: f64, leg: f64, thickness: f64, screw: &str) -> Result<Solid> {
    let i = metric(screw)?;
    let t = check("thickness", thickness, 2.0, 15.0)?;
    let rib = (t * 0.6).max(1.6);
    let (thickest, longer) = bracket_limits(size, screw)?;
    if size - 2.0 * rib < i.washer_outer + 0.6 {
        return bad(format!("the washer of an {} screw does not fit between the ribs of this bracket; make it at most {:.1} mm thick", i.name, (thickest * 10.0).floor() / 10.0));
    }
    let leg = check("leg", leg, t + longer, 150.0)?;
    let side = CrossSection::new(vec![vec![Vec2::new(0.0, 0.0), Vec2::new(leg, 0.0), Vec2::new(leg, t), Vec2::new(t, leg), Vec2::new(0.0, leg)]]);
    let ell = boxy(leg, t).translate(Vec2::new(leg / 2.0, t / 2.0)).union(&boxy(t, leg).translate(Vec2::new(t / 2.0, leg / 2.0)));
    // Drawn on its side, then stood up so that one plate lies on the bed.
    let body = pull(&ell, 0.0, size).union(&pull(&side, 0.0, rib)).union(&pull(&side, size - rib, size));
    let body = body.rotate(90.0, 0.0, 0.0).translate(Vec3::new(0.0, size / 2.0, 0.0));
    let at = t + (leg - t) / 2.0;
    let hole = bore_shape(i.clearance_normal, 0.0, false);
    let down = pull(&hole, -1.0, t + 1.0).translate(Vec3::new(at, 0.0, 0.0));
    let back = pull(&hole, -1.0, t + 1.0).rotate(0.0, 90.0, 0.0).translate(Vec3::new(0.0, 0.0, at));
    done(body.difference(&down).difference(&back))
}

