//! Crown gears: teeth on the face of a disc, for a straight spur pinion
//! that lies across it.
//!
//! The teeth are what the pinion leaves standing. It rolls round the disc
//! while it turns, and every place its own teeth pass through is cut away.
//! So the two fit each other exactly over the whole width, though the tooth
//! changes along it: towards the middle its foot is cut away, towards the
//! outside it comes to a point. The width ends before either.

use std::f64::consts::{PI, TAU};

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use manifold_rust::manifold::Manifold;

use super::{GearKind, GearSpec, Tooth, bad};
use crate::Result;
use crate::mesh::{Solid, TriMesh};

/// The narrowest teeth worth having, in modules.
const LEAST_WIDTH: f64 = 1.5;
/// How far the teeth reach inwards and outwards of the pitch circle at most.
const REACH: (f64, f64) = (3.0, 5.0);
/// What is left at the tip of a tooth, in modules.
const LAND: f64 = 0.2;

/// The sizes of a crown gear. Heights count from its flat side.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Crown {
    /// The tooth of the pinion it runs with.
    pinion: Tooth,
    /// Turns of this gear for one of the pinion.
    slow: f64,
    teeth: f64,
    module: f64,
    /// Half of what the play takes from the pinion's tooth, and widens the
    /// spaces here by, as an angle of the pinion.
    play: f64,
    /// The axis of the pinion.
    pub height: f64,
    /// The ground between the teeth, and their tips.
    pub floor: f64,
    pub top: f64,
    /// Where the teeth begin and end, from the axis.
    pub inner: f64,
    pub outer: f64,
}

impl Crown {
    /// The farthest the pinion's cutting teeth reach from its axis.
    fn deep(&self) -> f64 {
        self.pinion.tip + 0.25 * self.module
    }

    /// Half the angle of the pinion's tooth as it cuts, at a radius of its
    /// own: a little wider than it is, for the play, and a little longer.
    fn cutter(&self, q: f64) -> f64 {
        let tip = self.pinion.tip;
        let blunt = self.pinion.half_at(tip).min(0.1 * self.module / q);
        self.pinion.half_at(q).max(if q > tip { blunt } else { 0.0 }) + 2.0 * self.play
    }

    /// Half the angle of the space between two teeth at a distance from the
    /// axis and a height.
    fn space(&self, rho: f64, z: f64) -> f64 {
        let down = self.height - z;
        let deep = self.deep();
        let far = ((deep * deep - down * down).max(0.0).sqrt() / rho).min(0.99).asin();
        // Where the pinion is when it passes here, and how far it has turned
        // by then.
        let edge = |t: f64| {
            let y = rho * t.sin();
            t - (y.atan2(down) - self.cutter(y.hypot(down))) * self.slow
        };
        const STEPS: i32 = 40;
        let at = |i: i32| far * f64::from(i) / f64::from(STEPS);
        let best = (-STEPS..=STEPS).max_by(|a, b| edge(at(*a)).total_cmp(&edge(at(*b)))).unwrap_or(0);
        let (mut lo, mut hi) = (at((best - 1).max(-STEPS)), at((best + 1).min(STEPS)));
        for _ in 0..24 {
            let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if edge(a) < edge(b) { lo = a } else { hi = b }
        }
        edge((lo + hi) / 2.0).max(edge(at(best)))
    }

    /// Width of a tooth, mm.
    fn wide(&self, rho: f64, z: f64) -> f64 {
        2.0 * rho * (PI / self.teeth - self.space(rho, z))
    }

    /// Find where the teeth begin and end. False when hardly any are left.
    fn fit_width(&mut self) -> bool {
        let m = self.module;
        let pitch = m * self.teeth / 2.0;
        // Further in the tips would meet the pinion below its base circle,
        // where its flank has no involute.
        let below = self.height - self.top;
        self.inner = (self.pinion.base * self.pinion.base / below / self.slow).max(pitch - REACH.0 * m);
        let pointed = |rho: f64| self.wide(rho, self.top) < LAND * m;
        let (mut lo, mut hi) = (self.inner, pitch + REACH.1 * m);
        if pointed(lo) {
            return false;
        }
        if pointed(hi) {
            for _ in 0..40 {
                let mid = (lo + hi) / 2.0;
                if pointed(mid) { hi = mid } else { lo = mid }
            }
            hi = lo;
        }
        self.outer = hi;
        let least = |rho: f64| (0..=10).map(|i| self.wide(rho, self.floor + (self.top - self.floor) * f64::from(i) / 10.0)).fold(f64::INFINITY, f64::min);
        let steps = ((self.outer - self.inner) / (0.05 * m)).ceil().max(0.0) as u32;
        self.inner = (0..=steps).map(|i| self.inner + 0.05 * m * f64::from(i)).find(|rho| least(*rho) >= 0.4 * m).unwrap_or(self.outer);
        self.outer - self.inner >= LEAST_WIDTH * m
    }

    /// The middle of the teeth, from the axis: where the pinion goes.
    pub fn middle(&self) -> f64 {
        (self.inner + self.outer) / 2.0
    }

    /// The radius of the disc.
    pub fn rim(&self) -> f64 {
        self.outer + 0.25 * self.module
    }

    /// All the teeth, each a closed body that reaches a little into the disc.
    fn solid(&self, points: usize) -> Result<Manifold> {
        const ALONG: usize = 9;
        let sunk = 0.5 * self.floor.min(self.module);
        let rows: Vec<Vec<(f64, f64, f64)>> = (0..ALONG)
            .map(|i| {
                let rho = self.inner + (self.outer - self.inner) * i as f64 / (ALONG - 1) as f64;
                let half = |z: f64| PI / self.teeth - self.space(rho, z);
                let up = (0..points).map(|j| self.floor + (self.top - self.floor) * j as f64 / (points - 1) as f64);
                std::iter::once((rho, half(self.floor), self.floor - sunk)).chain(up.map(|z| (rho, half(z), z))).collect()
            })
            .collect();
        let high = points + 1;
        let mut mesh = TriMesh::default();
        for k in 0..self.teeth as u32 {
            let turn = TAU * f64::from(k) / self.teeth;
            let first = mesh.positions.len() as u32;
            for side in [-1.0, 1.0] {
                for (rho, half, z) in rows.iter().flatten() {
                    let a = turn + side * half;
                    mesh.positions.push([rho * a.cos(), rho * a.sin(), *z]);
                }
            }
            let at = |side: usize, i: usize, j: usize| first + ((side * ALONG + i) * high + j) as u32;
            let mut quad = |a: u32, b: u32, c: u32, d: u32| mesh.tris.extend([[a, b, c], [a, c, d]]);
            for i in 0..ALONG - 1 {
                for j in 0..high - 1 {
                    quad(at(0, i, j), at(0, i + 1, j), at(0, i + 1, j + 1), at(0, i, j + 1));
                    quad(at(1, i, j), at(1, i, j + 1), at(1, i + 1, j + 1), at(1, i + 1, j));
                }
                quad(at(0, i, 0), at(1, i, 0), at(1, i + 1, 0), at(0, i + 1, 0));
                quad(at(0, i, high - 1), at(0, i + 1, high - 1), at(1, i + 1, high - 1), at(1, i, high - 1));
            }
            for j in 0..high - 1 {
                quad(at(0, 0, j), at(0, 0, j + 1), at(1, 0, j + 1), at(1, 0, j));
                quad(at(0, ALONG - 1, j), at(1, ALONG - 1, j), at(1, ALONG - 1, j + 1), at(0, ALONG - 1, j + 1));
            }
        }
        Ok(Solid::from_mesh(&mesh)?.0)
    }
}

/// Why a crown gear cannot be made with these numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CrownLimit {
    /// The pinion has too few teeth, or too many.
    Pinion,
    /// It has to be this thick, mm.
    Thickness(f64),
    /// It needs this many teeth for its pinion.
    Teeth(u32),
    /// No number of teeth is enough.
    Never,
}

impl CrownLimit {
    fn say(self, mate: u32) -> String {
        match self {
            CrownLimit::Pinion => "the pinion of a crown gear has 8 to 200 teeth".into(),
            CrownLimit::Thickness(t) => format!("a crown gear of this module is at least {t} mm thick"),
            CrownLimit::Teeth(z) => format!("a crown gear needs more teeth for a pinion of {mate}: at least {z}"),
            CrownLimit::Never => "no crown gear can be made for this pinion: give it more teeth or another pressure angle".into(),
        }
    }
}

impl GearSpec {
    /// The sizes of a crown gear, or why it cannot be made.
    pub(crate) fn crown(&self) -> Result<Crown> {
        let GearKind::Crown { mate_teeth } = self.kind else { return bad("this is not a crown gear") };
        self.cut_crown(mate_teeth).or_else(|why| bad(why.say(mate_teeth)))
    }

    /// For a crown gear: what it is short of, if anything.
    pub fn crown_limit(&self) -> Option<CrownLimit> {
        let GearKind::Crown { mate_teeth } = self.kind else { return None };
        self.cut_crown(mate_teeth).err()
    }

    fn cut_crown(&self, mate_teeth: u32) -> std::result::Result<Crown, CrownLimit> {
        if !(8..=200).contains(&mate_teeth) {
            return Err(CrownLimit::Pinion);
        }
        let m = self.module;
        let pinion = self.involute(m, mate_teeth, self.profile_shift());
        // The tips stay as far from the ground between the pinion's teeth as
        // the pinion's from the ground here.
        let below = pinion.pitch - (1.0 - self.profile_shift()) * m;
        let depth = pinion.tip + 0.25 * m - below;
        let least = depth + (0.5 * m).max(1.0);
        if self.thickness < least - 1e-9 {
            return Err(CrownLimit::Thickness((least * 10.0).ceil() / 10.0));
        }
        let with = |teeth: u32| {
            let mut c = Crown {
                pinion,
                slow: f64::from(mate_teeth) / f64::from(teeth),
                teeth: f64::from(teeth),
                module: m,
                play: self.backlash / (4.0 * pinion.pitch),
                height: self.thickness + below,
                floor: self.thickness - depth,
                top: self.thickness,
                inner: 0.0,
                outer: 0.0,
            };
            c.fit_width().then_some(c)
        };
        match with(self.teeth) {
            Some(c) => Ok(c),
            None => {
                // The more teeth, the wider they can be.
                let (mut lo, mut hi) = (self.teeth, super::MOST_TEETH);
                if hi <= lo || with(hi).is_none() {
                    return Err(CrownLimit::Never);
                }
                while hi - lo > 1 {
                    let mid = lo + (hi - lo) / 2;
                    if with(mid).is_some() { hi = mid } else { lo = mid }
                }
                Err(CrownLimit::Teeth(hi))
            }
        }
    }

    pub(super) fn build_crown(&self) -> Result<Solid> {
        let c = self.crown()?;
        let rim = c.rim();
        let disc = CrossSection::circle(rim, ((TAU * rim / 0.8).ceil() as i32).clamp(64, 256));
        let disc = self.with_bore(disc, c.inner);
        let body = Manifold::extrude(&disc.to_polygons(), c.floor, 0, 0.0, Vec2::new(1.0, 1.0));
        let body = body.union(&c.solid(self.flank_points.clamp(8, 24) as usize)?);
        self.dressed(body, c.floor, c.inner, true)
    }

    /// For a crown gear: how high over its flat side the axis of its pinion
    /// lies, and how far from its own axis the middle of the teeth is.
    pub fn crown_place(&self) -> Option<(f64, f64)> {
        self.crown().ok().map(|c| (c.height, c.middle()))
    }
}
