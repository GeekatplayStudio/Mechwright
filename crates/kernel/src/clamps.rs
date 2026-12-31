//! Clamps for pipes and bars: two equal halves with a gap between them that
//! screws close. On a wall for one pipe or a row of them, or two pairs back
//! to back that join two pipes side by side or crossed.
//!
//! Every half lies on its flat side with the channel up, so it prints
//! without supports.

use glam::{DMat4, DVec3};
use manifold_rust::linalg::Vec3;

use crate::components::{hole_disc, pull, rod, rounded};
use crate::fasteners::FastenerInfo;
use crate::mesh::Solid;
use crate::nozzles::{Limit, no, refuse, within};
use crate::printed::metric;
use crate::Result;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Holds {
    /// This many pipes side by side, `width` along each.
    Row { count: u32, width: f64 },
    /// A second pipe, side by side with the first or across it.
    Second { pipe: f64, crossed: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clamp {
    /// Outside of the pipe.
    pub pipe: f64,
    pub holds: Holds,
    pub screw: String,
    /// Rubber around the pipe.
    pub lining: f64,
    /// What the screws can close.
    pub gap: f64,
    /// Least material around the pipe.
    pub wall: f64,
}

/// One half: its shape as it prints, and where it stands when closed.
pub struct Half {
    pub solid: Solid,
    pub place: DMat4,
}

pub struct Closed {
    pub halves: Vec<Half>,
    /// What a screw goes through.
    pub through: f64,
    pub screws: u32,
}

/// Lengths that screws are sold in.
const LENGTHS: [f64; 24] = [10.0, 12.0, 16.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0, 80.0, 90.0, 100.0, 110.0, 120.0, 130.0, 140.0, 150.0, 160.0];
/// Rounding of the corners.
const ROUND: f64 = 3.0;

impl Clamp {
    fn info(&self) -> Result<FastenerInfo> {
        metric(&self.screw)
    }

    fn channel(&self, pipe: f64) -> f64 {
        pipe / 2.0 + self.lining
    }

    /// Height of a half.
    fn high(&self, pipe: f64) -> f64 {
        self.wall + self.channel(pipe) - self.gap / 2.0
    }

    /// Between a screw and the pipe beside it.
    fn beside(&self) -> f64 {
        (self.wall * 0.6).max(2.0)
    }

    /// From one screw to the next, over a pipe.
    fn step(&self, i: &FastenerInfo) -> f64 {
        let pipe = match self.holds {
            Holds::Second { pipe, .. } => pipe.max(self.pipe),
            Holds::Row { .. } => self.pipe,
        };
        2.0 * (self.channel(pipe) + self.beside()) + i.clearance_normal
    }

    /// From the middle of a screw to the edge: a washer lies on it whole.
    fn edge(&self, i: &FastenerInfo) -> f64 {
        (i.washer_outer / 2.0 + 1.0).max(i.clearance_normal / 2.0 + self.beside())
    }

    /// What cannot be made, and a number that can.
    pub fn limit(&self) -> Option<Limit> {
        let mut sizes = vec![("pipe", self.pipe, 4.0, 160.0), ("lining", self.lining, 0.0, 8.0), ("wall", self.wall, 2.4, 20.0), ("gap", self.gap, 0.4, 6.0)];
        let least = self.info().map_or(5.0, |i| (2.0 * self.edge(&i)).ceil());
        match self.holds {
            Holds::Row { count, width } => sizes.extend([("count", f64::from(count), 1.0, 8.0), ("width", width, least, 200.0)]),
            Holds::Second { pipe, .. } => sizes.push(("pipe_2", pipe, 4.0, 160.0)),
        }
        if let Some(l) = within(&sizes) {
            return Some(l);
        }
        // The two halves must still go round the pipe.
        let small = match self.holds {
            Holds::Second { pipe, .. } => pipe.min(self.pipe),
            Holds::Row { .. } => self.pipe,
        };
        (self.gap > small / 3.0).then(|| no("gap", "most", (small / 3.0 * 10.0).floor() / 10.0)).flatten()
    }

    fn half(&self, pipe: f64, i: &FastenerInfo) -> Result<Solid> {
        let (step, edge, high) = (self.step(i), self.edge(i), self.high(pipe));
        let r = self.channel(pipe);
        let (count, wide, deep, rows) = match self.holds {
            Holds::Row { count, width } => (count, f64::from(count) * step + 2.0 * edge, width, vec![0.0]),
            Holds::Second { .. } => (1, step + 2.0 * edge, step + 2.0 * edge, vec![-step / 2.0, step / 2.0]),
        };
        let mut body = pull(&rounded(wide, deep, ROUND.min(edge - 0.5)), 0.0, high);
        let along = pull(&hole_disc(2.0 * r), -deep, deep).rotate(90.0, 0.0, 0.0);
        for k in 0..count {
            let x = (f64::from(k) - f64::from(count - 1) / 2.0) * step;
            body = body.difference(&along.translate(Vec3::new(x, 0.0, high + self.gap / 2.0)));
        }
        let hole = pull(&hole_disc(i.clearance_normal), -1.0, high + 1.0);
        for k in 0..=count {
            for y in &rows {
                body = body.difference(&hole.translate(Vec3::new((f64::from(k) - f64::from(count) / 2.0) * step, *y, 0.0)));
            }
        }
        Solid::checked(body)
    }

    pub fn build(&self) -> Result<Closed> {
        let i = self.info()?;
        refuse(self.limit())?;
        let over = |z: f64| DMat4::from_translation(DVec3::Z * z) * DMat4::from_rotation_x(std::f64::consts::PI);
        let first = self.half(self.pipe, &i)?;
        let pair = 2.0 * self.high(self.pipe) + self.gap;
        let mut halves = vec![Half { solid: first.clone(), place: DMat4::IDENTITY }, Half { solid: first, place: over(pair) }];
        let (pipe, crossed) = match self.holds {
            Holds::Row { count, .. } => return Ok(Closed { halves, through: pair, screws: count + 1 }),
            Holds::Second { pipe, crossed } => (pipe, crossed),
        };
        let second = self.half(pipe, &i)?;
        let turn = DMat4::from_translation(DVec3::Z * pair) * DMat4::from_rotation_z(if crossed { std::f64::consts::FRAC_PI_2 } else { 0.0 });
        let more = 2.0 * self.high(pipe) + self.gap;
        halves.push(Half { solid: second.clone(), place: turn });
        halves.push(Half { solid: second, place: turn * over(more) });
        Ok(Closed { halves, through: pair + more, screws: 4 })
    }

    /// The screw to buy for two pipes: through everything, two washers and
    /// a nut, and two turns more.
    pub fn bolt(&self, through: f64) -> Result<f64> {
        let i = self.info()?;
        let need = through + 2.0 * i.washer_thickness + i.nut_thickness + 2.0 * i.pitch;
        Ok(LENGTHS.into_iter().find(|l| *l >= need).unwrap_or_else(|| (need / 10.0).ceil() * 10.0))
    }

    /// A pipe in each channel, for tests and pictures.
    pub fn pipes(&self, long: f64) -> Vec<Solid> {
        let pair = 2.0 * self.high(self.pipe) + self.gap;
        let lie = |d: f64, z: f64| rod(d, -long / 2.0, long / 2.0).rotate(90.0, 0.0, 0.0).translate(Vec3::new(0.0, 0.0, z));
        let mut all = vec![lie(self.pipe, pair / 2.0)];
        if let Holds::Second { pipe, crossed } = self.holds {
            all.push(lie(pipe, pair + self.high(pipe) + self.gap / 2.0).rotate(0.0, 0.0, if crossed { 90.0 } else { 0.0 }));
        }
        all.into_iter().filter_map(|m| Solid::checked(m).ok()).collect()
    }
}
