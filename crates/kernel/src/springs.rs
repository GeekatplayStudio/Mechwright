//! Springs: as solids to print, as stand-ins for bought ones, and the
//! numbers an engineer asks of them.
//!
//! Units: mm, N, MPa, and N·mm per degree for springs that are twisted.
//!
//! The formulas are the usual ones for an even material and small
//! movements:
//! - coils: Wahl; Shigley, "Mechanical Engineering Design", ch. 10;
//!   EN 13906-1 to -3 for the stresses allowed in bought springs,
//! - flat wire: torsion of a rectangular bar (Shigley eq. 3-40 and 3-41),
//!   with Wahl's curvature factor for square wire,
//! - disc springs: Almen and Laszlo, as in DIN 2092 (now EN 16984),
//! - wave springs: the design formulas in Smalley's engineering catalogue,
//! - zigzag, arched and clock springs: bending energy of the strip.
//!
//! Printed parts differ from these numbers by a third and more.

use std::f64::consts::{PI, TAU};

use glam::DVec3;
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use serde::{Deserialize, Serialize};

use crate::materials::{self, Material};
use crate::mesh::{BoolOp, Solid};
use crate::{KernelError, Result, TriMesh, positive};

// ---------------------------------------------------------------------------
// Materials of springs
// ---------------------------------------------------------------------------

/// The wires bought springs are made of. They are not printed, so they are
/// not in the list of printing materials.
pub const METALS: [&str; 2] = ["spring-steel", "stainless-spring"];

/// Part of the strength that may be used, once, now and then, and many
/// times. Plastics: the share of the strength that snap-fit guides allow
/// (Bayer, "Snap-Fit Joints for Plastics": 70 % of yield once, 60 % of that
/// when used again), and about a fifth for many thousand times.
const PLASTIC: [f64; 3] = [0.7, 0.42, 0.2];
/// Bending of spring wire: 0.7 of the tensile strength at rest
/// (EN 13906-3), about 0.47 for a million times.
const WIRE_BENT: [f64; 3] = [0.7, 0.58, 0.47];
/// Shear in spring wire: 0.56 (EN 13906-1, pushed), 0.45 (EN 13906-2,
/// pulled), about 0.36 for a million times.
const WIRE_PUSHED: [f64; 3] = [0.56, 0.46, 0.36];
const WIRE_PULLED: [f64; 3] = [0.45, 0.4, 0.33];
/// Disc springs are set beyond yield when they are made, so the reference
/// stress may reach the strength at rest (DIN 2092).
const STEEL_DISC: [f64; 3] = [1.0, 0.8, 0.6];

/// Shear strength against tensile strength (von Mises).
const SHEAR: f64 = 0.577;
/// Flexible plastics are not worked beyond this strain: past it neither
/// the modulus nor the formulas hold.
const MOST_STRAIN: f64 = 0.2;

/// What a spring is made of, as the formulas need it.
#[derive(Clone, Debug)]
pub struct Stuff {
    pub id: String,
    pub metal: bool,
    /// Young's modulus and shear modulus, MPa.
    pub e: f64,
    pub g: f64,
    /// Tensile strength that can be used, MPa.
    pub strength: f64,
    /// Strength across the layers against that along them.
    pub layers: f64,
    pub flexible: bool,
    /// Strain at which it breaks.
    pub breaks: f64,
}

impl Stuff {
    pub fn printed(m: &Material) -> Stuff {
        let breaks = m.elongation_percent / 100.0;
        let poisson = if m.flexible { 0.48 } else { 0.35 };
        Stuff {
            id: m.id.clone(),
            metal: false,
            e: m.tensile_modulus_mpa,
            g: m.tensile_modulus_mpa / (2.0 * (1.0 + poisson)),
            strength: m.tensile_strength_mpa.min(m.tensile_modulus_mpa * breaks.min(MOST_STRAIN)),
            layers: m.layer_adhesion_factor,
            flexible: m.flexible,
            breaks,
        }
    }

    /// Spring wire (`strip` false) or strip of a thickness, mm. Wire: the
    /// constants of Shigley, tables 10-4 and 10-5, for music wire and
    /// stainless 302. Strip: typical values for hardened C75S and for
    /// 1.4310 rolled to C1300.
    pub fn metal(id: &str, thick: f64, strip: bool) -> Option<Stuff> {
        let d = thick.clamp(0.1, 10.0);
        let (e, g, strength) = match id {
            "spring-steel" => (if d < 3.0 { 196_500.0 } else { 193_000.0 }, 80_000.0, if strip { 1400.0 } else { 2211.0 / d.powf(0.145) }),
            "stainless-spring" => {
                let (a, m) = if d <= 2.5 { (1867.0, 0.146) } else if d <= 5.0 { (2065.0, 0.263) } else { (2911.0, 0.478) };
                (193_000.0, 69_000.0, if strip { 1300.0 } else { a / d.powf(m) })
            }
            _ => return None,
        };
        Some(Stuff { id: id.into(), metal: true, e, g, strength, layers: 1.0, flexible: false, breaks: 0.05 })
    }

    /// The largest strain that can be asked for once.
    pub fn strain_once(&self) -> f64 {
        PLASTIC[0] * self.strength / self.e
    }
}

pub fn is_metal(id: &str) -> bool {
    METALS.contains(&id)
}

/// How often it may be moved: `never`, `once`, `sometimes` or `many`.
/// `used` is the stress against the strength.
fn life(used: f64, allowed: [f64; 3]) -> &'static str {
    if used <= allowed[2] {
        "many"
    } else if used <= allowed[1] {
        "sometimes"
    } else if used <= allowed[0] * (1.0 + 1e-9) {
        "once"
    } else {
        "never"
    }
}

/// The same for a strain in a plastic.
pub(crate) fn life_of_strain(strain: f64, stuff: &Stuff) -> &'static str {
    life(strain * stuff.e / stuff.strength, PLASTIC)
}

// ---------------------------------------------------------------------------
// What cannot work
// ---------------------------------------------------------------------------

/// A size that cannot work: which one, why, and the number that would.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub field: &'static str,
    /// One of `REASONS`.
    pub why: &'static str,
    pub value: f64,
}

/// Why a size cannot work. `{0}` is the number that would.
pub const REASONS: [(&str, &str); 28] = [
    ("spring-low", "at least {0}"),
    ("spring-high", "at most {0}"),
    ("spring-lines", "at least {0} mm: two lines of the nozzle"),
    ("spring-tight", "at least {0} mm for this wire"),
    ("spring-turns-many", "at most {0} turns, or they touch"),
    ("spring-turns-few", "at least {0} turns, or they are too steep"),
    ("spring-short", "at least {0} mm for these turns"),
    ("spring-strip-short", "at least {0} mm for this thickness"),
    ("spring-tall-wire", "at most {0} mm for this wire"),
    ("spring-gap-wide", "at most {0} mm, or the turns are too steep"),
    ("spring-touch", "at most {0}, then it is closed"),
    ("spring-breaks", "at most {0}, or it breaks or stays bent. Longer or thinner moves further"),
    ("spring-shown-low", "at least {0} mm, then it is closed"),
    ("spring-shown-high", "at most {0} mm, its length when free"),
    ("spring-coil-wide", "at least {0} mm for these turns"),
    ("spring-hub", "at most {0} mm, or there is no room for the spring"),
    ("spring-arch-high", "at most {0} mm for this length"),
    ("spring-disc-high", "at most {0} mm, or it turns inside out"),
    ("spring-disc-hole", "at most {0} mm for this diameter"),
    ("spring-ring-wide", "at most {0} mm for this diameter"),
    ("spring-wave-steep", "at most {0} mm for so many waves"),
    ("spring-zigzag-short", "at least {0} mm for these folds"),
    ("spring-zigzag-narrow", "at least {0} mm for these folds"),
    ("job-length", "no such spring fits: a length of {0} mm would do"),
    ("job-diameter", "no such spring fits: a width of {0} mm would do"),
    ("job-travel", "no such spring fits: at most {0} mm of travel would do"),
    ("job-metal", "no printed spring of this size does it: spring steel would"),
    ("job-none", "no spring of this size does it: ask for less force or travel, or give it more room"),
];

impl Problem {
    pub fn text(&self) -> String {
        let text = REASONS.iter().chain(&crate::snaps::REASONS).find(|r| r.0 == self.why).map_or("cannot work", |r| r.1);
        format!("`{}`: {}", self.field, text.replace("{0}", &format!("{}", self.value)))
    }
}

impl From<Problem> for KernelError {
    fn from(p: Problem) -> KernelError {
        KernelError::InvalidDimension(p.text())
    }
}

/// The number named does work: it is rounded to the safe side, and a hair
/// is given to one that is typed as it was named.
pub(crate) fn at_most(field: &'static str, why: &'static str, value: f64, most: f64) -> Option<Problem> {
    let most = ((most * 100.0 + 1e-6).floor() / 100.0).max(0.0);
    (value > most + 1e-6).then_some(Problem { field, why, value: most })
}

pub(crate) fn at_least(field: &'static str, why: &'static str, value: f64, least: f64) -> Option<Problem> {
    let least = (least * 100.0 - 1e-6).ceil() / 100.0;
    (value < least - 1e-6).then_some(Problem { field, why, value: least })
}

// ---------------------------------------------------------------------------
// The spring
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpringKind {
    /// A coil that is pushed; a cone when the top is of another width.
    Coil,
    /// A coil that is pulled, with a hook at each end.
    Pull,
    /// A coil that is twisted by its two legs.
    Torsion,
    /// A strip wound flat around a hub.
    Clock,
    /// A strip held at one end.
    Leaf,
    /// A bent strip that lies on both ends and is pushed in the middle.
    Arch,
    /// A shallow cone with a hole (Belleville).
    Disc,
    /// Wavy rings, one on another.
    Wave,
    /// A strip that goes to and fro in a plane.
    Zigzag,
}

impl SpringKind {
    pub const ALL: [SpringKind; 9] = [Self::Coil, Self::Pull, Self::Torsion, Self::Clock, Self::Leaf, Self::Arch, Self::Disc, Self::Wave, Self::Zigzag];

    /// The name used in commands and for the names of parts.
    pub fn name(self) -> &'static str {
        match self {
            Self::Coil => "coil",
            Self::Pull => "pull",
            Self::Torsion => "torsion",
            Self::Clock => "clock",
            Self::Leaf => "leaf",
            Self::Arch => "arch",
            Self::Disc => "disc",
            Self::Wave => "wave",
            Self::Zigzag => "zigzag",
        }
    }

    /// The command that adds one.
    pub fn tool(self) -> &'static str {
        match self {
            Self::Coil => "add_coil_spring",
            Self::Pull => "add_pull_spring",
            Self::Torsion => "add_torsion_spring",
            Self::Clock => "add_clock_spring",
            Self::Leaf | Self::Arch => "add_leaf_spring",
            Self::Disc => "add_disc_spring",
            Self::Wave => "add_wave_spring",
            Self::Zigzag => "add_zigzag_spring",
        }
    }

    /// The kind an adding command makes.
    pub fn of_tool(tool: &str) -> Option<SpringKind> {
        Self::ALL.into_iter().find(|k| k.tool() == tool)
    }

    /// Whether it is twisted: loads in N·mm and movements in degrees.
    pub fn twists(self) -> bool {
        matches!(self, Self::Torsion | Self::Clock)
    }

    pub fn coiled(self) -> bool {
        matches!(self, Self::Coil | Self::Pull | Self::Torsion)
    }

    /// Its sizes with the smallest and largest that are taken. The names
    /// are those of the command.
    pub fn sizes(self) -> &'static [(&'static str, f64, f64)] {
        match self {
            Self::Coil => &[("wire", 0.2, 20.0), ("diameter", 2.0, 200.0), ("length", 3.0, 500.0), ("turns", 1.0, 60.0), ("travel", 0.0, 500.0), ("top_diameter", 2.0, 200.0), ("wire_height", 0.2, 30.0), ("shown_length", 1.0, 500.0)],
            Self::Pull => &[("wire", 0.2, 20.0), ("diameter", 2.0, 200.0), ("turns", 1.0, 60.0), ("travel", 0.0, 500.0), ("wire_height", 0.2, 30.0), ("gap", 0.1, 10.0)],
            Self::Torsion => &[("wire", 0.2, 20.0), ("diameter", 2.0, 200.0), ("turns", 1.0, 60.0), ("leg", 1.0, 300.0), ("travel", 0.0, 7200.0), ("wire_height", 0.2, 30.0), ("gap", 0.1, 10.0)],
            Self::Clock => &[("thickness", 0.2, 10.0), ("width", 0.4, 100.0), ("diameter", 8.0, 300.0), ("turns", 1.0, 40.0), ("travel", 0.0, 7200.0), ("shaft", 2.0, 50.0)],
            Self::Leaf => &[("thickness", 0.2, 30.0), ("width", 0.4, 200.0), ("length", 3.0, 500.0), ("travel", 0.0, 500.0)],
            Self::Arch => &[("thickness", 0.2, 30.0), ("width", 0.4, 200.0), ("length", 8.0, 500.0), ("rise", 0.5, 150.0), ("travel", 0.0, 500.0)],
            Self::Disc => &[("thickness", 0.3, 20.0), ("diameter", 6.0, 300.0), ("hole", 1.0, 250.0), ("rise", 0.1, 30.0), ("travel", 0.0, 30.0)],
            Self::Wave => &[("thickness", 0.3, 10.0), ("diameter", 8.0, 300.0), ("waves", 3.0, 12.0), ("rise", 0.3, 50.0), ("travel", 0.0, 500.0), ("ring", 0.4, 60.0), ("rings", 1.0, 20.0)],
            Self::Zigzag => &[("thickness", 0.2, 20.0), ("across", 4.0, 300.0), ("length", 10.0, 500.0), ("folds", 1.0, 40.0), ("travel", 0.0, 500.0), ("width", 0.4, 200.0)],
        }
    }

    /// Sizes that may be left to the program: 0 stands for that.
    pub fn automatic(name: &str) -> bool {
        matches!(name, "top_diameter" | "wire_height" | "shown_length" | "gap" | "ring")
    }
}

/// A spring by its sizes. Only those its kind has mean anything.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpringSpec {
    pub kind: SpringKind,
    /// One of `METALS` for a bought spring, empty for a printed one.
    pub metal: String,
    /// Thickness of the wire or strip in the direction it bends or, for a
    /// coil, away from the axis.
    pub wire: f64,
    /// The other side of the wire or strip. 0 in a coil: as `wire`.
    pub width: f64,
    /// Round wire instead of a flat one.
    pub round: bool,
    /// Outside diameter.
    pub diameter: f64,
    /// Outside diameter at the top of a cone; 0 for a straight coil.
    pub top_diameter: f64,
    pub hole: f64,
    /// Length when nothing pushes; of a leaf, what is free of it.
    pub length: f64,
    /// Turns that work, or folds of a zigzag, or waves of a ring.
    pub turns: f64,
    /// Space between the turns; 0 for the usual one.
    pub gap: f64,
    pub leg: f64,
    /// Side of the square hole in the hub.
    pub shaft: f64,
    /// Height of an arch, a cone or a wave.
    pub rise: f64,
    /// Width of a wavy ring; 0 for the usual one.
    pub ring: f64,
    /// Wavy rings on each other.
    pub rings: f64,
    /// Across the way a zigzag moves.
    pub across: f64,
    /// Round wire made flat at both ends, to stand well.
    pub ground: bool,
    /// How far it is to move: mm, or degrees when it is twisted.
    pub travel: f64,
    /// Drawn at this length, as if pushed; 0 for its free length.
    pub shown_length: f64,
    /// Drawn moved this far by the joint it works on, in the unit of
    /// `travel`; 0 when it is free (see `spring_work`).
    #[serde(skip_serializing_if = "crate::fits::is_zero")]
    pub moved: f64,
}

impl Default for SpringSpec {
    fn default() -> Self {
        SpringSpec {
            kind: SpringKind::Coil,
            metal: String::new(),
            wire: 2.4,
            width: 0.0,
            round: false,
            diameter: 24.0,
            top_diameter: 0.0,
            hole: 0.0,
            length: 45.0,
            turns: 6.0,
            gap: 0.0,
            leg: 0.0,
            shaft: 0.0,
            rise: 0.0,
            ring: 0.0,
            rings: 1.0,
            across: 0.0,
            ground: true,
            travel: 8.0,
            shown_length: 0.0,
            moved: 0.0,
        }
    }
}

/// What a spring does at the movement asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// N/mm, or N·mm per degree. For a disc, at the start of its movement.
    pub rate: f64,
    /// N or N·mm at `travel`.
    pub load: f64,
    pub stress: f64,
    /// The most this stress may be, used once.
    pub limit: f64,
    /// Movement at that limit.
    pub travel_at_limit: f64,
    /// Movement at which it is closed.
    pub touches_at: Option<f64>,
    /// Height when closed.
    pub solid: Option<f64>,
    /// Movement at which it bends out sideways.
    pub buckles_at: Option<f64>,
    /// `never`, `once`, `sometimes` or `many`.
    pub life: &'static str,
    /// The movement is large for the formulas.
    pub rough: bool,
    /// The thickest pin it still turns on when twisted this far.
    pub pin: Option<f64>,
    /// Length from end to end, for one made of turns.
    pub overall: Option<f64>,
}

/// Curvature factors: round and square wire twisted, round and flat bent.
fn wahl_round(c: f64) -> f64 {
    (4.0 * c - 1.0) / (4.0 * c - 4.0) + 0.615 / c
}
fn wahl_flat(c: f64) -> f64 {
    1.0 + 1.2 / c + 0.56 / (c * c) + 0.5 / (c * c * c)
}
fn bent_round(c: f64) -> f64 {
    (4.0 * c * c - c - 1.0) / (4.0 * c * (c - 1.0))
}
fn bent_flat(c: f64) -> f64 {
    (3.0 * c * c - c - 0.8) / (3.0 * c * (c - 1.0))
}

/// Torsion of a bar: (stiffness J in mm⁴, stress per N·mm in 1/mm³).
fn torsion_bar(a: f64, h: f64, round: bool) -> (f64, f64) {
    if round {
        return (PI * a.powi(4) / 32.0, 16.0 / (PI * a.powi(3)));
    }
    let (b, t) = (a.max(h), a.min(h));
    let r = t / b;
    (b * t.powi(3) * (1.0 / 3.0 - 0.21 * r * (1.0 - r.powi(4) / 12.0)), (3.0 + 1.8 * r) / (b * t * t))
}

/// Bending of a bar, `a` thick the way it bends: (I, stress per N·mm).
fn bending_bar(a: f64, h: f64, round: bool) -> (f64, f64) {
    if round { (PI * a.powi(4) / 64.0, 32.0 / (PI * a.powi(3))) } else { (h * a.powi(3) / 12.0, 6.0 / (h * a * a)) }
}

/// Space around the parts of an end pad of a zigzag, and its thickness.
const PAD: f64 = 3.0;
/// The length of the block that holds a leaf.
const BLOCK: f64 = 8.0;
/// The hole in the eye of a clock spring, and the wall around it.
const EYE: (f64, f64) = (3.2, 1.8);

impl SpringSpec {
    /// The usual spring of a kind, which works and prints as it is.
    pub fn usual(kind: SpringKind) -> SpringSpec {
        let base = SpringSpec { kind, ..Default::default() };
        match kind {
            SpringKind::Coil => base,
            SpringKind::Pull => SpringSpec { wire: 2.4, diameter: 20.0, turns: 8.0, travel: 8.0, ..base },
            SpringKind::Torsion => SpringSpec { wire: 2.4, diameter: 20.0, turns: 5.0, leg: 20.0, travel: 45.0, ..base },
            SpringKind::Clock => SpringSpec { wire: 1.2, width: 8.0, diameter: 50.0, turns: 5.0, shaft: 5.0, travel: 180.0, ..base },
            SpringKind::Leaf => SpringSpec { wire: 1.6, width: 10.0, length: 40.0, travel: 4.0, ..base },
            SpringKind::Arch => SpringSpec { wire: 1.6, width: 12.0, length: 60.0, rise: 8.0, travel: 4.0, ..base },
            SpringKind::Disc => SpringSpec { wire: 1.6, diameter: 40.0, hole: 16.0, rise: 1.6, travel: 1.0, ..base },
            SpringKind::Wave => SpringSpec { wire: 1.2, diameter: 40.0, turns: 3.0, rise: 4.0, rings: 3.0, travel: 4.0, ..base },
            SpringKind::Zigzag => SpringSpec { wire: 1.6, width: 8.0, across: 25.0, length: 50.0, turns: 6.0, travel: 6.0, ..base },
        }
    }

    /// A size by its name in the command.
    pub fn size_mut(&mut self, name: &str) -> Option<&mut f64> {
        Some(match name {
            "wire" | "thickness" => &mut self.wire,
            "wire_height" | "width" => &mut self.width,
            "diameter" => &mut self.diameter,
            "top_diameter" => &mut self.top_diameter,
            "hole" => &mut self.hole,
            "length" => &mut self.length,
            "turns" | "folds" | "waves" => &mut self.turns,
            "gap" => &mut self.gap,
            "leg" => &mut self.leg,
            "shaft" => &mut self.shaft,
            "rise" => &mut self.rise,
            "ring" => &mut self.ring,
            "rings" => &mut self.rings,
            "across" => &mut self.across,
            "travel" => &mut self.travel,
            "shown_length" => &mut self.shown_length,
            _ => return None,
        })
    }

    pub fn size(&self, name: &str) -> f64 {
        self.clone().size_mut(name).map_or(0.0, |v| *v)
    }

    /// Its sizes for a shop, mm: wire, outside and length, or the strip and
    /// its length.
    pub fn size_text(&self) -> String {
        let n = |v: f64| (v * 100.0).round() / 100.0;
        let list = match self.kind {
            SpringKind::Coil | SpringKind::Pull | SpringKind::Torsion => vec![self.wire, self.diameter, if self.kind == SpringKind::Coil { self.length } else { 0.0 }],
            SpringKind::Clock => vec![self.wire, self.width, self.diameter],
            SpringKind::Disc => vec![self.diameter, self.hole, self.wire],
            // A wave spring has no length of its own: it is bought by its ring.
            SpringKind::Wave => vec![self.diameter, self.ring_width(), self.wire],
            SpringKind::Leaf | SpringKind::Arch | SpringKind::Zigzag => vec![self.wire, self.width, self.length],
        };
        list.into_iter().filter(|v| *v > 0.0).map(|v| n(v).to_string()).collect::<Vec<_>>().join(" × ")
    }

    pub fn bought(&self) -> bool {
        !self.metal.is_empty()
    }

    /// What it is made of: its metal, or the material of its part. PETG
    /// stands in until a material is chosen.
    pub fn stuff(&self, material: Option<&str>) -> Result<Stuff> {
        if self.bought() {
            return Stuff::metal(&self.metal, self.wire, !self.kind.coiled()).ok_or_else(|| KernelError::InvalidDimension(format!("`{}` is not a spring metal; use {}", self.metal, METALS.join(" or "))));
        }
        materials::require(material.unwrap_or("petg")).map(Stuff::printed)
    }

    /// The side of the wire along the axis of a coil.
    fn tall(&self) -> f64 {
        if self.round || self.width <= 0.0 { self.wire } else { self.width }
    }

    /// Space left between turns that are drawn close together.
    fn between(&self) -> f64 {
        if self.gap > 0.0 {
            self.gap
        } else if self.bought() {
            // Wound tight in truth; drawn apart so that it stays a solid.
            (0.05 * self.wire).max(0.05)
        } else {
            0.4_f64.min(0.5 * self.wire)
        }
    }

    /// The least space between the turns of a coil that is pushed.
    fn least_gap(&self) -> f64 {
        if self.bought() { 0.1 * self.wire } else { 0.3_f64.min(0.5 * self.wire) }
    }

    fn top(&self) -> f64 {
        if self.top_diameter > 0.0 { self.top_diameter } else { self.diameter }
    }

    /// How far the middle of an end ring is above the end of the coil.
    fn seat(&self) -> f64 {
        self.tall() * if self.round && self.ground { 0.25 } else { 0.5 }
    }

    /// Height of a pushed coil when it is closed. The end rings and the
    /// part of the first turn that lies on them are not among its turns.
    fn solid_height(&self) -> f64 {
        (self.turns + 2.0) * self.tall() + 2.0 * self.seat()
    }

    fn ring_width(&self) -> f64 {
        if self.ring > 0.0 { self.ring } else { (self.diameter * 0.1).max(1.2) }
    }

    /// Hub radius of a clock spring: the square hole and a wall around it.
    fn hub(&self) -> f64 {
        self.shaft / 2.0_f64.sqrt() + 1.6
    }

    /// Middle of the strip where it leaves the hub and where it ends.
    fn wound(&self) -> (f64, f64) {
        (self.hub() + self.wire / 2.0, (self.diameter - self.wire) / 2.0)
    }

    /// Distance between the legs of a zigzag, and their length.
    fn zigzag(&self) -> (f64, f64) {
        let pitch = (self.length - 2.0 * PAD + self.wire) / (self.turns.round() + 2.0);
        (pitch, self.across - pitch - self.wire)
    }

    /// Length of the hooks beyond the coil at both ends together.
    fn hooks(&self) -> f64 {
        let r = (self.diameter - self.wire) / 2.0;
        2.0 * (2.1 * r + self.wire / 2.0)
    }

    /// The first size that cannot work. `nozzle` is that of the printer.
    pub fn check(&self, stuff: &Stuff, nozzle: Option<f64>) -> Option<Problem> {
        let mut first = self.wrong(stuff, nozzle)?;
        // A size at its limit can still be wrong for the others: the number
        // named has to be the one that works.
        while matches!(first.why, "spring-low" | "spring-high") {
            let mut other = self.clone();
            other.size_mut(first.field).map(|size| *size = first.value);
            match other.wrong(stuff, nozzle) {
                Some(next) if next.field == first.field && next.value != first.value => first = next,
                _ => break,
            }
        }
        let sizes = self.kind.sizes();
        let most = |name: &str| sizes.iter().find(|s| s.0 == name).map_or(f64::INFINITY, |s| s.2);
        if first.value <= most(first.field) {
            return Some(first);
        }
        // It would have to be larger than is taken: fewer turns, or a
        // thinner strip, help instead.
        for (name, from, _) in sizes.iter().filter(|s| ["turns", "folds", "wire", "thickness"].contains(&s.0)).rev() {
            let fits = |v: f64| {
                let mut other = self.clone();
                other.size_mut(name).map(|size| *size = v);
                other.wrong(stuff, nozzle).is_none_or(|p| p.field != *name && p.value <= most(p.field))
            };
            let v = largest(*from, self.size(name), fits);
            let v = if *name == "folds" { v.floor() } else { (v * 100.0).floor() / 100.0 };
            if v > *from && fits(v) {
                return Some(Problem { field: name, why: "spring-high", value: v });
            }
        }
        Some(first)
    }

    fn wrong(&self, stuff: &Stuff, nozzle: Option<f64>) -> Option<Problem> {
        for (name, from, to) in self.kind.sizes() {
            let v = self.size(name);
            if v == 0.0 && SpringKind::automatic(name) {
                continue;
            }
            if !v.is_finite() || v < *from - 1e-9 {
                return Some(Problem { field: name, why: "spring-low", value: *from });
            }
            if v > *to + 1e-9 {
                return Some(Problem { field: name, why: "spring-high", value: *to });
            }
        }
        let (a, h) = (self.wire, self.tall());
        let strip = if self.kind.coiled() { "wire" } else { "thickness" };
        // Rings that print lying down are as thick as their layers.
        let flat = matches!(self.kind, SpringKind::Disc | SpringKind::Wave);
        if let (Some(nozzle), false, false) = (nozzle, stuff.metal, flat) {
            if let p @ Some(_) = at_least(strip, "spring-lines", a, 2.0 * nozzle) {
                return p;
            }
        }
        if self.kind.coiled() {
            let p = at_least("diameter", "spring-tight", self.diameter, 4.0 * a)
                .or_else(|| at_least("top_diameter", "spring-tight", self.top(), 4.0 * a))
                .or_else(|| if self.round { None } else { at_most("wire_height", "spring-tall-wire", h, 1.5 * a) });
            if p.is_some() {
                return p;
            }
        }
        // A turn climbs no more than this, or it is no longer a coil.
        let steep = 0.7 * (self.diameter.min(self.top()) - a);
        let sizes = match self.kind {
            SpringKind::Coil => {
                let rise = self.length - 2.0 * self.seat() - 2.0 * h;
                let close = h + self.least_gap();
                // So long a coil would need more turns than are taken.
                let most = self.length - rise + 60.0 * steep;
                if self.length > most {
                    at_most("length", "spring-high", self.length, most)
                } else if rise / close >= 1.0 {
                    at_most("turns", "spring-turns-many", self.turns, rise / close).or_else(|| at_least("turns", "spring-turns-few", self.turns, rise / steep))
                } else {
                    at_least("length", "spring-short", self.length, self.length - rise + self.turns * close)
                }
                .or_else(|| {
                    if self.shown_length <= 0.0 {
                        return None;
                    }
                    at_least("shown_length", "spring-shown-low", self.shown_length, self.solid_height()).or_else(|| at_most("shown_length", "spring-shown-high", self.shown_length, self.length))
                })
            }
            SpringKind::Pull | SpringKind::Torsion => at_most("gap", "spring-gap-wide", self.between(), steep - h),
            SpringKind::Clock => {
                let (from, to) = self.wound();
                let step = a + self.least_gap();
                if (to - from) / step >= 1.0 {
                    at_most("turns", "spring-turns-many", self.turns, (to - from) / step)
                } else if self.hub() > 0.5 * self.diameter - a - step {
                    // A smaller hole helps as long as one is left.
                    let most = (0.5 * self.diameter - a - self.turns.min(1.0) * step - 1.7) * 2.0_f64.sqrt();
                    if most >= 2.0 { at_most("shaft", "spring-hub", self.shaft, most) } else { at_least("diameter", "spring-coil-wide", self.diameter, 2.0 * (from + a / 2.0 + self.turns * step)) }
                } else {
                    at_least("diameter", "spring-coil-wide", self.diameter, 2.0 * (from + a / 2.0 + self.turns * step))
                }
            }
            SpringKind::Leaf => at_least("length", "spring-strip-short", self.length, 4.0 * a),
            SpringKind::Arch => at_least("length", "spring-strip-short", self.length, 8.0 * a).or_else(|| at_most("rise", "spring-arch-high", self.rise, 0.3 * self.length)),
            SpringKind::Disc => at_most("hole", "spring-disc-hole", self.hole, 0.8 * self.diameter).or_else(|| {
                let slope = 0.3 * (self.diameter - self.hole);
                at_most("rise", if slope < 1.4 * a { "spring-high" } else { "spring-disc-high" }, self.rise, slope.min(1.4 * a))
            }),
            SpringKind::Wave => {
                let b = self.ring_width();
                at_most("ring", "spring-ring-wide", b, 0.25 * self.diameter).or_else(|| at_most("rise", "spring-wave-steep", self.rise, 0.6 * (self.diameter - b) / self.turns.round()))
            }
            SpringKind::Zigzag => {
                let least = a + (if stuff.metal { 0.2 } else { 0.5 });
                let folds = self.turns.round();
                at_least("length", "spring-zigzag-short", self.length, (folds + 2.0) * least + 2.0 * PAD - a).or_else(|| at_least("across", "spring-zigzag-narrow", self.across, self.zigzag().0 + 3.0 * a))
            }
        };
        if sizes.is_some() {
            return sizes;
        }
        let it = self.answer(stuff);
        let closed = it.touches_at.unwrap_or(f64::INFINITY);
        if closed <= it.travel_at_limit { at_most("travel", "spring-touch", self.travel, closed) } else { at_most("travel", "spring-breaks", self.travel, it.travel_at_limit) }
    }

    /// What it does at its movement. The sizes are taken as they are; see
    /// `check` for whether they can be.
    pub fn answer(&self, stuff: &Stuff) -> Answer {
        let (a, h, n, s) = (self.wire, self.tall(), self.turns, self.travel);
        let (e, g) = (stuff.e, stuff.g);
        let bent = if stuff.metal { WIRE_BENT } else { PLASTIC };
        // (rate, stress per load, strength that counts, what of it may be used)
        let straight = |rate: f64, stress: f64, strength: f64, allowed: [f64; 3]| {
            let load = rate * s;
            let limit = strength * allowed[0];
            Answer {
                rate,
                load,
                stress: load * stress,
                limit,
                travel_at_limit: limit / (rate * stress),
                touches_at: None,
                solid: None,
                buckles_at: None,
                life: life(load * stress / strength, allowed),
                rough: false,
                pin: None,
                overall: None,
            }
        };
        // Twisting a wire shears it along its layers, whichever way it was
        // printed, so what holds is the bond between them.
        let shear = stuff.strength * SHEAR * stuff.layers;
        let mean = self.diameter - a;
        match self.kind {
            SpringKind::Coil | SpringKind::Pull => {
                let top = if self.kind == SpringKind::Coil { self.top() - a } else { mean };
                let (j, twist) = torsion_bar(a, h, self.round);
                // Energy of the twist along a wire whose radius grows evenly.
                let bow = (mean + top) * (mean * mean + top * top) / 32.0;
                let rate = g * j / (TAU * n * bow);
                let wide = mean.max(top);
                let c = wide / a;
                let shape = if self.round { wahl_round(c) } else { wahl_flat(c) };
                let per_load = shape * twist * wide / 2.0;
                if self.kind == SpringKind::Coil {
                    // Metal: the tables give the shear allowed as a part of the tensile strength.
                    let (strength, allowed) = if stuff.metal { (stuff.strength, WIRE_PUSHED) } else { (shear, PLASTIC) };
                    let mut it = straight(rate, per_load, strength, allowed);
                    let solid = self.solid_height();
                    it.solid = Some(solid);
                    it.touches_at = Some((self.length - solid).max(0.0));
                    it.buckles_at = buckles(self.length, mean.min(top), e, g);
                    it.overall = Some(self.length);
                    return it;
                }
                // The hook is bent, and is across the layers when the coil stands.
                let (_, bend) = bending_bar(a, h, self.round);
                let hook = (if self.round { bent_round(c) } else { bent_flat(c) }) * bend * mean / 2.0 + 1.0 / if self.round { PI * a * a / 4.0 } else { a * h };
                let (body, eye) = if stuff.metal { ((stuff.strength, WIRE_PULLED), (stuff.strength, WIRE_BENT)) } else { ((shear, PLASTIC), (stuff.strength * stuff.layers, PLASTIC)) };
                // The one that gives first speaks.
                let used = |per: f64, of: (f64, [f64; 3])| per / (of.0 * of.1[0]);
                let mut it = if used(hook, eye) > used(per_load, body) { straight(rate, hook, eye.0, eye.1) } else { straight(rate, per_load, body.0, body.1) };
                it.overall = Some(n * (h + self.between()) + self.hooks());
                it
            }
            SpringKind::Torsion => {
                let (i, bend) = bending_bar(a, h, self.round);
                // The legs bend too: Shigley eq. 10-51.
                let turns = n + 2.0 * self.leg / (3.0 * PI * mean);
                let rate = e * i / (PI * mean * turns) * PI / 180.0;
                let c = mean / a;
                let mut it = straight(rate, bend * if self.round { bent_round(c) } else { bent_flat(c) }, stuff.strength, bent);
                // Winding it up adds turns in the same length and makes it narrower.
                // A wound metal spring just gets longer: its turns are drawn
                // apart, but lie on each other.
                it.touches_at = (!stuff.metal).then(|| 360.0 * n * self.between() / h);
                it.pin = Some((mean * n / (n + s / 360.0) - a).max(0.0));
                it.overall = Some(n * (h + self.between()) + h);
                it
            }
            SpringKind::Clock => {
                let b = self.width;
                let (from, to) = self.wound();
                let long = PI * n * (from + to);
                let (i, bend) = bending_bar(a, b, false);
                // The outer end hangs on a pin, which pushes but does not hold
                // its direction: opposite the pin the strip is bent twice as
                // hard as by the torque alone, and it turns a quarter more.
                let mut it = straight(e * i / long * PI / 180.0 / 1.25, bend * bent_flat(2.0 * from / a).max(2.0), stuff.strength, bent);
                // The turns it has when all of the strip lies on the hub.
                let hub = 2.0 * self.hub();
                let full = ((hub * hub + 4.0 * long * a / PI).sqrt() - hub) / (2.0 * a);
                it.touches_at = Some((full - n).max(0.0) * 360.0);
                it
            }
            SpringKind::Leaf => {
                let (i, bend) = bending_bar(a, self.width, false);
                let mut it = straight(3.0 * e * i / self.length.powi(3), bend * self.length, stuff.strength, bent);
                it.rough = s > 0.2 * self.length;
                it
            }
            SpringKind::Arch => {
                let (i, bend) = bending_bar(a, self.width, false);
                let (half, r) = (self.length / 2.0, arch_radius(self.length, self.rise));
                // Energy of bending along the bow, by Simpson's rule in the angle.
                let most = (half / r).asin();
                let steps = 40;
                let sum: f64 = (0..=steps)
                    .map(|k| {
                        let x = half - r * (most * f64::from(k) / f64::from(steps)).sin();
                        let w = if k == 0 || k == steps { 1.0 } else if k % 2 == 1 { 4.0 } else { 2.0 };
                        w * x * x / 4.0
                    })
                    .sum::<f64>()
                    * most
                    * r
                    / f64::from(steps)
                    / 3.0;
                let mut it = straight(e * i / (2.0 * sum), bend * self.length / 4.0, stuff.strength, bent);
                it.touches_at = Some(self.rise);
                it.rough = s > 0.2 * self.length;
                it
            }
            SpringKind::Disc => {
                let of = |s: f64| disc_spring(e, if stuff.metal { 0.3 } else { stuff.e / (2.0 * stuff.g) - 1.0 }, self.diameter, self.hole, a, self.rise, s);
                let worst = |d: &Disc| d.om.abs().max(d.pull);
                let allowed = if stuff.metal { STEEL_DISC } else { PLASTIC };
                let limit = stuff.strength * allowed[0];
                let now = of(s);
                Answer {
                    rate: of(0.001).load / 0.001,
                    load: now.load,
                    stress: worst(&now),
                    limit,
                    travel_at_limit: largest(0.0, 4.0 * self.rise, |s| worst(&of(s)) <= limit),
                    touches_at: Some(self.rise),
                    solid: Some(a),
                    buckles_at: None,
                    life: life(worst(&now) / stuff.strength, allowed),
                    rough: false,
                    pin: None,
                    overall: Some(self.rise + a),
                }
            }
            SpringKind::Wave => {
                let (b, waves, rings) = (self.ring_width(), n.round(), self.rings.round());
                let middle = self.diameter - b;
                // Smalley's factor for several waves.
                let k = if waves <= 4.0 { 3.88 } else if waves <= 6.5 { 2.9 } else if waves <= 9.5 { 2.3 } else { 2.13 };
                let rate = e * b * a.powi(3) * waves.powi(4) / (k * middle.powi(3) * rings) * self.diameter / (self.diameter - 2.0 * b);
                let mut it = straight(rate, 3.0 * PI * middle / (4.0 * b * a * a * waves * waves), stuff.strength, bent);
                it.touches_at = Some(rings * self.rise);
                it.overall = Some(self.wave_step() * rings + (self.rise + a - self.wave_step()));
                it.solid = it.overall.map(|l| l - rings * self.rise);
                it
            }
            SpringKind::Zigzag => {
                let (pitch, l) = self.zigzag();
                let (n, r) = (n.round(), pitch / 2.0);
                let (i, bend) = bending_bar(a, self.width, false);
                // A leg is bent by the load times the distance from the middle,
                // a round end by that and its own reach.
                let give = n * (l.powi(3) / 12.0 + r * (PI * l * l / 4.0 + 2.0 * l * r + PI * r * r / 2.0));
                let mut it = straight(e * i / give, bend * (l / 2.0 + r) * bent_flat(pitch / a), stuff.strength, bent);
                // The open sides close twice as fast as the middle.
                it.touches_at = Some(n * (pitch - a) / 2.0);
                it.rough = s > 0.3 * self.length;
                it
            }
        }
    }
}

/// Movement at which a long coil between two flat parallel faces bends out
/// sideways: Shigley eq. 10-10 with an end factor of 0.5. `None`: never.
fn buckles(length: f64, mean: f64, e: f64, g: f64) -> Option<f64> {
    let slender = 0.5 * length / mean;
    let c1 = e / (2.0 * (e - g));
    let c2 = 2.0 * PI * PI * (e - g) / (2.0 * g + e);
    let inside = 1.0 - c2 / (slender * slender);
    (inside > 0.0).then(|| length * c1 * (1.0 - inside.sqrt())).filter(|s| *s < length)
}

fn arch_radius(span: f64, rise: f64) -> f64 {
    (span * span / 4.0 + rise * rise) / (2.0 * rise)
}

/// The largest value for which `ok` holds, when it holds for all below it.
pub(crate) fn largest(from: f64, to: f64, ok: impl Fn(f64) -> bool) -> f64 {
    if ok(to) {
        return to;
    }
    let (mut lo, mut hi) = (from, to);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if ok(mid) { lo = mid } else { hi = mid }
    }
    lo
}

struct Disc {
    load: f64,
    /// Reference stress in the middle of the upper face.
    om: f64,
    /// The largest pull at the lower edges, II and III.
    pull: f64,
}

/// A single disc spring moved by `s`, as in DIN 2092: `h0` is the height of
/// the cone, `t` the thickness.
fn disc_spring(e: f64, nu: f64, de: f64, di: f64, t: f64, h0: f64, s: f64) -> Disc {
    let d = de / di;
    let ln = d.ln();
    let k1 = ((d - 1.0) / d).powi(2) / ((d + 1.0) / (d - 1.0) - 2.0 / ln) / PI;
    let k2 = 6.0 / PI * ((d - 1.0) / ln - 1.0) / ln;
    let k3 = 3.0 / PI * (d - 1.0) / ln;
    let base = 4.0 * e / (1.0 - nu * nu) * t * t / (k1 * de * de) * s / t;
    let (whole, half) = (h0 / t - s / t, h0 / t - s / (2.0 * t));
    let two = -base * (k2 * half - k3);
    let three = -base / d * ((k2 - 2.0 * k3) * half - k3);
    Disc { load: base * t * t * (whole * half + 1.0), om: base * 3.0 / PI, pull: two.max(three) }
}

// ---------------------------------------------------------------------------
// Solids
// ---------------------------------------------------------------------------

fn v2(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

/// Pieces of a full circle, for a facet no deeper than a few hundredths.
fn facets(radius: f64) -> usize {
    ((PI / (1.0 - 0.04 / radius.max(0.2)).max(0.0).acos()).ceil() as usize).clamp(24, 72)
}

pub(crate) fn disc(radius: f64, x: f64, y: f64) -> CrossSection {
    CrossSection::circle(radius, facets(radius) as i32).translate(v2(x, y))
}

pub(crate) fn outline(points: &[(f64, f64)]) -> CrossSection {
    CrossSection::new(vec![crate::profile::ccw(points.iter().map(|p| v2(p.0, p.1)).collect())])
}

pub(crate) fn pull_up(cs: &CrossSection, height: f64) -> Manifold {
    Manifold::extrude(&cs.to_polygons(), height, 0, 0.0, v2(1.0, 1.0))
}

/// What fills an inner corner at (x, y): a square with a round taken out.
/// `sx` and `sy` point into the open.
pub(crate) fn fillet(x: f64, y: f64, sx: f64, sy: f64, r: f64) -> CrossSection {
    // A little is given to the walls, so that the pieces join.
    let e = 0.01;
    outline(&[(x - sx * e, y - sy * e), (x + sx * r, y - sy * e), (x + sx * r, y + sy * r), (x - sx * e, y + sy * r)]).difference(&disc(r, x + sx * r, y + sy * r))
}

/// The outline of a wire, across it.
fn wire_section(a: f64, h: f64, round: bool) -> Vec<Vec2> {
    if !round {
        return vec![v2(-a / 2.0, -h / 2.0), v2(a / 2.0, -h / 2.0), v2(a / 2.0, h / 2.0), v2(-a / 2.0, h / 2.0)];
    }
    let n = ((PI * a / 0.8).ceil() as usize).clamp(12, 16);
    // As much material as the round wire has.
    let r = a / 2.0 * (TAU / n as f64 / (TAU / n as f64).sin()).sqrt();
    (0..n).map(|i| TAU * i as f64 / n as f64).map(|w| v2(r * w.cos(), r * w.sin())).collect()
}

/// A wire along a line of points. Each has the direction that the first
/// axis of the section takes there. An `upright` section keeps its second
/// axis along Z however the wire climbs, so that flat ends stay flat.
fn tube(line: &[(DVec3, DVec3)], section: &[Vec2], closed: bool, upright: bool) -> Result<Solid> {
    let (n, m) = (line.len(), section.len());
    let mut mesh = TriMesh::default();
    for i in 0..n {
        let before = if i > 0 { i - 1 } else if closed { n - 1 } else { 0 };
        let after = if i + 1 < n { i + 1 } else if closed { 0 } else { i };
        let along = (line[after].0 - line[before].0).normalize_or_zero();
        let across = line[i].1 - along * line[i].1.dot(along);
        let x = if upright { across.with_z(0.0) } else { across }.normalize_or_zero();
        let y = if upright { DVec3::Z } else { x.cross(along) };
        mesh.positions.extend(section.iter().map(|p| (line[i].0 + x * p.x + y * p.y).to_array()));
    }
    let at = |i: usize, k: usize| ((i % n) * m + k % m) as u32;
    for i in 0..if closed { n } else { n - 1 } {
        for k in 0..m {
            let (a, b, c, d) = (at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k));
            mesh.tris.extend([[a, b, c], [a, c, d]]);
        }
    }
    if !closed {
        for k in 1..m - 1 {
            mesh.tris.extend([[at(0, 0), at(0, k + 1), at(0, k)], [at(n - 1, 0), at(n - 1, k), at(n - 1, k + 1)]]);
        }
    }
    if mesh.report().volume < 0.0 {
        mesh.tris.iter_mut().for_each(|t| t.swap(1, 2));
    }
    Solid::from_mesh(&mesh)
}

fn around(angle: f64) -> DVec3 {
    DVec3::new(angle.cos(), angle.sin(), 0.0)
}

fn ring(radius: f64, z: f64, section: &[Vec2]) -> Result<Solid> {
    let n = facets(radius);
    let line: Vec<_> = (0..n).map(|i| around(TAU * i as f64 / n as f64)).map(|r| (r * radius + DVec3::Z * z, r)).collect();
    tube(&line, section, true, true)
}

impl SpringSpec {
    /// The solid, lying as it prints.
    pub fn build(&self) -> Result<Solid> {
        // The movement does not change the solid, so it is not looked at.
        let still = SpringSpec { travel: 0.0, moved: 0.0, ..self.clone() };
        if let Some(problem) = still.check(&self.stuff(None)?, None) {
            return Err(problem.into());
        }
        if self.moved != 0.0 {
            let (bent, shift) = self.bent();
            return crate::guarded(|| bent.shape()).map(|s| s.translated(shift));
        }
        crate::guarded(|| self.shape())
    }

    /// The spring as it is when its other end has moved, and what keeps the
    /// end that stays in its place. Twisted springs and leaves bend where
    /// they are made.
    fn bent(&self) -> (SpringSpec, DVec3) {
        let m = self.moved;
        let mut to = self.clone();
        let mut shift = DVec3::ZERO;
        match self.kind {
            SpringKind::Coil => to.shown_length = (self.length - m).clamp(self.solid_height(), self.length),
            SpringKind::Pull => to.gap = self.between() + m.max(0.0) / self.turns,
            SpringKind::Disc => to.rise = (self.rise - m).clamp(0.0, self.rise),
            SpringKind::Wave => to.rise = (self.rise - m / self.rings.round()).clamp(0.01, self.rise),
            SpringKind::Arch => {
                // The strip keeps its length, so the ends slide apart.
                let long = |span: f64, rise: f64| { let r = arch_radius(span, rise); 2.0 * r * (span / 2.0 / r).asin() };
                to.rise = (self.rise - m).clamp(0.02, self.rise);
                let whole = long(self.length, self.rise);
                to.length = largest(self.length, whole, |span| long(span, to.rise) <= whole);
                shift.y = (to.rise - self.rise) / 2.0;
            }
            SpringKind::Zigzag => {
                let l = self.zigzag().1;
                let least = (self.turns.round() + 2.0) * (self.wire + 0.02) + 2.0 * PAD - self.wire;
                to.length = (self.length - m).max(least);
                // The legs are as long as they were; only their distance changes.
                to.across = l + to.zigzag().0 + self.wire;
                shift.y = (to.length - self.length) / 2.0;
            }
            SpringKind::Torsion | SpringKind::Clock | SpringKind::Leaf => {}
        }
        (to, shift)
    }

    /// How far it can be drawn: up to where it is closed.
    pub fn drawn(&self, moved: f64, stuff: &Stuff) -> f64 {
        let most = self.answer(stuff).touches_at.unwrap_or(f64::INFINITY);
        let least = match self.kind {
            // They bend both ways.
            SpringKind::Leaf => -0.5 * self.length,
            SpringKind::Zigzag => -0.5 * self.length,
            _ => 0.0,
        };
        let most = if self.kind == SpringKind::Leaf { 0.5 * self.length } else { most * 0.999 };
        // A hair of movement is not worth a new solid.
        (moved.clamp(least, most.max(least)) * 1e3).round() / 1e3
    }

    /// Load at a movement: N, or N·mm for a spring that is twisted. One that
    /// is only laid against something pushes and does not pull.
    pub fn load_at(&self, moved: f64, stuff: &Stuff) -> f64 {
        let both = matches!(self.kind, SpringKind::Leaf | SpringKind::Zigzag | SpringKind::Torsion);
        if moved <= 0.0 && !both {
            return 0.0;
        }
        SpringSpec { travel: moved, ..self.clone() }.answer(stuff).load
    }

    fn shape(&self) -> Result<Solid> {
        match self.kind {
            SpringKind::Coil => self.build_coil(),
            SpringKind::Pull => self.build_pull(),
            SpringKind::Torsion => self.build_torsion(),
            SpringKind::Clock => self.build_clock(),
            SpringKind::Leaf => self.build_leaf(),
            SpringKind::Arch => self.build_arch(),
            SpringKind::Disc => {
                let (r, t) = ((self.diameter + self.hole) / 4.0, self.wire);
                let half = (self.diameter - self.hole) / 4.0;
                ring(r, 0.0, &[v2(-half, self.rise), v2(half, 0.0), v2(half, t), v2(-half, self.rise + t)])
            }
            SpringKind::Wave => self.build_wave(),
            SpringKind::Zigzag => self.build_zigzag(),
        }
    }

    /// A ring at each end and a wire that climbs from one to the other. The
    /// wire starts and ends inside the rings, a hair thinner than they are,
    /// so that no two faces lie in one plane.
    fn build_coil(&self) -> Result<Solid> {
        let (a, h, seat) = (self.wire, self.tall(), self.seat());
        let long = if self.shown_length > 0.0 { self.shown_length } else { self.length };
        let (low, high) = ((self.diameter - a) / 2.0, (self.top() - a) / 2.0);
        // Closed turns would touch; a hair keeps them apart.
        let climb = (long - 2.0 * seat).max((self.turns + 2.0) * h + 0.05 * self.turns);
        let step = (climb - 2.0 * h) / self.turns;
        let turns = self.turns + 2.0 * h / step;
        let long = climb + 2.0 * seat;
        let steps = (turns * facets(low.max(high)) as f64).ceil() as usize;
        let line: Vec<_> = (0..=steps)
            .map(|i| {
                let k = i as f64 / steps as f64;
                let r = around(TAU * turns * k);
                (r * (low + (high - low) * k) + DVec3::Z * (seat + climb * k), r)
            })
            .collect();
        let hair = 0.01;
        let section = wire_section(a, h, self.round);
        let coil = tube(&line, &wire_section(a - 2.0 * hair, h - 2.0 * hair, self.round), false, !self.round)?;
        let whole = coil.boolean(&ring(low, seat, &section)?, BoolOp::Add)?.boolean(&ring(high, long - seat, &section)?, BoolOp::Add)?;
        if !self.round {
            return Ok(whole);
        }
        // Its round outline is a hair larger where it is made of flats.
        Solid::checked(whole.0.trim_by_plane(Vec3::new(0.0, 0.0, 1.0), 0.0).trim_by_plane(Vec3::new(0.0, 0.0, -1.0), -long))
    }

    /// One wire: half of it is made, from the middle up, and turned over
    /// for the other half.
    fn build_pull(&self) -> Result<Solid> {
        let (a, h) = (self.wire, self.tall());
        let r = (self.diameter - a) / 2.0;
        let step = h + self.between();
        // The wire turns up out of the coil in this radius.
        let bend = (1.2 * a.max(h)).min(0.7 * r);
        let lead = (bend / r).asin();
        let end = PI * self.turns;
        let steps = (self.turns / 2.0 * facets(r) as f64).ceil() as usize;
        let mut half: Vec<(DVec3, DVec3)> = (0..=steps).map(|i| end * i as f64 / steps as f64).map(|w| (around(w) * r + DVec3::Z * (step * w / TAU), around(w))).collect();
        let top = step * end / TAU;
        let out = around(end + lead);
        let on = DVec3::Z.cross(out);
        for i in 1..=8 {
            let w = PI / 2.0 * f64::from(i) / 8.0;
            let k = f64::from(i) / 8.0;
            let from = around(end) * r;
            let p = out * (from.dot(out) + (r - from.dot(out)) * k) + on * (from.dot(on) * (1.0 - w.sin())) + DVec3::Z * (top + bend * (1.0 - w.cos()));
            half.push((p, out));
        }
        let middle = DVec3::Z * (top + (1.1 * r).max(bend + 0.05 * r));
        let bow = facets(r) * 200 / 360;
        for i in 0..=bow {
            let w = 200.0_f64.to_radians() * i as f64 / bow as f64;
            let away = out * w.cos() + DVec3::Z * w.sin();
            half.push((middle + away * r, away));
        }
        let over = |v: DVec3| DVec3::new(v.x, -v.y, -v.z);
        let mut line: Vec<_> = half[1..].iter().rev().map(|(p, n)| (over(*p), over(*n))).collect();
        line.extend(half);
        rest_on_plate(tube(&line, &wire_section(a, h, self.round), false, false)?)
    }

    fn build_torsion(&self) -> Result<Solid> {
        let (a, h) = (self.wire, self.tall());
        // Wound up it has more turns in the same wire and the same height.
        let turns = self.turns + self.moved / 360.0;
        let r = (self.diameter - a) / 2.0 * self.turns / turns;
        let step = (h + self.between()) * self.turns / turns;
        let steps = (turns * facets(r) as f64).ceil() as usize;
        let mut line: Vec<_> = (0..=steps).map(|i| TAU * turns * i as f64 / steps as f64).map(|w| (around(w) * r + DVec3::Z * (step * w / TAU), around(w))).collect();
        let (first, last) = (line[0], line[steps]);
        line.insert(0, (first.0 - DVec3::Z.cross(first.1) * self.leg, first.1));
        line.push((last.0 + DVec3::Z.cross(last.1) * self.leg, last.1));
        rest_on_plate(tube(&line, &wire_section(a, h, self.round), false, false)?)
    }

    fn build_clock(&self) -> Result<Solid> {
        let a = self.wire;
        let (from, to) = self.wound();
        // It starts inside the hub.
        let from = from - 0.4 * a;
        let whole = TAU * self.turns + self.moved.to_radians();
        let steps = (whole / TAU * facets(to) as f64).ceil() as usize;
        // Wound up, the strip lies turn on turn round the hub and then runs
        // out to its eye. It is as long as it was, which gives the power
        // and, once that is over 2, how much of it runs out.
        let close = (a + 0.05) / TAU;
        let rest = to - from - close * whole;
        let power = rest / ((TAU * self.turns * (from + to) / 2.0) / whole - from - close * whole / 2.0) - 1.0;
        let bent = self.moved != 0.0 && rest > 0.0;
        let closed = !(0.0..=2.0).contains(&power);
        let share = if !closed { 1.0 } else if power > 0.0 { (3.0 / (power + 1.0)).max(1.0 / whole) } else { 1.0 / whole };
        let power = if closed { 2.0 } else { power };
        let at = |k: f64, off: f64| {
            let w = whole * k;
            if !bent {
                let r = from + (to - from) * k + off;
                return (r * w.cos(), r * w.sin());
            }
            let u = ((k - 1.0) / share + 1.0).max(0.0);
            let slope = if u > 0.0 { rest * power * u.powf(power - 1.0) / (whole * share) } else { 0.0 };
            let (r, slope) = (from + close * w + rest * u.powf(power), close + slope);
            // Square to the strip, which runs outward more and more.
            let long = r.hypot(slope);
            let (out, on) = (off * r / long, -off * slope / long);
            ((r + out) * w.cos() - on * w.sin(), (r + out) * w.sin() + on * w.cos())
        };
        let mut points: Vec<_> = (0..=steps).map(|i| at(i as f64 / steps as f64, a / 2.0)).collect();
        points.extend((0..=steps).rev().map(|i| at(i as f64 / steps as f64, -a / 2.0)));
        let (hole, wall) = EYE;
        let eye = at(1.0, hole / 2.0 + wall - a / 2.0);
        let square = CrossSection::square_vec2(v2(self.shaft, self.shaft), true);
        let whole = outline(&points).union(&disc(self.hub(), 0.0, 0.0)).difference(&square).union(&disc(hole / 2.0 + wall, eye.0, eye.1)).difference(&disc(hole / 2.0, eye.0, eye.1));
        Solid::checked(pull_up(&whole, self.width))
    }

    fn build_leaf(&self) -> Result<Solid> {
        let (l, half) = (self.length, self.wire / 2.0);
        let tall = half + 4.0;
        let r = (self.wire * 0.8).min(3.0);
        let strip = if self.moved == 0.0 {
            outline(&[(-1.0, -half), (l, -half), (l, half), (-1.0, half)])
        } else {
            // The line of a beam pushed at its end.
            let at = |i: usize, off: f64| {
                let x = l * i as f64 / 24.0;
                let k = self.moved / (2.0 * l.powi(3));
                let (y, slope) = (k * (3.0 * l * x * x - x.powi(3)), k * (6.0 * l * x - 3.0 * x * x));
                let long = slope.hypot(1.0);
                (x - off * slope / long, y + off / long)
            };
            let mut points = vec![(-1.0, -half)];
            points.extend((0..=24).map(|i| at(i, -half)));
            points.extend((0..=24).rev().map(|i| at(i, half)));
            points.push((-1.0, half));
            outline(&points)
        };
        let mut whole = outline(&[(-BLOCK, -tall), (0.0, -tall), (0.0, tall), (-BLOCK, tall)]).union(&strip);
        for side in [-1.0, 1.0] {
            whole = whole.union(&fillet(0.0, side * half, 1.0, side, r));
        }
        Solid::checked(pull_up(&whole, self.width).translate(Vec3::new((BLOCK - l) / 2.0, 0.0, 0.0)))
    }

    fn build_arch(&self) -> Result<Solid> {
        let r = arch_radius(self.length, self.rise);
        let most = (self.length / 2.0 / r).asin();
        let n = (facets(r) * 4).min(160);
        let at = |i: usize, off: f64| {
            let w = most * (2.0 * i as f64 / n as f64 - 1.0);
            ((r + off) * w.sin(), (r + off) * w.cos() - r + self.rise / 2.0)
        };
        let mut points: Vec<_> = (0..=n).map(|i| at(i, self.wire / 2.0)).collect();
        points.extend((0..=n).rev().map(|i| at(i, -self.wire / 2.0)));
        Solid::checked(pull_up(&outline(&points), self.width))
    }

    /// From one wavy ring to the next: the crests sink into each other a
    /// little and become one piece.
    fn wave_step(&self) -> f64 {
        self.rise + 0.85 * self.wire
    }

    fn build_wave(&self) -> Result<Solid> {
        let (b, waves) = (self.ring_width(), self.turns.round());
        let r = (self.diameter - b) / 2.0;
        let n = facets(r).div_ceil(waves as usize * 2).max(8) * waves as usize * 2;
        let half = self.wire / 2.0;
        let mut whole: Option<Solid> = None;
        for level in 0..self.rings.round() as usize {
            let flip = if level % 2 == 0 { 1.0 } else { -1.0 };
            let low = self.wave_step() * level as f64;
            // Built upright, so that the crests keep their thickness.
            let mut mesh = TriMesh::default();
            for i in 0..n {
                let w = TAU * i as f64 / n as f64;
                let z = low + half + self.rise / 2.0 * (1.0 - flip * (waves * w).cos());
                for (side, up) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    mesh.positions.push((around(w) * (r + side * b / 2.0) + DVec3::Z * (z + up * half)).to_array());
                }
                let at = |i: usize, k: usize| ((i % n) * 4 + k % 4) as u32;
                for k in 0..4 {
                    let (a, b, c, d) = (at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k));
                    mesh.tris.extend([[a, c, b], [a, d, c]]);
                }
            }
            if mesh.report().volume < 0.0 {
                mesh.tris.iter_mut().for_each(|t| t.swap(1, 2));
            }
            let one = Solid::from_mesh(&mesh)?;
            whole = Some(match whole {
                Some(w) => w.boolean(&one, BoolOp::Add)?,
                None => one,
            });
        }
        whole.ok_or(KernelError::Empty)
    }

    fn build_zigzag(&self) -> Result<Solid> {
        let a = self.wire;
        let (pitch, l) = self.zigzag();
        let folds = self.turns.round() as usize;
        let r = pitch / 2.0;
        let bar = |x0: f64, x1: f64, y: f64| outline(&[(x0, y - a / 2.0), (x1, y - a / 2.0), (x1, y + a / 2.0), (x0, y + a / 2.0)]);
        // From the middle of the first pad to the middle of the last.
        let bottom = -self.length / 2.0 + PAD + (pitch - a) + a / 2.0;
        let mut whole = CrossSection::default();
        for i in 0..=folds {
            let y = bottom + pitch * i as f64;
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            // Each leg reaches from the end before it to its own; the
            // first and the last start in the middle.
            let from = if i == 0 { 0.0 } else { -side * l / 2.0 };
            let to = if i == folds { 0.0 } else { side * l / 2.0 };
            whole = whole.union(&bar(from.min(to) - 0.01, from.max(to) + 0.01, y));
            if i < folds {
                let round = disc(r + a / 2.0, 0.0, 0.0).difference(&disc(r - a / 2.0, 0.0, 0.0)).intersection(&outline(&[(-0.01, -pitch * 2.0), (pitch * 2.0, -pitch * 2.0), (pitch * 2.0, pitch * 2.0), (-0.01, pitch * 2.0)]));
                let round = if side > 0.0 { round } else { round.rotate(180.0) };
                whole = whole.union(&round.translate(v2(side * l / 2.0, y + r)));
            }
        }
        // A pad at each end, on a short neck in the middle.
        let neck = (1.5 * a).max(2.0).min(l / 2.0 + a);
        for side in [-1.0, 1.0] {
            let edge = side * self.length / 2.0;
            let pad = |x: f64, y0: f64, y1: f64| outline(&[(-x, y0), (x, y0), (x, y1), (-x, y1)]);
            whole = whole.union(&pad(self.across / 2.0, edge, edge - side * PAD)).union(&pad(neck / 2.0, edge - side * PAD / 2.0, edge - side * (PAD + pitch - a / 2.0)));
        }
        Solid::checked(pull_up(&whole, self.width))
    }
}

fn rest_on_plate(solid: Solid) -> Result<Solid> {
    let low = solid.bounds().0.z;
    Ok(solid.translated(DVec3::new(0.0, 0.0, -low)))
}

// ---------------------------------------------------------------------------
// A spring for a job
// ---------------------------------------------------------------------------

/// What a spring has to do, and the room there is for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    /// Coil, Pull, Leaf or Zigzag.
    pub kind: SpringKind,
    /// A printing material or one of `METALS`.
    pub material: String,
    pub force: f64,
    pub travel: f64,
    /// The room across: the outside of a coil, the width of a strip.
    pub across: f64,
    /// The room along.
    pub length: f64,
    /// 0 once, 1 now and then, 2 many times.
    pub often: usize,
    pub nozzle: f64,
}

const WIRES: [f64; 15] = [0.3, 0.4, 0.5, 0.6, 0.8, 1.0, 1.2, 1.5, 1.8, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0];

impl Order {
    /// The spring that does it with the least of the strength used, or what
    /// would have to change.
    pub fn find(&self) -> Result<std::result::Result<SpringSpec, Problem>> {
        for (name, v) in [("force", self.force), ("travel", self.travel), ("across", self.across), ("length", self.length), ("nozzle", self.nozzle)] {
            positive(name, v)?;
        }
        if !matches!(self.kind, SpringKind::Coil | SpringKind::Pull | SpringKind::Leaf | SpringKind::Zigzag) {
            return Err(KernelError::InvalidDimension("a spring is chosen by its force for coil, pull, leaf and zigzag; the others are made by their sizes".into()));
        }
        if !is_metal(&self.material) {
            materials::require(&self.material)?;
        }
        if let Some(found) = self.search() {
            return Ok(Ok(found));
        }
        // What would do: tried in steps, and said only when it does.
        let up = |v: f64, k: f64| (v * k).ceil();
        for k in [1.25, 1.5, 2.0, 2.5, 3.0] {
            let length = up(self.length, k);
            if (Order { length, ..self.clone() }).search().is_some() {
                return Ok(Err(Problem { field: "length", why: "job-length", value: length }));
            }
            let across = up(self.across, k);
            if (Order { across, ..self.clone() }).search().is_some() {
                return Ok(Err(Problem { field: "across", why: "job-diameter", value: across }));
            }
        }
        if !is_metal(&self.material) && (Order { material: METALS[0].into(), ..self.clone() }).search().is_some() {
            return Ok(Err(Problem { field: "material", why: "job-metal", value: 0.0 }));
        }
        for k in [0.75, 0.5, 0.33, 0.2, 0.1] {
            let travel = (self.travel * k * 100.0).floor() / 100.0;
            if travel > 0.0 && (Order { travel, ..self.clone() }).search().is_some() {
                return Ok(Err(Problem { field: "travel", why: "job-travel", value: travel }));
            }
        }
        Ok(Err(Problem { field: "force", why: "job-none", value: 0.0 }))
    }

    fn search(&self) -> Option<SpringSpec> {
        let metal = is_metal(&self.material);
        let wires: Vec<f64> = if metal { WIRES.to_vec() } else { (0..60).map(|i| ((2.0 * self.nozzle + 0.2 * f64::from(i)) * 100.0).round() / 100.0).collect() };
        let base = SpringSpec { metal: if metal { self.material.clone() } else { String::new() }, round: metal, travel: self.travel, ..SpringSpec::usual(self.kind) };
        let mut best: Option<(f64, SpringSpec)> = None;
        for wire in wires {
            let stuff = SpringSpec { wire, ..base.clone() }.stuff(Some(&self.material)).ok()?;
            let mut tries = Vec::new();
            match self.kind {
                SpringKind::Coil | SpringKind::Pull => {
                    for share in [1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.4, 0.3] {
                        let diameter = (self.across * share * 10.0).floor() / 10.0;
                        tries.push(SpringSpec { wire, diameter, turns: 1.0, length: self.length, ..base.clone() });
                    }
                }
                SpringKind::Leaf => tries.push(SpringSpec { wire, width: 1.0, length: self.length, ..base.clone() }),
                _ => tries.extend((1..=20).map(|folds| SpringSpec { wire, width: 1.0, across: self.across, length: self.length, turns: f64::from(folds), ..base.clone() })),
            }
            for mut spec in tries {
                if spec.kind.coiled() && spec.diameter < 4.0 * wire {
                    continue;
                }
                let wanted = self.force / self.travel;
                let one = spec.answer(&stuff).rate;
                if !(one.is_finite() && one > 0.0) {
                    continue;
                }
                if spec.kind.coiled() {
                    // Twice the turns give half the force.
                    spec.turns = (one / wanted * 100.0).round() / 100.0;
                    if spec.turns < 2.0 {
                        continue;
                    }
                    if spec.kind == SpringKind::Coil {
                        // A seventh of the way is left before it closes.
                        let least = spec.solid_height() + self.travel / 0.85;
                        spec.length = (least.max((spec.turns + 2.0) * spec.tall() + 2.0 * spec.seat() + spec.turns * spec.least_gap()) * 2.0).ceil() / 2.0;
                    }
                } else {
                    // Twice the width gives twice the force.
                    spec.width = (wanted / one * 100.0).round() / 100.0;
                    let most = if spec.kind == SpringKind::Leaf { self.across } else { 30.0_f64.max(self.across) };
                    if spec.width > most || spec.width < if metal { 2.0 } else { 3.0 } {
                        continue;
                    }
                }
                if spec.check(&stuff, (!metal).then_some(self.nozzle)).is_some() {
                    continue;
                }
                let it = spec.answer(&stuff);
                let long = if spec.kind.coiled() { it.overall.unwrap_or(spec.length) } else { self.length };
                let often = ["once", "sometimes", "many"].iter().position(|l| *l == it.life);
                if long > self.length + 1e-9 || often.is_none_or(|o| o < self.often) || it.buckles_at.is_some_and(|b| b < self.travel) || it.touches_at.is_some_and(|t| t * 0.86 < self.travel) {
                    continue;
                }
                let used = it.stress / it.limit;
                if best.as_ref().is_none_or(|b| used < b.0) {
                    best = Some((used, spec));
                }
            }
        }
        best.map(|b| b.1)
    }
}

// ---------------------------------------------------------------------------
// The plain calculator, for any modulus and strength
// ---------------------------------------------------------------------------

/// What a spring does. `kind` is `coil` (round wire, pushed or pulled),
/// `spiral` (a flat strip wound in a plane, twisted) or `leaf` (a flat
/// strip held at one end, pushed at the other). Lengths in mm, modulus
/// and strength in MPa. Returns (rate, stress per unit of load, load
/// unit, movement unit).
pub struct SpringAnswer {
    /// N/mm for coil and leaf, N·mm/degree for a spiral.
    pub rate: f64,
    /// Load at the asked-for movement: N, or N·mm for a spiral.
    pub load: f64,
    /// Highest stress in the material at that movement, MPa.
    pub stress: f64,
    /// Movement at which the stress reaches the material's strength.
    pub movement_at_yield: f64,
}

#[allow(clippy::too_many_arguments)]
pub fn spring(kind: &str, modulus: f64, strength: f64, thickness: f64, width: f64, length: f64, coil_diameter: f64, turns: f64, movement: f64) -> Result<SpringAnswer> {
    let (e, t) = (positive("modulus", modulus)?, positive("thickness", thickness)?);
    // Pushed the other way a negative stress would pass every limit.
    if !(movement.is_finite() && movement >= 0.0) {
        return Err(KernelError::InvalidDimension("the movement must be 0 or more".into()));
    }
    let answer = |rate: f64, stress_per_load: f64| {
        let load = rate * movement;
        SpringAnswer { rate, load, stress: load * stress_per_load, movement_at_yield: strength / (rate * stress_per_load) }
    };
    Ok(match kind {
        "coil" => {
            let (d, n) = (positive("coil_diameter", coil_diameter)?, positive("turns", turns)?);
            let index = d / t;
            if index <= 1.5 {
                return Err(KernelError::InvalidDimension("the coil is too tight for its wire: coil_diameter must be more than 1.5 times the wire thickness".into()));
            }
            // Shear modulus from Young's modulus, Poisson's ratio 0.35 for plastics.
            let g = e / 2.7;
            let wahl = (4.0 * index - 1.0) / (4.0 * index - 4.0) + 0.615 / index;
            // Shear strength is taken as 0.58 of tensile strength.
            let mut a = answer(g * t.powi(4) / (8.0 * d.powi(3) * n), 8.0 * d * wahl / (PI * t.powi(3)));
            a.movement_at_yield *= 0.58;
            a
        }
        "spiral" => {
            let (b, l) = (positive("width", width)?, positive("length", length)?);
            answer(e * b * t.powi(3) / (12.0 * l) * PI / 180.0, 6.0 / (b * t * t))
        }
        "leaf" => {
            let (b, l) = (positive("width", width)?, positive("length", length)?);
            answer(e * b * t.powi(3) / (4.0 * l.powi(3)), 6.0 * l / (b * t * t))
        }
        other => return Err(KernelError::InvalidDimension(format!("`{other}` is not a spring; use coil, spiral or leaf"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_formulas_give_textbook_values() {
        // Steel leaf: E 200 GPa, 20 x 2 mm, 100 mm long, 5 mm movement.
        let leaf = spring("leaf", 200_000.0, 1000.0, 2.0, 20.0, 100.0, 0.0, 0.0, 5.0).unwrap();
        assert!((leaf.rate - 8.0).abs() < 1e-9 && (leaf.load - 40.0).abs() < 1e-9 && (leaf.stress - 300.0).abs() < 1e-9);
        assert!((leaf.movement_at_yield - 5.0 * 1000.0 / 300.0).abs() < 1e-9);
        let coil = spring("coil", 2700.0, 50.0, 2.0, 0.0, 0.0, 16.0, 5.0, 1.0).unwrap();
        assert!((coil.rate - 1000.0 * 16.0 / (8.0 * 4096.0 * 5.0)).abs() < 1e-9);
    }

    fn steel(d: f64) -> Stuff {
        Stuff::metal("spring-steel", d, false).unwrap()
    }

    fn near(a: f64, b: f64, part: f64) -> bool {
        (a - b).abs() <= part * b.abs()
    }

    #[test]
    fn a_wire_coil_gives_the_numbers_of_the_book() {
        // Shigley, example 10-1: music wire 0.037 in, outside diameter
        // 7/16 in, 10.5 active turns: k = 4.13 lbf/in with G = 11.85 Mpsi.
        let inch = 25.4;
        let spec = SpringSpec { wire: 0.037 * inch, diameter: 0.4375 * inch, turns: 10.5, round: true, length: 40.0, travel: 1.0, metal: "spring-steel".into(), ..Default::default() };
        let it = spec.answer(&Stuff { g: 81_700.0, ..steel(1.0) });
        assert!(near(it.rate, 4.13 * 4.448 / inch, 0.01), "{}", it.rate);
        // The strength of that wire there: 201 / 0.037^0.145 kpsi = 324 kpsi.
        assert!(near(steel(0.037 * inch).strength, 324.0 * 6.895, 0.01));
        // Stress by hand: Wahl 8 F D / π d³.
        let (d, m) = (0.037 * inch, 0.4005 * inch);
        let c = m / d;
        let wahl = (4.0 * c - 1.0) / (4.0 * c - 4.0) + 0.615 / c;
        assert!(near(it.stress, wahl * 8.0 * it.load * m / (PI * d.powi(3)), 1e-9));
    }

    #[test]
    fn square_wire_and_cones_follow_the_known_formulas() {
        // Square wire: G b⁴ / (5.59 D³ n) (Wahl, "Mechanical Springs").
        let spec = SpringSpec { wire: 3.0, width: 3.0, diameter: 27.0, turns: 5.0, travel: 1.0, ..Default::default() };
        let stuff = Stuff::printed(materials::require("petg").unwrap());
        assert!(near(spec.answer(&stuff).rate, stuff.g * 81.0 / (5.59 * 24.0_f64.powi(3) * 5.0), 0.005));
        // Square bar: stress T / 0.208 b³.
        assert!(near(torsion_bar(3.0, 3.0, false).1, 1.0 / (0.208 * 27.0), 0.002));
        // Cone: G d⁴ / (2 n (D1 + D2)(D1² + D2²)).
        let cone = SpringSpec { round: true, top_diameter: 15.0, ..spec };
        let by_hand = stuff.g * 81.0 / (2.0 * 5.0 * (24.0 + 12.0) * (576.0 + 144.0));
        assert!(near(cone.answer(&stuff).rate, by_hand, 1e-9));
    }

    #[test]
    fn a_twisted_coil_gives_the_numbers_of_the_book() {
        // Theory: E d⁴ / (64 D n) for each radian, no legs to speak of.
        let spec = SpringSpec { kind: SpringKind::Torsion, wire: 2.0, round: true, diameter: 18.0, turns: 6.0, leg: 1e-9, travel: 90.0, ..Default::default() };
        let it = spec.answer(&steel(2.0));
        assert!(near(it.rate, 196_500.0 * 16.0 / (64.0 * 16.0 * 6.0) * PI / 180.0, 1e-6));
        // A quarter turn more in 6 turns: the inside shrinks from 14 to 13.36.
        assert!(near(it.pin.unwrap(), 16.0 * 6.0 / 6.25 - 2.0, 1e-9));
        assert!(near(bent_round(8.0), (256.0 - 8.0 - 1.0) / (32.0 * 7.0), 1e-12));
    }

    #[test]
    fn a_disc_spring_gives_the_numbers_of_the_standard() {
        // DIN 2093, series A, 50 x 25.4 x 3, h0 1.1: 12 000 N at 0.83 mm,
        // reference stress 1250, at edge II 1430 N/mm².
        let d = disc_spring(206_000.0, 0.3, 50.0, 25.4, 3.0, 1.1, 0.825);
        assert!(near(d.load, 12_000.0, 0.02), "{}", d.load);
        assert!(near(d.om, 1250.0, 0.03), "{}", d.om);
        assert!(near(d.pull, 1430.0, 0.03), "{}", d.pull);
    }

    #[test]
    fn a_zigzag_bends_as_its_strip_summed_piece_by_piece_does() {
        let spec = SpringSpec::usual(SpringKind::Zigzag);
        let stuff = Stuff::printed(materials::require("petg").unwrap());
        let (pitch, l) = spec.zigzag();
        let n = 4000;
        let bit = |i: i32| (f64::from(i) + 0.5) / f64::from(n);
        // x² along one leg, and along one round end.
        let leg: f64 = (0..n).map(|i| (l * (bit(i) - 0.5)).powi(2)).sum::<f64>() * l / f64::from(n);
        let r = pitch / 2.0;
        let bow: f64 = (0..n).map(|i| (l / 2.0 + r * (PI * bit(i)).sin()).powi(2)).sum::<f64>() * PI * r / f64::from(n);
        let i = 8.0 * 1.6_f64.powi(3) / 12.0;
        assert!(near(spec.answer(&stuff).rate, stuff.e * i / (spec.turns * (leg + bow)), 1e-5));
    }

    #[test]
    fn arches_and_waves_agree_with_a_beam() {
        // Nearly flat: 48 E I / L³, and 1.5 F L / b t².
        let stuff = Stuff::printed(materials::require("petg").unwrap());
        let spec = SpringSpec { rise: 0.5, travel: 0.4, ..SpringSpec::usual(SpringKind::Arch) };
        let it = spec.answer(&stuff);
        let i = 12.0 * 1.6_f64.powi(3) / 12.0;
        assert!(near(it.rate, 48.0 * 1900.0 * i / 60.0_f64.powi(3), 0.002));
        assert!(near(it.stress, 1.5 * it.load * 60.0 / (12.0 * 2.56), 1e-9));
        // Smalley: f = P K Dm³ Z / (E b t³ N⁴) x ID / OD.
        let w = SpringSpec { ring: 4.0, turns: 3.0, rings: 2.0, ..SpringSpec::usual(SpringKind::Wave) };
        let it = w.answer(&stuff);
        let f = it.load * 3.88 * 36.0_f64.powi(3) * 2.0 / (1900.0 * 4.0 * 1.2_f64.powi(3) * 81.0) * 32.0 / 40.0;
        assert!(near(f, w.travel, 1e-9));
    }

    #[test]
    fn long_thin_coils_bend_out_sideways() {
        // Shigley: steel between parallel faces is steady below 5.26 D.
        let g = 79_300.0;
        assert!(buckles(5.2 * 20.0, 20.0, 206_000.0, g).is_none());
        assert!(buckles(5.4 * 20.0, 20.0, 206_000.0, g).is_some());
    }

    /// Numbers that are the same in every run, from 0 to 1.
    fn dice(seed: &mut u64) -> f64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*seed >> 33) as f64 / (1u64 << 31) as f64
    }

    #[test]
    fn whatever_is_accepted_is_one_printable_solid() {
        let pla = Stuff::printed(materials::require("pla").unwrap());
        std::thread::scope(|scope| {
            for kind in SpringKind::ALL {
                let pla = &pla;
                scope.spawn(move || {
                    let mut seed = kind as u64 + 5;
                    let mut made = 0;
                    for round in 0..160 {
                        let mut spec = SpringSpec { travel: 0.0, round: round % 2 == 1, ground: round % 4 < 2, ..SpringSpec::usual(kind) };
                        for (name, from, to) in kind.sizes() {
                            if *name == "travel" {
                                continue;
                            }
                            // Near the usual, and at both ends.
                            let v = match (dice(&mut seed) * 10.0) as u32 {
                                0 => *from,
                                1 => *to,
                                _ if SpringKind::automatic(name) => if round % 3 == 0 { from + (to - from) * 0.1 * dice(&mut seed) } else { 0.0 },
                                _ => (spec.size(name) * (0.3 + 2.0 * dice(&mut seed))).clamp(*from, *to),
                            };
                            *spec.size_mut(name).unwrap() = v;
                        }
                        // The advice is followed until it can be made.
                        for _ in 0..12 {
                            let Some(p) = spec.check(pla, Some(0.4)) else { break };
                            *spec.size_mut(p.field).unwrap() = p.value;
                            assert!(spec.check(pla, Some(0.4)).is_none_or(|again| again.field != p.field), "{p:?} was not enough: {:?}, {spec:?}", spec.check(pla, Some(0.4)));
                        }
                        assert_eq!(spec.check(pla, Some(0.4)), None, "{spec:?}");
                        let solid = spec.build().unwrap_or_else(|e| panic!("{e}: {spec:?}"));
                        let report = solid.mesh().report();
                        assert!(report.is_printable(), "{spec:?}");
                        assert_eq!(solid.pieces().len(), 1, "in pieces: {spec:?}");
                        assert!(crate::mesh::Solid::from_mesh(&solid.print_mesh()).is_ok(), "not after welding: {spec:?}");
                        assert!(solid.bounds().0.z > -1e-6 && solid.triangle_count() < 200_000, "{} {}: {spec:?}", solid.bounds().0, solid.triangle_count());
                        made += 1;
                    }
                    assert_eq!(made, 160);
                });
            }
        });
    }

    #[test]
    fn solids_have_the_size_and_the_material_they_should() {
        let size = |s: &Solid| { let (a, b) = s.bounds(); b - a };
        // Flat wire: rings, turns, and the wedge that lies on the rings.
        let spec = SpringSpec::usual(SpringKind::Coil);
        let s = spec.build().unwrap();
        assert!(near(size(&s).z, spec.length, 1e-6) && near(size(&s).x, spec.diameter, 0.005), "{}", size(&s));
        let (a, m) = (2.4, 24.0 - 2.4);
        let step = (45.0 - 2.4 - 4.8) / 6.0;
        assert!(near(s.volume(), a * a * PI * m * (2.0 + 6.0 + a / step), 0.02), "{}", s.volume());
        // Shown pushed it is as high as asked, and no lower than closed.
        let shown = SpringSpec { shown_length: 30.0, ..spec.clone() };
        assert!(near(size(&shown.build().unwrap()).z, 30.0, 1e-6));
        assert_eq!(SpringSpec { shown_length: 10.0, ..spec.clone() }.check(&Stuff::printed(materials::require("petg").unwrap()), None).unwrap().why, "spring-shown-low");
        // Ground round wire stands on a flat 0.87 of its thickness wide.
        let round = SpringSpec { round: true, ..spec }.build().unwrap();
        assert!(near(size(&round).z, 45.0, 1e-6));
        // Hooks: as long as said.
        let pull = SpringSpec::usual(SpringKind::Pull);
        let it = pull.answer(&steel(2.4));
        assert!(near(size(&pull.build().unwrap()).z, it.overall.unwrap(), 0.02), "{} {:?}", size(&pull.build().unwrap()), it.overall);
        // A disc: Pappus, thickness upright times the ring.
        let disc = SpringSpec::usual(SpringKind::Disc);
        let s = disc.build().unwrap();
        assert!(near(s.volume(), 1.6 * PI / 4.0 * (1600.0 - 256.0), 0.01) && near(size(&s).z, 3.2, 1e-9));
        assert!(s.bounds().0.z.abs() < 1e-9, "it stands on the plate");
        let zig = SpringSpec::usual(SpringKind::Zigzag);
        let s = zig.build().unwrap();
        assert!(near(size(&s).y, 50.0, 1e-6) && near(size(&s).x, 25.0, 0.002) && near(size(&s).z, 8.0, 1e-9), "{}", size(&s));
        let wave = SpringSpec::usual(SpringKind::Wave);
        assert!(near(size(&wave.build().unwrap()).z, wave.answer(&steel(1.2)).overall.unwrap(), 1e-6));
    }

    #[test]
    fn usual_springs_work_now_and_then_at_least_and_do_not_bend_out() {
        let petg = Stuff::printed(materials::require("petg").unwrap());
        for kind in SpringKind::ALL {
            let spec = SpringSpec::usual(kind);
            assert_eq!(spec.check(&petg, Some(0.4)), None, "{kind:?}");
            let it = spec.answer(&petg);
            assert!(["sometimes", "many"].contains(&it.life), "{kind:?} {it:?}");
            assert!(it.buckles_at.is_none_or(|b| b > spec.travel) && !it.rough, "{kind:?} {it:?}");
        }
    }

    #[test]
    fn a_spring_is_found_for_a_job_or_what_would_do_is_said() {
        let job = Order { kind: SpringKind::Coil, material: "petg".into(), force: 5.0, travel: 8.0, across: 25.0, length: 50.0, often: 1, nozzle: 0.4 };
        for kind in [SpringKind::Coil, SpringKind::Pull, SpringKind::Leaf, SpringKind::Zigzag] {
            for material in ["petg", "spring-steel"] {
                let job = Order { kind, material: material.into(), length: 80.0, ..job.clone() };
                let spec = job.find().unwrap().unwrap_or_else(|p| panic!("{kind:?} {material}: {p:?}"));
                let stuff = spec.stuff(Some(material)).unwrap();
                let it = spec.answer(&stuff);
                assert_eq!(spec.check(&stuff, None), None);
                assert!(near(it.load, 5.0, 0.03), "{kind:?} {material}: {}", it.load);
                assert!(it.overall.unwrap_or(spec.length) <= 80.0 && it.life != "once", "{it:?}");
                assert!(spec.build().unwrap().mesh().report().is_printable());
            }
        }
        // Far too much for plastic of this size: what is named does work.
        let hard = Order { force: 200.0, ..job.clone() };
        let p = hard.find().unwrap().unwrap_err();
        assert_eq!(p.why, "job-metal", "{p:?}");
        assert!((Order { material: "spring-steel".into(), ..hard }).find().unwrap().is_ok());
        let short = Order { length: 14.0, ..job };
        let p = short.find().unwrap().unwrap_err();
        assert!(["job-length", "job-diameter"].contains(&p.why), "{p:?}");
        let mut more = short.clone();
        if p.field == "length" { more.length = p.value } else { more.across = p.value }
        assert!(more.find().unwrap().is_ok());
        let none = Order { force: 1e6, travel: 100.0, length: 20.0, ..short };
        assert_eq!(none.find().unwrap().unwrap_err().why, "job-none");
    }

    #[test]
    fn old_and_short_files_of_a_spring_load() {
        let spec: SpringSpec = serde_json::from_str(r#"{"kind": "coil", "wire": 2.0}"#).unwrap();
        assert_eq!(spec, SpringSpec { wire: 2.0, ..Default::default() });
    }
}
