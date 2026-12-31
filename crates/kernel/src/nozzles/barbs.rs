//! Barbed fittings for soft hoses: ridges that the hose is pushed over, and
//! at the other end more of them, a pipe thread, or nothing.
//!
//! A ridge rises slowly from the side the hose comes from and falls away at
//! once behind. On an end that points up the fall is a short cone, so that it
//! prints in the air.

use std::f64::consts::PI;

use manifold_rust::cross_section::CrossSection;

use super::{Branch, COLLAR, CONE, Cuff, Hold, Limit, Line, Made, Mouth, Nozzle, Side, Tube, down, made, no, refuse, up, within};
use crate::components::pull;
use crate::fasteners::{PIPE_DEPTH, pipe_thread};
use crate::mesh::Solid;
use crate::Result;

/// The ridges of one fitting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Barbs {
    pub count: u32,
    /// How far they stand out over the inside of the hose, mm per side;
    /// `None` for what suits the hose.
    pub grip: Option<f64>,
}

/// The edge of a ridge, so that it is more than a line of plastic.
const EDGE: f64 = 0.3;
/// Smooth tube behind the last ridge.
const NECK: f64 = 2.0;
/// The narrowest way through, as a radius.
const WAY: f64 = 1.0;

impl Barbs {
    pub fn grip(&self, hose: f64) -> f64 {
        self.grip.unwrap_or_else(|| ((hose * 0.8).round() / 10.0).clamp(0.5, 1.5))
    }

    /// From one ridge to the next.
    fn pitch(&self, hose: f64) -> f64 {
        (hose * 0.35).max(3.5 * self.grip(hose)).max(3.0).min((3.5 * self.grip(hose)).max(7.0))
    }

    /// The end of a fitting for this hose.
    pub(super) fn cuff(&self, hose: f64, wall: f64) -> Cuff {
        let half = hose / 2.0;
        let tip = half - (half * 0.05).clamp(0.2, 0.6);
        let depth = f64::from(self.count) * self.pitch(hose) + NECK;
        Cuff { side: Side::Into, tip, root: half, half, way: tip - wall - 0.05, wall, depth, barbs: Some(*self) }
    }

    /// The smallest hose that leaves a way through.
    pub(super) fn least(&self, wall: f64) -> f64 {
        up(2.0 * ((WAY + wall + 0.05) / 0.95).max(WAY + wall + 0.25)).max(5.0)
    }
}

impl Tube {
    /// Ridges on the end that stands on the plate, with its tip down.
    pub(super) fn ridges_below(&mut self, c: &Cuff) {
        let Some(b) = c.barbs else { return };
        let (pitch, grip) = (b.pitch(2.0 * c.half), b.grip(2.0 * c.half));
        for i in 0..b.count {
            let top = f64::from(i + 1) * pitch;
            self.out(top - 0.2 - EDGE, c.half + grip);
            self.out(top - 0.2, c.half + grip);
            self.out(top, c.half);
        }
    }

    /// Ridges on an end that points up and begins at `from`.
    pub(super) fn ridges_above(&mut self, from: f64, c: &Cuff) {
        let Some(b) = c.barbs else { return };
        let (pitch, grip) = (b.pitch(2.0 * c.half), b.grip(2.0 * c.half));
        // Steep on an end that leans too, or it would not hold the hose.
        let rise = grip / CONE;
        for i in 0..b.count {
            let low = from + NECK + f64::from(i) * pitch;
            self.out(low, c.half);
            self.out(low + rise, c.half + grip);
            self.out(low + rise + EDGE, c.half + grip);
        }
    }
}

/// A pipe thread that fittings can be bought for.
#[derive(Debug, PartialEq)]
pub struct Thread {
    pub name: &'static str,
    /// Outside, mm.
    pub diameter: f64,
    pub pitch: f64,
    pub length: f64,
    /// Across the flats of the hexagon.
    pub spanner: f64,
}

const fn thread(name: &'static str, diameter: f64, pitch: f64, length: f64, spanner: f64) -> Thread {
    Thread { name, diameter, pitch, length, spanner }
}

/// ISO 228, and the American garden hose thread (ASME B1.20.7).
pub const THREADS: [Thread; 7] = [
    thread("g1/8", 9.728, 0.907, 8.0, 14.0),
    thread("g1/4", 13.157, 1.337, 11.0, 19.0),
    thread("g3/8", 16.662, 1.337, 12.0, 22.0),
    thread("g1/2", 20.955, 1.814, 15.0, 27.0),
    thread("g3/4", 26.441, 1.814, 16.0, 32.0),
    thread("g1", 33.249, 2.309, 19.0, 41.0),
    thread("ght", 26.988, 2.209, 14.0, 32.0),
];
/// Taken off a printed thread, per side, so that it goes in.
const PLAY: f64 = 0.15;

impl Thread {
    fn outside(&self) -> f64 {
        self.diameter / 2.0 - PLAY
    }

    /// Radius at the bottom of its grooves.
    fn core(&self) -> f64 {
        self.outside() - PIPE_DEPTH * self.pitch
    }
}

/// What is at the other end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// A second hose, `bend` degrees out of line.
    Barb { hose: f64, bend: f64 },
    /// Two more hoses, `angle` degrees between them.
    Branch { hoses: [f64; 2], angle: f64 },
    Thread(&'static Thread),
    /// Closed.
    Plug,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Barb {
    /// Inside of the hose.
    pub hose: f64,
    pub end: End,
    /// Ridges on each end.
    pub count: u32,
    pub grip: Option<f64>,
    pub wall: f64,
}

/// The largest soft hose.
const MOST: f64 = 80.0;

impl Barb {
    fn barbs(&self) -> Barbs {
        Barbs { count: self.count, grip: self.grip }
    }

    /// Outside of the ridges in the first hose.
    pub fn ridge(&self) -> f64 {
        self.hose + 2.0 * self.barbs().grip(self.hose)
    }

    /// Across the flats of the hexagon: wide enough to stop the hose too.
    pub fn spanner(&self, thread: &Thread) -> f64 {
        thread.spanner.max((self.hose + 2.0 * COLLAR).ceil())
    }

    fn nozzle(&self, hose: f64, bend: f64) -> Nozzle {
        Nozzle { hose: self.hose, side: Side::Into, mouth: Mouth::Hose(Side::Into, hose), bend, cuff: 30.0, length: None, hold: Hold::Plain, wall: self.wall, gap: 0.0, barbs: Some(self.barbs()) }
    }

    fn branch(&self, hoses: [f64; 2], angle: f64) -> Branch {
        Branch { hose: self.hose, side: Side::Into, out: hoses, out_side: Side::Into, angle, cuff: 30.0, taper: false, wall: self.wall, gap: 0.0, barbs: Some(self.barbs()) }
    }

    /// What cannot be made, and a number that can.
    pub fn limit(&self) -> Option<Limit> {
        let mut sizes = vec![("wall", self.wall, 1.2, 6.0), ("barbs", f64::from(self.count), 2.0, 6.0)];
        if let Some(grip) = self.grip {
            sizes.push(("grip", grip, 0.3, 3.0));
        }
        if let Some(l) = within(&sizes) {
            return Some(l);
        }
        let least = self.barbs().least(self.wall);
        let mut hoses = vec![("hose", self.hose, least, MOST)];
        match self.end {
            End::Barb { hose, bend } => hoses.extend([("hose_2", hose, least, MOST), ("bend", bend, 0.0, 90.0)]),
            End::Branch { hoses: [a, b], angle } => hoses.extend([("hose_2", a, least, MOST), ("hose_3", b, least, MOST), ("angle", angle, 30.0, 70.0)]),
            End::Thread(_) | End::Plug => {}
        }
        if let Some(l) = within(&hoses) {
            return Some(l);
        }
        match self.end {
            End::Barb { hose, bend } => self.nozzle(hose, bend).limit().map(|l| Limit { field: if l.field == "width" { "hose_2" } else { l.field }, ..l }),
            End::Thread(t) if t.core() - self.wall < WAY => no("wall", "most", down(t.core() - WAY)),
            _ => None,
        }
    }

    pub fn build(&self) -> Result<Made> {
        refuse(self.limit())?;
        // A ridge on an end that leans has a rough underside at worst. The
        // question is whether the fitting itself hangs in the air.
        let smooth = Barb { grip: Some(0.0), ..self.clone() };
        match self.end {
            End::Barb { hose, bend } if bend > 0.0 => Ok(Made { supports: smooth.nozzle(hose, bend).build()?.supports, ..self.nozzle(hose, bend).build()? }),
            End::Barb { hose, bend } => self.nozzle(hose, bend).build(),
            End::Branch { hoses, angle } => Ok(Made { supports: smooth.branch(hoses, angle).build()?.supports, ..self.branch(hoses, angle).build()? }),
            End::Thread(t) => self.threaded(t),
            End::Plug => self.plug(),
        }
    }

    /// The barbs, a hexagon that grows out of them, and the thread on top.
    /// The face around the thread is flat, for a washer.
    fn threaded(&self, t: &Thread) -> Result<Made> {
        let c = self.barbs().cuff(self.hose, self.wall);
        let flats = self.spanner(t);
        let corner = flats / 3f64.sqrt();
        let mut tube = Tube::new(corner, self.wall);
        tube.out(0.0, c.tip);
        tube.ridges_below(&c);
        tube.out(c.depth, c.root);
        let full = c.depth + (corner - c.root) / CONE;
        let way = c.way.min(t.core() - self.wall - 0.05);
        // Room for a spanner, and for the way to get narrower inside.
        let face = full + (t.spanner * 0.2).max(4.0);
        tube.out(full, corner + 0.1);
        tube.out(face, corner + 0.1);
        let end = face + t.length;
        tube.hole(-1.0, c.way);
        tube.hole(c.depth, c.way);
        if way < c.way - 1e-6 {
            tube.hole(c.depth + (c.way - way) / CONE, way);
        }
        tube.hole(end + 1.0, way);
        let line = Line { up: end, radius: 1.0, bend: 0.0 };
        let hexagon = pull(&CrossSection::circle(corner, 6), -1.0, face + 1.0);
        let body = line.loft(&tube.outer)?.intersection(&hexagon);
        let bore = line.loft(&tube.inner)?;
        // Whether it hangs in the air is a question about the rest: the
        // flanks of a thread are short and always print.
        let plain = made(body.clone(), bore.clone(), c.way, PI * c.way * c.way, vec![PI * way * way])?;
        let thread = pipe_thread(t.pitch, t.outside(), face - 0.3 * t.pitch, end)?;
        let solid = Solid::checked(body.union(&thread.0).difference(&bore))?;
        Ok(Made { solid, ..plain })
    }

    /// A collar with a closed top.
    fn plug(&self) -> Result<Made> {
        let c = self.barbs().cuff(self.hose, self.wall);
        let wide = c.half + COLLAR;
        let mut tube = Tube::new(wide, self.wall);
        tube.out(0.0, c.tip);
        tube.ridges_below(&c);
        tube.out(c.depth, c.root);
        let out = c.depth + (wide - c.root) / CONE;
        // The hollow ends in a cone, which needs nothing under it.
        let roof = (c.way - 0.2) / CONE;
        let top = (out + 2.0).max(roof + self.wall * 1.5 + 1.0);
        tube.out(out, wide);
        tube.out(top, wide);
        tube.hole(-1.0, c.way);
        tube.hole(top - self.wall * 1.5 - roof, c.way);
        tube.hole(top - self.wall * 1.5, 0.2);
        let line = Line { up: top, radius: 1.0, bend: 0.0 };
        made(line.loft(&tube.outer)?, line.loft(&tube.inner)?, c.way, PI * c.way * c.way, Vec::new())
    }
}
