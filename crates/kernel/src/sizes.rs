//! The sizes of a part by name, and the other numbers of it that can follow
//! a formula: the thickness of its wall, where it is and how it is turned.

use std::borrow::Cow;

use crate::fasteners::FastenerKind;
use crate::form::Form;
use crate::gears::GearKind;
use crate::paths::Section;
use crate::pieces;
use crate::profile::Profile;
use crate::scene::Part;
use crate::shape::{Fill, Shape};
use crate::sketch::{Measure, Sketch};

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
    Teeth,
    /// The size of the teeth.
    Module,
}

impl Size {
    pub const ALL: [Size; 17] = [Size::Width, Size::Depth, Size::Diameter, Size::Height, Size::Length, Size::Corner, Size::Line, Size::Sides, Size::TopDiameter, Size::Taper, Size::Twist, Size::Segments, Size::Bore, Size::Thickness, Size::TextSize, Size::Teeth, Size::Module];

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
            Size::Teeth => "teeth",
            Size::Module => "module",
        }
    }

    /// The smallest and the largest value that makes sense.
    fn limits(self) -> (f64, f64) {
        match self {
            Size::Corner | Size::TopDiameter => (0.0, 100_000.0),
            Size::Sides => (3.0, 64.0),
            Size::Segments => (3.0, 360.0),
            Size::Teeth => (4.0, 600.0),
            Size::Module => (0.1, 50.0),
            Size::Taper => (0.0, 2.0),
            Size::Twist => (-100_000.0, 100_000.0),
            _ => (0.001, 100_000.0),
        }
    }

    fn whole(self) -> bool {
        matches!(self, Size::Sides | Size::Segments | Size::Teeth)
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
            (Shape::Path(p), n) => match (n, &p.section) {
                (Size::Width, s) if !matches!(s, Section::Line | Section::Wall | Section::Filled) => p.width,
                (Size::Line, Section::Wall) => p.width,
                (Size::Height, s) if *s != Section::Line => p.height,
                (Size::Corner, s) if !matches!(s, Section::Line | Section::Round | Section::Filled) => p.round,
                (Size::Sides, Section::Polygon { corners }) => f64::from(*corners),
                (Size::Sides, Section::Star { points, .. }) => f64::from(*points),
                (Size::Segments, _) => f64::from(p.segments),
                _ => return None,
            },
            (Shape::Hole { length, .. }, Size::Length) => *length,
            (Shape::Gear(g), Size::Bore) if g.bore > 0.0 => g.bore,
            (Shape::Gear(g), Size::Thickness) if !matches!(g.kind, GearKind::Worm { .. }) => g.thickness,
            // The starts of a worm are not teeth.
            (Shape::Gear(g), Size::Teeth) if !matches!(g.kind, GearKind::Worm { .. }) => f64::from(g.teeth),
            (Shape::Gear(g), Size::Module) => g.module,
            (Shape::Fastener(f), n) => match (&f.kind, n) {
                (FastenerKind::Bolt { length, .. }, Size::Length) => *length,
                (FastenerKind::Standoff { height, .. }, Size::Height) => *height,
                _ => return None,
            },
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
            (Shape::Path(p), n) => match (n, &mut p.section) {
                (Size::Width | Size::Line, _) => p.width = v,
                (Size::Height, _) => p.height = v,
                (Size::Corner, _) => p.round = v,
                (Size::Sides, Section::Polygon { corners }) => *corners = whole(v, 3),
                (Size::Sides, Section::Star { points, .. }) => *points = whole(v, 3).min(32),
                (Size::Segments, _) => p.segments = whole(v, 8),
                _ => {}
            },
            (Shape::Hole { length, .. }, Size::Length) => *length = v,
            (Shape::Gear(g), Size::Bore) => g.bore = v,
            (Shape::Gear(g), Size::Thickness) => g.thickness = v,
            (Shape::Gear(g), Size::Teeth) => {
                g.teeth = whole(v, 4);
                if let GearKind::Ring { smallest_mate, .. } = &mut g.kind {
                    // The smallest gear must still have room to turn in it.
                    *smallest_mate = (*smallest_mate).min(g.teeth.saturating_sub(12)).max(6);
                }
            }
            (Shape::Gear(g), Size::Module) => g.module = v,
            (Shape::Fastener(f), n) => match (&mut f.kind, n) {
                (FastenerKind::Bolt { length, .. }, Size::Length) => *length = v,
                (FastenerKind::Standoff { height, .. }, Size::Height) => *height = v,
                _ => {}
            },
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
    /// A number of Scale and bend, by its place in [`FORMS`].
    Form(usize),
    /// The number of a rule of an outline, of a round hole in it, and of a
    /// rounded corner.
    Rule(usize),
    Hole(usize),
    Round(usize),
}

const PLACES: [&str; 3] = ["x", "y", "z"];
const TURNS: [&str; 3] = ["turn_x", "turn_y", "turn_z"];
/// The numbers of Scale and bend with the least and the most of each.
/// Shares are in percent and the others in degrees, as they are shown.
const FORMS: [(&str, f64, f64); 13] = [
    ("scale_x", 1.0, 10_000.0),
    ("scale_y", 1.0, 10_000.0),
    ("scale_z", 1.0, 10_000.0),
    ("tilt_x", -75.0, 75.0),
    ("tilt_y", -75.0, 75.0),
    ("twist_x", -1440.0, 1440.0),
    ("twist_y", -1440.0, 1440.0),
    ("twist_z", -1440.0, 1440.0),
    ("bend_x", -340.0, 340.0),
    ("bend_y", -340.0, 340.0),
    ("taper_x", 1.0, 1000.0),
    ("taper_y", 1.0, 1000.0),
    ("squeeze", -90.0, 300.0),
];
/// Those of an outline are counted.
const DRAWN: [&str; 3] = ["rule_", "hole_", "round_"];

/// A number of a form, and how it is counted: percent for shares.
fn form_number(form: &mut Form, i: usize) -> Option<(&mut f64, f64)> {
    Some(match i {
        0..3 => (&mut form.scale[i], 100.0),
        3..5 => (&mut form.tilt[i - 3], 1.0),
        5..8 => (&mut form.twist[i - 5], 1.0),
        8..10 => (&mut form.bend[i - 8], 1.0),
        10..12 => (&mut form.taper[i - 10], 100.0),
        12 => (&mut form.squeeze, 100.0),
        _ => return None,
    })
}

impl Field {
    /// All but those of outlines, which are as many as an outline has.
    pub fn all() -> impl Iterator<Item = Field> {
        Size::ALL.into_iter().map(Field::Size).chain([Field::Wall]).chain((0..3).map(Field::Place)).chain((0..3).map(Field::Turn)).chain((0..FORMS.len()).map(Field::Form))
    }

    pub fn from_name(name: &str) -> Option<Field> {
        let counted = |start: &str| name.strip_prefix(start).filter(|n| n.len() < 6 && n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok());
        Self::all().find(|f| f.name() == name).or_else(|| {
            let [rule, hole, round] = DRAWN;
            counted(rule).map(Field::Rule).or_else(|| counted(hole).map(Field::Hole)).or_else(|| counted(round).map(Field::Round))
        })
    }

    pub fn name(self) -> Cow<'static, str> {
        let [rule, hole, round] = DRAWN;
        match self {
            Field::Size(s) => s.name().into(),
            Field::Wall => "wall".into(),
            Field::Place(axis) => PLACES[axis].into(),
            Field::Turn(axis) => TURNS[axis].into(),
            Field::Form(i) => FORMS[i].0.into(),
            Field::Rule(i) => format!("{rule}{i}").into(),
            Field::Hole(i) => format!("{hole}{i}").into(),
            Field::Round(i) => format!("{round}{i}").into(),
        }
    }

    /// Whether it is a number of an outline.
    pub fn is_drawn(self) -> bool {
        matches!(self, Field::Rule(_) | Field::Hole(_) | Field::Round(_))
    }

    /// The number of an outline that is meant.
    pub fn measure(self, s: &Sketch) -> Option<Measure> {
        match self {
            Field::Rule(i) => s.rules.get(i).filter(|r| r.number().is_some()).map(|r| Measure::Rule(*r)),
            Field::Hole(i) => s.holes.get(i).map(|wide| Measure::Hole { corner: s.corners() + i, wide: *wide }),
            Field::Round(corner) => Some(Measure::Round { corner, radius: s.radius(corner) }).filter(|m| m.number() > 0.0),
            _ => None,
        }
    }

    /// The name of a number of an outline.
    pub fn of_measure(s: &Sketch, of: &Measure) -> Option<Field> {
        Some(match of {
            Measure::Rule(r) => Field::Rule(s.rules.iter().position(|x| x == r)?),
            Measure::Hole { corner, .. } => Field::Hole(s.hole(*corner)?),
            Measure::Round { corner, .. } => Field::Round(*corner),
        })
    }

    /// Degrees, counts and shares have no units of length.
    pub fn is_length(self) -> bool {
        !matches!(self, Field::Turn(_) | Field::Form(_) | Field::Size(Size::Sides | Size::Taper | Size::Twist | Size::Segments | Size::Teeth))
    }

    pub fn is_place(self) -> bool {
        matches!(self, Field::Place(_) | Field::Turn(_))
    }

    /// The value as the field takes it, or what it has to be between.
    pub fn take(self, v: f64) -> std::result::Result<f64, (f64, f64)> {
        let (low, high) = match self {
            Field::Size(s) => s.limits(),
            Field::Wall | Field::Rule(_) | Field::Hole(_) | Field::Round(_) => (0.001, 100_000.0),
            Field::Form(i) => (FORMS[i].1, FORMS[i].2),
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
            // A piece has none that could be changed.
            Field::Form(_) if !path.is_empty() || !crate::form::can_be_formed(shape) => None,
            Field::Form(i) => form_number(&mut part.form.clone(), i).map(|(v, by)| *v * by),
            Field::Rule(_) | Field::Hole(_) | Field::Round(_) => self.measure(sketch_of(part, path)?).map(|m| m.number()),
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
        if let Field::Form(i) = self {
            if let Some((number, by)) = form_number(&mut part.form, i) {
                *number = v / by;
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
            // Those of an outline depend on each other: see `Sketch::with_numbers`.
            _ => {}
        }
    }
}

/// The outline of a part or a piece that has more to it than its corners.
pub fn sketch_of<'a>(part: &'a Part, path: &[usize]) -> Option<&'a Sketch> {
    match if path.is_empty() { &part.shape } else { &pieces::get(&part.shape, path)?.shape } {
        Shape::Extrude { profile: Profile::Sketch { sketch, .. }, .. } => Some(sketch),
        _ => None,
    }
}

pub fn sketch_mut<'a>(part: &'a mut Part, path: &[usize]) -> Option<&'a mut Sketch> {
    match if path.is_empty() { &mut part.shape } else { &mut pieces::get_mut(&mut part.shape, path)?.shape } {
        Shape::Extrude { profile: Profile::Sketch { sketch, .. }, .. } => Some(sketch),
        _ => None,
    }
}
