//! What is bought and goes into a printed part: magnets, screws, nuts and
//! rods. None of them is a part of the design. A part remembers what goes into
//! it, so that it is counted as often as the part is there.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::components::{Component, Geometry, library};
use crate::mesh::BoolOp;
use crate::shape::Shape;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Magnet,
    Screw,
    Nut,
    Washer,
    Rod,
    /// Without a head: it presses on a shaft.
    SetScrew,
    /// Cuts its own thread in plastic.
    Tapping,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Magnet => "magnet",
            Kind::Screw => "screw",
            Kind::Nut => "nut",
            Kind::Washer => "washer",
            Kind::Rod => "rod",
            Kind::SetScrew => "setscrew",
            Kind::Tapping => "tapping",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Magnet => "disc magnet",
            Kind::Screw => "socket head screw",
            Kind::SetScrew => "set screw",
            Kind::Tapping => "self-tapping screw for plastic",
            other => other.id(),
        }
    }

    /// For the assembly sheet.
    pub fn russian(self) -> &'static str {
        match self {
            Kind::Magnet => "дисковый магнит",
            Kind::Screw => "винт с внутренним шестигранником",
            Kind::Nut => "гайка",
            Kind::Washer => "шайба",
            Kind::Rod => "стальной пруток",
            Kind::SetScrew => "стопорный винт",
            Kind::Tapping => "саморез по пластику",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bought {
    pub kind: Kind,
    pub diameter: f64,
    /// Length, or the thickness of a magnet. 0 where the diameter says it all.
    #[serde(default, skip_serializing_if = "none")]
    pub length: f64,
    pub count: u32,
}

fn none(v: &f64) -> bool {
    *v == 0.0
}

fn n(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Bought {
    pub fn new(kind: Kind, diameter: f64, length: f64, count: usize) -> Self {
        // Nobody cuts a rod to a hundredth.
        let length = if kind == Kind::Rod { (length * 10.0).round() / 10.0 } else { n(length) };
        Self { kind, diameter: n(diameter), length, count: count as u32 }
    }

    fn same(&self, other: &Self) -> bool {
        (self.kind, self.diameter, self.length) == (other.kind, other.diameter, other.length)
    }

    /// The one in the library that is just like it.
    fn known(&self) -> Option<&'static Component> {
        library().iter().find(|c| match (&c.geometry, self.kind) {
            (Geometry::MagnetDisc { diameter, height }, Kind::Magnet) => (*diameter, *height) == (self.diameter, self.length),
            (Geometry::Shaft { diameter, flat }, Kind::Rod) => *flat == 0.0 && *diameter == self.diameter,
            _ => false,
        })
    }

    /// What it is counted and priced under. What is in the library has the
    /// same key as a part of that kind.
    pub fn key(&self) -> String {
        self.known().map_or_else(|| format!("{}-{}x{}", self.kind.id(), self.diameter, self.length), |c| c.key(self.length))
    }

    /// `M4 × 40`, `Ø6 × 3`.
    pub fn size(&self) -> String {
        let wide = if matches!(self.kind, Kind::Magnet | Kind::Rod) { "Ø" } else { "M" };
        if self.length > 0.0 { format!("{wide}{} × {}", self.diameter, self.length) } else { format!("{wide}{}", self.diameter) }
    }

    /// For an order, in English.
    pub fn what(&self) -> String {
        let (d, l, name) = (self.diameter, self.length, self.kind.name());
        match self.kind {
            Kind::Magnet => format!("{name} {d} x {l} mm"),
            Kind::Rod => format!("{name} {d} mm, {l} mm long"),
            _ if l > 0.0 => format!("M{d} x {l} {name}"),
            _ => format!("M{d} {name}"),
        }
    }

    pub fn json(&self) -> Value {
        let mut out = json!({"what": self.what(), "kind": self.kind.id(), "diameter": self.diameter, "count": self.count});
        if self.length > 0.0 {
            out["length"] = json!(self.length);
        }
        out
    }
}

/// Lengths small screws are sold in, mm.
const LENGTHS: [f64; 24] = [2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 70.0, 80.0, 100.0];

/// The set screw for a wall this thick between a shaft and the outside: as
/// long as goes in without standing out, but no longer than holds more. One
/// shorter than it is thick is hard to come by, so in a thin wall it stands
/// out a little.
pub fn set_screw(thread: f64, wall: f64, count: usize) -> Bought {
    let sold = || LENGTHS.iter().copied().filter(|l| *l >= thread - 1e-9 && ![14.0, 18.0].contains(l));
    let long = sold().filter(|l| *l <= wall.min(5.0 * thread) + 0.05).last().or_else(|| sold().next()).unwrap_or(thread);
    Bought::new(Kind::SetScrew, thread, long, count)
}

/// The self-tapping screw that goes through something `through` thick into a
/// hole `deep`: two and a half times its thickness in the plastic hold as
/// much as the plastic does. Without that much room, the longest that does
/// not touch the end of the hole.
pub fn tapping(thread: f64, through: f64, deep: f64, count: usize) -> Bought {
    let sold = || LENGTHS.iter().copied().filter(|l| *l >= 4.0);
    let fits = |l: &f64| *l <= through + deep + 1e-9;
    let long = sold().filter(fits).find(|l| l - through >= 2.5 * thread - 1e-9).or_else(|| sold().filter(fits).last()).unwrap_or(4.0);
    Bought::new(Kind::Tapping, thread, long, count)
}

/// A screw with a head that cuts its thread in a wall and presses on what is
/// behind it.
pub fn pressing(thread: f64, wall: f64) -> Bought {
    let long = LENGTHS.iter().copied().find(|l| *l >= wall + 1.5).unwrap_or(wall.ceil() + 2.0);
    Bought::new(Kind::Screw, thread, long, 1)
}

/// A screw and its nut for something `through` thick, the nut included.
pub fn bolted(thread: f64, through: f64, count: usize) -> [Bought; 2] {
    let long = LENGTHS.iter().copied().find(|l| *l >= through - 1e-9).unwrap_or_else(|| (through / 10.0).ceil() * 10.0);
    [Bought::new(Kind::Screw, thread, long, count), Bought::new(Kind::Nut, thread, 0.0, count)]
}

/// What goes into a shape by its own sizes: the set screw in the hub of a
/// gear. It changes with the gear, so it is not noted but read from it.
pub fn inside(shape: &Shape) -> Vec<Bought> {
    match shape {
        Shape::Gear(g) => g.set_screw().into_iter().collect(),
        Shape::Group { op, children } => {
            // What is only cut away brings nothing along.
            let count = if *op == BoolOp::Subtract { 1 } else { children.len() };
            let mut all = Vec::new();
            children.iter().take(count).filter(|c| !c.off).for_each(|c| add(&mut all, &inside(&c.shape)));
            all
        }
        _ => Vec::new(),
    }
}

/// Put more to what there is, alike ones counted together.
pub fn add(to: &mut Vec<Bought>, more: &[Bought]) {
    for b in more.iter().filter(|b| b.count > 0) {
        match to.iter_mut().find(|t| t.same(b)) {
            Some(t) => t.count += b.count,
            None => to.push(*b),
        }
    }
}
