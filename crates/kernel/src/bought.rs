//! What is bought and goes into a printed part: magnets, screws, nuts and
//! rods. None of them is a part of the design. A part remembers what goes into
//! it, so that it is counted as often as the part is there.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::components::{Component, Geometry, library};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Magnet,
    Screw,
    Nut,
    Washer,
    Rod,
}

impl Kind {
    pub fn id(self) -> &'static str {
        match self {
            Kind::Magnet => "magnet",
            Kind::Screw => "screw",
            Kind::Nut => "nut",
            Kind::Washer => "washer",
            Kind::Rod => "rod",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Magnet => "disc magnet",
            Kind::Screw => "socket head screw",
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

/// Put more to what there is, alike ones counted together.
pub fn add(to: &mut Vec<Bought>, more: &[Bought]) {
    for b in more.iter().filter(|b| b.count > 0) {
        match to.iter_mut().find(|t| t.same(b)) {
            Some(t) => t.count += b.count,
            None => to.push(*b),
        }
    }
}
