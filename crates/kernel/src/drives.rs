//! Belt and chain drives: the wheels with their true tooth form, the way
//! the belt runs round them, its length in whole teeth or links and the
//! distance of the shafts that goes with it.
//!
//! Everything is worked out in the plane of the drive: X and Y in mm, the
//! first wheel drives and turns anticlockwise.

use std::f64::consts::{PI, TAU};
use std::sync::{Arc, Mutex};

use glam::{DVec2, DVec3};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::OpType;
use serde::{Deserialize, Serialize};

use crate::mesh::Solid;
use crate::{KernelError, Result, TriMesh, positive};

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

/// A toothed belt, seen from the side. Lengths in mm.
pub struct ToothedBelt {
    pub name: &'static str,
    pub pitch: f64,
    /// From the land between the teeth to the cord, which keeps its length.
    pub cord: f64,
    pub tooth_depth: f64,
    /// Whole height, back to tooth tip.
    pub height: f64,
    flank: Flank,
    tip_radius: f64,
    /// Rounding between tooth and land.
    root_radius: f64,
    /// Fewest teeth on a pulley: with less the belt is bent too sharply.
    pub min_teeth: u32,
}

/// The sides of a belt tooth.
enum Flank {
    /// An arc: its middle from the middle of the tooth (negative: the far
    /// side), on the land, and its radius.
    Arc(f64, f64),
    /// Straight, leaning this many degrees out towards the land.
    Lean(f64),
}

/// GT2 with 2 mm pitch, every number from the drawing of the belt that
/// Adafruit publishes (cdn-shop.adafruit.com/datasheets/gt2tooth.jpg). The
/// arcs meet each other smoothly with exactly these.
pub const GT2: ToothedBelt = ToothedBelt { name: "GT2", pitch: 2.0, cord: 0.254, tooth_depth: 0.75, height: 1.38, flank: Flank::Arc(-0.4, 1.0), tip_radius: 0.555, root_radius: 0.15, min_teeth: 12 };

/// HTD with 5 mm pitch (ISO 13050). Depth, height, both radii and the 14°
/// between the sides are from the table of a belt maker (Protorque, "Section
/// dimensions"), the cord from the pulleys of another (ContiTech: pitch
/// diameter 31.83, outside 30.69). The height is 3.6 to 3.8 between makers.
pub const HTD5M: ToothedBelt = ToothedBelt { name: "HTD 5M", pitch: 5.0, cord: 0.5715, tooth_depth: 2.06, height: 3.8, flank: Flank::Lean(7.0), tip_radius: 1.49, root_radius: 0.42, min_teeth: 14 };

/// A roller chain (ISO 606, ANSI B29.1). Lengths in mm.
pub struct RollerChain {
    pub name: &'static str,
    pub pitch: f64,
    pub roller: f64,
    /// Between the inner plates.
    pub inner_width: f64,
    pub pin: f64,
    pub plate: f64,
    pub plate_height: f64,
    /// Smallest breaking load, N (ANSI B29.1).
    pub breaking_load: f64,
}

/// Pin, plate thickness and plate height differ a little between makers;
/// they are only used to draw the chain.
pub const ANSI25: RollerChain = RollerChain { name: "ANSI 25 (04C)", pitch: 6.35, roller: 3.30, inner_width: 3.18, pin: 2.31, plate: 0.75, plate_height: 6.0, breaking_load: 3470.0 };
pub const ANSI35: RollerChain = RollerChain { name: "ANSI 35 (06C)", pitch: 9.525, roller: 5.08, inner_width: 4.77, pin: 3.58, plate: 1.25, plate_height: 9.0, breaking_load: 7830.0 };

#[derive(Clone, Copy)]
pub enum Kind {
    Toothed(&'static ToothedBelt),
    /// A round cord of this diameter in V grooves.
    Round(f64),
    Chain(&'static RollerChain),
}

// ---- small shapes -----------------------------------------------------------

fn v(p: DVec2) -> Vec2 {
    Vec2::new(p.x, p.y)
}

fn section(points: Vec<DVec2>) -> CrossSection {
    CrossSection::new(vec![crate::profile::ccw(points.into_iter().map(v).collect())])
}

pub(crate) fn pull(cs: &CrossSection, from: f64, to: f64) -> Manifold {
    Manifold::extrude(&cs.to_polygons(), to - from, 0, 0.0, Vec2::new(1.0, 1.0)).translate(Vec3::new(0.0, 0.0, from))
}

fn round_steps(radius: f64) -> i32 {
    ((TAU * radius / 0.7).ceil() as i32).clamp(24, 180)
}

/// A disc whose corners are on the radius.
pub(crate) fn disc(radius: f64) -> CrossSection {
    CrossSection::circle(radius, round_steps(radius))
}

/// A round opening whose flats are on the radius, so that a round part of
/// that size does pass.
pub(crate) fn opening(radius: f64) -> CrossSection {
    let n = round_steps(radius);
    CrossSection::circle(radius / (PI / f64::from(n)).cos(), n)
}

/// A solid turned on a lathe, from (radius, height) going round it.
pub(crate) fn lathe(outline: &[(f64, f64)]) -> Manifold {
    let widest = outline.iter().map(|p| p.0).fold(0.0, f64::max);
    let cs = section(outline.iter().map(|p| DVec2::new(p.0, p.1)).collect());
    Manifold::revolve(&cs.to_polygons(), round_steps(widest), 360.0)
}

/// The hole for the shaft. All drives use this one.
pub(crate) fn bored(body: Manifold, bore: f64, low: f64, high: f64) -> Manifold {
    if bore > 0.0 { body.difference(&pull(&opening(bore / 2.0), low - 1.0, high + 1.0)) } else { body }
}

// ---- tooth forms ------------------------------------------------------------

fn arc(out: &mut Vec<DVec2>, centre: DVec2, radius: f64, from: f64, to: f64, steps: usize) {
    out.extend((0..=steps).map(|i| centre + DVec2::from_angle(from + (to - from) * i as f64 / steps as f64) * radius));
}

/// One tooth of a belt: across it and down from the land, from the one side
/// to the other.
pub fn belt_tooth(b: &ToothedBelt) -> Vec<DVec2> {
    let (tip, r) = (DVec2::new(0.0, b.tooth_depth - b.tip_radius), b.root_radius);
    let mut half = Vec::new();
    match b.flank {
        Flank::Arc(x, flank) => {
            let middle = DVec2::new(x, 0.0);
            let corner = DVec2::new(x + ((flank + r).powi(2) - r * r).sqrt(), r);
            let meet = (middle - corner).to_angle().rem_euclid(TAU);
            arc(&mut half, corner, r, 1.5 * PI, meet, 4);
            let join = (tip - middle).to_angle();
            arc(&mut half, middle, flank, meet - PI, join, 4);
            arc(&mut half, tip, b.tip_radius, join, PI / 2.0, 6);
        }
        Flank::Lean(degrees) => {
            // The side touches both the round tip and the rounding.
            let lean = degrees.to_radians();
            let corner = DVec2::new((b.tip_radius + r + (tip.y - r) * lean.sin()) / lean.cos(), r);
            arc(&mut half, corner, r, 1.5 * PI, PI + lean, 4);
            arc(&mut half, tip, b.tip_radius, lean, PI / 2.0, 8);
        }
    }
    half.dedup_by(|a, b| a.distance(*b) < 1e-6);
    let other: Vec<DVec2> = half.iter().rev().skip(1).map(|p| DVec2::new(-p.x, p.y)).collect();
    half.extend(other);
    half
}

/// Outer radius of a pulley: the cord runs above it.
pub fn pulley_radius(b: &ToothedBelt, teeth: u32) -> f64 {
    b.pitch * f64::from(teeth) / TAU - b.cord
}

/// The outline of a toothed pulley. A groove is at angle 0. `play` is the
/// room on each side of a belt tooth. The one place this form comes from.
pub fn pulley_profile(b: &ToothedBelt, teeth: u32, play: f64) -> Result<CrossSection> {
    if !(b.min_teeth..=400).contains(&teeth) {
        return bad(format!("a {} pulley needs {} to 400 teeth: a smaller one bends the belt too sharply", b.name, b.min_teeth));
    }
    let outer = pulley_radius(b, teeth);
    let mut groove: Vec<DVec2> = belt_tooth(b).into_iter().map(|p| DVec2::new(outer - p.y, p.x)).collect();
    // Open to the outside.
    let (first, last) = (groove[0].y, groove[groove.len() - 1].y);
    groove.push(DVec2::new(outer + 1.0, last));
    groove.push(DVec2::new(outer + 1.0, first));
    let mut groove = section(groove);
    if play > 0.0 {
        groove = groove.offset(play);
    }
    let step = 360.0 / f64::from(teeth);
    let all: Vec<CrossSection> = (0..teeth).map(|k| groove.rotate(step * f64::from(k))).collect();
    let body = CrossSection::circle(outer, (teeth * 6) as i32);
    Ok(body.difference(&CrossSection::batch_boolean(&all, OpType::Add)))
}

/// The circles of a sprocket, mm (ISO 606).
#[derive(Clone, Copy, Debug)]
pub struct SprocketSizes {
    /// Radius of the circle the pins run on.
    pub pitch_radius: f64,
    pub tip_radius: f64,
    pub root_radius: f64,
    /// Room for a hub beside the plates of the chain.
    pub hub_radius: f64,
    /// Thickness of the teeth.
    pub width: f64,
}

pub fn sprocket_sizes(c: &RollerChain, teeth: u32) -> SprocketSizes {
    let z = f64::from(teeth);
    let d = c.pitch / (PI / z).sin();
    // Between the largest and the smallest tip circle of the standard.
    let (most, least) = (d + 1.25 * c.pitch - c.roller, d + c.pitch * (1.0 - 1.6 / z) - c.roller);
    SprocketSizes {
        pitch_radius: d / 2.0,
        tip_radius: (most + least) / 4.0,
        root_radius: (d - c.roller) / 2.0,
        hub_radius: (c.pitch / (PI / z).tan() - 1.04 * c.plate_height - 0.76) / 2.0,
        width: 0.91 * c.inner_width,
    }
}

/// The outline of a sprocket after ISO 606: a seat for the roller and
/// rounded flanks, each half way between the two limits of the standard.
/// A gap is at angle 0. `play` widens the seats.
pub fn sprocket_profile(c: &RollerChain, teeth: u32, play: f64) -> Result<CrossSection> {
    if !(9..=150).contains(&teeth) {
        return bad("a sprocket needs 9 to 150 teeth");
    }
    let z = f64::from(teeth);
    let s = sprocket_sizes(c, teeth);
    let seat = 0.505 * c.roller + play;
    let half = (130.0 - 90.0 / z).to_radians() / 2.0;
    let flank = (0.12 * c.roller * (z + 2.0) + 0.008 * c.roller * (z * z + 180.0)) / 2.0;
    let roller = DVec2::new(s.pitch_radius, 0.0);
    let end = PI - half;
    let middle = roller + DVec2::from_angle(end) * (seat + flank);
    let start = end - PI;
    // Follow the flank until it is outside the wheel.
    let (mut lo, mut hi) = (start, 0.0);
    for _ in 0..40 {
        let a = (lo + hi) / 2.0;
        if (middle + DVec2::from_angle(a) * flank).length() < s.tip_radius + 0.5 { lo = a } else { hi = a }
    }
    let mut points = Vec::new();
    arc(&mut points, middle, flank, hi, start, 8);
    arc(&mut points, roller, seat, end, PI + half, 12);
    let below: Vec<DVec2> = points[..9].iter().rev().map(|p| DVec2::new(p.x, -p.y)).collect();
    points.extend(below);
    points.dedup_by(|a, b| a.distance(*b) < 1e-6);
    // Open to the outside.
    let side = points[0].y;
    points.push(DVec2::new(s.tip_radius + 2.0, -side));
    points.push(DVec2::new(s.tip_radius + 2.0, side));
    let gap = section(points);
    let step = 360.0 / z;
    let gaps: Vec<CrossSection> = (0..teeth).map(|k| gap.rotate(step * f64::from(k))).collect();
    Ok(CrossSection::circle(s.tip_radius, (teeth * 6) as i32).difference(&CrossSection::batch_boolean(&gaps, OpType::Add)))
}

// ---- wheels -----------------------------------------------------------------

/// Thickness of the lower rim of a pulley, mm.
const RIM: f64 = 1.2;

/// A wheel as it is printed, lying on its side, and where the middle of the
/// belt is above that side.
pub struct Wheel {
    pub solid: Solid,
    pub middle: f64,
    /// Everything of it is inside this radius.
    pub reach: f64,
}

/// The widest shaft hole a wheel has room for, mm.
pub fn largest_bore(kind: Kind, size: f64, play: f64) -> f64 {
    let root = match kind {
        Kind::Toothed(b) => pulley_radius(b, size as u32) - b.tooth_depth - play,
        Kind::Round(cord) => size / 2.0 - 0.6 * cord,
        Kind::Chain(c) => sprocket_sizes(c, size as u32).root_radius - play,
    };
    2.0 * (root - 1.2)
}

fn bore_fits(bore: f64, root: f64) -> Result<()> {
    if bore < 0.0 {
        return bad("the shaft hole cannot be negative");
    }
    if bore / 2.0 + 1.2 > root {
        return bad(format!("the shaft hole is too wide for this wheel: at most {:.1} mm", ((root - 1.2) * 20.0).floor() / 10.0));
    }
    Ok(())
}

/// Rims on both sides of a band of `width`. The upper one grows at 45
/// degrees, so nothing hangs in the air.
fn rimmed(teeth: &CrossSection, root: f64, rim: f64, width: f64, bore: f64) -> Result<Wheel> {
    let slope = rim - root;
    let top = RIM + width + slope + 0.8;
    let cone = lathe(&[(0.0, RIM + width), (root, RIM + width), (rim, RIM + width + slope), (rim, top), (0.0, top)]);
    let body = pull(&disc(rim), 0.0, RIM).union(&pull(teeth, RIM - 0.01, RIM + width + slope)).union(&cone);
    Ok(Wheel { solid: Solid::checked(bored(body, bore, 0.0, top))?, middle: RIM + width / 2.0, reach: rim })
}

fn band_width(belt: f64) -> f64 {
    belt + (belt * 0.1).max(0.6)
}

/// A pulley for a toothed belt `width` wide.
pub fn pulley(b: &ToothedBelt, teeth: u32, width: f64, bore: f64, rims: bool, play: f64) -> Result<Wheel> {
    let profile = pulley_profile(b, teeth, play)?;
    let outer = pulley_radius(b, teeth);
    let root = outer - b.tooth_depth - play;
    bore_fits(bore, root)?;
    let wide = band_width(positive("belt width", width)?);
    if rims {
        rimmed(&profile, root, outer + b.height - b.tooth_depth + 0.6, wide, bore)
    } else {
        Ok(Wheel { solid: Solid::checked(bored(pull(&profile, 0.0, wide), bore, 0.0, wide))?, middle: wide / 2.0, reach: outer })
    }
}

/// A smooth roller for the back of a belt.
fn roller(b: &ToothedBelt, radius: f64, width: f64, bore: f64) -> Result<Wheel> {
    bore_fits(bore, radius)?;
    rimmed(&disc(radius), radius, radius + b.height * 0.8, band_width(width), bore)
}

/// A pulley with a V groove of 90 degrees for a round belt. `diameter` is
/// that of the middle of the belt.
pub fn round_pulley(cord: f64, diameter: f64, bore: f64) -> Result<Wheel> {
    let (r, cord_r) = (positive("diameter", diameter)? / 2.0, positive("cord", cord)? / 2.0);
    if diameter < 4.0 * cord {
        return bad(format!("this wheel bends the belt too sharply: make it at least {:.0} mm", 4.0 * cord));
    }
    // The cord lies against both sides of the V, clear of its bottom.
    let (low, high) = (r - 1.2 * cord_r, r + 0.5 * cord_r);
    let half = |radius: f64| radius - (r - cord_r * 2f64.sqrt());
    bore_fits(bore, low)?;
    let edge = half(high) + 1.0;
    let body = lathe(&[(0.0, 0.0), (high, 0.0), (high, edge - half(high)), (low, edge - half(low)), (low, edge + half(low)), (high, edge + half(high)), (high, 2.0 * edge), (0.0, 2.0 * edge)]);
    Ok(Wheel { solid: Solid::checked(bored(body, bore, 0.0, 2.0 * edge))?, middle: edge, reach: high })
}

/// A sprocket with a hub on its upper side where the chain leaves room.
pub fn sprocket(c: &RollerChain, teeth: u32, bore: f64, play: f64) -> Result<Wheel> {
    let profile = sprocket_profile(c, teeth, play)?;
    let s = sprocket_sizes(c, teeth);
    bore_fits(bore, s.root_radius - play)?;
    let w = s.width;
    // The teeth are narrower at the tip, so the chain finds its way on. The
    // lower side is cut at 45 degrees only, to print without supports.
    let side = 0.13 * c.pitch;
    let t = s.tip_radius + 0.01;
    let mut outline = vec![(0.0, 0.0), (t - side, 0.0), (t, side)];
    // An arc of radius `pitch` that runs out into the upper side.
    let in_from = |less: f64| (c.pitch * c.pitch - (c.pitch - less).powi(2)).max(0.0).sqrt();
    for i in 0..=4 {
        let less = side * (1.0 - f64::from(i) / 4.0);
        outline.push((t - in_from(side) + in_from(less), w - less));
    }
    outline.push((0.0, w));
    let mut body = pull(&profile, 0.0, w).intersection(&lathe(&outline));
    let mut top = w;
    let hub = s.hub_radius.min((bore / 2.0 + (bore * 0.5).max(3.0)).max(5.0));
    if bore > 0.0 && hub >= bore / 2.0 + 1.5 {
        top = w + bore.max(6.0);
        body = body.union(&pull(&disc(hub), 0.0, top));
    }
    Ok(Wheel { solid: Solid::checked(bored(body, bore, 0.0, top))?, middle: w / 2.0, reach: s.tip_radius })
}

// ---- the way round the wheels -------------------------------------------------

/// A wheel as the belt sees it. `radius` is where the cord or the pins run:
/// negative when the wheel is on the outside of the loop. `around` is the
/// length of belt that goes once round it.
#[derive(Clone, Copy, Debug)]
pub struct Turn {
    pub at: DVec2,
    pub radius: f64,
    pub around: f64,
}

/// The way of the belt: from wheel 0 to wheel 1 and so on, back to wheel 0.
#[derive(Clone, Debug)]
pub struct Route {
    turns: Vec<Turn>,
    /// Straight run after each wheel: from, direction, length.
    runs: Vec<(DVec2, DVec2, f64)>,
    /// Angle where the belt meets each wheel, and how far it goes round.
    pub meets: Vec<(f64, f64)>,
    /// Length of belt at which it meets each wheel. Zero is where it leaves
    /// wheel 0.
    pub starts: Vec<f64>,
    pub length: f64,
}

/// Lead a belt round the wheels in this order, anticlockwise.
pub fn route(turns: &[Turn]) -> Result<Route> {
    let n = turns.len();
    if n < 2 {
        return bad("a belt needs at least two wheels");
    }
    let mut runs = Vec::with_capacity(n);
    for i in 0..n {
        let (a, b) = (turns[i], turns[(i + 1) % n]);
        let (d, h) = (b.at - a.at, b.radius - a.radius);
        if d.length() <= h.abs() + 1e-9 {
            return bad("two wheels stand too close together");
        }
        let long = (d.length_squared() - h * h).sqrt();
        let way = DVec2::from_angle(d.to_angle() - h.atan2(long));
        runs.push((a.at - way.perp() * a.radius, way, long));
    }
    let mut meets = vec![(0.0, 0.0); n];
    let mut total = 0.0;
    for i in 0..n {
        let (before, after) = (runs[(i + n - 1) % n].1, runs[i].1);
        let side = turns[i].radius.signum();
        let mut turn = (side * before.angle_to(after)).rem_euclid(TAU);
        if turn > TAU - 1e-9 {
            turn = 0.0;
        }
        // Two equal wheels turn the belt by half a turn each.
        total += side * turn;
        meets[i] = ((-before.perp() * side).to_angle(), turn);
    }
    if (total - TAU).abs() > 1e-6 || meets.iter().any(|m| m.1 < 1e-9) {
        return bad("the belt does not touch every wheel: one of them stands inside the loop");
    }
    let (mut starts, mut s) = (vec![0.0; n], 0.0);
    for i in 0..n {
        s += runs[i].2;
        let next = (i + 1) % n;
        starts[next] = s;
        s += meets[next].1 / TAU * turns[next].around;
    }
    Ok(Route { turns: turns.to_vec(), runs, meets, starts, length: s })
}

impl Route {
    /// The place and direction at a length of belt from where it leaves
    /// wheel 0.
    pub fn at(&self, s: f64) -> (DVec2, DVec2) {
        let s = s.rem_euclid(self.length);
        let n = self.turns.len();
        let mut from = 0.0;
        for i in 0..n {
            let (p, way, long) = self.runs[i];
            if s <= from + long {
                return (p + way * (s - from), way);
            }
            let next = (i + 1) % n;
            let t = self.turns[next];
            let round = self.meets[next].1 / TAU * t.around;
            if s <= from + long + round || i + 1 == n {
                let side = t.radius.signum();
                let a = self.meets[next].0 + side * (s - from - long) / t.around * TAU;
                let out = DVec2::from_angle(a);
                return (t.at + out * t.radius.abs(), out.perp() * side);
            }
            from += long + round;
        }
        (self.runs[0].0, self.runs[0].1)
    }

    /// Lengths of belt that show the whole way: the ends of the straight
    /// runs, and enough places on the wheels.
    fn stops(&self) -> Vec<f64> {
        let mut out = Vec::new();
        for (i, t) in self.turns.iter().enumerate() {
            let long = self.meets[i].1 / TAU * t.around;
            let steps = (self.meets[i].1.to_degrees() / 5.0).ceil().max(2.0) as usize;
            out.extend((0..=steps).map(|k| self.starts[i] + long * k as f64 / steps as f64));
        }
        out.iter_mut().for_each(|s| *s = s.rem_euclid(self.length));
        out.sort_by(f64::total_cmp);
        out.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
        if out.len() > 1 && out[out.len() - 1] > self.length - 1e-7 {
            out.pop();
        }
        out
    }

    /// Where the teeth or pins are, `pitch` apart and a multiple of `by` of
    /// them, `moved` mm on from where the belt was laid. On the wheels they
    /// are exactly in the gaps (see `phase`); what the way is longer or
    /// shorter than the belt goes into the free run after wheel 0.
    fn places(&self, pitch: f64, by: usize, moved: f64, most: usize) -> Vec<f64> {
        let count = (((self.length / (pitch * by as f64)).round().max(1.0) as usize) * by).min(most);
        let whole = count as f64 * pitch;
        let (long, over) = (self.runs[0].2, self.length - whole);
        let free = long - over;
        if free < 0.5 * long {
            // Far too long or too short: the same everywhere.
            return (0..count).map(|k| (k as f64 * pitch + moved).rem_euclid(whole) / whole * self.length).collect();
        }
        (0..count)
            .map(|k| {
                let u = (k as f64 * pitch + moved - over).rem_euclid(whole);
                if u < free { u * long / free } else { u + over }
            })
            .collect()
    }

    /// The loop moved sideways: towards the inside when positive.
    fn beside(&self, inwards: f64) -> CrossSection {
        section(self.stops().into_iter().map(|s| {
            let (p, way) = self.at(s);
            p + way.perp() * inwards
        }).collect())
    }

    /// How a wheel has to be turned so that its gaps meet the teeth, when
    /// one tooth is where the belt leaves wheel 0. Radians.
    fn phase(&self, i: usize) -> f64 {
        let t = self.turns[i];
        self.meets[i].0 - t.radius.signum() * self.starts[i] / t.around * TAU
    }
}

// ---- a whole drive ------------------------------------------------------------

/// What is asked for.
pub struct Setup {
    pub kind: Kind,
    /// Teeth of each wheel, or for a round belt its diameter in mm.
    pub sizes: Vec<f64>,
    pub shafts: Vec<DVec2>,
    /// The shafts are where they are. Otherwise the second of two moves
    /// until a belt fits.
    pub fixed: bool,
    pub idler: bool,
    pub bores: Vec<f64>,
    /// Width of a toothed belt, mm.
    pub width: f64,
    pub rims: bool,
    /// Room on each side of a belt tooth, or round a roller, mm.
    pub play: f64,
    /// Also make a toothed belt to be printed.
    pub printed: bool,
}

pub struct Placed {
    pub wheel: Wheel,
    pub at: DVec2,
    pub turn_deg: f64,
    /// Turns for each turn of the first wheel.
    pub ratio: f64,
    /// Teeth or rollers that hold, or degrees for a round belt.
    pub holds: f64,
    pub wrap_deg: f64,
    pub size: f64,
    pub idler: bool,
}

pub struct Drive {
    pub wheels: Vec<Placed>,
    /// What the belt or chain looks like, its middle at height 0. Not for
    /// printing.
    pub run: Solid,
    /// The same, to keep in a project.
    pub strand: Strand,
    /// A belt for printing, lying on the plate.
    pub printed: Option<Solid>,
    /// Length of the belt that is to be bought, mm, and its teeth or links.
    pub length: f64,
    pub count: Option<u32>,
    /// Length of the way round the wheels as they stand. Another number
    /// than `length` only when the shafts are fixed and there is no idler.
    pub way: f64,
    /// Between the first two shafts, and what would suit the belt exactly.
    pub distance: f64,
    pub right_distance: Option<f64>,
}

pub(crate) fn turn_of(kind: Kind, size: f64, at: DVec2) -> Turn {
    match kind {
        Kind::Toothed(b) => Turn { at, radius: b.pitch * size / TAU, around: b.pitch * size },
        Kind::Round(_) => Turn { at, radius: size / 2.0, around: PI * size },
        Kind::Chain(c) => Turn { at, radius: c.pitch / (2.0 * (PI / size).sin()), around: c.pitch * size },
    }
}

/// The belt's step: teeth or links come in whole numbers of these. A chain
/// closes only with an even number of links.
pub(crate) fn step_of(kind: Kind) -> Option<f64> {
    match kind {
        Kind::Toothed(b) => Some(b.pitch),
        Kind::Round(_) => None,
        Kind::Chain(c) => Some(2.0 * c.pitch),
    }
}

/// Length of a belt round two wheels by the formula in belt and chain
/// makers' books, which is exact to a few hundredths of a millimetre.
pub fn makers_length(kind: Kind, a: f64, b: f64, distance: f64) -> f64 {
    let (p, q) = (turn_of(kind, a, DVec2::ZERO).around, turn_of(kind, b, DVec2::ZERO).around);
    2.0 * distance + (p + q) / 2.0 + ((q - p) / TAU).powi(2) / distance
}

fn length_at(kind: Kind, a: f64, b: f64, distance: f64) -> Result<f64> {
    Ok(route(&[turn_of(kind, a, DVec2::ZERO), turn_of(kind, b, DVec2::new(distance, 0.0))])?.length)
}

/// The distance of two shafts for a belt of this length.
pub fn distance_for(kind: Kind, a: f64, b: f64, length: f64) -> Result<f64> {
    let (ra, rb) = (turn_of(kind, a, DVec2::ZERO).radius, turn_of(kind, b, DVec2::ZERO).radius);
    let (mut lo, mut hi) = ((ra - rb).abs() + 1e-6, length / 2.0);
    if lo >= hi || length_at(kind, a, b, lo)? > length {
        return bad("this belt is too short for the two wheels");
    }
    for _ in 0..80 {
        let c = (lo + hi) / 2.0;
        if length_at(kind, a, b, c)? < length { lo = c } else { hi = c }
    }
    Ok((lo + hi) / 2.0)
}

fn wheel_of(s: &Setup, i: usize) -> Result<Wheel> {
    let bore = s.bores.get(i).or(s.bores.last()).copied().unwrap_or(0.0);
    one_wheel(s.kind, s.sizes[i], bore, s.width, s.rims, s.play)
}

/// A wheel for a belt or chain of this kind.
pub(crate) fn one_wheel(kind: Kind, size: f64, bore: f64, width: f64, rims: bool, play: f64) -> Result<Wheel> {
    match kind {
        Kind::Toothed(b) => pulley(b, size as u32, width, bore, rims, play),
        Kind::Round(cord) => round_pulley(cord, size, bore),
        Kind::Chain(c) => sprocket(c, size as u32, bore, play),
    }
}

/// How far everything of the belt is from its cord.
fn half_height(kind: Kind) -> f64 {
    match kind {
        Kind::Toothed(b) => b.height,
        Kind::Round(cord) => cord / 2.0,
        Kind::Chain(c) => c.plate_height / 2.0,
    }
}

/// The least distance of two shafts that keeps the wheels apart.
pub fn least_distance(s: &Setup) -> Result<f64> {
    let own = |i: usize| -> f64 {
        let r = turn_of(s.kind, s.sizes[i], DVec2::ZERO).radius;
        match s.kind {
            Kind::Toothed(b) => r + b.height,
            Kind::Round(c) => r + c / 2.0,
            Kind::Chain(c) => r + c.plate_height / 2.0,
        }
    };
    Ok(own(0) + own(1) + 1.0)
}

/// Put an idler on the slack side, pressed in just as far as a belt of
/// whole length needs. Returns where, its size and the length.
fn idler(s: &Setup, turns: &[Turn], bore: f64) -> Result<(Turn, f64, f64)> {
    let plain = route(turns)?;
    let smallest = turns.iter().map(|t| t.radius).fold(f64::MAX, f64::min);
    let (size, radius, around) = match s.kind {
        Kind::Toothed(b) => {
            // On the back of the belt: smooth.
            let r = (smallest * 0.8).max(bore / 2.0 + 2.0).max(b.pitch * 3.0).min(b.pitch * 8.0f64.max(bore / b.pitch));
            let run = r + b.height - b.tooth_depth - b.cord;
            (2.0 * r, run, TAU * run)
        }
        Kind::Round(cord) => {
            let d = (smallest * 1.6).max(5.0 * cord).max(bore + 2.4 * cord + 4.0).min(16.0 * cord.max(bore / 8.0));
            (d, d / 2.0, PI * d)
        }
        Kind::Chain(c) => {
            let z = (9..=21).find(|z| sprocket_sizes(c, *z).root_radius - s.play > bore / 2.0 + 1.3 && *z >= 11).unwrap_or(21);
            let t = turn_of(s.kind, f64::from(z), DVec2::ZERO);
            (f64::from(z), t.radius, t.around)
        }
    };
    let (from, way, long) = plain.runs[0];
    let middle = from + way * (long / 2.0);
    let placed = |press: f64| Turn { at: middle - way.perp() * (radius - press), radius: -radius, around };
    let with = |press: f64| -> Result<f64> {
        let mut all = turns.to_vec();
        all.insert(1, placed(press));
        Ok(route(&all)?.length)
    };
    let no_room = || KernelError::InvalidDimension("there is no room for an idler between the wheels: put the shafts further apart or use smaller wheels".into());
    // Far enough in that the belt does lie on it.
    let least = (long * 0.04).max(1.5);
    let start = with(least).map_err(|_| no_room())?;
    let target = match step_of(s.kind) {
        Some(p) => (start / p - 1e-6).ceil() * p,
        None => start,
    };
    let (mut lo, mut hi) = (least, least);
    while with(hi).map_err(|_| no_room())? < target {
        hi += 1.0;
        if hi > long {
            return Err(no_room());
        }
    }
    for _ in 0..60 {
        let t = (lo + hi) / 2.0;
        if with(t)? < target { lo = t } else { hi = t }
    }
    let t = placed((lo + hi) / 2.0);
    // Clear of the wheels and of the other side of the belt.
    let mut all = turns.to_vec();
    all.insert(1, t);
    let r = route(&all)?;
    let reach = radius + half_height(s.kind);
    let near = turns.iter().any(|w| w.at.distance(t.at) < w.radius + reach + half_height(s.kind) + 0.5);
    let crossing = (2..all.len()).any(|i| {
        let (p, way, long) = r.runs[i];
        let k = (t.at - p).dot(way).clamp(0.0, long);
        (p + way * k).distance(t.at) < reach + half_height(s.kind) + 0.5
    });
    if near || crossing { Err(no_room()) } else { Ok((t, size, target)) }
}

/// Work out a drive and make its parts.
pub fn drive(s: &Setup) -> Result<Drive> {
    let n = s.shafts.len();
    if n < 2 || s.sizes.len() != n {
        return bad("a drive needs at least two wheels");
    }
    if !(0.0..=1.0).contains(&s.play) {
        return bad("the play must be 0 to 1 mm");
    }
    let mut wheels = (0..n).map(|i| wheel_of(s, i)).collect::<Result<Vec<_>>>()?;
    let mut shafts = s.shafts.clone();
    if n == 2 {
        let (least, now) = (least_distance(s)?, shafts[0].distance(shafts[1]));
        if now < least {
            return bad(format!("the wheels are in each other's way: the shafts must be at least {:.1} mm apart", (least * 10.0).ceil() / 10.0));
        }
    } else {
        for i in 0..n {
            for j in i + 1..n {
                if shafts[i].distance(shafts[j]) < wheels[i].reach + wheels[j].reach + 2.0 * half_height(s.kind) {
                    return bad("two of the shafts are too close together for these wheels");
                }
            }
        }
    }
    let turns = |shafts: &[DVec2]| -> Vec<Turn> { shafts.iter().zip(&s.sizes).map(|(at, size)| turn_of(s.kind, *size, *at)).collect() };
    let step = step_of(s.kind);
    let whole = |length: f64, step: f64| (length / step).round() * step;
    let mut right = None;
    let mut all = turns(&shafts);
    let mut sizes = s.sizes.clone();
    let mut length = route(&all)?.length;
    let mut way = length;
    let mut extra = None;
    if s.idler {
        let bore = s.bores.last().copied().unwrap_or(0.0);
        let (t, size, target) = idler(s, &all, bore)?;
        wheels.insert(1, match s.kind {
            Kind::Toothed(b) => roller(b, size / 2.0, s.width, bore)?,
            Kind::Round(cord) => round_pulley(cord, size, bore)?,
            Kind::Chain(c) => sprocket(c, size as u32, bore, s.play)?,
        });
        all.insert(1, t);
        sizes.insert(1, size);
        extra = Some(1);
        (length, way) = (target, target);
    } else if let Some(step) = step {
        let mut target = whole(length, step);
        if n == 2 {
            let mut c = distance_for(s.kind, s.sizes[0], s.sizes[1], target);
            while !s.fixed && c.as_ref().map_or(true, |c| *c < least_distance(s).unwrap_or(0.0)) && target < length + 3.0 * step {
                target += step;
                c = distance_for(s.kind, s.sizes[0], s.sizes[1], target);
            }
            let c = c?;
            right = Some(c);
            if !s.fixed {
                let along = (shafts[1] - shafts[0]).normalize_or(DVec2::X);
                shafts[1] = shafts[0] + along * c;
                all = turns(&shafts);
                way = target;
            }
        }
        length = target;
    }
    let r = route(&all)?;
    let lead = all[0].around;
    let mut placed = Vec::new();
    for (i, wheel) in wheels.into_iter().enumerate() {
        let t = all[i];
        let smooth = matches!(s.kind, Kind::Round(_)) || matches!(s.kind, Kind::Toothed(_)) && extra == Some(i);
        let wrap = r.meets[i].1;
        // No more turned than one tooth: the same picture, a smaller number.
        let pitch = TAU / if smooth { 1.0 } else { sizes[i] };
        let turn = if smooth { 0.0 } else { (r.phase(i) + pitch / 2.0).rem_euclid(pitch) - pitch / 2.0 };
        placed.push(Placed {
            wheel,
            at: t.at,
            turn_deg: turn.to_degrees(),
            ratio: t.radius.signum() * lead / t.around,
            holds: if smooth { wrap.to_degrees() } else { wrap / TAU * sizes[i] },
            wrap_deg: wrap.to_degrees(),
            size: sizes[i],
            idler: extra == Some(i),
        });
    }
    let reach: Vec<(DVec2, f64)> = placed.iter().map(|p| (p.at, p.wheel.reach)).collect();
    let count = match s.kind {
        Kind::Toothed(b) => Some((length / b.pitch).round() as u32),
        Kind::Round(_) => None,
        Kind::Chain(c) => Some((length / c.pitch).round() as u32),
    };
    let printed = match (s.kind, s.printed, count) {
        (Kind::Toothed(b), true, Some(teeth)) => Some(printed_belt(b, teeth, s.width)?),
        _ => None,
    };
    let strand = Strand {
        belt: match s.kind {
            Kind::Toothed(b) if b.pitch == HTD5M.pitch => "htd5m",
            Kind::Toothed(_) => "gt2",
            Kind::Round(_) => "round",
            Kind::Chain(c) if c.pitch == ANSI35.pitch => "35",
            Kind::Chain(_) => "25",
        }.into(),
        width: if let Kind::Round(cord) = s.kind { cord } else { s.width },
        length,
        wheels: all.iter().zip(&reach).map(|(t, r)| [t.at.x, t.at.y, t.radius, t.around, r.1]).collect(),
        moved: 0.0,
    };
    let run = strand.solid()?;
    let distance = placed[0].at.distance(placed[if extra.is_some() { 2 } else { 1 }].at);
    Ok(Drive { wheels: placed, run, strand, printed, length, count, way, distance, right_distance: right })
}

/// A belt or chain on its wheels: what a project keeps of it, and enough
/// to buy one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Strand {
    /// `gt2`, `htd5m`, `round`, or the ANSI number of a chain.
    pub belt: String,
    /// Width of a toothed belt, thickness of a round one, mm.
    pub width: f64,
    /// Length to buy, mm.
    pub length: f64,
    /// Each wheel: middle x and y, radius the cord runs at (negative on the
    /// outside of the loop), length of belt once round it, outer radius.
    pub wheels: Vec<[f64; 5]>,
    /// How far it has run from where it was laid, mm, the way it leaves the
    /// first wheel. Less than what it takes to look the same again.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub moved: f64,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// What the id of a stand-in begins with when it is a belt or chain.
const STRAND: &str = "strand:";

/// The longest belt or chain that is drawn, mm. Every tooth and link of it
/// is a piece of the picture.
const LONGEST: f64 = 100_000.0;

impl Strand {
    pub fn kind(&self) -> Result<Kind> {
        Ok(match self.belt.as_str() {
            "gt2" => Kind::Toothed(&GT2),
            "htd5m" => Kind::Toothed(&HTD5M),
            "round" => Kind::Round(self.width),
            "25" => Kind::Chain(&ANSI25),
            "35" => Kind::Chain(&ANSI35),
            other => return bad(format!("there is no belt called `{other}`")),
        })
    }

    pub fn id(&self) -> String {
        format!("{STRAND}{}", serde_json::to_string(self).unwrap_or_default())
    }

    /// The belt behind the id of a stand-in, when it is one.
    pub fn from_id(id: &str) -> Option<Strand> {
        serde_json::from_str(id.strip_prefix(STRAND)?).ok()
    }

    /// Teeth of a toothed belt or links of a chain.
    pub fn count(&self) -> Option<u32> {
        let pitch = match self.kind().ok()? {
            Kind::Toothed(b) => b.pitch,
            Kind::Round(_) => return None,
            Kind::Chain(c) => c.pitch,
        };
        Some((self.length / pitch).round() as u32)
    }

    pub fn name(&self) -> &'static str {
        match self.kind() {
            Ok(Kind::Toothed(b)) => b.name,
            Ok(Kind::Chain(c)) => c.name,
            _ => "round belt",
        }
    }

    /// What to ask for in a shop.
    pub fn to_buy(&self) -> String {
        match (self.kind(), self.count()) {
            (Ok(Kind::Toothed(b)), Some(n)) => format!("{} belt, closed, {n} teeth, {:.0} mm long, {} mm wide", b.name, self.length, self.width),
            (Ok(Kind::Chain(c)), Some(n)) => format!("{} roller chain, {n} links with a connecting link, {:.0} mm long", c.name, self.length),
            _ => format!("round belt {} mm thick, closed length {:.0} mm along its middle", self.width, self.length),
        }
    }

    fn route(&self) -> Result<Route> {
        route(&self.wheels.iter().map(|w| Turn { at: DVec2::new(w[0], w[1]), radius: w[2], around: w[3] }).collect::<Vec<_>>())
    }

    /// Length of the way round the wheels, mm.
    pub fn way(&self) -> Result<f64> {
        Ok(self.route()?.length)
    }

    /// After how many mm it looks the same again.
    pub fn repeats(&self) -> Result<f64> {
        Ok(match self.kind()? {
            Kind::Toothed(b) => b.pitch,
            // Every second link is another one.
            Kind::Chain(c) => 2.0 * c.pitch,
            Kind::Round(_) => self.way()?,
        })
    }

    /// How far it runs when a wheel turns by so many degrees, mm. A wheel
    /// on the outside of the loop turns the other way.
    pub fn run_by(&self, wheel: usize, degrees: f64) -> f64 {
        self.wheels.get(wheel).map_or(0.0, |w| degrees / 360.0 * w[3] * w[2].signum())
    }

    /// The same belt, so many mm on from where it was laid.
    pub fn moved_to(&self, mm: f64) -> Result<Strand> {
        let round = self.repeats()?;
        // Whole turns leave no dust behind.
        let moved = (mm.rem_euclid(round) * 1e6).round() / 1e6;
        Ok(Strand { moved: if moved.is_finite() && moved < round - 1e-6 { moved } else { 0.0 }, ..self.clone() })
    }

    /// How each wheel has to be turned so that its gaps meet the teeth.
    pub(crate) fn phases(&self) -> Result<Vec<f64>> {
        let r = self.route()?;
        Ok((0..self.wheels.len()).map(|i| r.phase(i)).collect())
    }

    /// What it looks like, its middle at height 0: the surface and the edges
    /// drawn on it, without making a solid of it. A belt that runs is drawn
    /// many times a second, and this takes a small part of the time.
    pub fn looks(&self) -> Result<Looks> {
        // These numbers may come from a file, and anything can stand there.
        if self.wheels.iter().any(|w| w.iter().any(|v| !v.is_finite()) || w[2] == 0.0 || w[3] <= 0.0) {
            return bad("a wheel of this belt has a size that cannot be: its radius and the length around it must be more than 0");
        }
        if !self.moved.is_finite() {
            return bad("this belt cannot have moved that far");
        }
        let r = self.route()?;
        if !(r.length > 0.0 && r.length <= LONGEST) {
            return bad(format!("this belt would be {:.0} mm long: at most {LONGEST:.0} mm here", r.length));
        }
        let flat = || bad("shape has no volume");
        match self.kind()? {
            Kind::Toothed(_) if !(self.width > 0.0 && self.width.is_finite()) => flat(),
            Kind::Round(cord) if !(cord != 0.0 && cord.is_finite()) => flat(),
            Kind::Toothed(b) => Ok(belt_run(b, &r, self.width, self.moved)),
            Kind::Round(cord) => Ok(cord_run(&r, cord, self.moved)),
            Kind::Chain(c) => chain_run(c, &r, self.moved),
        }
    }

    /// The room it takes up while it runs: a smooth ring round all wheels.
    pub(crate) fn band(&self) -> Result<Solid> {
        let (r, kind) = (self.route()?, self.kind()?);
        let high = match kind {
            Kind::Toothed(_) => self.width / 2.0,
            Kind::Round(cord) => cord / 2.0,
            Kind::Chain(c) => c.inner_width / 2.0 + 2.0 * c.plate + 0.43,
        };
        let thick = half_height(kind);
        // To the left of its way is the inside of the loop.
        let side = |off: f64| r.stops().into_iter().map(|s| { let (p, way) = r.at(s); p + way.perp() * off }).collect::<Vec<_>>();
        Solid::checked(pull(&section(side(-thick)), -high, high).difference(&pull(&section(side(thick)), -high - 1.0, high + 1.0)))
    }

    /// The same as a solid, made of the very surface that is drawn, so that
    /// the picture, the collision check and what is written to a file agree.
    pub fn solid(&self) -> Result<Solid> {
        Solid::from_mesh(&self.looks()?.mesh)
    }
}

// ---- what the belt looks like ---------------------------------------------------

/// The bend from which an edge is drawn on a part, degrees: the same as
/// for every other part.
const EDGE: f64 = 28.0;

/// The surface of a belt or chain, and the edges to draw on it: those that
/// `TriMesh::feature_edges` finds at 28 degrees.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Looks {
    pub mesh: TriMesh,
    pub edges: Vec<[[f64; 3]; 2]>,
}

/// A closed tube through rings of points that all go round it the same way.
fn tube<const N: usize>(rings: &[[DVec3; N]]) -> Looks {
    let n = rings.len();
    let mut mesh = TriMesh { positions: rings.iter().flatten().map(|p| p.to_array()).collect(), tris: Vec::with_capacity(2 * n * N) };
    let id = |i: usize, k: usize| ((i % n) * N + k % N) as u32;
    for i in 0..n {
        for k in 0..N {
            let (a, b, c, d) = (id(i, k), id(i + 1, k), id(i + 1, k + 1), id(i, k + 1));
            mesh.tris.push([a, b, c]);
            mesh.tris.push([a, c, d]);
        }
    }
    // Inside out when the rings go round the other way.
    if mesh.tris.iter().map(|t| mesh.p(t[0]).dot(mesh.p(t[1]).cross(mesh.p(t[2])))).sum::<f64>() < 0.0 {
        mesh.tris.iter_mut().for_each(|t| t.swap(1, 2));
    }
    let edges = mesh.feature_edges(EDGE);
    Looks { mesh, edges }
}

/// Cuts an outline that goes round anticlockwise into triangles, each
/// given by the numbers of its three corners, anticlockwise too.
fn in_triangles(outline: &[DVec2]) -> Vec<[u32; 3]> {
    let mut left: Vec<u32> = (0..outline.len() as u32).collect();
    let mut out = Vec::with_capacity(outline.len().saturating_sub(2));
    let p = |i: u32| outline[i as usize];
    while left.len() > 3 {
        let n = left.len();
        let corner = |k: usize| (left[(k + n - 1) % n], left[k], left[(k + 1) % n]);
        let bulge = |k: usize| {
            let (a, b, c) = corner(k);
            (p(b) - p(a)).perp_dot(p(c) - p(b))
        };
        // A corner that sticks out, with no other point in its triangle.
        let free = |k: usize| {
            let (a, b, c) = corner(k);
            bulge(k) > 1e-12 && !left.iter().any(|&q| q != a && q != b && q != c && [(a, b), (b, c), (c, a)].iter().all(|&(from, to)| (p(to) - p(from)).perp_dot(p(q) - p(from)) >= 0.0))
        };
        // None can only be found in an outline that crosses itself: then the sharpest goes.
        let k = (0..n).find(|k| free(*k)).unwrap_or_else(|| (0..n).max_by(|a, b| bulge(*a).total_cmp(&bulge(*b))).unwrap_or(0));
        let (a, b, c) = corner(k);
        out.push([a, b, c]);
        left.remove(k);
    }
    if let [a, b, c] = left[..] {
        out.push([a, b, c]);
    }
    out
}

/// The belt as a band just clear of the pulleys, its teeth a little smaller
/// than the grooves they lie in. Its surface is laid directly, without
/// cutting an outline out of a sheet: the back and the toothed side stand
/// up between the same points as ever, and the two flat faces are a strip
/// between the back and the feet of the teeth, with the face of a tooth,
/// cut into triangles once for all of them, on each pair of feet.
fn belt_run(b: &ToothedBelt, r: &Route, width: f64, moved: f64) -> Looks {
    let back = b.height - b.tooth_depth - b.cord;
    let land = 0.6 * b.cord;
    // Every second point is enough to look at, and quicker while it runs.
    let form: Vec<DVec2> = belt_tooth(b).into_iter().rev().step_by(2).collect();
    let deep = (b.cord + b.tooth_depth - 0.06 - land) / b.tooth_depth;
    let reach = form.iter().map(|q| q.x.abs()).fold(1e-9, f64::max);
    let mut teeth = r.places(b.pitch, 1, moved, 60_000);
    teeth.sort_by(f64::total_cmp);
    let (count, each) = (teeth.len(), form.len());
    let mut inside = Vec::with_capacity(count * each);
    for (k, s) in teeth.iter().enumerate() {
        // Teeth that were pushed together are drawn narrower, not into each other.
        let before = if k == 0 { s + r.length - teeth[count - 1] } else { s - teeth[k - 1] };
        let after = if k + 1 == count { teeth[0] + r.length - s } else { teeth[k + 1] - s };
        let wide = (0.49 * before.min(after) / reach).min(0.9);
        let (p, way) = r.at(*s);
        inside.extend(form.iter().map(|q| p + way * (q.x * wide) + way.perp() * (land + q.y * deep)));
    }
    let outside: Vec<DVec2> = r
        .stops()
        .into_iter()
        .map(|s| {
            let (p, way) = r.at(s);
            p - way.perp() * (back - 0.05)
        })
        .collect();
    // The points: the toothed side below and above, then the back.
    let (inner, outer, half) = (inside.len(), outside.len(), width / 2.0);
    let mut mesh = TriMesh { positions: Vec::with_capacity(2 * (inner + outer)), tris: Vec::with_capacity(4 * (inner + outer)) };
    for (line, z) in [(&inside, -half), (&inside, half), (&outside, -half), (&outside, half)] {
        mesh.positions.extend(line.iter().map(|p| [p.x, p.y, z]));
    }
    let (low, high, back_low, back_high) = (0, inner as u32, 2 * inner as u32, (2 * inner + outer) as u32);
    let mut edges = Vec::with_capacity(3 * (inner + outer));
    // The two sides. An edge is drawn along each of them below and above,
    // and upright where the side bends enough; which triangles meet there
    // is known here, so they need not be looked up.
    let limit = EDGE.to_radians().cos();
    for (low, high, n, inwards) in [(low, high, inner as u32, true), (back_low, back_high, outer as u32, false)] {
        let from = mesh.tris.len();
        for a in 0..n {
            let b = (a + 1) % n;
            mesh.tris.extend(if inwards { [[low + a, high + b, low + b], [low + a, high + a, high + b]] } else { [[low + a, low + b, high + b], [low + a, high + b, high + a]] });
        }
        let normal = |i: usize| mesh.face_normal(mesh.tris[from + i]);
        for a in 0..n as usize {
            let (b, before) = ((a + 1) % n as usize, (a + n as usize - 1) % n as usize);
            let p = |i: u32| mesh.positions[i as usize];
            edges.extend([[p(low + a as u32), p(low + b as u32)], [p(high + a as u32), p(high + b as u32)]]);
            // The first triangle of each piece ends it, the second begins it.
            if normal(2 * before).dot(normal(2 * a + 1)) < limit {
                edges.push([p(low + a as u32), p(high + a as u32)]);
            }
            if normal(2 * a).dot(normal(2 * a + 1)) < limit {
                edges.push([p(low + a as u32), p(high + b as u32)]);
            }
        }
    }
    // The faces of the teeth: the same triangles on every tooth.
    let outline: Vec<DVec2> = form.iter().rev().copied().collect();
    for [a, b, c] in in_triangles(&outline).into_iter().map(|t| t.map(|i| each as u32 - 1 - i)) {
        for first in (0..count as u32).map(|k| k * each as u32) {
            mesh.tris.extend([[high + first + a, high + first + b, high + first + c], [low + first + a, low + first + c, low + first + b]]);
        }
    }
    // Between the feet of the teeth and the back: from a bar across the
    // band on to the next one, always the shorter of the two that can follow.
    let feet: Vec<u32> = (0..count as u32).flat_map(|k| [k * each as u32, (k + 1) * each as u32 - 1]).collect();
    let foot = |i: usize| inside[feet[i % feet.len()] as usize];
    let first = (0..outer).min_by(|a, b| outside[*a].distance_squared(foot(0)).total_cmp(&outside[*b].distance_squared(foot(0)))).unwrap_or(0);
    let behind = |j: usize| outside[(first + j) % outer];
    let (mut i, mut j) = (0, 0);
    while i < feet.len() || j < outer {
        let (f, g) = (feet[i % feet.len()], feet[(i + 1) % feet.len()]);
        let (o, q) = (((first + j) % outer) as u32, ((first + j + 1) % outer) as u32);
        if j == outer || i < feet.len() && foot(i + 1).distance_squared(behind(j)) <= foot(i).distance_squared(behind(j + 1)) {
            mesh.tris.extend([[high + g, high + f, back_high + o], [low + f, low + g, back_low + o]]);
            i += 1;
        } else {
            mesh.tris.extend([[back_high + o, back_high + q, high + f], [back_low + q, back_low + o, low + f]]);
            j += 1;
        }
    }
    Looks { mesh, edges }
}

/// A tube along the way. Where its ends are welded together it is a little
/// thicker, so that one sees it run.
fn cord_run(r: &Route, cord: f64, moved: f64) -> Looks {
    const SIDES: usize = 12;
    let (thin, thick) = (cord / 2.0 * 0.93, cord / 2.0 * 0.98);
    let (seam, half) = (moved.rem_euclid(r.length), 0.4 * cord);
    let from_seam = |s: f64| (s - seam + r.length / 2.0).rem_euclid(r.length) - r.length / 2.0;
    let mut stops: Vec<(f64, f64)> = r.stops().into_iter().filter(|s| from_seam(*s).abs() > half + 0.05).map(|s| (s, thin)).collect();
    stops.extend([(-half, thin), (0.02 - half, thick), (half - 0.02, thick), (half, thin)].map(|(s, radius)| ((seam + s).rem_euclid(r.length), radius)));
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    let rings: Vec<[DVec3; SIDES]> = stops
        .iter()
        .map(|(s, radius)| {
            let (p, way) = r.at(*s);
            std::array::from_fn(|k| {
                let (sin, cos) = (TAU * k as f64 / SIDES as f64).sin_cos();
                (p + way.perp() * (radius * cos)).extend(radius * sin)
            })
        })
        .collect();
    tube(&rings)
}

/// The two links a chain is made of, each lying along X with its middle at
/// the origin: one with the rollers between its plates, and the one outside
/// it with the ends of the pins.
fn link_pair(c: &RollerChain) -> Result<[Looks; 2]> {
    let ends = [DVec2::new(-c.pitch / 2.0, 0.0), DVec2::new(c.pitch / 2.0, 0.0)];
    let rounds = |radius: f64, n: i32| CrossSection::batch_boolean(&ends.map(|p| CrossSection::circle(radius, n).translate(v(p))), OpType::Add);
    let side = DVec2::new(0.0, 0.3 * c.plate_height);
    let plate = section(vec![ends[0] - side, ends[1] - side, ends[1] + side, ends[0] + side]).union(&rounds(c.plate_height / 2.0, 12));
    let (w, t) = (c.inner_width / 2.0, c.plate);
    let both = |m: Manifold| m.union(&m.mirror(Vec3::new(0.0, 0.0, 1.0)));
    let inner = both(pull(&plate, w, w + t)).union(&pull(&rounds(c.roller / 2.0, 10), -w - 0.05, w + 0.05));
    // A hair of air, so that no two links are one.
    let low = w + t + 0.03;
    let outer = both(pull(&plate, low, low + t).union(&pull(&rounds(c.pin / 2.0, 8), low + 0.05, low + t + 0.4)));
    let looks = |m: Manifold| -> Result<Looks> {
        let mesh = Solid::checked(m)?.mesh();
        Ok(Looks { edges: mesh.feature_edges(EDGE), mesh })
    };
    Ok([looks(inner)?, looks(outer)?])
}

/// Link after link, every one of them, on the wheels too.
fn chain_run(c: &RollerChain, r: &Route, moved: f64) -> Result<Looks> {
    // A chain that runs is drawn many times a second with the same links.
    static KEPT: Mutex<Vec<(u64, Arc<[Looks; 2]>)>> = Mutex::new(Vec::new());
    let key = c.pitch.to_bits();
    let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|k| k.0 == key).map(|k| k.1.clone());
    let pair = match kept {
        Some(pair) => pair,
        None => {
            let pair = Arc::new(link_pair(c)?);
            KEPT.lock().unwrap_or_else(|e| e.into_inner()).push((key, pair.clone()));
            pair
        }
    };
    let pins: Vec<DVec2> = r.places(c.pitch, 2, moved, 20_000).into_iter().map(|s| r.at(s).0).collect();
    let of_each = |what: fn(&Looks) -> usize| (what(&pair[0]) + what(&pair[1])) * pins.len().div_ceil(2);
    let mut mesh = TriMesh { positions: Vec::with_capacity(of_each(|l| l.mesh.positions.len())), tris: Vec::with_capacity(of_each(|l| l.mesh.tris.len())) };
    let mut edges = Vec::with_capacity(of_each(|l| l.edges.len()));
    for (k, a) in pins.iter().enumerate() {
        let b = pins[(k + 1) % pins.len()];
        let (middle, way) = ((*a + b) / 2.0, (b - *a).normalize_or(DVec2::X));
        let (link, first) = (&pair[k % 2], mesh.positions.len() as u32);
        let placed = |p: &[f64; 3]| {
            let q = middle + way * p[0] + way.perp() * p[1];
            [q.x, q.y, p[2]]
        };
        mesh.positions.extend(link.mesh.positions.iter().map(placed));
        mesh.tris.extend(link.mesh.tris.iter().map(|t| t.map(|i| i + first)));
        edges.extend(link.edges.iter().map(|e| [placed(&e[0]), placed(&e[1])]));
    }
    Ok(Looks { mesh, edges })
}

/// A closed toothed belt to print in a flexible material, on its side.
/// It has no cord, so it stretches.
pub fn printed_belt(b: &ToothedBelt, teeth: u32, width: f64) -> Result<Solid> {
    let length = b.pitch * f64::from(teeth);
    // Two half circles and two straight runs, to stay on the plate.
    let radius = (length / TAU).min((b.pitch * 10.0).max(length / 14.0));
    let apart = (length / 2.0 - PI * radius).max(1e-3);
    let turn = |x: f64| Turn { at: DVec2::new(x, 0.0), radius, around: TAU * radius };
    let r = route(&[turn(-apart / 2.0), turn(apart / 2.0)])?;
    let mut parts = vec![r.beside(-(b.height - b.tooth_depth - b.cord)).difference(&r.beside(b.cord))];
    let mut form = belt_tooth(b);
    let (first, last) = (form[0].x, form[form.len() - 1].x);
    form.push(DVec2::new(last, -0.3));
    form.push(DVec2::new(first, -0.3));
    for k in 0..teeth {
        let (p, way) = r.at(f64::from(k) * b.pitch);
        parts.push(section(form.iter().map(|q| p + way * q.x + way.perp() * (b.cord + q.y)).collect()));
    }
    Solid::checked(pull(&CrossSection::batch_boolean(&parts, OpType::Add), 0.0, width))
}

/// The order in which a belt meets these shafts, anticlockwise and from the
/// first on.
pub fn order(shafts: &[DVec2]) -> Vec<usize> {
    let middle = shafts.iter().sum::<DVec2>() / shafts.len().max(1) as f64;
    let mut out: Vec<usize> = (0..shafts.len()).collect();
    out.sort_by(|a, b| (shafts[*a] - middle).to_angle().total_cmp(&(shafts[*b] - middle).to_angle()));
    let first = out.iter().position(|i| *i == 0).unwrap_or(0);
    out.rotate_left(first);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The band of a toothed belt made the long way: its outline cut out of
    /// a sheet and pulled up. What `belt_run` lays directly has to be this.
    fn cut_belt(b: &ToothedBelt, r: &Route, width: f64, moved: f64) -> Solid {
        let back = b.height - b.tooth_depth - b.cord;
        let land = 0.6 * b.cord;
        let form: Vec<DVec2> = belt_tooth(b).into_iter().step_by(2).collect();
        let deep = (b.cord + b.tooth_depth - 0.06 - land) / b.tooth_depth;
        let inside = r.places(b.pitch, 1, moved, 60_000).into_iter().flat_map(|s| {
            let (p, way) = r.at(s);
            form.iter().rev().map(move |q| p + way * (q.x * 0.9) + way.perp() * (land + q.y * deep))
        });
        let band = r.beside(-(back - 0.05)).difference(&section(inside.collect()));
        Solid::checked(pull(&band, -width / 2.0, width / 2.0)).unwrap()
    }

    #[test]
    fn a_belt_laid_directly_is_the_one_cut_from_a_sheet() {
        let setup = |b: &'static ToothedBelt, sizes: &[f64], shafts: &[[f64; 2]], idler: bool| Setup { kind: Kind::Toothed(b), sizes: sizes.to_vec(), shafts: shafts.iter().map(|p| DVec2::from_array(*p)).collect(), fixed: sizes.len() > 2, idler, bores: vec![3.0], width: 6.0, rims: true, play: 0.1, printed: false };
        let two = |d: f64| [[0.0, 0.0], [d, 0.0]];
        let small = |b: &'static ToothedBelt| f64::from(b.min_teeth);
        let drives = [
            setup(&GT2, &[small(&GT2), small(&GT2)], &two(30.0), false),
            setup(&GT2, &[small(&GT2), 120.0], &two(70.0), false),
            setup(&GT2, &[20.0, 20.0], &two(90.0), true),
            setup(&GT2, &[20.0, 30.0, 20.0], &[[0.0, 0.0], [100.0, 0.0], [40.0, 70.0]], false),
            setup(&HTD5M, &[small(&HTD5M), small(&HTD5M)], &two(60.0), false),
            setup(&HTD5M, &[16.0, 72.0], &two(150.0), true),
        ];
        let mut strands: Vec<Strand> = drives.iter().map(|s| drive(s).unwrap().strand).collect();
        assert_eq!((strands[2].wheels.len(), strands[5].wheels.len()), (3, 3));
        // The smallest pulleys, and a roller smaller still that presses the
        // back of the belt in between them.
        for (from, radius) in [(0, 2.5), (4, 6.0)] {
            let mut pressed = strands[from].clone();
            let (a, b) = (pressed.wheels[0], pressed.wheels[1]);
            pressed.wheels.insert(1, [(a[0] + b[0]) / 2.0, a[1] - a[2] - radius + 0.3 * a[2], -radius, TAU * radius, radius]);
            strands.push(pressed);
        }
        for (number, strand) in strands.iter().enumerate() {
            let Ok(Kind::Toothed(b)) = strand.kind() else { unreachable!() };
            let r = strand.route().unwrap();
            for moved in [0.0, 0.31 * b.pitch, 0.77 * b.pitch] {
                let what = format!("belt {number} moved {moved}");
                let old = cut_belt(b, &r, strand.width, moved);
                let looks = Strand { moved, ..strand.clone() }.looks().unwrap();
                let new = Solid::from_mesh(&looks.mesh).unwrap();
                assert_eq!(new.pieces().len(), 1, "{what}");
                assert!((new.volume() / old.volume() - 1.0).abs() < 1e-7, "{what}: {} instead of {}", new.volume(), old.volume());
                let common = new.intersection_opt(&old).unwrap().volume();
                assert!((common / old.volume() - 1.0).abs() < 1e-7, "{what}: only {common} of {} in common", old.volume());
                let ((lo, hi), (old_lo, old_hi)) = (new.bounds(), old.bounds());
                assert!((lo - old_lo).abs().max_element() < 1e-6 && (hi - old_hi).abs().max_element() < 1e-6, "{what}");
                // Its flat faces look up and down everywhere: none is folded
                // over, and none lies on another.
                let m = &looks.mesh;
                let mut faces = 0.0;
                for t in &m.tris {
                    let (p, q, r) = (m.p(t[0]), m.p(t[1]), m.p(t[2]));
                    if p.z == q.z && q.z == r.z {
                        let up = (q - p).cross(r - p).z;
                        assert!(up * p.z > 0.0, "{what}: a flat face is folded");
                        faces += up.abs() / 2.0;
                    }
                }
                assert!((faces * strand.width / 2.0 / old.volume() - 1.0).abs() < 1e-7, "{what}: the flat faces lie over each other");
                assert_eq!(m.tris.len(), 2 * m.positions.len());
            }
        }
    }

    #[test]
    fn teeth_pushed_together_still_make_a_closed_belt() {
        // A free run of hardly a tooth between a pulley and a roller on the
        // back, and a way that is half a tooth shorter than the belt: with
        // some of these two teeth have little more than a millimetre for
        // each other, less than they are wide.
        for gap in [1.0f64, 1.1, 1.2, 2.6] {
            for (further, run) in (23..29).flat_map(|further| (9..15).map(move |run| (f64::from(further), f64::from(run)))) {
                let (a, b) = (10.0f64, 8.0f64);
                let along = ((a + b) * (a + b) + gap * gap).sqrt();
                let strand = Strand { belt: "gt2".into(), width: 6.0, length: 0.0, wheels: vec![[0.0, 0.0, a, TAU * a, a], [along, 0.0, -b, TAU * b, b], [2.0 * along + 0.05 * further, 0.0, a, TAU * a, a]], moved: 0.1 * run };
                let m = strand.looks().unwrap().mesh;
                assert!(m.report().is_printable(), "gap {gap}, {further}, {run}: {:?}", m.report());
                let folded = m.tris.iter().filter(|t| m.p(t[0]).z == m.p(t[1]).z && m.p(t[1]).z == m.p(t[2]).z && m.face_normal(**t).z * m.p(t[0]).z <= 0.0).count();
                assert_eq!(folded, 0, "gap {gap}, {further}, {run}");
                assert!(strand.solid().is_ok(), "gap {gap}, {further}, {run}");
            }
        }
    }

    #[test]
    fn a_belt_with_senseless_wheels_is_refused_before_it_is_drawn() {
        let wheel = |x: f64| [x, 0.0, 10.0, TAU * 10.0, 12.0];
        let good = Strand { belt: "round".into(), width: 3.0, length: 0.0, wheels: vec![wheel(0.0), wheel(60.0)], moved: 0.0 };
        assert!(good.solid().is_ok());
        for (number, value) in [(0, 1e12), (0, f64::NAN), (2, 0.0), (2, f64::INFINITY), (3, 0.0), (3, -5.0)] {
            for belt in ["gt2", "25", "round"] {
                let mut odd = Strand { belt: belt.into(), width: 6.0, ..good.clone() };
                odd.wheels[1][number] = value;
                assert!(odd.solid().is_err(), "{belt}: number {number} of a wheel is {value}");
            }
        }
    }
}
