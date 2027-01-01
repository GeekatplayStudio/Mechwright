//! 2D profiles: what the drawing tools produce and what gets extruded.
//!
//! All 2D boolean and offset work happens here, before extrusion, because it
//! is far more robust than doing the same thing in 3D.

use std::f64::consts::TAU;

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use serde::{Deserialize, Serialize};

use crate::{KernelError, Result, positive};

pub type Pt = [f64; 2];

/// Mitre join, as a mechanical drawing expects sharp corners.
const JOIN_MITER: i32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Profile {
    /// Centred rectangle; `radius` rounds the corners.
    Rect { w: f64, h: f64, radius: f64 },
    /// Centred ellipse (a circle when `rx == ry`).
    Ellipse { rx: f64, ry: f64 },
    /// Regular polygon; `radius` is centre to corner.
    Ngon { sides: u32, radius: f64 },
    /// Closed outline drawn point by point.
    Polygon { points: Vec<Pt> },
    /// A wall: the line through `points` thickened to `width`.
    Path { points: Vec<Pt>, width: f64, closed: bool },
    /// An outline with rules and rounded corners. Filled when `width` is 0,
    /// otherwise a wall of that width.
    Sketch { sketch: crate::sketch::Sketch, width: f64 },
}

pub(crate) fn signed_area(p: &[Vec2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i].x * p[(i + 1) % n].y - p[(i + 1) % n].x * p[i].y).sum::<f64>() / 2.0
}

pub(crate) fn ccw(mut p: Vec<Vec2>) -> Vec<Vec2> {
    if signed_area(&p) < 0.0 {
        p.reverse();
    }
    p
}

fn circle_pts(rx: f64, ry: f64, segs: u32, phase: f64) -> Vec<Vec2> {
    (0..segs)
        .map(|i| {
            let a = phase + TAU * i as f64 / segs as f64;
            Vec2::new(rx * a.cos(), ry * a.sin())
        })
        .collect()
}

/// Drop consecutive duplicates (and a closing point equal to the first).
fn dedup(points: &[Pt]) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::with_capacity(points.len());
    for p in points {
        let v = Vec2::new(p[0], p[1]);
        if out.last().is_none_or(|l| (l.x - v.x).hypot(l.y - v.y) > 1e-9) {
            out.push(v);
        }
    }
    if out.len() > 1 {
        let (f, l) = (out[0], out[out.len() - 1]);
        if (f.x - l.x).hypot(f.y - l.y) <= 1e-9 {
            out.pop();
        }
    }
    out
}

/// Thicken an open polyline to `width` with mitred corners.
fn thicken_open(pts: &[Vec2], width: f64) -> Vec<Vec2> {
    let h = width / 2.0;
    let n = pts.len();
    let dir = |a: Vec2, b: Vec2| {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let l = dx.hypot(dy).max(1e-12);
        (dx / l, dy / l)
    };
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);
    for i in 0..n {
        let d_in = if i > 0 { dir(pts[i - 1], pts[i]) } else { dir(pts[0], pts[1]) };
        let d_out = if i + 1 < n { dir(pts[i], pts[i + 1]) } else { d_in };
        // Mitre direction is the average of the two segment normals.
        let (nx, ny) = (-(d_in.1 + d_out.1), d_in.0 + d_out.0);
        let nl = nx.hypot(ny);
        let (nx, ny, k) = if nl < 1e-9 {
            // A full reversal: fall back to the incoming normal.
            (-d_in.1, d_in.0, 1.0)
        } else {
            let (nx, ny) = (nx / nl, ny / nl);
            // 1/cos(half turn), capped so hairpins do not spike.
            let cos_half = (nx * -d_in.1 + ny * d_in.0).max(0.25);
            (nx, ny, 1.0 / cos_half)
        };
        left.push(Vec2::new(pts[i].x + nx * h * k, pts[i].y + ny * h * k));
        right.push(Vec2::new(pts[i].x - nx * h * k, pts[i].y - ny * h * k));
    }
    right.extend(left.into_iter().rev());
    ccw(right)
}

impl Profile {
    pub fn rect(w: f64, h: f64) -> Self {
        Self::Rect { w, h, radius: 0.0 }
    }

    pub fn circle(r: f64) -> Self {
        Self::Ellipse { rx: r, ry: r }
    }

    /// The filled region. `segs` is the number of segments in a full circle.
    pub fn section(&self, segs: u32) -> Result<CrossSection> {
        let segs = segs.clamp(3, 720);
        let cs = match self {
            Profile::Rect { w, h, radius } => {
                let (w, h) = (positive("width", *w)?, positive("depth", *h)?);
                let r = radius.clamp(0.0, w.min(h) / 2.0);
                if r < 1e-9 {
                    CrossSection::square_vec2(Vec2::new(w, h), true)
                } else {
                    let per = (segs / 4).max(1);
                    let mut pts = Vec::new();
                    let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
                    for (q, (sx, sy)) in corners.into_iter().enumerate() {
                        let (cx, cy) = (sx * (w / 2.0 - r), sy * (h / 2.0 - r));
                        for i in 0..=per {
                            let a = TAU / 4.0 * (q as f64 + i as f64 / per as f64);
                            pts.push(Vec2::new(cx + r * a.cos(), cy + r * a.sin()));
                        }
                    }
                    CrossSection::new(vec![pts])
                }
            }
            Profile::Ellipse { rx, ry } => {
                let (rx, ry) = (positive("radius", *rx)?, positive("radius", *ry)?);
                CrossSection::new(vec![circle_pts(rx, ry, segs, 0.0)])
            }
            Profile::Ngon { sides, radius } => {
                let r = positive("radius", *radius)?;
                let sides = (*sides).clamp(3, 720);
                // Rotate so one edge is parallel to X: squares come out square.
                let phase = TAU / 4.0 - TAU / (2.0 * sides as f64);
                CrossSection::new(vec![circle_pts(r, r, sides, phase)])
            }
            Profile::Polygon { points } => {
                let pts = dedup(points);
                if pts.len() < 3 {
                    return Err(KernelError::InvalidDimension(
                        "an outline needs at least 3 points".into(),
                    ));
                }
                CrossSection::new(vec![ccw(pts)])
            }
            Profile::Path { points, width, closed } => {
                let width = positive("wall thickness", *width)?;
                let pts = dedup(points);
                if pts.len() < 2 {
                    return Err(KernelError::InvalidDimension(
                        "a wall needs at least 2 points".into(),
                    ));
                }
                if *closed && pts.len() >= 3 {
                    let base = CrossSection::new(vec![ccw(pts)]);
                    let outer = base.offset_with_params(width / 2.0, JOIN_MITER, 4.0, 0);
                    let inner = base.offset_with_params(-width / 2.0, JOIN_MITER, 4.0, 0);
                    outer.difference(&inner)
                } else {
                    CrossSection::new(vec![thicken_open(&pts, width)])
                }
            }
            Profile::Sketch { sketch, width } => return sketch.profile(*width, segs)?.section(segs),
        };
        if cs.is_empty() || cs.area() <= 1e-12 {
            return Err(KernelError::InvalidDimension("the outline encloses no area".into()));
        }
        Ok(cs)
    }

    /// Outline points for drawing a preview (closed loops).
    pub fn outline(&self, segs: u32) -> Vec<Vec<Pt>> {
        self.section(segs)
            .map(|cs| {
                cs.to_polygons()
                    .into_iter()
                    .map(|l| l.into_iter().map(|v| [v.x, v.y]).collect())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Shrink (negative) or grow (positive) a region, keeping sharp corners.
pub(crate) fn offset(cs: &CrossSection, delta: f64) -> CrossSection {
    cs.offset_with_params(delta, JOIN_MITER, 4.0, 0)
}
