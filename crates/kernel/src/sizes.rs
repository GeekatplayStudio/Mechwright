//! The sizes of a part by name, and the other numbers of it that can follow
//! a formula: the thickness of its wall, where it is and how it is turned.

use crate::gears::GearKind;
use crate::pieces;
use crate::profile::Profile;
use crate::scene::Part;
use crate::shape::{Fill, Shape};

/// A size of a shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Width,
    Depth,
    Diameter,
    Height,
    Length,
    Corner,
    /// How wide an outline is that was drawn as a line.
    Line,
    Sides,
    TopDiameter,
    Taper,
    Twist,
    Segments,
    Bore,
    Thickness,
    TextSize,
}

impl Size {
    pub const ALL: [Size; 15] = [Size::Width, Size::Depth, Size::Diameter, Size::Height, Size::Length, Size::Corner, Size::Line, Size::Sides, Size::TopDiameter, Size::Taper, Size::Twist, Size::Segments, Size::Bore, Size::Thickness, Size::TextSize];

    /// The name it has in files and commands.
    pub fn name(self) -> &'static str {
        match self {
            Size::Width => "width",
            Size::Depth => "depth",
            Size::Diameter => "diameter",
            Size::Height => "height",
            Size::Length => "length",
            Size::Corner => "corner_radius",
            Size::Line => "line_width",
            Size::Sides => "sides",
            Size::TopDiameter => "top_diameter",
            Size::Taper => "taper",
            Size::Twist => "twist",
            Size::Segments => "segments",
            Size::Bore => "bore",
            Size::Thickness => "thickness",
            Size::TextSize => "text_size",
        }
    }

    /// The smallest and the largest value that makes sense.
    fn limits(self) -> (f64, f64) {
        match self {
            Size::Corner | Size::TopDiameter => (0.0, 100_000.0),
            Size::Sides => (3.0, 64.0),
            Size::Segments => (3.0, 360.0),
            Size::Taper => (0.0, 2.0),
            Size::Twist => (-100_000.0, 100_000.0),
            _ => (0.001, 100_000.0),
        }
    }

    fn whole(self) -> bool {
        matches!(self, Size::Sides | Size::Segments)
    }

    pub fn of(self, shape: &Shape) -> Option<f64> {
        Some(match (shape, self) {
            (Shape::Box { size }, Size::Width) => size[0],
            (Shape::Box { size }, Size::Depth) => size[1],
            (Shape::Box { size }, Size::Height) => size[2],
            (Shape::Cylinder { radius, .. } | Shape::Pyramid { radius, .. } | Shape::Sphere { radius, .. }, Size::Diameter) => radius * 2.0,
            (Shape::Cylinder { top_radius, .. }, Size::TopDiameter) => top_radius * 2.0,
            (Shape::Cylinder { height, .. } | Shape::Pyramid { height, .. } | Shape::Extrude { height, .. }, Size::Height) => *height,
            (Shape::Cylinder { segments, .. } | Shape::Sphere { segments, .. } | Shape::Ellipsoid { segments, .. } | Shape::Extrude { segments, .. }, Size::Segments) => f64::from(*segments),
            (Shape::Pyramid { sides, .. }, Size::Sides) => f64::from(*sides),
            (Shape::Pyramid { top_scale, .. } | Shape::Extrude { top_scale, .. }, Size::Taper) => *top_scale,
            (Shape::Ellipsoid { radii, .. }, Size::Width) => radii[0] * 2.0,
            (Shape::Ellipsoid { radii, .. }, Size::Depth) => radii[1] * 2.0,
            (Shape::Ellipsoid { radii, .. }, Size::Height) => radii[2] * 2.0,
            (Shape::Extrude { twist_deg, .. }, Size::Twist) => *twist_deg,
            (Shape::Extrude { profile, .. }, n) => match (profile, n) {
                (Profile::Rect { w, .. }, Size::Width) => *w,
                (Profile::Rect { h, .. }, Size::Depth) => *h,
                (Profile::Rect { radius, .. }, Size::Corner) => *radius,
                (Profile::Ellipse { rx, .. }, Size::Width) => rx * 2.0,
                (Profile::Ellipse { ry, .. }, Size::Depth) => ry * 2.0,
                (Profile::Ngon { sides, .. }, Size::Sides) => f64::from(*sides),
                (Profile::Ngon { radius, .. }, Size::Diameter) => radius * 2.0,
                (Profile::Path { width, .. }, Size::Line) => *width,
                (Profile::Sketch { width, .. }, Size::Line) if *width > 0.0 => *width,
                _ => return None,
            },
            (Shape::Hole { length, .. }, Size::Length) => *length,
            (Shape::Gear(g), Size::Bore) if g.bore > 0.0 => g.bore,
            (Shape::Gear(g), Size::Thickness) if !matches!(g.kind, GearKind::Worm { .. }) => g.thickness,
            (Shape::Text { height, .. }, Size::Thickness) => *height,
            (Shape::Text { size, .. }, Size::TextSize) => *size,
            _ => return None,
        })
    }

    pub fn set(self, shape: &mut Shape, v: f64) {
        let whole = |v: f64, low: u32| (v.round().max(f64::from(low))) as u32;
        match (shape, self) {
            (Shape::Box { size }, Size::Width) => size[0] = v,
            (Shape::Box { size }, Size::Depth) => size[1] = v,
            (Shape::Box { size }, Size::Height) => size[2] = v,
            (Shape::Cylinder { radius, top_radius, .. }, Size::Diameter) => {
                // A straight cylinder stays straight.
                if (*radius - *top_radius).abs() <= 1e-9 {
                    *top_radius = v / 2.0;
                }
                *radius = v / 2.0;
            }
            (Shape::Pyramid { radius, .. } | Shape::Sphere { radius, .. }, Size::Diameter) => *radius = v / 2.0,
            (Shape::Cylinder { top_radius, .. }, Size::TopDiameter) => *top_radius = v / 2.0,
            (Shape::Cylinder { height, .. } | Shape::Pyramid { height, .. } | Shape::Extrude { height, .. }, Size::Height) => *height = v,
            (Shape::Cylinder { segments, .. }, Size::Segments) => *segments = whole(v, 3),
            (Shape::Sphere { segments, .. } | Shape::Ellipsoid { segments, .. }, Size::Segments) => *segments = whole(v, 4),
            (Shape::Extrude { segments, .. }, Size::Segments) => *segments = whole(v, 6),
            (Shape::Pyramid { sides, .. }, Size::Sides) => *sides = whole(v, 3),
            (Shape::Pyramid { top_scale, .. } | Shape::Extrude { top_scale, .. }, Size::Taper) => *top_scale = v,
            (Shape::Ellipsoid { radii, .. }, Size::Width) => radii[0] = v / 2.0,
            (Shape::Ellipsoid { radii, .. }, Size::Depth) => radii[1] = v / 2.0,
            (Shape::Ellipsoid { radii, .. }, Size::Height) => radii[2] = v / 2.0,
            (Shape::Extrude { twist_deg, .. }, Size::Twist) => *twist_deg = v,
            (Shape::Extrude { profile, .. }, n) => match (profile, n) {
                (Profile::Rect { w, .. }, Size::Width) => *w = v,
                (Profile::Rect { h, .. }, Size::Depth) => *h = v,
                (Profile::Rect { radius, .. }, Size::Corner) => *radius = v,
                (Profile::Ellipse { rx, .. }, Size::Width) => *rx = v / 2.0,
                (Profile::Ellipse { ry, .. }, Size::Depth) => *ry = v / 2.0,
                (Profile::Ngon { sides, .. }, Size::Sides) => *sides = whole(v, 3),
                (Profile::Ngon { radius, .. }, Size::Diameter) => *radius = v / 2.0,
                (Profile::Path { width, .. } | Profile::Sketch { width, .. }, Size::Line) => *width = v,
                _ => {}
            },
            (Shape::Hole { length, .. }, Size::Length) => *length = v,
            (Shape::Gear(g), Size::Bore) => g.bore = v,
            (Shape::Gear(g), Size::Thickness) => g.thickness = v,
            (Shape::Text { height, .. }, Size::Thickness) => *height = v,
            (Shape::Text { size, .. }, Size::TextSize) => *size = v,
            _ => {}
        }
    }
}

/// A number of a part, or of a piece of it, that can follow a formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Size(Size),
    /// The wall of a hollow part.
    Wall,
    Place(usize),
    Turn(usize),
}

const PLACES: [&str; 3] = ["x", "y", "z"];
const TURNS: [&str; 3] = ["turn_x", "turn_y", "turn_z"];

impl Field {
    pub fn all() -> impl Iterator<Item = Field> {
        Size::ALL.into_iter().map(Field::Size).chain([Field::Wall]).chain((0..3).map(Field::Place)).chain((0..3).map(Field::Turn))
    }

    pub fn from_name(name: &str) -> Option<Field> {
        Self::all().find(|f| f.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Field::Size(s) => s.name(),
            Field::Wall => "wall",
            Field::Place(axis) => PLACES[axis],
            Field::Turn(axis) => TURNS[axis],
        }
    }

    /// Degrees, counts and shares have no units of length.
    pub fn is_length(self) -> bool {
        !matches!(self, Field::Turn(_) | Field::Size(Size::Sides | Size::Taper | Size::Twist | Size::Segments))
    }

    pub fn is_place(self) -> bool {
        matches!(self, Field::Place(_) | Field::Turn(_))
    }

    /// The value as the field takes it, or what it has to be between.
    pub fn take(self, v: f64) -> std::result::Result<f64, (f64, f64)> {
        let (low, high) = match self {
            Field::Size(s) => s.limits(),
            Field::Wall => (0.001, 100_000.0),
            _ => (-1.0e9, 1.0e9),
        };
        let v = if matches!(self, Field::Size(s) if s.whole()) { v.round() } else { v };
        if v.is_finite() && v >= low && v <= high { Ok(v) } else { Err((low, high)) }
    }

    /// The number as it is now. `path` names a piece of a combined part, and
    /// is empty for the part itself.
    pub fn of(self, part: &Part, path: &[usize]) -> Option<f64> {
        let piece = if path.is_empty() { None } else { Some(pieces::get(&part.shape, path)?) };
        let (shape, fill, place) = piece.map_or((&part.shape, part.fill, &part.transform), |c| (&c.shape, c.fill, &c.transform));
        match self {
            Field::Size(s) => s.of(shape),
            Field::Wall => if let Fill::Shell { wall, .. } = fill { Some(wall) } else { None },
            Field::Place(axis) if path.is_empty() => Some(place.pos[axis]),
            Field::Place(axis) => pieces::place(&part.shape, path).map(|p| p[axis]),
            Field::Turn(axis) => Some(place.rot_deg[axis]),
        }
    }

    pub fn set(self, part: &mut Part, path: &[usize], v: f64) {
        if let Field::Place(axis) = self {
            if path.is_empty() {
                part.transform.pos[axis] = v;
            } else if let Some(mut at) = pieces::place(&part.shape, path) {
                at[axis] = v;
                pieces::move_to(&mut part.shape, path, at);
            }
            return;
        }
        let (shape, fill, place) = if path.is_empty() {
            (&mut part.shape, &mut part.fill, &mut part.transform)
        } else {
            let Some(c) = pieces::get_mut(&mut part.shape, path) else { return };
            (&mut c.shape, &mut c.fill, &mut c.transform)
        };
        match self {
            Field::Size(s) => s.set(shape, v),
            Field::Wall => if let Fill::Shell { wall, .. } = fill { *wall = v },
            Field::Turn(axis) => place.rot_deg[axis] = v,
            Field::Place(_) => {}
        }
    }
}
