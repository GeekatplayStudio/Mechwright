//! Test prints: small pieces that are bent, broken and slid by hand, what
//! they should do by the calculation, and what the difference says about the
//! material. A ruler and a kitchen or luggage scale are enough.
//!
//! - A strip held at the edge of a table with a weight on its end: how stiff
//!   the material is.
//! - Two bars with a thin place, pulled aside until they give way: how strong
//!   it is along the layers (printed lying) and between them (standing).
//! - A rail that is raised at one end until a block slides down: friction.
//! - Any spring that is a part of the design, with a weight on it.

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::fits::{plate, pull};
use crate::materials::{Material, Measured};
use crate::{KernelError, Result, Solid};

/// N for each gram.
pub const GRAM: f64 = 9.81e-3;
/// Friction that is assumed until it was measured: dry plastic.
pub const USUAL_FRICTION: f64 = 0.3;

/// The strip: how wide and thick, mm.
pub const STRIP: [f64; 2] = [15.0, 3.0];
/// The thin place of the bars: its width, and its height the way it is
/// bent, mm.
pub const NECK: [f64; 2] = [5.0, 4.0];
/// From the thin place to the hole for the hook, mm.
pub const ARM: f64 = 45.0;
/// Length of the rail, mm.
pub const RAIL: f64 = 150.0;

/// Further from what is expected than this, something was read wrongly.
const BELIEVED: [f64; 2] = [0.4, 2.5];
/// Bent further than this part of its length, the strip follows no formula
/// used here.
const MOST_SAG: f64 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Test {
    Bend,
    /// The bar that was printed lying.
    Break,
    /// The bar that was printed standing.
    Layers,
    Slide,
    Spring,
}

impl Test {
    pub const ALL: [Test; 5] = [Test::Bend, Test::Break, Test::Layers, Test::Slide, Test::Spring];

    pub fn id(self) -> &'static str {
        match self {
            Test::Bend => "bend",
            Test::Break => "break",
            Test::Layers => "layers",
            Test::Slide => "slide",
            Test::Spring => "spring",
        }
    }

    pub fn parse(s: &str) -> Result<Test> {
        Self::ALL.into_iter().find(|t| t.id() == s.trim()).ok_or_else(|| KernelError::InvalidDimension(format!("`{s}` is not a test: use {}", Self::ALL.map(Test::id).join(", "))))
    }
}

fn bad<T>(s: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(s.into()))
}

/// How far the strip stands out over the table, mm: soft materials would
/// hang down by their own weight at full length.
pub fn reach(m: &Material) -> f64 {
    if m.tensile_modulus_mpa < 500.0 { 40.0 } else { 120.0 }
}

/// Stress at which a bar gives way when it is bent, MPa. Bending spares all
/// but the outermost layer, so it is more than in a straight pull.
fn bending_strength(m: &Material) -> f64 {
    m.flexural_strength_mpa.unwrap_or(1.5 * m.tensile_strength_mpa)
}

// ---- what is expected ---------------------------------------------------------

/// A strip bent far moves less than the simple formula says, because the
/// weight comes closer. From the exact curve: `simple = x + 1.16 x³`, both
/// in lengths of the strip; good to 1 % up to `MOST_SAG`.
fn simple_from(x: f64) -> f64 {
    x + 1.16 * x.powi(3)
}

/// How far the end of the strip goes down, mm.
pub fn sag(modulus: f64, grams: f64, length: f64, thickness: f64) -> f64 {
    let simple = 4.0 * grams * GRAM * length.powi(2) / (modulus * STRIP[0] * thickness.powi(3));
    let mut x = simple.min(1.0);
    for _ in 0..30 {
        x -= (simple_from(x) - simple) / (1.0 + 3.48 * x * x);
    }
    x * length
}

/// The stiffness of a strip that went down this far, MPa.
pub fn modulus_from(sag: f64, grams: f64, length: f64, thickness: f64) -> f64 {
    4.0 * grams * GRAM * length.powi(2) / (simple_from(sag / length) * STRIP[0] * thickness.powi(3))
}

/// The pull at the hole at which a bar gives way, g on a scale.
pub fn breaks_at(m: &Material, standing: bool, thickness: f64) -> f64 {
    let stress = bending_strength(m) * if standing { m.layer_adhesion_factor } else { 1.0 };
    stress * NECK[0] * thickness.powi(2) / 6.0 / ARM / GRAM
}

/// How high the end of the rail is when the block begins to slide, mm.
pub fn slides_at(friction: f64) -> f64 {
    RAIL * friction.atan().sin()
}

pub fn friction_from(raised: f64) -> f64 {
    (raised / RAIL).asin().tan()
}

/// A weight that people have at hand, near this one, g.
pub fn handy(grams: f64) -> f64 {
    const STEPS: [f64; 14] = [2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 150.0, 200.0, 300.0, 500.0, 750.0, 1000.0, 2000.0, 5000.0];
    STEPS.into_iter().min_by(|a, b| (a / grams).ln().abs().total_cmp(&(b / grams).ln().abs())).unwrap_or(100.0)
}

/// The weight for the strip: enough to read it well, not so much that it
/// hangs.
pub fn strip_weight(m: &Material, length: f64, thickness: f64) -> f64 {
    handy(0.09 * length * m.tensile_modulus_mpa * STRIP[0] * thickness.powi(3) / (4.0 * length.powi(3) * GRAM))
}

// ---- what was found -------------------------------------------------------------

/// What somebody read on the ruler and the scale. What was not measured is
/// None.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    pub weight: Option<f64>,
    pub moved: Option<f64>,
    pub raised: Option<f64>,
    pub thickness: Option<f64>,
    pub length: Option<f64>,
}

/// A test against its calculation.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// What this weight, or this piece, should have shown: mm of the strip,
    /// g at the hook, mm of the rail.
    pub expected: f64,
    /// The unit of `expected`.
    pub unit: &'static str,
    /// The weight to use, or the one that was used, g.
    pub weight: Option<f64>,
    /// How many times the usual value was found; None until measured.
    pub times: Option<f64>,
    /// How far `times` can be off by the ruler and the scale, as a share.
    pub sure: f64,
    /// Why the reading is doubtful: `far-off`, `bent-far` or `hardly-moved`.
    pub doubts: Vec<&'static str>,
}

impl Found {
    /// What there is to keep about the material, unless the reading cannot
    /// be right.
    pub fn keep(&self, test: Test) -> Option<Measured> {
        let t = self.times.filter(|_| !self.doubts.iter().any(|d| ["far-off", "bent-far"].contains(d)))?;
        let mut m = Measured::default();
        match test {
            Test::Bend | Test::Spring => m.stiffness = Some(t),
            Test::Break => m.strength = Some(t),
            Test::Layers => m.layers = Some(t),
            Test::Slide => m.friction = Some(t * USUAL_FRICTION),
        }
        Some(m)
    }
}

/// Doubts that hold for every test.
fn found(expected: f64, unit: &'static str, weight: Option<f64>, times: Option<f64>, off: &[f64], mut doubts: Vec<&'static str>) -> Found {
    if times.is_some_and(|t| !(BELIEVED[0]..=BELIEVED[1]).contains(&t)) {
        doubts.push("far-off");
    }
    Found { expected, unit, weight, times, sure: off.iter().map(|v| v * v).sum::<f64>().sqrt(), doubts }
}

/// Compare a reading of the strip, a bar or the rail with what the material
/// usually does. Springs: see `spring`.
pub fn compare(test: Test, m: &Material, r: &Reading) -> Result<Found> {
    for (what, v, most) in [("weight", r.weight, 100_000.0), ("moved", r.moved, 1000.0), ("raised", r.raised, RAIL - 0.5), ("length", r.length, 150.0)] {
        if let Some(v) = v.filter(|v| !(*v > 0.0 && *v <= most)) {
            return bad(format!("`{what}` is {v}: it must be more than 0 and at most {most}"));
        }
    }
    let usual = if test == Test::Bend { STRIP[1] } else { NECK[1] };
    if let Some(t) = r.thickness.filter(|t| !(0.5 * usual..=1.5 * usual).contains(t)) {
        return bad(format!("`thickness` is {t}: this piece is drawn {usual} mm thick there"));
    }
    let thick = r.thickness.unwrap_or(usual);
    // Prints are off by a tenth or so; calipers show less.
    let off_thick = if r.thickness.is_some() { 0.03 } else { 0.1 } / thick;
    match test {
        Test::Bend => {
            let length = r.length.unwrap_or_else(|| reach(m));
            let weight = r.weight.unwrap_or_else(|| strip_weight(m, length, thick));
            let expected = sag(m.tensile_modulus_mpa, weight, length, thick);
            let mut doubts = Vec::new();
            let mut times = None;
            if let Some(moved) = r.moved {
                if moved >= length {
                    return bad(format!("`moved` is {moved}: the strip stands out by only {length} mm"));
                }
                if moved > MOST_SAG * length {
                    doubts.push("bent-far");
                } else if moved < 3.0 {
                    doubts.push("hardly-moved");
                }
                times = Some(modulus_from(moved, weight, length, thick) / m.tensile_modulus_mpa);
            }
            Ok(found(expected, "mm", Some(weight), times, &[0.5 / r.moved.unwrap_or(expected), 3.0 * off_thick, 0.03], doubts))
        }
        Test::Break | Test::Layers => {
            if m.flexible {
                return bad(format!("{} bends round without breaking, so this test says nothing about it", m.name));
            }
            let expected = breaks_at(m, test == Test::Layers, thick);
            Ok(found(expected, "g", None, r.weight.map(|w| w / expected), &[50.0 / r.weight.unwrap_or(expected), 2.0 * off_thick, 0.05], Vec::new()))
        }
        Test::Slide => {
            let expected = slides_at(USUAL_FRICTION);
            Ok(found(expected, "mm", None, r.raised.map(|h| friction_from(h) / USUAL_FRICTION), &[2.0 / r.raised.unwrap_or(expected), 0.05], Vec::new()))
        }
        Test::Spring => bad("a spring is compared with its own calculation"),
    }
}

/// Compare a spring. `load` gives what the calculation says for a movement,
/// N or N·mm; `arm` is how far from the axis the weight pulls, for one that
/// is twisted.
pub fn spring(load: impl Fn(f64) -> f64, made_for: f64, arm: Option<f64>, r: &Reading) -> Result<Found> {
    let each = GRAM * arm.unwrap_or(1.0);
    let weight = r.weight.unwrap_or_else(|| handy(load(made_for) / each));
    if !(weight > 0.0 && weight <= 100_000.0) {
        return bad("`weight` must be more than 0 and at most 100000 g");
    }
    // The movement this weight should give: more load, more movement.
    let (mut low, mut high) = (0.0, made_for.max(1.0));
    for _ in 0..12 {
        if load(high) >= weight * each {
            break;
        }
        high *= 2.0;
    }
    for _ in 0..50 {
        let middle = (low + high) / 2.0;
        if load(middle) < weight * each { low = middle } else { high = middle }
    }
    let (expected, unit, read) = if arm.is_some() { (high, "degrees", 3.0) } else { (high, "mm", 0.5) };
    let mut doubts = Vec::new();
    let mut times = None;
    if let Some(moved) = r.moved {
        if !(moved.is_finite() && moved > 0.0) {
            return bad("`moved` must be more than 0");
        }
        if moved < 4.0 * read {
            doubts.push("hardly-moved");
        }
        let should = load(moved);
        if !(should.is_finite() && should > 0.0) {
            return bad("the calculation gives no load for that movement");
        }
        times = Some(weight * each / should);
    }
    Ok(found(expected, unit, Some(weight), times, &[read / r.moved.unwrap_or(expected), 0.05], doubts))
}

// ---- the pieces -------------------------------------------------------------------

fn turned(m: Manifold) -> Manifold {
    // What points along X stands up along Z.
    m.rotate(0.0, -90.0, 0.0)
}

/// The strip with the pad it is held by. The table's edge is where the pad
/// ends; the weight hangs from the hole.
fn strip(m: &Material) -> Result<Solid> {
    let reach = reach(m);
    let shape = plate(-20.0, 0.0, 40.0, 40.0).union(&plate(reach / 2.0 + 2.5, 0.0, reach + 7.0, STRIP[0])).difference(&CrossSection::circle(1.6, 32).translate(Vec2::new(reach, 0.0)));
    Solid::checked(pull(&shape, STRIP[1], 0.0).translate(Vec3::new(20.0 - reach / 2.0, 0.0, 0.0)))
}

/// A bar seen from the side, its thin place at the origin, without its foot.
fn bar() -> CrossSection {
    const ROUND: f64 = 15.0;
    let away = NECK[1] / 2.0 + ROUND;
    let bite = |y: f64| CrossSection::circle(ROUND, 160).translate(Vec2::new(0.0, y));
    plate((ARM - 12.0) / 2.0, 0.0, ARM + 12.0, 10.0)
        .difference(&bite(away))
        .difference(&bite(-away))
        .union(&CrossSection::circle(7.0, 64).translate(Vec2::new(ARM, 0.0)))
        .difference(&CrossSection::circle(2.75, 32).translate(Vec2::new(ARM, 0.0)))
}

fn bars() -> Result<[Solid; 2]> {
    let lying = pull(&bar().union(&plate(-26.5, 0.0, 30.0, 30.0)), NECK[0], 0.0).translate(Vec3::new(0.0, -22.0, 0.0));
    // The same on its end, on a foot.
    let up = turned(pull(&bar(), NECK[0], -NECK[0] / 2.0)).translate(Vec3::new(0.0, 0.0, 5.0 + 12.0 - 0.01));
    let standing = up.union(&pull(&plate(0.0, 0.0, 30.0, 30.0), 5.0, 0.0)).translate(Vec3::new(0.0, 22.0, 0.0));
    Ok([Solid::checked(lying)?, Solid::checked(standing)?])
}

/// A block whose lowest edge is cut away a little, so that a first layer
/// pressed wide does not stand out of the faces that slide.
fn block(w: f64, d: f64, h: f64, y: f64) -> Result<Solid> {
    const CUT: f64 = 0.6;
    let low = Manifold::extrude(&plate(0.0, 0.0, w - 2.0 * CUT, d - 2.0 * CUT).to_polygons(), CUT, 0, 0.0, Vec2::new(w / (w - 2.0 * CUT), d / (d - 2.0 * CUT)));
    Solid::checked(low.union(&pull(&plate(0.0, 0.0, w, d), h - CUT, CUT)).translate(Vec3::new(0.0, y, 0.0)))
}

/// The pieces of a test, lying on the plate as they are to be printed.
pub fn pieces(test: Test, m: &Material) -> Result<Vec<(&'static str, Solid)>> {
    crate::guarded(|| match test {
        Test::Bend => Ok(vec![("Bend test strip", strip(m)?)]),
        Test::Break | Test::Layers => {
            let [lying, standing] = bars()?;
            Ok(vec![("Break test lying", lying), ("Break test standing", standing)])
        }
        // Both stand on edge: what slides are their sides, as in a bearing.
        Test::Slide => Ok(vec![("Slide test rail", block(RAIL, 8.0, 30.0, 0.0)?), ("Slide test block", block(30.0, 8.0, 20.0, -20.0)?)]),
        Test::Spring => bad("a spring comes from the Library, by its own sizes"),
    })
}
