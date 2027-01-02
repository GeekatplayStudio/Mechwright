//! Parametric shapes and how they turn into solids.
//!
//! Every shape is built resting on Z = 0 and centred on the Z axis, so parts
//! land on the build plate when dropped into the scene.

use glam::{DMat4, DQuat, DVec3, EulerRot};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::OpType;
use serde::{Deserialize, Serialize};

use crate::fasteners::{FastenerSpec, HoleSpec};
use crate::gears::GearSpec;
use crate::mesh::{BoolOp, Solid};
use crate::profile::{self, Profile};
use crate::shared::Shared;
use crate::text::{FontProvider, text_section};
use crate::{KernelError, Result, positive};

/// Position and orientation of a part. Sizes live in the shape itself, so
/// there is deliberately no scale: dimensions stay exact.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub pos: [f64; 3],
    /// Rotation about X, then Y, then Z, in degrees.
    pub rot_deg: [f64; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self { pos: [0.0; 3], rot_deg: [0.0; 3] }
    }
}

impl Transform {
    pub fn at(pos: [f64; 3]) -> Self {
        Self { pos, ..Default::default() }
    }

    pub fn rotation(&self) -> DQuat {
        let [x, y, z] = self.rot_deg.map(f64::to_radians);
        DQuat::from_euler(EulerRot::ZYX, z, y, x)
    }

    pub fn matrix(&self) -> DMat4 {
        DMat4::from_rotation_translation(self.rotation(), DVec3::from_array(self.pos))
    }
}

/// What is inside a shape.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Fill {
    Solid,
    /// Walls of `wall` thickness around a cavity.
    Shell {
        wall: f64,
        /// Leave the top off: a container instead of a sealed body.
        open_top: bool,
        /// 0–1: how much of the cavity is filled with a rib grid.
        infill: f64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Child {
    pub shape: Shape,
    pub fill: Fill,
    pub transform: Transform,
    /// The fits of its places, and how it was made: the same as in `Part`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fits: Vec<crate::fits::FitNote>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<crate::fits::Made>,
    /// What it was called and looked like as a part of its own. Files from
    /// before do not say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// What was painted on it as a part of its own. For the first of its
    /// group that is kept with the whole.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surfaces: Vec<crate::surfaces::Surface>,
    /// Left out for now: kept, but the part is built without it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// Which of its numbers follow variables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formulas: Vec<crate::variables::Formula>,
}

impl Child {
    pub fn new(shape: Shape, fill: Fill, transform: Transform) -> Child {
        Child { shape, fill, transform, fits: Vec::new(), made: None, name: String::new(), color: None, material: None, surfaces: Vec::new(), off: false, formulas: Vec::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Box { size: [f64; 3] },
    /// Cylinder, or a cone when the radii differ (`top_radius` may be 0).
    Cylinder { radius: f64, top_radius: f64, height: f64, segments: u32 },
    /// Regular pyramid or prism; `top_scale` 0 is a point, 1 a prism.
    Pyramid { sides: u32, radius: f64, top_scale: f64, height: f64 },
    Sphere { radius: f64, segments: u32 },
    Ellipsoid { radii: [f64; 3], segments: u32 },
    /// A drawn profile pulled up to `height`.
    Extrude { profile: Profile, height: f64, top_scale: f64, twist_deg: f64, segments: u32 },
    Text {
        text: String,
        font: String,
        size: f64,
        height: f64,
        /// Bevel, rounding, weight and bend; plain when left out.
        #[serde(default, skip_serializing_if = "crate::text::TextStyle::is_plain")]
        style: crate::text::TextStyle,
    },
    Gear(GearSpec),
    /// A path with what goes along it.
    Path(crate::paths::PathShape),
    /// A bolt, nut, washer or standoff.
    Fastener(FastenerSpec),
    /// A spring, printed or bought.
    Spring(crate::springs::SpringSpec),
    /// The shape to cut out of a part for a screw: only useful as a member
    /// of a group that subtracts it.
    Hole { spec: HoleSpec, length: f64 },
    /// The smallest convex solid around a set of points: rocks, crystals,
    /// wedges and other shapes without hollows.
    Hull { points: Vec<[f64; 3]> },
    /// A finished solid kept as plain triangles, for generated parts too
    /// intricate to be edited point by point.
    Fixed(Shared<crate::mesh::TriMesh>),
    /// Something bought, by id: a stand-in to design around, not something to
    /// print. A board from the device library, a part from the component
    /// library (see `components`), or a belt or chain, whose id says how it
    /// runs (see `drives::Strand`).
    Device(String),
    /// The thin toothed cup of a strain-wave drive, which bends as the drive
    /// turns.
    FlexCup(crate::reducers::FlexCup),
    /// A free-form mesh whose points, edges and faces are edited directly.
    /// Any other part becomes one the first time it is edited that way.
    Mesh(Shared<crate::edit::EditMesh>),
    /// Another shape scaled, twisted or bent. Only inside a group: a part
    /// keeps its own form beside its shape (see `form`).
    Formed { base: Box<Shape>, fill: Fill, form: crate::form::Form },
    /// Several shapes combined. For `Subtract` the first child is the body
    /// and the rest are cut out of it.
    Group { op: BoolOp, children: Vec<Child> },
}

const ONE: Vec2 = Vec2 { x: 1.0, y: 1.0 };
/// How far an open cavity pokes out of the top, so the cut is clean.
const OVERSHOOT: f64 = 1.0;

fn up(z: f64) -> Vec3 {
    Vec3::new(0.0, 0.0, z)
}

/// A profile pulled from Z = 0 to `height`, with optional taper and twist.
fn prism(cs: &CrossSection, height: f64, top_scale: f64, twist: f64) -> Manifold {
    let div = if twist.abs() > 1e-9 { ((twist.abs() / 6.0).ceil() as i32).max(2) } else { 0 };
    let s = top_scale.max(0.0);
    Manifold::extrude(&cs.to_polygons(), height, div, twist, Vec2::new(s, s))
}

impl Shape {
    /// Keep a finished solid as a part: editable point by point when its
    /// mesh allows it, as plain triangles otherwise.
    pub fn from_solid(solid: &Solid) -> Shape {
        match crate::edit::EditMesh::from_solid(solid) {
            Ok(mesh) => Shape::Mesh(mesh.into()),
            Err(_) => Shape::Fixed(solid.mesh().into()),
        }
    }

    /// Short stable name, used for default part names and translation keys.
    pub fn kind(&self) -> &'static str {
        match self {
            Shape::Box { .. } => "box",
            Shape::Cylinder { top_radius, radius, .. } if top_radius != radius => "cone",
            Shape::Cylinder { .. } => "cylinder",
            Shape::Pyramid { top_scale, .. } if *top_scale >= 1.0 => "prism",
            Shape::Pyramid { .. } => "pyramid",
            Shape::Sphere { .. } => "sphere",
            Shape::Ellipsoid { .. } => "ellipsoid",
            Shape::Extrude { profile: Profile::Path { .. }, .. } => "wall",
            Shape::Extrude { profile: Profile::Sketch { width, .. }, .. } if *width > 0.0 => "wall",
            Shape::Extrude { .. } => "extrusion",
            Shape::Text { .. } => "text",
            Shape::Gear(_) => "gear",
            Shape::Path(_) => "path",
            Shape::Fastener(_) => "fastener",
            Shape::Spring(_) => "spring",
            Shape::Hole { .. } => "hole",
            Shape::Mesh(_) | Shape::Fixed(_) => "mesh",
            Shape::Device(_) => "device",
            Shape::FlexCup(_) => "flex-cup",
            Shape::Hull { .. } => "hull",
            Shape::Formed { base, .. } => base.kind(),
            Shape::Group { .. } => "group",
        }
    }

    /// The section and vertical parameters of shapes that are a profile
    /// pulled upward: (section, height, top scale, twist).
    fn as_prism(&self) -> Result<Option<(CrossSection, f64, f64, f64)>> {
        Ok(match self {
            Shape::Box { size } => {
                positive("height", size[2])?;
                Some((Profile::rect(size[0], size[1]).section(4)?, size[2], 1.0, 0.0))
            }
            Shape::Cylinder { radius, top_radius, height, segments } => {
                let r = positive("radius", *radius)?;
                if !(top_radius.is_finite() && *top_radius >= 0.0) {
                    return Err(KernelError::InvalidDimension("top radius cannot be negative".into()));
                }
                Some((Profile::circle(r).section(*segments)?, positive("height", *height)?, top_radius / r, 0.0))
            }
            Shape::Pyramid { sides, radius, top_scale, height } => Some((
                Profile::Ngon { sides: *sides, radius: *radius }.section(*sides)?,
                positive("height", *height)?,
                top_scale.clamp(0.0, 4.0),
                0.0,
            )),
            Shape::Extrude { profile, height, top_scale, twist_deg, segments } => Some((
                profile.section(*segments)?,
                positive("height", *height)?,
                top_scale.clamp(0.0, 4.0),
                *twist_deg,
            )),
            _ => None,
        })
    }

    fn outer(&self, fonts: &dyn FontProvider) -> Result<Manifold> {
        if let Some((cs, h, s, twist)) = self.as_prism()? {
            return Ok(prism(&cs, h, s, twist));
        }
        Ok(match self {
            Shape::Sphere { radius, segments } => {
                let r = positive("radius", *radius)?;
                Manifold::sphere(r, (*segments).clamp(4, 360) as i32).translate(up(r))
            }
            Shape::Ellipsoid { radii, segments } => {
                for r in radii {
                    positive("radius", *r)?;
                }
                Manifold::sphere(1.0, (*segments).clamp(4, 360) as i32)
                    .scale(Vec3::new(radii[0], radii[1], radii[2]))
                    .translate(up(radii[2]))
            }
            Shape::Text { text, font, size, height, style } => {
                let bytes = fonts
                    .font(font)
                    .ok_or_else(|| KernelError::Font(format!("font “{font}” was not found")))?;
                let cs = text_section(text, &bytes, *size, 3)?;
                let b = cs.bounds();
                let centre = Vec2::new(-(b.min.x + b.max.x) / 2.0, -(b.min.y + b.max.y) / 2.0);
                crate::text::styled(&cs.translate(centre), *height, style)?
            }
            Shape::Gear(spec) => spec.build()?.0,
            Shape::Path(path) => path.solid()?,
            Shape::Fastener(spec) => spec.build()?.0,
            Shape::Spring(spec) => spec.build()?.0,
            Shape::Hole { spec, length } => spec.cutter(*length)?.0,
            Shape::Mesh(mesh) => mesh.to_solid()?.0,
            Shape::Fixed(mesh) => Solid::from_mesh(mesh)?.0,
            Shape::Hull { points } => {
                if points.len() < 4 || points.iter().flatten().any(|c| !c.is_finite()) {
                    return Err(KernelError::InvalidDimension("a hull needs at least four points that are not all in one plane".into()));
                }
                let points: Vec<Vec3> = points.iter().map(|p| Vec3::new(p[0], p[1], p[2])).collect();
                Manifold::hull(&points)
            }
            Shape::FlexCup(cup) => cup.build()?.0,
            Shape::Device(id) => {
                if let Some(strand) = crate::drives::Strand::from_id(id) {
                    return Ok(strand.solid()?.0);
                }
                if let Some((component, length)) = crate::components::resolve(id) {
                    return Ok(component.solid(length)?.0);
                }
                if let Some(cable) = crate::cables::Cable::from_id(id) {
                    return Ok(cable.solid()?.0);
                }
                if let Some((device, turn)) = crate::plugs::of_key(id) {
                    return Ok(crate::plugs::solid(device, turn)?.0);
                }
                let device = crate::devices::find(id).ok_or_else(|| KernelError::InvalidDimension(format!("there is no device called `{id}` in the library")))?;
                crate::devices::device_solid(device)?.0
            }
            Shape::Formed { base, fill, form } => form.apply(&build(base, fill, fonts)?)?.0,
            Shape::Group { op, children } => {
                let mut parts = Vec::with_capacity(children.len());
                for c in children.iter().filter(|c| !c.off) {
                    parts.push(build(&c.shape, &c.fill, fonts)?.transformed(&c.transform.matrix()).0);
                }
                if parts.is_empty() {
                    return Err(KernelError::Empty);
                }
                match op {
                    BoolOp::Add => Manifold::batch_boolean(&parts, OpType::Add),
                    BoolOp::Intersect => Manifold::batch_boolean(&parts, OpType::Intersect),
                    BoolOp::Subtract => {
                        if parts.len() == 1 {
                            parts.remove(0)
                        } else {
                            let cutters = Manifold::batch_boolean(&parts[1..], OpType::Add);
                            parts[0].difference(&cutters)
                        }
                    }
                }
            }
            _ => unreachable!("prism shapes are handled above"),
        })
    }

    /// The empty space inside a shell, or `None` when the walls would meet.
    fn cavity(&self, wall: f64, open_top: bool) -> Result<Option<Manifold>> {
        if let Some((cs, h, s, twist)) = self.as_prism()? {
            if h <= wall * if open_top { 1.0 } else { 2.0 } {
                return Ok(None);
            }
            let inner = profile::offset(&cs, -wall);
            if inner.is_empty() || inner.area() < 1e-9 {
                return Ok(None);
            }
            // Build the inner body past the top, then trim, so taper and
            // twist follow the outside exactly.
            // A shape that comes to a point ends there: past its point the
            // inside would be wider than the outside and cut through the wall.
            let tall = if s < 1.0 { (h + OVERSHOOT).min(h / (1.0 - s)) } else { h + OVERSHOOT };
            let k = tall / h;
            let body = prism(&inner, tall, (1.0 + (s - 1.0) * k).max(0.0), twist * k);
            let mut c = body.trim_by_plane(up(1.0), wall);
            if !open_top {
                c = c.trim_by_plane(up(-1.0), -(h - wall));
            }
            return Ok((!c.is_empty()).then_some(c));
        }
        Ok(match self {
            Shape::Sphere { radius, segments } if *radius > wall => Some(
                Manifold::sphere(radius - wall, (*segments).clamp(4, 360) as i32).translate(up(*radius)),
            ),
            Shape::Ellipsoid { radii, segments } if radii.iter().all(|r| *r > wall) => Some(
                Manifold::sphere(1.0, (*segments).clamp(4, 360) as i32)
                    .scale(Vec3::new(radii[0] - wall, radii[1] - wall, radii[2] - wall))
                    .translate(up(radii[2])),
            ),
            Shape::Path(path) => path.cavity(wall, open_top)?,
            _ => None,
        })
    }

    /// The room a fill leaves inside, and the grid of ribs that stands in it,
    /// reaching past it on all sides. `None` for a solid part.
    pub(crate) fn hollow(&self, fill: &Fill) -> Result<Option<(Solid, Option<Solid>)>> {
        crate::guarded(|| {
            let Fill::Shell { wall, open_top, infill } = *fill else { return Ok(None) };
            let infill = if infill.is_finite() { infill.clamp(0.0, 1.0) } else { 0.0 };
            if infill >= 0.995 {
                return Ok(None);
            }
            let Some(cavity) = self.cavity(positive("wall thickness", wall)?, open_top)? else { return Ok(None) };
            let ribs = (infill > 0.005).then(|| rib_bars(&cavity, wall.max(0.8), infill, OVERSHOOT));
            Ok(Some((Solid(cavity), ribs.map(Solid))))
        })
    }

    /// Bought, not printed: a board, or a spring of metal. Drawn to design
    /// around, and left out of what goes to the printer.
    pub fn is_bought(&self) -> bool {
        match self {
            Shape::Device(_) => true,
            Shape::Spring(spec) => spec.bought(),
            _ => false,
        }
    }

    /// A path without a shape: a line to work with, and nothing to print.
    pub fn is_line(&self) -> bool {
        matches!(self, Shape::Path(path) if path.is_line())
    }

    /// Made on the printer: neither bought nor only a line.
    pub fn is_printed(&self) -> bool {
        !self.is_bought() && !self.is_line()
    }

    /// Whether a wall thickness means anything for this shape.
    pub fn supports_shell(&self) -> bool {
        !self.is_line() && !matches!(self, Shape::Text { .. } | Shape::Gear(_) | Shape::Fastener(_) | Shape::Spring(_) | Shape::Hole { .. } | Shape::Mesh(_) | Shape::Fixed(_) | Shape::Hull { .. } | Shape::Device(_) | Shape::FlexCup(_) | Shape::Formed { .. } | Shape::Group { .. })
    }
}

/// A square grid of ribs covering `cavity`, filling about `fraction` of it.
fn rib_grid(cavity: &Manifold, rib: f64, fraction: f64) -> Manifold {
    rib_bars(cavity, rib, fraction, 0.0).intersection(cavity)
}

/// The same grid before it is trimmed to the cavity, `past` higher and lower.
fn rib_bars(cavity: &Manifold, rib: f64, fraction: f64, past: f64) -> Manifold {
    let b = cavity.bounding_box();
    // Two crossing sets of ribs of width t at pitch p cover 1 - (1 - t/p)^2.
    let pitch = rib / (1.0 - (1.0 - fraction).sqrt());
    let (w, d) = (b.max.x - b.min.x, b.max.y - b.min.y);
    let mut bars = Vec::new();
    let count = |len: f64| ((len / pitch).floor() as i64).clamp(0, 400);
    for i in 0..=count(w) {
        let x = (b.min.x + b.max.x) / 2.0 + (i as f64 - count(w) as f64 / 2.0) * pitch;
        bars.push(CrossSection::square_vec2(Vec2::new(rib, d + 2.0), true).translate(Vec2::new(x, (b.min.y + b.max.y) / 2.0)));
    }
    for i in 0..=count(d) {
        let y = (b.min.y + b.max.y) / 2.0 + (i as f64 - count(d) as f64 / 2.0) * pitch;
        bars.push(CrossSection::square_vec2(Vec2::new(w + 2.0, rib), true).translate(Vec2::new((b.min.x + b.max.x) / 2.0, y)));
    }
    let grid = CrossSection::batch_boolean(&bars, OpType::Add);
    Manifold::extrude(&grid.to_polygons(), b.max.z - b.min.z + 2.0 * past, 0, 0.0, ONE).translate(up(b.min.z - past))
}

/// Build a shape with its fill into a solid.
pub fn build(shape: &Shape, fill: &Fill, fonts: &dyn FontProvider) -> Result<Solid> {
    crate::guarded(|| {
        let outer = shape.outer(fonts)?;
        let Fill::Shell { wall, open_top, infill } = *fill else {
            return Solid::checked(outer);
        };
        let wall = positive("wall thickness", wall)?;
        let infill = if infill.is_finite() { infill.clamp(0.0, 1.0) } else { 0.0 };
        if infill >= 0.995 {
            return Solid::checked(outer);
        }
        let Some(cavity) = shape.cavity(wall, open_top)? else {
            // Walls meet in the middle: the part is simply solid.
            return Solid::checked(outer);
        };
        let mut result = outer.difference(&cavity);
        if infill > 0.005 {
            result = result.union(&rib_grid(&cavity, wall.max(0.8), infill));
        }
        Solid::checked(result)
    })
}
