//! What is done to a part after its shape is made: scaled, squeezed,
//! tapered, twisted, bent and tilted. The shape keeps its own sizes, so
//! that each of these can be changed or taken away at any time.

use glam::{DMat4, DQuat, DVec3};
use serde::{Deserialize, Serialize};

use crate::mesh::{Solid, TriMesh};
use crate::profile::Profile;
use crate::shape::Shape;
use crate::{KernelError, Result};

/// All of it is about the part's own axes. Twist, taper, squeeze, bend and
/// tilt run from the bottom of the part to its top, around its middle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    /// Times larger along X, Y and Z.
    pub scale: [f64; 3],
    /// How much wider the middle of the height is: 0.5 is half as much
    /// again, -0.5 is a waist of half the width.
    pub squeeze: f64,
    /// Size of the top against the bottom, across X and across Y.
    pub taper: [f64; 2],
    /// Degrees that one end is turned against the other, about X, Y and Z.
    pub twist: [f64; 3],
    /// Degrees the part curls over, towards X and towards Y.
    pub bend: [f64; 2],
    /// Degrees the part leans over, towards X and towards Y; its layers
    /// stay flat.
    pub tilt: [f64; 2],
}

impl Default for Form {
    fn default() -> Self {
        Form { scale: [1.0; 3], squeeze: 0.0, taper: [1.0; 2], twist: [0.0; 3], bend: [0.0; 2], tilt: [0.0; 2] }
    }
}

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

/// Parts whose exact sizes are their point, or that are bought: these are
/// not scaled or bent.
pub fn can_be_formed(shape: &Shape) -> bool {
    match shape {
        Shape::Gear(_) | Shape::Fastener(_) | Shape::Spring(_) | Shape::Hole { .. } | Shape::Device(_) | Shape::FlexCup(_) => false,
        Shape::Formed { base, .. } => can_be_formed(base),
        _ => true,
    }
}

impl Form {
    pub fn is_plain(&self) -> bool {
        *self == Form::default()
    }

    /// Whether it only stretches and leans: flat faces stay flat.
    fn is_straight(&self) -> bool {
        self.squeeze == 0.0 && self.taper == [1.0; 2] && self.twist == [0.0; 3] && self.bend == [0.0; 2]
    }

    fn check(&self) -> Result<()> {
        let within = |all: &[f64], lo: f64, hi: f64| all.iter().all(|v| v.is_finite() && *v >= lo && *v <= hi);
        if !within(&self.scale, 0.01, 100.0) {
            return bad("`scale` is 0.01 to 100 times");
        }
        if !within(&[self.squeeze], -0.9, 3.0) {
            return bad("`squeeze` is -90 to 300 percent");
        }
        if !within(&self.taper, 0.01, 10.0) {
            return bad("`taper` is 1 to 1000 percent");
        }
        if !within(&self.twist, -1440.0, 1440.0) {
            return bad("`twist` is -1440 to 1440 degrees");
        }
        if !within(&self.bend, -340.0, 340.0) {
            return bad("`bend` is -340 to 340 degrees");
        }
        if !within(&self.tilt, -75.0, 75.0) {
            return bad("`tilt` is -75 to 75 degrees");
        }
        Ok(())
    }

    /// The solid with this done to it.
    pub fn apply(&self, solid: &Solid) -> Result<Solid> {
        if self.is_plain() {
            return Ok(solid.clone());
        }
        self.check()?;
        let scaled = if self.scale == [1.0; 3] { solid.clone() } else { solid.transformed(&DMat4::from_scale(DVec3::from_array(self.scale))) };
        let (lo, hi) = scaled.bounds();
        let size = (hi - lo).max(DVec3::splat(1e-6));
        let middle = (lo + hi) / 2.0;
        let lean = |p: DVec3| {
            let up = p.z - lo.z;
            DVec3::new(p.x + up * self.tilt[0].to_radians().tan(), p.y + up * self.tilt[1].to_radians().tan(), p.z)
        };
        if self.is_straight() {
            let m = DMat4::from_cols(glam::DVec4::X, glam::DVec4::Y, lean(DVec3::new(0.0, 0.0, 1.0 + lo.z)).extend(0.0) - glam::DVec4::new(0.0, 0.0, lo.z, 0.0), glam::DVec4::W);
            let at = DMat4::from_translation(DVec3::new(0.0, 0.0, lo.z));
            return Ok(scaled.transformed(&(at * m * at.inverse())));
        }
        for (axis, turn) in self.bend.iter().enumerate() {
            // The inside of the bend must not fold over itself.
            let widest = size[axis] / 2.0 * self.taper[axis].max(1.0) * (1.0 + self.squeeze.max(0.0));
            if turn.to_radians().abs() * widest > size.z * 0.98 {
                let most = (size.z * 0.98 / widest).to_degrees().floor();
                return bad(format!("the bend is at most {most} degrees for a part this wide and low"));
            }
        }
        let change = |p: DVec3| {
            let t = ((p.z - lo.z) / size.z).clamp(0.0, 1.0);
            let wide = 1.0 + self.squeeze * (std::f64::consts::PI * t).sin();
            let mut p = DVec3::new(
                middle.x + (p.x - middle.x) * wide * (1.0 + (self.taper[0] - 1.0) * t),
                middle.y + (p.y - middle.y) * wide * (1.0 + (self.taper[1] - 1.0) * t),
                p.z,
            );
            for (axis, turn) in self.twist.iter().enumerate().filter(|a| *a.1 != 0.0) {
                let along = (p[axis] - lo[axis]) / size[axis];
                let way = [DVec3::X, DVec3::Y, DVec3::Z][axis];
                p = middle + DQuat::from_axis_angle(way, (turn * along).to_radians()) * (p - middle);
            }
            for (axis, turn) in self.bend.iter().enumerate().filter(|a| *a.1 != 0.0) {
                let radius = size.z / turn.to_radians();
                let angle = (p.z - lo.z) / radius;
                let reach = radius - (p[axis] - middle[axis]);
                p[axis] = middle[axis] + radius - reach * angle.cos();
                p.z = lo.z + reach * angle.sin();
            }
            lean(p)
        };
        // Flat faces need points inside them to curve: about 4 degrees apart.
        let turned = self.twist.iter().chain(&self.bend).fold(0.0f64, |a, v| a.max(v.abs()));
        let steps = (turned / 4.0).clamp(24.0, 120.0);
        let mut mesh = finer(scaled.mesh(), (size.max_element() / steps).max(0.2));
        for p in &mut mesh.positions {
            *p = change(DVec3::from_array(*p)).to_array();
        }
        Solid::from_mesh(&mesh).or_else(|_| bad("that much folds the part into itself: use less"))
    }
}

/// The same surface in triangles with no side longer than `most`. Both
/// triangles beside a long side cut it at the same point, so it stays closed.
fn finer(mut mesh: TriMesh, most: f64) -> TriMesh {
    use std::collections::HashMap;
    const ENOUGH: usize = 250_000;
    while mesh.tris.len() < ENOUGH {
        let mut cut: HashMap<(u32, u32), u32> = HashMap::new();
        let mut points = std::mem::take(&mut mesh.positions);
        let mut out = Vec::with_capacity(mesh.tris.len() * 2);
        for t in &mesh.tris {
            let mut half = |a: u32, b: u32| {
                let (p, q) = (DVec3::from_array(points[a as usize]), DVec3::from_array(points[b as usize]));
                (p.distance(q) > most).then(|| {
                    *cut.entry((a.min(b), a.max(b))).or_insert_with(|| {
                        points.push(((p + q) / 2.0).to_array());
                        points.len() as u32 - 1
                    })
                })
            };
            let [a, b, c] = *t;
            match [half(a, b), half(b, c), half(c, a)] {
                [None, None, None] => out.push(*t),
                [Some(ab), Some(bc), Some(ca)] => out.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]),
                [Some(m), None, None] => out.extend([[a, m, c], [m, b, c]]),
                [None, Some(m), None] => out.extend([[b, m, a], [m, c, a]]),
                [None, None, Some(m)] => out.extend([[c, m, b], [m, a, b]]),
                [Some(ab), Some(bc), None] => out.extend([[ab, b, bc], [a, ab, bc], [a, bc, c]]),
                [None, Some(bc), Some(ca)] => out.extend([[bc, c, ca], [b, bc, ca], [b, ca, a]]),
                [Some(ab), None, Some(ca)] => out.extend([[ca, a, ab], [c, ca, ab], [c, ab, b]]),
            }
        }
        mesh = TriMesh { positions: points, tris: out };
        if cut.is_empty() {
            break;
        }
    }
    mesh
}

impl Shape {
    /// Make the shape `by` times as large along each axis in its own sizes.
    /// Gives back what its sizes cannot say, to be kept in a `Form`.
    pub fn stretch(&mut self, by: [f64; 3]) -> [f64; 3] {
        const DONE: [f64; 3] = [1.0; 3];
        let round = (by[0] - by[1]).abs() < 1e-9;
        let even = round && (by[0] - by[2]).abs() < 1e-9;
        match self {
            Shape::Box { size } => {
                (0..3).for_each(|i| size[i] *= by[i]);
                DONE
            }
            Shape::Cylinder { radius, top_radius, height, .. } => {
                *height *= by[2];
                if !round {
                    return [by[0], by[1], 1.0];
                }
                *radius *= by[0];
                *top_radius *= by[0];
                DONE
            }
            Shape::Pyramid { radius, height, .. } => {
                *height *= by[2];
                if !round {
                    return [by[0], by[1], 1.0];
                }
                *radius *= by[0];
                DONE
            }
            Shape::Sphere { radius, segments } => {
                if even {
                    *radius *= by[0];
                } else {
                    *self = Shape::Ellipsoid { radii: by.map(|b| b * *radius), segments: *segments };
                }
                DONE
            }
            Shape::Ellipsoid { radii, .. } => {
                (0..3).for_each(|i| radii[i] *= by[i]);
                DONE
            }
            Shape::Extrude { height, .. } => {
                *height *= by[2];
                [by[0], by[1], 1.0]
            }
            Shape::Path(path) => {
                *path = path.scaled(by);
                DONE
            }
            Shape::Hull { points } => {
                points.iter_mut().for_each(|p| (0..3).for_each(|i| p[i] *= by[i]));
                DONE
            }
            Shape::Gear(spec) if even => {
                *spec = spec.scaled(by[0]);
                DONE
            }
            Shape::Gear(spec) if round && by[0] == 1.0 => match spec.widened(by[2]) {
                Some(to) => {
                    *spec = to;
                    DONE
                }
                None => by,
            },
            Shape::Fastener(spec) if even => {
                *spec = spec.scaled(by[0]);
                DONE
            }
            _ => by,
        }
    }

    /// The shape `by` times as large along each axis, when its own sizes can
    /// say so, outlines of a drawn piece included. None when they cannot.
    pub fn resized(&self, by: [f64; 3]) -> Option<Shape> {
        let mut to = self.clone();
        if let Shape::Extrude { profile, height, twist_deg, .. } = &mut to {
            let round = (by[0] - by[1]).abs() < 1e-9;
            if !round && *twist_deg != 0.0 {
                return None;
            }
            *height *= by[2];
            match profile {
                Profile::Rect { w, h, radius } => {
                    *w *= by[0];
                    *h *= by[1];
                    *radius = if round { *radius * by[0] } else { radius.min(w.min(*h) / 2.0) };
                }
                Profile::Ellipse { rx, ry } => {
                    *rx *= by[0];
                    *ry *= by[1];
                }
                Profile::Ngon { radius, .. } if round => *radius *= by[0],
                Profile::Polygon { points } => points.iter_mut().for_each(|p| *p = [p[0] * by[0], p[1] * by[1]]),
                _ if by[0] == 1.0 && by[1] == 1.0 => {}
                _ => return None,
            }
            return Some(to);
        }
        to.stretch(by).iter().all(|f| (f - 1.0).abs() < 1e-9).then_some(to)
    }
}

/// Whether a part can be made larger or smaller as a whole. Gears and
/// screws can, by their own numbers; not what has one size only.
pub fn can_be_scaled(shape: &Shape) -> bool {
    can_be_formed(shape) || matches!(shape, Shape::Gear(_) | Shape::Fastener(_))
}
