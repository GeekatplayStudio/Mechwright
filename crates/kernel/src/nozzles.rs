//! Nozzles and adapters for hoses: a cuff that fits a measured hose, a
//! smooth way to another mouth, a branch for two hoses, a quick coupling
//! held by magnets, and rings to find the gap that fits.
//!
//! Everything stands on the end that takes the hose and grows upward. A
//! tube is two lofts, the outside and the bore, made of rings along a line
//! that may bend once. All rings have the same number of points, each with
//! its own fixed normal, so a wall is a step along the normals.

use std::f64::consts::{PI, TAU};

use glam::DVec3;
use manifold_rust::linalg::Vec3;
use manifold_rust::manifold::Manifold;

pub mod barbs;

use barbs::Barbs;

use crate::components::{disc, hole_disc, pull};
use crate::containers::{block, r};
use crate::mesh::{Solid, TriMesh};
use crate::{KernelError, Result};

/// Where a part and a hose go into each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The part goes over the hose, whose outside was measured.
    Over,
    /// The part goes into the hose, whose inside was measured.
    Into,
}

/// How the hose is kept on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Plain,
    /// Leans by one degree, so that the hose jams.
    Taper,
    /// A hole for an M3 screw that cuts its own thread.
    Screw,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mouth {
    /// Inside diameter.
    Round(f64),
    /// Inside width and height.
    Oval(f64, f64),
    Slot(f64, f64),
    /// A second hose of this diameter.
    Hose(Side, f64),
}

/// A number that does not work, and one that does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub field: &'static str,
    /// `least` and `most` for the number; `over` when a screw is wanted in a
    /// part that goes into the hose.
    pub why: &'static str,
    pub number: f64,
}

impl Limit {
    pub fn text(&self) -> String {
        let (f, n) = (self.field, r(self.number));
        match self.why {
            "least" => format!("`{f}` is at least {n} here"),
            "most" => format!("`{f}` is at most {n} here"),
            _ => "a screw needs a part that goes over the hose: set `side` to over, or `hold` to taper".into(),
        }
    }
}

pub(crate) fn no(field: &'static str, why: &'static str, number: f64) -> Option<Limit> {
    Some(Limit { field, why, number })
}

pub(crate) fn refuse(limit: Option<Limit>) -> Result<()> {
    limit.map_or(Ok(()), |l| Err(KernelError::InvalidDimension(l.text())))
}

/// The first of these that lies outside its limits.
pub(crate) fn within(sizes: &[(&'static str, f64, f64, f64)]) -> Option<Limit> {
    sizes.iter().find_map(|&(field, v, lo, hi)| {
        if !v.is_finite() || v < lo - 1e-9 {
            no(field, "least", lo)
        } else if v > hi + 1e-9 {
            no(field, "most", hi)
        } else {
            None
        }
    })
}

fn up(v: f64) -> f64 {
    ((v - 1e-9) * 10.0).ceil() / 10.0
}

fn down(v: f64) -> f64 {
    ((v + 1e-9) * 10.0).floor() / 10.0
}

/// How far the end of the hose is stopped by a step, per side.
const LEDGE: f64 = 1.5;
/// How far a collar stands out over the measured inside of a hose.
const COLLAR: f64 = 2.5;
/// A cone that prints: this much out for one up.
const CONE: f64 = 0.9;
/// The straight end of a mouth.
const LAND: f64 = 4.0;
/// The part of a transition, at each end, in which its slope builds up.
const EASE: f64 = 0.3;
/// The slope of a taper, per side and mm.
const JAM: f64 = 0.017_455;
const SCREW_HOLE: f64 = 2.5;
const PAD: [f64; 2] = [10.0, 3.5];

/// One end for a hose: its radii at the tip and at the bottom of the way.
#[derive(Clone, Copy)]
struct Cuff {
    side: Side,
    tip: f64,
    root: f64,
    /// Half the measured diameter.
    half: f64,
    /// Radius of the way through behind it.
    way: f64,
    wall: f64,
    depth: f64,
    barbs: Option<Barbs>,
}

impl Cuff {
    fn new(size: f64, side: Side, depth: f64, taper: bool, wall: f64, gap: f64) -> Cuff {
        let half = size / 2.0;
        let e = if taper { depth * JAM / 2.0 } else { 0.0 };
        let (tip, root, way) = match side {
            Side::Over => (half + gap + e, half + gap - e, half - LEDGE.min(half * 0.3)),
            // A little more wall than asked: circles are made of flats.
            Side::Into => (half - gap - e, half - gap + e, half - gap - e - wall - 0.05),
        };
        Cuff { side, tip, root, half, way, wall, depth, barbs: None }
    }

    /// The widest it gets outside.
    fn widest(&self) -> f64 {
        match self.side {
            Side::Over => self.tip + self.wall,
            Side::Into => self.half + COLLAR,
        }
    }

    /// The smallest measured diameter that leaves a way through.
    fn least(side: Side, depth: f64, taper: bool, wall: f64, gap: f64) -> f64 {
        match side {
            Side::Over => 5.0,
            Side::Into => up(2.0 * (1.5 - Cuff::new(0.0, side, depth, taper, wall, gap).way)).max(5.0),
        }
    }
}

type Ring = Vec<[f64; 2]>;

/// The normals of the points of every ring. At the four axes there are two
/// points with the same normal, for the flats of a slot.
struct Round {
    normals: Ring,
    /// A circle through its corners is this much larger than on its flats.
    fat: f64,
}

/// Half of the shortest flat, so that no two points fall together.
const FLAT: f64 = 0.004;

impl Round {
    fn new(largest: f64) -> Round {
        let step = 2.0 * (1.0 - 0.02 / largest.max(2.0)).acos();
        let k = ((TAU / 4.0 / step).ceil() as usize).clamp(8, 26);
        let normals = (0..4).flat_map(|q| (0..=k).map(move |i| TAU / 4.0 * (q as f64 + i as f64 / k as f64))).map(|a| [a.cos(), a.sin()]).collect();
        Round { normals, fat: 1.0 / (TAU / 8.0 / k as f64).cos() }
    }

    /// A rectangle `w` by `h` half sizes with corners of radius `c`.
    fn rect(&self, w: f64, h: f64, c: f64) -> Ring {
        let c = c.min(w - FLAT).min(h - FLAT);
        let n = self.normals.len() / 4;
        self.normals.iter().enumerate().map(|(i, a)| {
            let (sx, sy) = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)][i / n];
            [sx * (w - c) + c * a[0], sy * (h - c) + c * a[1]]
        }).collect()
    }

    fn circle(&self, radius: f64) -> Ring {
        self.rect(radius, radius, radius)
    }

    /// A circle that nothing inside it touches before `radius`.
    fn hole(&self, radius: f64) -> Ring {
        self.circle(radius * self.fat)
    }

    fn oval(&self, w: f64, h: f64) -> Ring {
        let n = self.normals.len() / 4;
        self.normals.iter().enumerate().map(|(i, a)| {
            let (sx, sy) = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)][i / n];
            let long = (w * a[0]).hypot(h * a[1]);
            [w * w * a[0] / long + sx * FLAT, h * h * a[1] / long + sy * FLAT]
        }).collect()
    }

    fn grown(&self, ring: &Ring, by: impl Fn(usize) -> f64) -> Ring {
        ring.iter().zip(&self.normals).enumerate().map(|(i, (p, n))| [p[0] + n[0] * by(i), p[1] + n[1] * by(i)]).collect()
    }

    /// How far `to` lies outside `from`, along each normal.
    fn beyond(&self, from: &Ring, to: &Ring) -> Vec<f64> {
        from.iter().zip(to).zip(&self.normals).map(|((a, b), n)| (b[0] - a[0]) * n[0] + (b[1] - a[1]) * n[1]).collect()
    }
}

fn mix(a: &Ring, b: &Ring, t: f64) -> Ring {
    a.iter().zip(b).map(|(a, b)| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]).collect()
}

fn area(ring: &Ring) -> f64 {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>() / 2.0
}

/// The line a tube follows: up, round a bend towards +Y, and straight on.
#[derive(Clone, Copy)]
struct Line {
    up: f64,
    radius: f64,
    /// Radians.
    bend: f64,
}

impl Line {
    fn arc(&self) -> f64 {
        self.radius * self.bend
    }

    /// Where a point of a ring at `s` along the line is.
    fn at(&self, s: f64, p: [f64; 2]) -> DVec3 {
        let turned = ((s - self.up) / self.radius).clamp(0.0, self.bend);
        let (sin, cos) = turned.sin_cos();
        let on = s.min(self.up);
        let past = (s - self.up - self.arc()).max(0.0);
        let y = self.radius * (1.0 - cos) + past * sin;
        let z = on + self.radius * sin + past * cos;
        DVec3::new(p[0], y + p[1] * cos, z - p[1] * sin)
    }

    /// The rings, with more of them where the line bends.
    fn dense(&self, rings: &[(f64, Ring)]) -> Vec<(f64, Ring)> {
        let steps = (self.bend.to_degrees() / 4.0).ceil().max(1.0) as usize;
        let turns: Vec<f64> = if self.bend > 0.0 { (0..=steps).map(|i| self.up + self.arc() * i as f64 / steps as f64).collect() } else { Vec::new() };
        let mut out = vec![rings[0].clone()];
        for pair in rings.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            for s in turns.iter().filter(|s| **s > a.0 + 0.01 && **s < b.0 - 0.01) {
                out.push((*s, mix(&a.1, &b.1, (s - a.0) / (b.0 - a.0))));
            }
            out.push(b.clone());
        }
        out
    }

    fn loft(&self, rings: &[(f64, Ring)]) -> Result<Manifold> {
        let rings = self.dense(rings);
        let n = rings[0].1.len() as u32;
        let mut m = TriMesh::default();
        for (s, ring) in &rings {
            m.positions.extend(ring.iter().map(|p| self.at(*s, *p).to_array()));
        }
        let last = (rings.len() as u32 - 1) * n;
        for i in 1..n - 1 {
            m.tris.push([0, i + 1, i]);
            m.tris.push([last, last + i, last + i + 1]);
        }
        for k in 0..rings.len() as u32 - 1 {
            for i in 0..n {
                let (a, b) = (k * n + i, k * n + (i + 1) % n);
                m.tris.push([a, b, b + n]);
                m.tris.push([a, b + n, a + n]);
            }
        }
        Ok(Solid::from_mesh(&m)?.0)
    }
}

/// A tube being put together from below.
struct Tube {
    round: Round,
    outer: Vec<(f64, Ring)>,
    inner: Vec<(f64, Ring)>,
    wall: f64,
}

impl Tube {
    fn new(largest: f64, wall: f64) -> Tube {
        let round = Round::new(largest);
        // On the flats of the rings the wall is as thick as asked.
        let wall = wall * round.fat;
        Tube { round, outer: Vec::new(), inner: Vec::new(), wall }
    }

    fn out(&mut self, s: f64, radius: f64) {
        let ring = self.round.circle(radius);
        self.outer.push((s, ring));
    }

    fn hole(&mut self, s: f64, radius: f64) {
        let ring = self.round.hole(radius);
        self.inner.push((s, ring));
    }

    /// The outside of a plain tube round this way.
    fn skin(&self, way: f64) -> f64 {
        way * self.round.fat + self.wall
    }

    /// The end that stands on the plate. Returns how high it reaches.
    fn begin(&mut self, c: &Cuff) -> f64 {
        let d = c.depth;
        let skin = self.skin(c.way);
        match c.side {
            Side::Over => {
                let wide = self.skin(c.tip);
                let step = d + (c.root - c.way) / CONE;
                let top = step + (wide - skin).max(0.2);
                self.out(0.0, wide);
                self.out(step, wide);
                self.out(top, skin);
                self.hole(-1.0, c.tip);
                self.hole(0.0, c.tip);
                self.hole(d, c.root);
                self.hole(step, c.way);
                top
            }
            Side::Into => {
                let wide = c.half + COLLAR;
                let out = d + (wide - c.root) / CONE;
                let top = out + 1.5 + (wide - skin).max(0.2);
                self.out(0.0, c.tip);
                self.ridges_below(c);
                self.out(d, c.root);
                self.out(out, wide);
                self.out(out + 1.5, wide);
                self.out(top, skin);
                self.hole(-1.0, c.way);
                self.hole(0.0, c.way);
                top
            }
        }
    }

    /// From one ring to another over `long`, with an even wall.
    fn change(&mut self, from: f64, long: f64, a: &Ring, b: &Ring) {
        let beyond = self.round.beyond(a, b);
        let steps = (long / 1.5).clamp(16.0, 48.0) as i32;
        // The outside is as far from the bore as a ball of the wall's size
        // that rolls along it reaches.
        let ball: Vec<(f64, f64)> = (-12..=12).map(|i| self.wall * f64::from(i) / 12.0).map(|d| (d, (self.wall * self.wall - d * d).max(0.0).sqrt())).collect();
        for i in 0..=steps {
            let t = f64::from(i) / f64::from(steps);
            let done = eased(t);
            let reach: Vec<(f64, f64)> = ball.iter().map(|(d, high)| (eased((t + d / long).clamp(0.0, 1.0)) - done, *high)).collect();
            let ring = mix(a, b, done);
            let outside = self.round.grown(&ring, |k| reach.iter().map(|(more, high)| beyond[k] * more + high).fold(0.0, f64::max));
            self.outer.push((from + long * t, outside));
            self.inner.push((from + long * t, ring));
        }
    }

    /// The upper end for a hose. `slope` is what still prints on a tube
    /// that leans.
    fn finish(&mut self, from: f64, c: &Cuff, slope: f64) -> f64 {
        let skin = self.skin(c.way);
        let d = c.depth;
        match c.side {
            Side::Over => {
                let wide = self.skin(c.tip);
                let out = from + (wide - skin).max(0.2) / slope;
                let stop = out + c.root - c.way;
                let end = stop + d;
                self.out(out, wide);
                self.out(end, wide);
                self.hole(out, c.way);
                self.hole(stop, c.root);
                self.hole(end, c.tip);
                self.hole(end + 1.0, c.tip);
                end
            }
            Side::Into => {
                let wide = c.half + COLLAR;
                let out = from + (wide - skin) / slope;
                let root = out + 1.5 + (wide - c.root);
                self.out(out, wide);
                self.out(out + 1.5, wide);
                self.out(root, c.root);
                self.ridges_above(root, c);
                self.out(root + d, c.tip);
                self.hole(root + d, c.way);
                self.hole(root + d + 1.0, c.way);
                root + d
            }
        }
    }
}

/// How far a transition has gone after `t` of its way. The slope builds up
/// and dies away over `EASE` at each end.
fn eased(t: f64) -> f64 {
    let top = 1.0 / (1.0 - EASE);
    if t < EASE {
        top * t * t / (2.0 * EASE)
    } else if t > 1.0 - EASE {
        1.0 - top * (1.0 - t).powi(2) / (2.0 * EASE)
    } else {
        top * (t - EASE / 2.0)
    }
}

/// How much out for one up still prints on a tube that leans so far. One
/// that leans too far needs supports anyway.
fn slope(bend_deg: f64) -> f64 {
    if bend_deg <= 35.0 { CONE * (45.0 - bend_deg).to_radians().tan() } else { CONE }
}

/// The shortest transition between two rings.
fn shortest(beyond: &[f64], slope: f64) -> f64 {
    let most = beyond.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    up((most / (1.0 - EASE) / (0.83 * slope)).max(8.0))
}

/// Up to here, in degrees, a nozzle becomes as long as it takes to print
/// without supports. Beyond, that would be very long.
const FREE: f64 = 30.0;

/// How a bend turns: wide enough for the air, and with room inside it.
fn bend_radius(way: f64, wall: f64) -> f64 {
    (2.0 * way).max(way + 1.1 * wall + 3.0)
}

/// What was made, and what goes through it.
pub struct Made {
    pub solid: Solid,
    /// The way through, reaching out of every opening.
    pub bore: Solid,
    /// Inside diameter behind the hose, and its area.
    pub way: f64,
    pub way_area: f64,
    /// Area of each mouth at its narrowest, mm².
    pub mouths: Vec<f64>,
    /// Some of it leans further than prints in the air.
    pub supports: bool,
}

fn made(outer: Manifold, bore: Manifold, way: f64, way_area: f64, mouths: Vec<f64>) -> Result<Made> {
    let solid = Solid::checked(outer.difference(&bore))?;
    let over = crate::printcheck::overhangs(&solid.mesh(), 0.0, 47.0, 1e-4);
    let supports = over.overhang_area > 2.0 || !over.starts_in_air.is_empty();
    Ok(Made { solid, bore: Solid::checked(bore)?, way: 2.0 * way, way_area, mouths, supports })
}

/// A cuff for a hose that turns into something else.
#[derive(Clone, Debug, PartialEq)]
pub struct Nozzle {
    pub hose: f64,
    pub side: Side,
    pub mouth: Mouth,
    /// Degrees the mouth leans.
    pub bend: f64,
    /// How far part and hose go into each other.
    pub cuff: f64,
    /// Length of the transition; `None` for the shortest that prints without
    /// supports, or with them for one that leans further than `FREE`.
    pub length: Option<f64>,
    pub hold: Hold,
    pub wall: f64,
    pub gap: f64,
    /// For soft hoses, on every end that goes into one; `cuff`, `hold` and
    /// `gap` mean nothing there.
    pub barbs: Option<Barbs>,
}

struct Plan {
    tube: Tube,
    line: Line,
    way: f64,
    mouth: f64,
}

impl Nozzle {
    fn taper(&self) -> bool {
        self.hold == Hold::Taper
    }

    fn low(&self) -> Cuff {
        self.cuff_for(self.hose, self.side)
    }

    fn cuff_for(&self, size: f64, side: Side) -> Cuff {
        match &self.barbs {
            Some(b) if side == Side::Into => b.cuff(size, self.wall),
            _ => Cuff::new(size, side, self.cuff, self.taper(), self.wall, self.gap),
        }
    }

    fn high(&self) -> Option<Cuff> {
        match self.mouth {
            Mouth::Hose(side, d) => Some(self.cuff_for(d, side)),
            _ => None,
        }
    }

    fn largest(&self) -> f64 {
        let mouth = match self.mouth {
            Mouth::Round(d) | Mouth::Hose(_, d) => d,
            Mouth::Oval(w, h) | Mouth::Slot(w, h) => w.max(h),
        };
        mouth.max(self.hose) / 2.0 + self.wall
    }

    fn mouth_ring(&self, round: &Round) -> Ring {
        match self.mouth {
            Mouth::Round(d) => round.hole(d / 2.0),
            Mouth::Oval(w, h) => round.oval(w / 2.0, h / 2.0),
            Mouth::Slot(w, h) => round.rect(w / 2.0, h / 2.0, w.min(h) * 0.35),
            Mouth::Hose(..) => round.hole(self.high().map_or(1.0, |c| c.way)),
        }
    }

    fn takes(&self, slope: f64) -> f64 {
        let round = Round::new(self.largest());
        shortest(&round.beyond(&round.hole(self.low().way), &self.mouth_ring(&round)), slope)
    }

    /// The shortest transition that can be made.
    pub fn shortest(&self) -> f64 {
        self.takes(CONE)
    }

    /// The length of the transition.
    pub fn long(&self) -> f64 {
        self.length.unwrap_or_else(|| self.takes(if self.bend <= FREE { slope(self.bend) } else { CONE }))
    }

    fn plan(&self) -> Plan {
        let low = self.low();
        let mut tube = Tube::new(self.largest(), self.wall);
        let top = tube.begin(&low);
        let line = Line { up: top, radius: bend_radius(low.way, self.wall), bend: self.bend.to_radians() };
        let (a, b) = (tube.round.hole(low.way), self.mouth_ring(&tube.round));
        let from = top + line.arc();
        let long = self.long();
        // Without a bend the two rings would be in one place.
        if line.arc() < 0.02 {
            tube.outer.pop();
        }
        tube.change(from, long, &a, &b);
        let mouth = area(&b);
        match self.high() {
            Some(c) => {
                tube.finish(from + long, &c, slope(self.bend));
            }
            None => {
                let outside = tube.outer[tube.outer.len() - 1].1.clone();
                tube.outer.push((from + long + LAND, outside));
                tube.inner.push((from + long + LAND, b.clone()));
                tube.inner.push((from + long + LAND + 1.0, b));
            }
        }
        Plan { tube, line, way: low.way, mouth }
    }

    /// The lowest point of what is above the bend.
    fn lowest(&self) -> f64 {
        let p = self.plan();
        p.tube.outer.iter().filter(|o| o.0 > p.line.up).flat_map(|(s, ring)| ring.iter().map(|q| p.line.at(*s, *q).z)).fold(f64::INFINITY, f64::min)
    }

    /// What cannot be made, and a number that can.
    pub fn limit(&self) -> Option<Limit> {
        let mut sizes = vec![
            ("hose", self.hose, 5.0, 200.0),
            ("wall", self.wall, 1.2, 6.0),
            ("cuff", self.cuff, 8.0, 100.0),
            ("bend", self.bend, 0.0, 90.0),
            ("clearance", self.gap, 0.0, 1.0),
        ];
        match self.mouth {
            Mouth::Round(d) => sizes.push(("width", d, 2.0, 300.0)),
            Mouth::Hose(_, d) => sizes.push(("width", d, 5.0, 200.0)),
            Mouth::Oval(w, h) | Mouth::Slot(w, h) => sizes.extend([("width", w, 2.0, 300.0), ("height", h, 2.0, 200.0)]),
        }
        if let Some(l) = within(&sizes) {
            return Some(l);
        }
        if self.hold == Hold::Screw {
            if self.side == Side::Into {
                return no("hold", "over", 0.0);
            }
            if self.cuff < 12.0 {
                return no("cuff", "least", 12.0);
            }
        }
        let least = |side| match &self.barbs {
            Some(b) if side == Side::Into => b.least(self.wall),
            _ => Cuff::least(side, self.cuff, self.taper(), self.wall, self.gap),
        };
        if self.hose < least(self.side) - 1e-9 {
            return no("hose", "least", least(self.side));
        }
        if let Mouth::Hose(side, d) = self.mouth && d < least(side) - 1e-9 {
            return no("width", "least", least(side));
        }
        if let Some(long) = self.length {
            if long < self.shortest() - 1e-9 {
                return no("length", "least", self.shortest());
            }
            if long > 500.0 {
                return no("length", "most", 500.0);
            }
        }
        // A wide mouth that leans far would reach below the plate.
        if self.lowest() < -1e-6 {
            if let Some(cuff) = first((self.cuff, 100.0), |cuff| Nozzle { cuff, ..self.clone() }.lowest() >= 0.0) {
                return no("cuff", "least", up(cuff));
            }
            let field = if matches!(self.mouth, Mouth::Oval(..) | Mouth::Slot(..)) { "height" } else { "width" };
            let with = |v: f64| {
                let mouth = match self.mouth {
                    Mouth::Round(_) => Mouth::Round(v),
                    Mouth::Hose(side, _) => Mouth::Hose(side, v),
                    Mouth::Oval(w, _) => Mouth::Oval(w, v),
                    Mouth::Slot(w, _) => Mouth::Slot(w, v),
                };
                Nozzle { mouth, cuff: self.cuff, ..self.clone() }
            };
            let now = match self.mouth {
                Mouth::Round(d) | Mouth::Hose(_, d) => d,
                Mouth::Oval(_, h) | Mouth::Slot(_, h) => h,
            };
            let most = first((-now, -2.0), |v| with(-v).lowest() >= 0.0).map_or(2.0, |v| -v);
            return no(field, "most", down(most));
        }
        None
    }

    pub fn build(&self) -> Result<Made> {
        refuse(self.limit())?;
        let p = self.plan();
        let mut outer = p.line.loft(&p.tube.outer)?;
        let bore = p.line.loft(&p.tube.inner)?;
        if self.hold == Hold::Screw {
            outer = outer.union(&self.pad());
        }
        let mut out = made(outer, bore, p.way, PI * p.way * p.way, vec![p.mouth])?;
        if self.hold == Hold::Screw {
            let far = self.low().widest() + PAD[1];
            let hole = pull(&hole_disc(SCREW_HOLE), 0.0, far - self.hose / 2.0 + 1.0).rotate(90.0, 0.0, 0.0).translate(Vec3::new(0.0, -(self.hose / 2.0 - 0.5), self.screw_height()));
            out.solid = Solid::checked(out.solid.0.difference(&hole))?;
        }
        Ok(out)
    }

    /// How thick the plastic is that the screw goes through to the hose.
    pub fn screw_wall(&self) -> Option<f64> {
        (self.hold == Hold::Screw).then(|| self.low().widest() + PAD[1] - self.hose / 2.0)
    }

    fn screw_height(&self) -> f64 {
        (self.cuff / 2.0).max(6.0).max(self.wall + 1.5)
    }

    /// More plastic for the screw, standing on the plate.
    fn pad(&self) -> Manifold {
        let c = self.low();
        let half = PAD[0].max(SCREW_HOLE + 0.5 + 2.0 * self.wall) / 2.0;
        block([-half, -(c.widest() + PAD[1]), 0.0], [half, -(c.tip + self.wall / 2.0), self.screw_height() + (self.wall + 1.5).max(5.0)])
    }
}

/// The smallest number between two for which something holds, if it holds at
/// the far end at all.
fn first((mut lo, mut hi): (f64, f64), holds: impl Fn(f64) -> bool) -> Option<f64> {
    if !holds(hi) {
        return None;
    }
    while hi - lo > 0.01 {
        let mid = (lo + hi) / 2.0;
        if holds(mid) { hi = mid } else { lo = mid }
    }
    Some(hi)
}

/// One hose that parts into two.
#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub hose: f64,
    pub side: Side,
    /// The hoses at the two ends.
    pub out: [f64; 2],
    pub out_side: Side,
    /// Degrees between the two.
    pub angle: f64,
    pub cuff: f64,
    pub taper: bool,
    pub wall: f64,
    pub gap: f64,
    /// As for a nozzle.
    pub barbs: Option<Barbs>,
}

impl Branch {
    fn cuff(&self, size: f64, side: Side) -> Cuff {
        match &self.barbs {
            Some(b) if side == Side::Into => b.cuff(size, self.wall),
            _ => Cuff::new(size, side, self.cuff, self.taper, self.wall, self.gap),
        }
    }

    pub fn limit(&self) -> Option<Limit> {
        let sizes = [
            ("hose", self.hose, 5.0, 200.0),
            ("out", self.out[0], 5.0, 200.0),
            ("out_2", self.out[1], 5.0, 200.0),
            ("wall", self.wall, 1.2, 6.0),
            ("cuff", self.cuff, 8.0, 100.0),
            ("angle", self.angle, 30.0, 70.0),
            ("clearance", self.gap, 0.0, 1.0),
        ];
        if let Some(l) = within(&sizes) {
            return Some(l);
        }
        let least = |side| match &self.barbs {
            Some(b) if side == Side::Into => b.least(self.wall),
            _ => Cuff::least(side, self.cuff, self.taper, self.wall, self.gap),
        };
        [("hose", self.hose, self.side), ("out", self.out[0], self.out_side), ("out_2", self.out[1], self.out_side)]
            .into_iter()
            .find(|(_, d, side)| *d < least(*side) - 1e-9)
            .and_then(|(field, _, side)| no(field, "least", least(side)))
    }

    pub fn build(&self) -> Result<Made> {
        refuse(self.limit())?;
        let largest = self.hose.max(self.out[0]).max(self.out[1]) / 2.0 + self.wall;
        let low = self.cuff(self.hose, self.side);
        let mut trunk = Tube::new(largest, self.wall);
        let top = trunk.begin(&low);
        let skin = trunk.skin(low.way);
        // A hair narrower at its end, inside the two that go on, so that no
        // two surfaces are the same and there is no step.
        trunk.hole(top, low.way);
        trunk.out(top + 1.0, skin - 0.06);
        trunk.hole(top + 1.0, low.way - 0.06);
        let straight = Line { up: top, radius: 1.0, bend: 0.0 };
        let (mut outer, mut bore) = (straight.loft(&trunk.outer)?, straight.loft(&trunk.inner)?);
        let lean = (self.angle / 2.0).to_radians();
        let k = slope(self.angle / 2.0);
        let mut mouths = Vec::new();
        for (size, turn) in self.out.into_iter().zip([-90.0, 90.0]) {
            let end = self.cuff(size, self.out_side);
            let mut leg = Tube::new(largest, self.wall);
            let line = Line { up: top, radius: bend_radius(low.way, self.wall), bend: lean };
            leg.out(top - 0.6, skin - 0.03);
            leg.hole(top - 0.6, low.way - 0.03);
            let (a, b) = (leg.round.hole(low.way), leg.round.hole(end.way));
            // The two ends must be clear of each other.
            let apart = (end.widest() * lean.cos() + 1.5 - line.radius * (1.0 - lean.cos())) / lean.sin();
            // One that gets wider first goes on as it is until there is a
            // wall between the two, and then widens less than they part.
            let wider = end.way > low.way + 0.01;
            let alone = if wider { ((low.way * lean.cos() + self.wall - line.radius * (1.0 - lean.cos())) / lean.sin()).max(0.0) } else { 0.0 };
            let long = shortest(&leg.round.beyond(&a, &b), if wider { k.min(0.95 * lean.tan()) } else { k }).max(apart - alone);
            let from = top + line.arc() + alone;
            leg.change(from, long, &a, &b);
            leg.finish(from + long, &end, k);
            outer = outer.union(&line.loft(&leg.outer)?.rotate(0.0, 0.0, turn));
            bore = bore.union(&line.loft(&leg.inner)?.rotate(0.0, 0.0, turn));
            mouths.push(PI * end.way * end.way);
        }
        made(outer, bore, low.way, PI * low.way * low.way, mouths)
    }
}

/// Two halves that magnets pull together.
#[derive(Clone, Debug, PartialEq)]
pub struct Coupling {
    pub hoses: [f64; 2],
    pub sides: [Side; 2],
    pub cuff: f64,
    pub taper: bool,
    /// Diameter and thickness.
    pub magnet: [f64; 2],
    /// Magnets in each half.
    pub count: u32,
    pub wall: f64,
    pub gap: f64,
}

/// How far the ring of one half reaches into the other.
const REGISTER: f64 = 3.0;

pub struct Halves {
    /// The half with the ring, and the one that takes it, each standing on
    /// its cuff.
    pub halves: [Made; 2],
    /// Height of the faces that meet.
    pub faces: [f64; 2],
}

impl Coupling {
    fn cuffs(&self) -> [Cuff; 2] {
        [0, 1].map(|i| Cuff::new(self.hoses[i], self.sides[i], self.cuff, self.taper, self.wall, self.gap))
    }

    /// Outside of the ring that goes into the other half.
    fn lip(&self) -> f64 {
        let [a, b] = self.cuffs();
        a.way.max(b.way) + self.wall
    }

    /// Radius of the circle the magnets stand on.
    fn circle(&self) -> f64 {
        self.lip() + self.gap + self.wall + self.magnet[0] / 2.0 + 0.2
    }

    pub fn limit(&self) -> Option<Limit> {
        let sizes = [
            ("hose", self.hoses[0], 5.0, 200.0),
            ("hose_2", self.hoses[1], 5.0, 200.0),
            ("wall", self.wall, 1.2, 6.0),
            ("cuff", self.cuff, 8.0, 100.0),
            ("magnet", self.magnet[0], 3.0, 20.0),
            ("magnet_height", self.magnet[1], 1.0, 10.0),
            ("clearance", self.gap, 0.0, 1.0),
        ];
        if let Some(l) = within(&sizes) {
            return Some(l);
        }
        if self.count < 2 {
            return no("magnets", "least", 2.0);
        }
        for (i, field) in ["hose", "hose_2"].into_iter().enumerate() {
            let least = Cuff::least(self.sides[i], self.cuff, self.taper, self.wall, self.gap);
            if self.hoses[i] < least - 1e-9 {
                return no(field, "least", least);
            }
        }
        // Between two magnets there is a wall too.
        let most = (PI / ((self.magnet[0] + 0.2 + self.wall) / 2.0 / self.circle()).min(1.0).asin()).floor().min(24.0);
        if f64::from(self.count) > most {
            return no("magnets", "most", most);
        }
        None
    }

    pub fn build(&self) -> Result<Halves> {
        refuse(self.limit())?;
        let mut faces = [0.0; 2];
        let mut halves = Vec::new();
        let (lip, circle) = (self.lip(), self.circle());
        let [md, mh] = self.magnet;
        let rim = circle + md / 2.0 + 0.1 + self.wall;
        for (i, c) in self.cuffs().iter().enumerate() {
            let mut tube = Tube::new(rim, self.wall);
            // The cuff, and then a cone out to the flange. It stops a hose
            // that goes over the cuff.
            let start = match c.side {
                Side::Over => tube.skin(c.tip),
                Side::Into => c.root,
            };
            tube.out(0.0, if c.side == Side::Over { start } else { c.tip });
            let step = match c.side {
                Side::Over => self.cuff + (c.root - c.way) / CONE,
                Side::Into => self.cuff,
            };
            let thick = (mh + 0.2).max(REGISTER + 0.3) + self.wall;
            let edge = rim.max(start + 0.5) * tube.round.fat;
            let cone = self.cuff + (edge - start) / CONE;
            let face = (cone + thick).max(step + REGISTER + 0.3 + self.wall);
            tube.out(self.cuff, start);
            tube.out(cone, edge);
            tube.out(face, edge);
            tube.hole(-1.0, c.tip.min(if c.side == Side::Into { c.way } else { f64::INFINITY }));
            if c.side == Side::Over {
                tube.hole(0.0, c.tip);
                tube.hole(self.cuff, c.root);
                tube.hole(step, c.way);
            }
            tube.hole(face + REGISTER + 1.0, c.way);
            let line = Line { up: face, radius: 1.0, bend: 0.0 };
            let (mut outer, mut bore) = (line.loft(&tube.outer)?, line.loft(&tube.inner)?);
            if i == 0 {
                let line = Line { up: face + REGISTER, radius: 1.0, bend: 0.0 };
                let round = &tube.round;
                let lead = 0.6;
                outer = outer.union(&line.loft(&[(face - 1.0, round.circle(lip)), (face + REGISTER - lead, round.circle(lip)), (face + REGISTER, round.circle(lip - lead))])?);
            } else {
                let room = tube.round.hole(lip + self.gap);
                bore = bore.union(&line.loft(&[(face - REGISTER - 0.3, room.clone()), (face + 1.0, room)])?);
            }
            let hole = pull(&hole_disc(md + 0.2), face - mh - 0.2, face + REGISTER + 2.0);
            for k in 0..self.count {
                let t = TAU * f64::from(k) / f64::from(self.count);
                outer = outer.difference(&hole.translate(Vec3::new(circle * t.cos(), circle * t.sin(), 0.0)));
            }
            faces[i] = face;
            halves.push(made(outer, bore, c.way, PI * c.way * c.way, Vec::new())?);
        }
        let halves = halves.try_into().map_err(|_| KernelError::Empty)?;
        Ok(Halves { halves, faces })
    }
}

/// The gaps of the rings, mm per side. The first has one notch.
pub const RINGS: [f64; 6] = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5];
const RING_HEIGHT: f64 = 12.0;

pub fn rings_limit(hose: f64, side: Side, wall: f64) -> Option<Limit> {
    let least = if side == Side::Into { up(2.0 * (RINGS[5] + wall + 1.5)).max(8.0) } else { 8.0 };
    within(&[("wall", wall, 1.2, 6.0), ("hose", hose, least, 200.0)])
}

/// Short rings to try on a hose, one for each gap, marked by notches.
pub fn rings(hose: f64, side: Side, wall: f64) -> Result<Vec<Solid>> {
    refuse(rings_limit(hose, side, wall))?;
    RINGS.iter().enumerate().map(|(i, gap)| {
        let (inner, outer) = match side {
            Side::Over => (hose / 2.0 + gap, hose / 2.0 + gap + wall),
            Side::Into => (hose / 2.0 - gap - wall, hose / 2.0 - gap),
        };
        let mut ring = pull(&disc(2.0 * outer), 0.0, RING_HEIGHT).difference(&pull(&hole_disc(2.0 * inner), -1.0, RING_HEIGHT + 1.0));
        for k in 0..=i {
            let turn = (3.4 / outer).to_degrees() * (k as f64 - i as f64 / 2.0);
            ring = ring.difference(&block([-0.75, -outer - 1.0, RING_HEIGHT - 1.6], [0.75, -inner + 0.5, RING_HEIGHT + 1.0]).rotate(0.0, 0.0, turn));
        }
        Solid::checked(ring)
    }).collect()
}
