//! A tray with a pocket for each thing that was traced from a photo.

use glam::DVec2;
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;

use crate::containers::round_rect;
use crate::drives::pull;
use crate::mesh::Solid;
use crate::trace::holds;
use crate::{KernelError, Result};

/// The least wall that is left beside a place for fingers, mm.
const THIN: f64 = 1.6;

fn bad(text: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(text.into())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tray {
    /// Outside; None: as large as the pockets need.
    pub width: Option<f64>,
    pub depth: Option<f64>,
    /// How deep the things lie in it, and what is left under them.
    pub pocket: f64,
    pub floor: f64,
    /// From the pockets to the outside, at least.
    pub border: f64,
    pub radius: f64,
    /// Width of the places for fingers beside each pocket; 0 for none.
    pub finger: f64,
}

pub struct Made {
    pub solid: Solid,
    pub size: [f64; 3],
}

fn section(points: &[[f64; 2]]) -> CrossSection {
    CrossSection::new(vec![points.iter().map(|p| Vec2::new(p[0], p[1])).collect()])
}

/// The box around outlines.
pub fn around(outlines: &[Vec<[f64; 2]>]) -> (DVec2, DVec2) {
    outlines.iter().flatten().fold((DVec2::MAX, DVec2::MIN), |a, p| (a.0.min(DVec2::from_array(*p)), a.1.max(DVec2::from_array(*p))))
}

impl Tray {
    /// Outlines are in mm, counter-clockwise; they keep their places to each
    /// other and stand in the middle of the tray.
    pub fn build(&self, outlines: &[Vec<[f64; 2]>]) -> Result<Made> {
        for (name, v, lo, hi) in [("pocket_depth", self.pocket, 1.0, 100.0), ("floor", self.floor, 0.6, 20.0), ("border", self.border, THIN, 50.0), ("radius", self.radius, 0.0, 30.0), ("finger", self.finger, 0.0, 40.0)] {
            if !(lo..=hi).contains(&v) {
                return Err(bad(format!("`{name}` is {lo} to {hi} mm")));
            }
        }
        if outlines.is_empty() {
            return Err(bad("there is nothing to make pockets for"));
        }
        let (lo, hi) = around(outlines);
        let least = hi - lo + 2.0 * self.border;
        let side = |name: &str, asked: Option<f64>, least: f64| match asked {
            Some(v) if v < least - 0.01 => Err(bad(format!("`{name}` must be at least {:.1} mm for these pockets", least))),
            Some(v) if v > 1000.0 => Err(bad(format!("`{name}` is at most 1000 mm"))),
            Some(v) => Ok(v),
            None => Ok(least),
        };
        let size = DVec2::new(side("width", self.width, least.x)?, side("depth", self.depth, least.y)?);
        let middle = (lo + hi) / 2.0;
        let slab = |inset: f64, radius: f64| {
            let steps = if radius > 0.1 { [12; 4] } else { [0; 4] };
            section(&round_rect(size.x - 2.0 * inset, size.y - 2.0 * inset, radius, steps))
        };
        let mut pockets = CrossSection::default();
        let mut fingers = CrossSection::default();
        for o in outlines {
            let o: Vec<DVec2> = o.iter().map(|p| DVec2::from_array(*p) - middle).collect();
            pockets = pockets.union(&section(&o.iter().map(DVec2::to_array).collect::<Vec<_>>()));
            if self.finger > 0.0 {
                fingers = fingers.union(&self.fingers(&o));
            }
        }
        let inside = slab(THIN, self.radius - THIN);
        let pockets = pockets.union(&fingers.intersection(&inside));
        let high = self.floor + self.pocket;
        let solid = pull(&slab(0.0, self.radius), 0.0, high).difference(&pull(&pockets, self.floor, high + 1.0));
        Ok(Made { solid: Solid::checked(solid)?, size: [size.x, size.y, high] })
    }

    /// Room for two fingers, across the thing and over its middle.
    fn fingers(&self, o: &[DVec2]) -> CrossSection {
        let n = o.len();
        let (mut area, mut mid) = (0.0, DVec2::ZERO);
        for i in 0..n {
            let (a, b) = (o[i], o[(i + 1) % n]);
            let k = a.perp_dot(b);
            area += k;
            mid += (a + b) * k / 3.0;
        }
        mid /= area;
        // The way it is long, from how its area is spread.
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for i in 0..n {
            let (a, b) = (o[i] - mid, o[(i + 1) % n] - mid);
            let k = a.perp_dot(b) / 12.0;
            xx += k * (a.x * a.x + a.x * b.x + b.x * b.x);
            yy += k * (a.y * a.y + a.y * b.y + b.y * b.y);
            xy += k * (2.0 * a.x * a.y + a.x * b.y + b.x * a.y + 2.0 * b.x * b.y) / 2.0;
        }
        let along = DVec2::from_angle(0.5 * (2.0 * xy).atan2(xx - yy));
        let across = along.perp();
        // Where a line across it meets its sides. The middle of a bent thing
        // may lie beside it: then the nearest part is taken.
        let mut meets: Vec<f64> = (0..n)
            .filter_map(|i| {
                let (a, b) = (o[i] - mid, o[(i + 1) % n] - mid);
                let (u, v) = (a.dot(along), b.dot(along));
                ((u > 0.0) != (v > 0.0)).then(|| a.lerp(b, u / (u - v)).dot(across))
            })
            .collect();
        meets.sort_by(f64::total_cmp);
        let parts = meets.chunks_exact(2).map(|c| (c[0], c[1]));
        let Some((from, to)) = parts.min_by(|a, b| if holds(o, mid) { let out = |p: &(f64, f64)| p.0.max(-p.1).max(0.0); out(a).total_cmp(&out(b)) } else { a.0.abs().min(a.1.abs()).total_cmp(&b.0.abs().min(b.1.abs())) }) else { return CrossSection::default() };
        let r = self.finger / 2.0;
        // A finger's width beside it, as far as its round end.
        let ends = [from - 0.3 * self.finger, to + 0.3 * self.finger].map(|t| mid + across * t);
        let round: Vec<Vec2> = ends.iter().flat_map(|c| (0..32).map(move |i| *c + DVec2::from_angle(std::f64::consts::TAU * f64::from(i) / 32.0) * r)).map(|p| Vec2::new(p.x, p.y)).collect();
        CrossSection::hull_points(&round)
    }
}
