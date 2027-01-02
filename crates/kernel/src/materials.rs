//! Printing materials and a quick strength estimate.
//!
//! The estimate uses the classical hand formulas for bars and beams (axial
//! stress, Euler buckling, bending of a cantilever or a simply supported
//! beam) on real cross-sections cut from the part. It is not a finite-element
//! analysis and does not try to look like one: every report lists the
//! assumptions it was made under.
//!
//! Units: millimetres, newtons, MPa (N/mm²), grams, °C. Z is up and, unless
//! the print settings say otherwise, the direction in which layers stack.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

use glam::{DMat4, DVec4};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use manifold_rust::manifold::Manifold;
use serde::{Deserialize, Serialize};

use crate::{KernelError, Result, Solid, guarded};

/// Safety factor aimed for when the caller does not give one.
pub const DEFAULT_SAFETY_FACTOR: f64 = 2.0;

/// How many slices a part is cut into along the load axis.
const STATIONS: usize = 32;

/// Euler effective-length factor for a column fixed at the bed and free at
/// the top, the cautious choice for a printed post.
const BUCKLING_K: f64 = 2.0;

/// Shell thickness suggestions move in steps of one common extrusion width.
const WALL_STEP_MM: f64 = 0.4;

/// Largest cross-section scale that is still offered as a suggestion.
const MAX_SCALE: f64 = 5.0;

fn bad(msg: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(msg.into())
}

/// Short number for messages: no trailing zeros, at most three decimals.
fn num(v: f64) -> String {
    if !v.is_finite() {
        return "unlimited".into();
    }
    let s = if v.abs() >= 100.0 {
        format!("{v:.0}")
    } else if v.abs() >= 10.0 {
        format!("{v:.1}")
    } else if v.abs() >= 1.0 {
        format!("{v:.2}")
    } else {
        format!("{v:.3}")
    };
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

// ---------------------------------------------------------------------------
// Materials
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Process {
    /// Filament printers.
    Fdm,
    /// Resin printers (SLA, DLP, LCD).
    Resin,
    /// Powder bed (laser sintering and Multi Jet Fusion).
    Sls,
}

/// How long or how often a load acts. Plastic takes much less of one that
/// stays or comes again than of one that is tried once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lasting {
    /// Once or now and then, for minutes.
    #[default]
    Short,
    /// For weeks and longer: the plastic creeps.
    Long,
    /// Again and again, up to millions of times: small cracks grow.
    Often,
}

impl Lasting {
    pub const ALL: [Lasting; 3] = [Lasting::Short, Lasting::Long, Lasting::Often];

    /// The share of its short-time strength that is counted. Rough: for
    /// `Often`, printed PLA was found to last 2 million pulls at about 10 %
    /// of its strength (Ezeh and Susmel 2018), ASA, PC, PC-ABS and nylon 12
    /// at 7 to 25 %. For `Long` half is the usual rule of thumb; no
    /// measurement of printed parts stands behind it.
    pub fn share(self) -> f64 {
        match self {
            Lasting::Short => 1.0,
            Lasting::Long => 0.5,
            Lasting::Often => 0.1,
        }
    }
}

/// How a material stands the warmth it gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warmth {
    Fine,
    /// Less than `HEAT_MARGIN` below the heat at which it bends under load.
    Near,
    Soft,
    /// The heat it stands is not known.
    Unknown,
}

/// Under steady load plastic gives way slowly some degrees before its limit.
pub const HEAT_MARGIN: f64 = 15.0;

/// Which tensile strength a datasheet value is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StrengthKind {
    /// Stress at which the part starts to deform permanently.
    Yield,
    /// Highest stress before it breaks.
    Ultimate,
}

/// The bed temperatures of two filaments that do not go together on one
/// plate: no temperature suits both, of the bed or of the nozzle that is
/// changed in between. None when they do, or when nothing is known.
pub fn too_different(a: &Material, b: &Material) -> Option<[[f64; 2]; 2]> {
    let apart = |x: [f64; 2], y: [f64; 2]| (y[0] - x[1]).max(x[0] - y[1]);
    let (bed, nozzle) = ((a.bed_c?, b.bed_c?), (a.nozzle_c?, b.nozzle_c?));
    (apart(bed.0, bed.1) >= 5.0 || apart(nozzle.0, nozzle.1) >= 20.0).then_some([bed.0, bed.1])
}

/// One printing material. Values are typical datasheet figures; real printed
/// parts differ with printer, settings and moisture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    pub id: String,
    pub name: String,
    pub process: Process,
    pub density_g_cm3: f64,
    /// In the layer plane.
    pub tensile_strength_mpa: f64,
    pub tensile_strength_kind: StrengthKind,
    pub tensile_modulus_mpa: f64,
    pub elongation_percent: f64,
    #[serde(default)]
    pub flexural_strength_mpa: Option<f64>,
    #[serde(default)]
    pub flexural_modulus_mpa: Option<f64>,
    /// Strength across layers relative to strength in the layer plane.
    pub layer_adhesion_factor: f64,
    /// At 0.45 MPa where the datasheet gives it; see `notes`.
    #[serde(default)]
    pub heat_deflection_c: Option<f64>,
    #[serde(default)]
    pub glass_transition_c: Option<f64>,
    /// Lowest and highest usual nozzle temperature (filament only).
    #[serde(default)]
    pub nozzle_c: Option<[f64; 2]>,
    #[serde(default)]
    pub bed_c: Option<[f64; 2]>,
    #[serde(default)]
    pub needs_enclosure: bool,
    /// Wears out brass nozzles; needs a hardened one.
    #[serde(default)]
    pub abrasive: bool,
    /// Absorbs moisture from the air and must be kept dry.
    #[serde(default)]
    pub hygroscopic: bool,
    #[serde(default)]
    pub uv_resistant: bool,
    #[serde(default)]
    pub flexible: bool,
    /// How much a print of it gets smaller while cooling, percent.
    #[serde(default)]
    pub shrinkage_percent: Option<f64>,
    /// Room a gap needs beyond what PLA needs, mm per side: it oozes,
    /// strings or swells into the gap.
    #[serde(default)]
    pub gap_extra_mm: Option<f64>,
    /// 1 (cheapest) to 5.
    pub relative_cost: u8,
    #[serde(default)]
    pub typical_price_per_kg_usd: Option<f64>,
    #[serde(default)]
    pub good_for: Vec<String>,
    #[serde(default)]
    pub avoid_for: Vec<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub notes: String,
    /// Friction of two prints of it on each other, where it was measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub friction: Option<f64>,
    /// Some of these numbers come from the user's own test prints.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
}

/// What the user's own test prints say about a material (see `trials`).
/// The first three are how many times the shipped value was found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Measured {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stiffness: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength: Option<f64>,
    /// Strength of what is pulled apart between the layers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layers: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub friction: Option<f64>,
}

impl Measured {
    pub fn is_empty(&self) -> bool {
        *self == Measured::default()
    }

    /// Without what cannot be: a settings file may have been edited by hand.
    fn sound(self) -> Measured {
        let times = |v: Option<f64>| v.filter(|v| v.is_finite() && (0.05..=20.0).contains(v));
        Measured { stiffness: times(self.stiffness), strength: times(self.strength), layers: times(self.layers), friction: self.friction.filter(|v| (0.0..=1.5).contains(v)) }
    }

    /// The material as it was measured.
    pub fn apply(self, m: &Material) -> Material {
        let (own, mut m) = (self.sound(), m.clone());
        if own.is_empty() {
            return m;
        }
        if let Some(t) = own.stiffness {
            m.tensile_modulus_mpa *= t;
            m.flexural_modulus_mpa = m.flexural_modulus_mpa.map(|v| v * t);
        }
        let strength = own.strength.unwrap_or(1.0);
        m.tensile_strength_mpa *= strength;
        m.flexural_strength_mpa = m.flexural_strength_mpa.map(|v| v * strength);
        // Kept as a share of the strength along the layers.
        if let Some(t) = own.layers {
            m.layer_adhesion_factor = (m.layer_adhesion_factor * t / strength).clamp(0.01, 1.0);
        }
        m.friction = own.friction.or(m.friction);
        m.measured = true;
        m
    }
}

impl Material {
    /// The same with the strength that counts for a load of this kind.
    pub fn under(&self, lasting: Lasting) -> Material {
        Material { tensile_strength_mpa: self.tensile_strength_mpa * lasting.share(), ..self.clone() }
    }

    /// Whether it still keeps its shape at so many degrees.
    pub fn warmth(&self, c: f64) -> Warmth {
        match self.heat_deflection_c {
            None => Warmth::Unknown,
            Some(limit) if c > limit => Warmth::Soft,
            Some(limit) if c > limit - HEAT_MARGIN => Warmth::Near,
            Some(_) => Warmth::Fine,
        }
    }

    /// Price used for cost estimates: the listed price, or a rough figure
    /// for the cost class when none is listed.
    pub fn price_per_kg_usd(&self) -> f64 {
        self.typical_price_per_kg_usd.unwrap_or(match self.relative_cost {
            0 | 1 => 22.0,
            2 => 35.0,
            3 => 50.0,
            4 => 100.0,
            _ => 300.0,
        })
    }

    /// Check that the numbers can be used in a calculation.
    pub fn validate(&self) -> std::result::Result<(), String> {
        let what = if self.id.trim().is_empty() { "a material" } else { self.id.as_str() };
        let fail = |msg: &str| Err(format!("{what}: {msg}"));
        let ok = |v: f64| v.is_finite() && v > 0.0;
        if self.id.trim().is_empty() {
            return fail("the id is missing");
        }
        if self.name.trim().is_empty() {
            return fail("the name is missing");
        }
        if !ok(self.density_g_cm3) || self.density_g_cm3 > 25.0 {
            return fail("the density must be a positive number in g/cm³");
        }
        if !ok(self.tensile_strength_mpa) {
            return fail("the tensile strength must be greater than 0");
        }
        if !ok(self.tensile_modulus_mpa) {
            return fail("the tensile modulus must be greater than 0");
        }
        if !self.elongation_percent.is_finite() || self.elongation_percent < 0.0 {
            return fail("the elongation must not be negative");
        }
        if !ok(self.layer_adhesion_factor) || self.layer_adhesion_factor > 1.0 {
            return fail("the layer adhesion factor must be above 0 and at most 1");
        }
        if !(1..=5).contains(&self.relative_cost) {
            return fail("the relative cost must be between 1 and 5");
        }
        for v in [self.flexural_strength_mpa, self.flexural_modulus_mpa, self.typical_price_per_kg_usd]
            .into_iter()
            .flatten()
        {
            if !ok(v) {
                return fail("optional strength, modulus and price values must be greater than 0");
            }
        }
        if self.shrinkage_percent.is_some_and(|v| !(0.0..=10.0).contains(&v)) {
            return fail("the shrinkage must be 0 to 10 percent");
        }
        if self.gap_extra_mm.is_some_and(|v| !(-0.2..=1.0).contains(&v)) {
            return fail("the extra gap must be -0.2 to 1 mm");
        }
        Ok(())
    }
}

/// Read a materials file: a plain list, `{ "materials": [...] }` or a
/// single material. Entries are read one by one so that a mistake in one
/// does not lose the others; each mistake becomes a sentence.
fn parse_materials(text: &str) -> std::result::Result<(Vec<Material>, Vec<String>), String> {
    use serde_json::Value;
    let root: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let entries = match root {
        Value::Array(list) => list,
        Value::Object(mut map) => match map.remove("materials") {
            Some(Value::Array(list)) => list,
            Some(_) => return Err("\"materials\" must be a list".into()),
            None => vec![Value::Object(map)],
        },
        _ => return Err("expected a list of materials".into()),
    };
    let (mut good, mut problems) = (Vec::new(), Vec::new());
    for (i, entry) in entries.into_iter().enumerate() {
        let label = entry
            .get("id")
            .and_then(Value::as_str)
            .map_or_else(|| format!("entry {}", i + 1), str::to_string);
        match serde_json::from_value::<Material>(entry) {
            Ok(m) => match m.validate() {
                Ok(()) => good.push(m),
                Err(why) => problems.push(why),
            },
            Err(e) => problems.push(format!("{label}: {e}")),
        }
    }
    Ok((good, problems))
}

/// The materials with the user's own measured values, when there are any.
static OWN: RwLock<Option<&'static [Material]>> = RwLock::new(None);

/// The materials every calculation uses: those shipped with the application,
/// with what the user measured in place of the usual values.
pub fn library() -> &'static [Material] {
    OWN.read().ok().and_then(|own| *own).unwrap_or_else(shipped)
}

/// From now on, use these measured values. Materials that are not known are
/// left out.
pub fn set_measured(own: &BTreeMap<String, Measured>) {
    let any = shipped().iter().any(|m| own.get(&m.id).is_some_and(|x| !x.sound().is_empty()));
    let new: Option<Vec<Material>> = any.then(|| shipped().iter().map(|m| own.get(&m.id).map_or_else(|| m.clone(), |x| x.apply(m))).collect());
    let Ok(mut now) = OWN.write() else { return };
    if new.as_deref() != *now {
        // Lent out for good, since anyone may hold one. It is small, and
        // changes only when somebody measured something.
        *now = new.map(|list| &*Vec::leak(list));
    }
}

/// The materials as they were shipped.
pub fn shipped() -> &'static [Material] {
    static LIB: OnceLock<Vec<Material>> = OnceLock::new();
    LIB.get_or_init(|| {
        parse_materials(include_str!("../data/materials.json")).map(|(good, _)| good).unwrap_or_default()
    })
}

/// A built-in material by id.
pub fn find(id: &str) -> Option<&'static Material> {
    library().iter().find(|m| m.id == id)
}

/// What a material is called, for files: one that is not known by its id.
pub fn name_of(id: Option<&String>) -> Option<String> {
    id.map(|id| find(id).map_or_else(|| id.clone(), |m| m.name.clone()))
}

/// Like [`find`], with a sentence to show when the id is unknown.
pub fn require(id: &str) -> Result<&'static Material> {
    find(id).ok_or_else(|| bad(format!("there is no material with the id \"{id}\"")))
}

/// Read every `.json` file in a folder of the user's own materials.
///
/// Returns the materials that could be used and one sentence for each file
/// or entry that could not. A folder that does not exist is simply empty.
pub fn load_folder(path: impl AsRef<Path>) -> (Vec<Material>, Vec<String>) {
    let path = path.as_ref();
    let mut found: Vec<Material> = Vec::new();
    let mut problems = Vec::new();
    if !path.exists() {
        return (found, problems);
    }
    let entries = match std::fs::read_dir(path) {
        Ok(e) => e,
        Err(e) => {
            problems.push(format!("The materials folder {} could not be read: {e}.", path.display()));
            return (found, problems);
        }
    };
    let mut files: Vec<_> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();
    for file in files {
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) => {
                problems.push(format!("{name} could not be read: {e}."));
                continue;
            }
        };
        let (list, skipped) = match parse_materials(&text) {
            Ok(r) => r,
            Err(e) => {
                problems.push(format!("{name} is not a valid materials file: {e}."));
                continue;
            }
        };
        problems.extend(skipped.into_iter().map(|why| format!("{name}: skipped {why}.")));
        for m in list {
            if found.iter().any(|o| o.id == m.id) {
                problems.push(format!("{name}: skipped a second material with the id \"{}\".", m.id));
            } else {
                found.push(m);
            }
        }
    }
    (found, problems)
}

// ---------------------------------------------------------------------------
// Print settings, mass and cost
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }

    pub fn name(self) -> &'static str {
        ["X", "Y", "Z"][self.index()]
    }

    /// The two axes spanning a plane cut perpendicular to this one, in the
    /// order used for section coordinates (u, v): X gives (Y, Z), Y gives
    /// (Z, X) and Z gives (X, Y).
    pub fn plane_axes(self) -> (Axis, Axis) {
        match self {
            Self::X => (Self::Y, Self::Z),
            Self::Y => (Self::Z, Self::X),
            Self::Z => (Self::X, Self::Y),
        }
    }
}

/// How the part is printed, as far as strength and weight are concerned.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PrintSettings {
    /// Thickness of the solid outer shell (perimeters, top and bottom).
    pub walls_mm: f64,
    /// 0 to 100.
    pub infill_percent: f64,
    /// The part axis along which layers stack. Z when the part is printed
    /// as it sits.
    pub layer_direction: Axis,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self { walls_mm: 1.2, infill_percent: 20.0, layer_direction: Axis::Z }
    }
}

impl PrintSettings {
    /// Printed completely solid.
    pub fn solid() -> Self {
        Self { infill_percent: 100.0, ..Self::default() }
    }

    fn check(&self) -> Result<()> {
        if !self.walls_mm.is_finite() || self.walls_mm <= 0.0 {
            return Err(bad("shell thickness must be greater than 0"));
        }
        if !self.infill_percent.is_finite() || !(0.0..=100.0).contains(&self.infill_percent) {
            return Err(bad("infill must be between 0 and 100 percent"));
        }
        Ok(())
    }
}

/// Share of solid material that sparse infill is worth structurally.
///
/// Infill at density `f` (0 to 1) has `f` of the material, but its thin
/// walls buckle and bend before the material is fully used, so it carries
/// less than its share. The efficiency is taken to rise in a straight line
/// from one half for very sparse infill to one at 100 %, which gives
/// `f × (0.5 + 0.5 f)`: 20 % infill counts as 12 % of solid, 50 % as 37.5 %.
pub fn infill_factor(infill_percent: f64) -> f64 {
    let f = if infill_percent.is_finite() { (infill_percent / 100.0).clamp(0.0, 1.0) } else { 0.0 };
    f * (0.5 + 0.5 * f)
}

/// Estimated weight of a print.
///
/// The shell volume is the surface area times the shell thickness (capped at
/// the whole volume, which also covers thin parts that are all shell); the
/// rest is filled at the infill percentage. Supports, brims and purge waste
/// are not included.
pub fn mass_grams(
    solid_volume_mm3: f64,
    surface_area_mm2: f64,
    material: &Material,
    settings: &PrintSettings,
) -> Result<f64> {
    settings.check()?;
    let fine = |v: f64| v.is_finite() && v >= 0.0;
    if !fine(solid_volume_mm3) || !fine(surface_area_mm2) {
        return Err(bad("volume and surface area must not be negative"));
    }
    let shell = (surface_area_mm2 * settings.walls_mm).min(solid_volume_mm3);
    let printed = shell + (solid_volume_mm3 - shell) * settings.infill_percent / 100.0;
    Ok(printed * material.density_g_cm3 / 1000.0)
}

/// Material cost of a print of the given weight, in US dollars.
pub fn print_cost_usd(mass_g: f64, material: &Material) -> f64 {
    mass_g.max(0.0) / 1000.0 * material.price_per_kg_usd()
}

// ---------------------------------------------------------------------------
// Cross-sections
// ---------------------------------------------------------------------------

/// A flat cut through a part.
///
/// Positions in the cut use the coordinates (u, v) given by
/// [`Axis::plane_axes`] of the cutting axis, in part space. For a cut
/// perpendicular to X, u is Y and v is Z.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// The axis the cutting plane is perpendicular to.
    pub axis: Axis,
    /// Where along that axis the cut was made.
    pub at: f64,
    /// Material area, holes taken out.
    pub area: f64,
    /// Centre of area, as (u, v).
    pub centroid: [f64; 2],
    /// Second moment of area about the line through the centroid parallel
    /// to u (the integral of v²). Resists bending by a load along v.
    pub ixx: f64,
    /// Second moment about the line through the centroid parallel to v (the
    /// integral of u²). Resists bending by a load along u.
    pub iyy: f64,
    /// Product of area about the centroid; zero for a symmetric section.
    pub ixy: f64,
    /// Smallest and largest (u, v) of the outline.
    pub extents: [[f64; 2]; 2],
    /// The outline: outer loops counter-clockwise, holes clockwise.
    pub outline: Vec<Vec<[f64; 2]>>,
}

/// Area integrals of a set of loops about some origin. They add and
/// subtract, which is what lets a shell be "everything minus the core".
#[derive(Clone, Copy, Debug, Default)]
struct Props {
    a: f64,
    su: f64,
    sv: f64,
    juu: f64,
    jvv: f64,
    juv: f64,
}

impl Props {
    /// Green's theorem over each loop; clockwise holes come out negative.
    fn of(loops: &[Vec<[f64; 2]>], origin: [f64; 2]) -> Props {
        let mut p = Props::default();
        for l in loops {
            for i in 0..l.len() {
                let (a, b) = (l[i], l[(i + 1) % l.len()]);
                let (x0, y0) = (a[0] - origin[0], a[1] - origin[1]);
                let (x1, y1) = (b[0] - origin[0], b[1] - origin[1]);
                let c = x0 * y1 - x1 * y0;
                p.a += c / 2.0;
                p.su += (x0 + x1) * c / 6.0;
                p.sv += (y0 + y1) * c / 6.0;
                p.juu += (x0 * x0 + x0 * x1 + x1 * x1) * c / 12.0;
                p.jvv += (y0 * y0 + y0 * y1 + y1 * y1) * c / 12.0;
                p.juv += (x0 * y1 + 2.0 * x0 * y0 + 2.0 * x1 * y1 + x1 * y0) * c / 24.0;
            }
        }
        p
    }

    fn minus(self, o: Props, share: f64) -> Props {
        Props {
            a: self.a - share * o.a,
            su: self.su - share * o.su,
            sv: self.sv - share * o.sv,
            juu: self.juu - share * o.juu,
            jvv: self.jvv - share * o.jvv,
            juv: self.juv - share * o.juv,
        }
    }
}

fn section_from(loops: Vec<Vec<[f64; 2]>>, axis: Axis, at: f64) -> Option<Section> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in loops.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    // Integrate about the middle of the outline to keep the numbers small.
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let p = Props::of(&loops, mid);
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    if !p.a.is_finite() || p.a <= 1e-12 * span * span || p.a <= 0.0 {
        return None;
    }
    let (cu, cv) = (p.su / p.a, p.sv / p.a);
    Some(Section {
        axis,
        at,
        area: p.a,
        centroid: [mid[0] + cu, mid[1] + cv],
        ixx: p.jvv - p.a * cv * cv,
        iyy: p.juu - p.a * cu * cu,
        ixy: p.juv - p.a * cu * cv,
        extents: [lo, hi],
        outline: loops,
    })
}

/// A part turned so that the cutting axis points up, ready to be sliced
/// many times.
struct Slicer {
    turned: Manifold,
    axis: Axis,
    lo: f64,
    hi: f64,
}

impl Slicer {
    fn new(solid: &Solid, axis: Axis) -> Slicer {
        let (lo, hi) = solid.bounds();
        let (u, v) = axis.plane_axes();
        let turned = if axis == Axis::Z {
            solid.0.clone()
        } else {
            // Send u to x, v to y and the cutting axis to z: a pure rotation.
            let mut cols = [DVec4::ZERO, DVec4::ZERO, DVec4::ZERO, DVec4::W];
            cols[u.index()] = DVec4::X;
            cols[v.index()] = DVec4::Y;
            cols[axis.index()] = DVec4::Z;
            solid.transformed(&DMat4::from_cols(cols[0], cols[1], cols[2], cols[3])).0
        };
        Slicer { turned, axis, lo: lo.to_array()[axis.index()], hi: hi.to_array()[axis.index()] }
    }

    fn length(&self) -> f64 {
        self.hi - self.lo
    }

    /// `None` when the plane cuts no material.
    fn cut(&self, at: f64) -> Option<Section> {
        if !at.is_finite() || at < self.lo || at > self.hi {
            return None;
        }
        let loops = self
            .turned
            .slice(at)
            .to_polygons()
            .into_iter()
            .filter(|l| l.len() >= 3)
            .map(|l| l.into_iter().map(|p| [p.x, p.y]).collect())
            .collect();
        section_from(loops, self.axis, at)
    }
}

/// Cut the part with a plane perpendicular to `axis` at coordinate `at` and
/// measure the cut: area, centroid and second moments, holes included.
pub fn section_properties(solid: &Solid, axis: Axis, at: f64) -> Result<Section> {
    guarded(|| {
        let s = Slicer::new(solid, axis);
        s.cut(at).ok_or_else(|| {
            bad(format!(
                "the cutting plane at {n} = {} mm misses the part, which runs from {} to {} mm along {n}",
                num(at),
                num(s.lo),
                num(s.hi),
                n = axis.name()
            ))
        })
    })
}

/// The cut with the least material among `samples` evenly spaced planes
/// perpendicular to `axis`.
pub fn weakest_section(solid: &Solid, axis: Axis, samples: usize) -> Result<Section> {
    if samples == 0 {
        return Err(bad("at least one sample is needed to look for the weakest section"));
    }
    guarded(|| {
        let s = Slicer::new(solid, axis);
        let step = s.length() / samples as f64;
        (0..samples)
            .filter_map(|i| s.cut(s.lo + (i as f64 + 0.5) * step))
            .min_by(|a, b| a.area.total_cmp(&b.area))
            .ok_or_else(|| bad(format!("no plane perpendicular to {} cuts the part", axis.name())))
    })
}

/// A section as it behaves once printed with shells and sparse infill.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EffectiveSection {
    /// Area that counts as solid material.
    pub area: f64,
    /// Centre of the effective area, as (u, v).
    pub centroid: [f64; 2],
    /// Effective second moments about the effective centroid; see
    /// [`Section`] for which is which.
    pub ixx: f64,
    pub iyy: f64,
    pub ixy: f64,
    /// Area within the shell thickness of any surface, printed solid.
    pub shell_area: f64,
    /// Area inside the shells, printed as infill.
    pub core_area: f64,
    /// What the infill counts for relative to solid; see [`infill_factor`].
    pub infill_factor: f64,
    /// Distance from the effective centroid to the farthest edge along u
    /// and along v, where bending stress is highest.
    pub edge_distance: [f64; 2],
}

impl EffectiveSection {
    /// Smallest second moment in any direction (what buckling looks for).
    pub fn min_second_moment(&self) -> f64 {
        let mean = (self.ixx + self.iyy) / 2.0;
        let half = (self.ixx - self.iyy) / 2.0;
        mean - (half * half + self.ixy * self.ixy).sqrt()
    }
}

/// Area integrals, about the section's centroid, of the region left when
/// the outline is moved inwards by `wall`: the part printed as infill.
fn core_props(section: &Section, wall: f64) -> Props {
    let loops = section
        .outline
        .iter()
        .map(|l| l.iter().map(|p| Vec2::new(p[0], p[1])).collect())
        .collect();
    // Mitred corners keep the inner outline of a box a box.
    let inner = CrossSection::new(loops).offset_with_params(-wall, 2, 2.0, 0);
    let loops: Vec<Vec<[f64; 2]>> = inner
        .to_polygons()
        .into_iter()
        .map(|l| l.into_iter().map(|p| [p.x, p.y]).collect())
        .collect();
    let mut p = Props::of(&loops, section.centroid);
    if !p.a.is_finite() || p.a <= 0.0 {
        return Props::default();
    }
    // Rounding in the offset must never make the core larger than the cut.
    if p.a > section.area {
        p = Props { a: section.area, su: 0.0, sv: 0.0, juu: section.iyy, jvv: section.ixx, juv: section.ixy };
    }
    p
}

/// Combine a section with its core. `scale` enlarges the whole section
/// while the shell keeps its thickness; the core must then have been
/// computed for a wall of `wall / scale`.
fn combine(section: &Section, core: &Props, factor: f64, scale: f64) -> EffectiveSection {
    let whole =
        Props { a: section.area, su: 0.0, sv: 0.0, juu: section.iyy, jvv: section.ixx, juv: section.ixy };
    let e = whole.minus(*core, 1.0 - factor);
    let (cu, cv) = (e.su / e.a, e.sv / e.a);
    let centre = [section.centroid[0] + cu, section.centroid[1] + cv];
    let far = |k: usize| (section.extents[1][k] - centre[k]).max(centre[k] - section.extents[0][k]);
    let (s2, s4) = (scale * scale, scale.powi(4));
    EffectiveSection {
        area: e.a * s2,
        centroid: centre,
        ixx: (e.jvv - e.a * cv * cv) * s4,
        iyy: (e.juu - e.a * cu * cu) * s4,
        ixy: (e.juv - e.a * cu * cv) * s4,
        shell_area: (section.area - core.a) * s2,
        core_area: core.a * s2,
        infill_factor: factor,
        edge_distance: [far(0) * scale, far(1) * scale],
    }
}

/// How a section behaves when printed with the given shells and infill.
///
/// The model is deliberately simple. Everything within the shell thickness
/// of the outline (outer faces and the walls of holes alike) is printed
/// solid and carries load fully. What is left inside is infill and counts
/// for [`infill_factor`] of solid material, both in area and in second
/// moment of area. The stresses reported are those in the solid shell.
pub fn effective_section(section: &Section, settings: &PrintSettings) -> Result<EffectiveSection> {
    settings.check()?;
    guarded(|| {
        let core = core_props(section, settings.walls_mm);
        Ok(combine(section, &core, infill_factor(settings.infill_percent), 1.0))
    })
}

// ---------------------------------------------------------------------------
// Load cases and the estimate
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FixedEnd {
    /// The end with the smallest coordinate along the beam is clamped.
    Min,
    Max,
}

/// A simple way of loading a part. Forces are in newtons (about 9.8 N per
/// kilogram of weight) and must not be negative.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum LoadCase {
    /// Pulled apart along `axis`.
    Tension { force_n: f64, axis: Axis },
    /// Pressed together along `axis`; includes a buckling check.
    Compression { force_n: f64, axis: Axis },
    /// A beam running along `along`, clamped at one end, with the force
    /// pushing on the other end in the direction `load_dir`.
    Cantilever { force_n: f64, along: Axis, load_dir: Axis, fixed_end: FixedEnd },
    /// A beam running along `along`, resting on both ends, with the force
    /// in the middle in the direction `load_dir`.
    SimplySupported { force_n: f64, along: Axis, load_dir: Axis },
}

impl LoadCase {
    pub fn force_n(&self) -> f64 {
        match *self {
            Self::Tension { force_n, .. }
            | Self::Compression { force_n, .. }
            | Self::Cantilever { force_n, .. }
            | Self::SimplySupported { force_n, .. } => force_n,
        }
    }

    /// The axis the part is cut across: the pull or push direction, or the
    /// length of the beam. The stress acts along this axis.
    pub fn axis(&self) -> Axis {
        match *self {
            Self::Tension { axis, .. } | Self::Compression { axis, .. } => axis,
            Self::Cantilever { along, .. } | Self::SimplySupported { along, .. } => along,
        }
    }

    fn load_dir(&self) -> Option<Axis> {
        match *self {
            Self::Cantilever { load_dir, .. } | Self::SimplySupported { load_dir, .. } => Some(load_dir),
            _ => None,
        }
    }

    /// Whether the stress tries to pull layers apart for this layer
    /// direction. Pressing layers together does not.
    pub fn pulls_layers_apart(&self, layer_direction: Axis) -> bool {
        !matches!(self, Self::Compression { .. }) && self.axis() == layer_direction
    }

    fn check(&self) -> Result<()> {
        let f = self.force_n();
        if !f.is_finite() || f < 0.0 {
            return Err(bad("the force must be 0 or more newtons"));
        }
        if self.load_dir() == Some(self.axis()) {
            return Err(bad("the load direction must differ from the direction the beam runs in"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    /// Meets the target safety factor.
    Ok,
    /// Holds on paper, but with less margin than asked for.
    Marginal,
    /// The estimated stress or buckling load is beyond what the material takes.
    Fails,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SuggestionKind {
    RaiseInfill { infill_percent: f64 },
    ThickenShells { walls_mm: f64 },
    /// Make the part thicker: both directions across the load axis grow to
    /// this percentage of their present size, the length stays.
    ScaleSection { percent: f64 },
    /// Turn the part on the print bed so layers stack along this part axis.
    Reorient { layer_direction: Axis },
    SwitchMaterial { material_id: String },
}

/// One computed way to reach the target safety factor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub kind: SuggestionKind,
    /// A sentence for the user.
    pub text: String,
    /// Safety factor the same estimate gives with this change applied.
    pub predicted_safety_factor: f64,
    /// Change in print weight; negative when the part gets lighter.
    pub extra_mass_g: f64,
    /// Change in material cost.
    pub extra_cost_usd: f64,
}

/// The result of [`analyse`]. An estimate, with its assumptions attached.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrengthReport {
    /// Highest estimated stress in the solid material, MPa.
    pub max_stress_mpa: f64,
    /// The axis the part was cut across and the coordinate of the section
    /// where that stress occurs.
    pub axis: Axis,
    pub at: f64,
    /// The section at that place as cut from the part.
    pub section: Section,
    /// Material strength, reduced by the layer adhesion factor when the
    /// stress pulls layers apart.
    pub allowable_stress_mpa: f64,
    pub across_layers: bool,
    /// Allowable stress over maximum stress, or buckling load over force if
    /// that is lower. Infinite when there is no load.
    pub safety_factor: f64,
    pub target_safety_factor: f64,
    /// Movement of the loaded point (stretch, shortening, tip or mid-span
    /// deflection).
    pub deflection_mm: f64,
    /// Force at which a compressed part bows out sideways.
    pub buckling_load_n: Option<f64>,
    pub mass_g: f64,
    pub cost_usd: f64,
    pub verdict: Verdict,
    /// What the numbers rest on and what was left out, in plain sentences.
    pub assumptions: Vec<String>,
    /// Ways to reach the target, cheapest first. Empty when the verdict is Ok.
    pub suggestions: Vec<Suggestion>,
}

struct Station {
    section: Section,
    /// Length of part this station stands for when adding up deflection;
    /// zero for the extra stations that are only checked for stress.
    weight: f64,
}

/// What the formulas give for one choice of shells, infill and scale. The
/// material enters afterwards: stress does not depend on it, and deflection
/// and buckling only through the modulus.
#[derive(Clone, Copy)]
struct Outcome {
    max_stress: f64,
    /// Index of the station with that stress.
    station: usize,
    /// Deflection times modulus.
    flexibility: f64,
    /// Smallest second moment along the part (buckling).
    i_min: f64,
    /// Effective area and infill share at the critical station.
    area: f64,
    core_area: f64,
}

struct Study {
    load: LoadCase,
    lo: f64,
    hi: f64,
    stations: Vec<Station>,
    /// Infill regions already worked out, by shell thickness.
    cores: Vec<(f64, Vec<Props>)>,
}

impl Study {
    fn new(solid: &Solid, load: LoadCase) -> Result<Study> {
        let axis = load.axis();
        let s = Slicer::new(solid, axis);
        let len = s.length();
        if !len.is_finite() || len <= 0.0 {
            return Err(bad(format!("the part has no length along {}", axis.name())));
        }
        let step = len / STATIONS as f64;
        let mut stations = Vec::with_capacity(STATIONS + 3);
        for i in 0..STATIONS {
            let at = s.lo + (i as f64 + 0.5) * step;
            let section = s.cut(at).ok_or_else(|| {
                bad(format!(
                    "the part is not in one piece along {n}: nothing is cut at {n} = {} mm",
                    num(at),
                    n = axis.name()
                ))
            })?;
            stations.push(Station { section, weight: step });
        }
        // The ends and the middle are where bending peaks, so look there
        // too. A cut exactly on an end face is unreliable; step just inside.
        for at in [s.lo + len * 1e-4, s.lo + len / 2.0, s.hi - len * 1e-4] {
            if let Some(section) = s.cut(at) {
                stations.push(Station { section, weight: 0.0 });
            }
        }
        Ok(Study { load, lo: s.lo, hi: s.hi, stations, cores: Vec::new() })
    }

    fn length(&self) -> f64 {
        self.hi - self.lo
    }

    fn cores(&mut self, wall: f64) -> usize {
        if let Some(i) = self.cores.iter().position(|(w, _)| *w == wall) {
            return i;
        }
        let list = self.stations.iter().map(|s| core_props(&s.section, wall)).collect();
        self.cores.push((wall, list));
        self.cores.len() - 1
    }

    /// Run the formulas for shells of `wall`, infill of `infill` percent and
    /// the cross-section enlarged by `scale`.
    fn outcome(&mut self, wall: f64, infill: f64, scale: f64) -> Outcome {
        let ci = self.cores(wall / scale);
        let cores = &self.cores[ci].1;
        let factor = infill_factor(infill);
        let force = self.load.force_n();
        let (u_axis, _) = self.load.axis().plane_axes();
        let mut out = Outcome {
            max_stress: -1.0,
            station: 0,
            flexibility: 0.0,
            i_min: f64::MAX,
            area: 0.0,
            core_area: 0.0,
        };
        for (i, (st, core)) in self.stations.iter().zip(cores).enumerate() {
            let e = combine(&st.section, core, factor, scale);
            let x = st.section.at;
            // Second moment and edge distance for the direction of the load.
            let bending = |dir: Axis| {
                if dir == u_axis { (e.iyy, e.edge_distance[0]) } else { (e.ixx, e.edge_distance[1]) }
            };
            let (stress, flex) = match self.load {
                LoadCase::Tension { .. } | LoadCase::Compression { .. } => {
                    (force / e.area, force / e.area)
                }
                LoadCase::Cantilever { load_dir, fixed_end, .. } => {
                    let tip = if fixed_end == FixedEnd::Min { self.hi } else { self.lo };
                    let arm = (tip - x).abs();
                    let (i2, c) = bending(load_dir);
                    (force * arm * c / i2, force * arm * arm / i2)
                }
                LoadCase::SimplySupported { load_dir, .. } => {
                    let d = (x - self.lo).min(self.hi - x).max(0.0);
                    let (i2, c) = bending(load_dir);
                    (force * d / 2.0 * c / i2, force * d * d / 4.0 / i2)
                }
            };
            out.flexibility += flex * st.weight;
            out.i_min = out.i_min.min(e.min_second_moment());
            if stress > out.max_stress {
                out.max_stress = stress;
                out.station = i;
                out.area = e.area;
                out.core_area = e.core_area;
            }
        }
        out.max_stress = out.max_stress.max(0.0);
        out
    }

    fn buckling_load(&self, out: &Outcome, material: &Material) -> Option<f64> {
        matches!(self.load, LoadCase::Compression { .. }).then(|| {
            let l = BUCKLING_K * self.length();
            std::f64::consts::PI.powi(2) * material.tensile_modulus_mpa * out.i_min / (l * l)
        })
    }

    fn safety_factor(&self, out: &Outcome, material: &Material, across_layers: bool) -> f64 {
        let force = self.load.force_n();
        if force <= 0.0 || out.max_stress <= 0.0 {
            return f64::INFINITY;
        }
        let allowable = allowable_stress(material, across_layers);
        let mut sf = allowable / out.max_stress;
        if let Some(p) = self.buckling_load(out, material) {
            sf = sf.min(p / force);
        }
        sf
    }
}

fn allowable_stress(material: &Material, across_layers: bool) -> f64 {
    material.tensile_strength_mpa * if across_layers { material.layer_adhesion_factor } else { 1.0 }
}

/// Estimate whether a part printed in `material` with `settings` carries
/// `load`, and what to change if it does not.
///
/// `target_safety_factor` is how many times the load the part should be
/// able to take; `None` means [`DEFAULT_SAFETY_FACTOR`].
pub fn analyse(
    solid: &Solid,
    material: &Material,
    settings: &PrintSettings,
    load: &LoadCase,
    target_safety_factor: Option<f64>,
) -> Result<StrengthReport> {
    settings.check()?;
    load.check()?;
    material.validate().map_err(bad)?;
    let target = target_safety_factor.unwrap_or(DEFAULT_SAFETY_FACTOR);
    if !target.is_finite() || target < 1.0 {
        return Err(bad("the target safety factor must be 1 or more"));
    }
    guarded(|| {
        let mut study = Study::new(solid, *load)?;
        let (wall, infill) = (settings.walls_mm, settings.infill_percent);
        let across = load.pulls_layers_apart(settings.layer_direction);
        let out = study.outcome(wall, infill, 1.0);
        let sf = study.safety_factor(&out, material, across);
        let buckling = study.buckling_load(&out, material);
        let (volume, surface) = (solid.volume(), solid.surface_area());
        let mass = mass_grams(volume, surface, material, settings)?;
        let cost = print_cost_usd(mass, material);
        let verdict = if sf >= target {
            Verdict::Ok
        } else if sf >= 1.0 {
            Verdict::Marginal
        } else {
            Verdict::Fails
        };
        let section = study.stations[out.station].section.clone();
        let assumptions = assumptions(&study, &out, material, settings, across, buckling);

        let mut suggestions = Vec::new();
        if verdict != Verdict::Ok {
            let base = Base { material, settings, target, across, mass, cost, volume, surface };
            suggest(&mut study, &base, &mut suggestions)?;
            suggestions.sort_by(|a, b| {
                a.extra_cost_usd
                    .total_cmp(&b.extra_cost_usd)
                    .then(a.extra_mass_g.total_cmp(&b.extra_mass_g))
            });
        }

        Ok(StrengthReport {
            max_stress_mpa: out.max_stress,
            axis: load.axis(),
            at: section.at,
            section,
            allowable_stress_mpa: allowable_stress(material, across),
            across_layers: across,
            safety_factor: sf,
            target_safety_factor: target,
            deflection_mm: out.flexibility / material.tensile_modulus_mpa,
            buckling_load_n: buckling,
            mass_g: mass,
            cost_usd: cost,
            verdict,
            assumptions,
            suggestions,
        })
    })
}

fn assumptions(
    study: &Study,
    out: &Outcome,
    material: &Material,
    settings: &PrintSettings,
    across: bool,
    buckling: Option<f64>,
) -> Vec<String> {
    let load = &study.load;
    let n = load.axis().name();
    let section = &study.stations[out.station].section;
    let mut a = vec![
        "This is an estimate from classical hand formulas for bars and beams, not a finite-element analysis; use it to compare options, not to certify a part.".to_string(),
    ];
    a.push(match load {
        LoadCase::Tension { .. } => format!(
            "Tension along {n}: stress is the force divided by the effective area of the smallest section, and stretch is added up along the part."
        ),
        LoadCase::Compression { .. } => format!(
            "Compression along {n}: stress is the force divided by the effective area of the smallest section, and compressive strength is taken equal to tensile strength."
        ),
        LoadCase::Cantilever { load_dir, fixed_end, .. } => format!(
            "Cantilever along {n}, clamped rigidly at its {} end with the force at the very tip of the other end pushing along {}: stress is bending moment times edge distance over second moment of area (M·c/I), checked at {} sections, and tip deflection is added up from the curvature of each.",
            if *fixed_end == FixedEnd::Min { "lower" } else { "upper" },
            load_dir.name(),
            study.stations.len()
        ),
        LoadCase::SimplySupported { load_dir, .. } => format!(
            "Beam along {n} resting freely on both ends with the force in the middle pushing along {}: stress is bending moment times edge distance over second moment of area (M·c/I), checked at {} sections, and mid-span deflection is added up from the curvature of each.",
            load_dir.name(),
            study.stations.len()
        ),
    });
    a.push(format!(
        "The highest stress is at the section cut perpendicular to {n} at {n} = {} mm, which has {} mm² of material and counts as {} mm² once printed.",
        num(section.at),
        num(section.area),
        num(out.area)
    ));
    a.push(if out.core_area <= 1e-9 * section.area || settings.infill_percent >= 100.0 {
        "That section is printed solid, so no reduction for infill applies.".to_string()
    } else {
        format!(
            "Shells of {} mm are counted as solid; the {} % infill inside them is counted as {} % of solid material because sparse infill carries less than its share.",
            num(settings.walls_mm),
            num(settings.infill_percent),
            num(infill_factor(settings.infill_percent) * 100.0)
        )
    });
    let kind = match material.tensile_strength_kind {
        StrengthKind::Yield => "yield",
        StrengthKind::Ultimate => "ultimate (breaking)",
    };
    a.push(format!(
        "Strength is the tensile {kind} strength of {}, {} MPa, a typical datasheet value; real printed parts vary widely with printer, settings and moisture.",
        material.name,
        num(material.tensile_strength_mpa)
    ));
    let l = settings.layer_direction.name();
    a.push(if across && material.layer_adhesion_factor < 1.0 {
        format!(
            "Layers stack along {l}, so this stress pulls them apart and the strength is reduced to {} % of the in-plane value.",
            num(material.layer_adhesion_factor * 100.0)
        )
    } else if matches!(load, LoadCase::Compression { .. }) {
        "Compression presses the layers together, so no reduction for layer adhesion is applied.".to_string()
    } else if across {
        format!("Layers stack along {l}, across the stress, but this material is taken to be equally strong in every direction.")
    } else {
        format!("Layers stack along {l}, so the stress runs along the layers and the full in-plane strength is used.")
    });
    if let Some(p) = buckling {
        a.push(format!(
            "Buckling uses Euler's formula for a column fixed at one end and free at the other (effective length twice the {} mm height), giving {} N; a column held at both ends takes about four times as much.",
            num(study.length()),
            num(p)
        ));
    }
    if let Some(dir) = load.load_dir() {
        let (u, _) = load.axis().plane_axes();
        let depth = if dir == u {
            section.extents[1][0] - section.extents[0][0]
        } else {
            section.extents[1][1] - section.extents[0][1]
        };
        a.push(if study.length() < 5.0 * depth {
            format!(
                "The part is short for its depth ({} mm long, {} mm deep), where shear matters and beam formulas are less accurate; expect larger errors.",
                num(study.length()),
                num(depth)
            )
        } else {
            "Shear stress and shear deflection are ignored, which is reasonable for a slender beam.".to_string()
        });
        if section.ixy.abs() > 0.05 * section.ixx.min(section.iyy) {
            a.push("The section is not symmetric about the load direction, so the part will also bend sideways and may twist; that is not included.".to_string());
        }
    }
    a.push("The force is assumed to act steadily through the centre of the section, and separate islands in one cut are assumed to work together.".to_string());
    a.push("Stress concentrations at holes, notches and sharp corners, fatigue from repeated loading, creep under long-term load, impact and the loss of strength when warm are not included.".to_string());
    a.push("Stiffness uses the tensile modulus in every direction; a part loaded across its layers is usually somewhat more flexible.".to_string());
    if material.flexible {
        a.push(format!(
            "{} is rubber-like and stretches far beyond the range where these straight-line formulas hold, so treat the numbers as a rough guide only.",
            material.name
        ));
    }
    a
}

/// The present design, against which suggestions are measured.
struct Base<'a> {
    material: &'a Material,
    settings: &'a PrintSettings,
    target: f64,
    across: bool,
    mass: f64,
    cost: f64,
    volume: f64,
    surface: f64,
}

fn suggest(study: &mut Study, b: &Base, out: &mut Vec<Suggestion>) -> Result<()> {
    let (wall, infill) = (b.settings.walls_mm, b.settings.infill_percent);
    let sf_at = |study: &mut Study, wall: f64, infill: f64, scale: f64| {
        let o = study.outcome(wall, infill, scale);
        study.safety_factor(&o, b.material, b.across)
    };
    let priced = |settings: &PrintSettings, material: &Material, scale: f64| -> Result<(f64, f64)> {
        // A thicker part has more section (scale²) around the same length.
        let mass = mass_grams(b.volume * scale * scale, b.surface * scale, material, settings)?;
        Ok((mass - b.mass, print_cost_usd(mass, material) - b.cost))
    };

    // More infill: the smallest step of 5 % that reaches the target.
    if infill < 100.0 && sf_at(study, wall, 100.0, 1.0) >= b.target {
        let mut p = ((infill / 5.0).floor() + 1.0) * 5.0;
        while p < 100.0 && sf_at(study, wall, p, 1.0) < b.target {
            p += 5.0;
        }
        let p = p.min(100.0);
        let s = PrintSettings { infill_percent: p, ..*b.settings };
        let (dm, dc) = priced(&s, b.material, 1.0)?;
        out.push(Suggestion {
            kind: SuggestionKind::RaiseInfill { infill_percent: p },
            text: format!("Raise the infill from {} % to {} %.", num(infill), num(p)),
            predicted_safety_factor: sf_at(study, wall, p, 1.0),
            extra_mass_g: dm,
            extra_cost_usd: dc,
        });
    }

    // Thicker shells: the fewest extra extrusion widths that reach it.
    if infill < 100.0 {
        let thickest = study
            .stations
            .iter()
            .map(|s| {
                let e = s.section.extents;
                (e[1][0] - e[0][0]).min(e[1][1] - e[0][1]) / 2.0
            })
            .fold(0.0, f64::max);
        let most = (((thickest - wall) / WALL_STEP_MM).ceil() as i64).clamp(0, 60);
        let w_of = |n: i64| wall + n as f64 * WALL_STEP_MM;
        if most >= 1 && sf_at(study, w_of(most), infill, 1.0) >= b.target {
            let (mut lo, mut hi) = (0, most);
            while hi - lo > 1 {
                let mid = (lo + hi) / 2;
                if sf_at(study, w_of(mid), infill, 1.0) >= b.target { hi = mid } else { lo = mid }
            }
            // Keep the value tidy (1.2 + 0.4 must not print as 1.6000000001).
            let w = (w_of(hi) * 1000.0).round() / 1000.0;
            let s = PrintSettings { walls_mm: w, ..*b.settings };
            let (dm, dc) = priced(&s, b.material, 1.0)?;
            out.push(Suggestion {
                kind: SuggestionKind::ThickenShells { walls_mm: w },
                text: format!("Thicken the shells from {} mm to {} mm.", num(wall), num(w)),
                predicted_safety_factor: sf_at(study, w, infill, 1.0),
                extra_mass_g: dm,
                extra_cost_usd: dc,
            });
        }
    }

    // A thicker part: the smallest whole percentage that reaches it.
    if sf_at(study, wall, infill, MAX_SCALE) >= b.target {
        let (mut lo, mut hi) = (1.0, MAX_SCALE);
        while hi - lo > 0.005 {
            let mid = (lo + hi) / 2.0;
            if sf_at(study, wall, infill, mid) >= b.target { hi = mid } else { lo = mid }
        }
        let mut percent = (hi * 100.0).ceil();
        while percent < MAX_SCALE * 100.0 && sf_at(study, wall, infill, percent / 100.0) < b.target {
            percent += 1.0;
        }
        let scale = percent / 100.0;
        let (dm, dc) = priced(b.settings, b.material, scale)?;
        out.push(Suggestion {
            kind: SuggestionKind::ScaleSection { percent },
            text: format!(
                "Make the part thicker: scale it to {} % in both directions across {}, keeping its length.",
                num(percent),
                study.load.axis().name()
            ),
            predicted_safety_factor: sf_at(study, wall, infill, scale),
            extra_mass_g: dm,
            extra_cost_usd: dc,
        });
    }

    let now = study.outcome(wall, infill, 1.0);

    // Turning the part so the layers run along the stress costs nothing.
    if b.across && b.material.layer_adhesion_factor < 1.0 {
        let sf = study.safety_factor(&now, b.material, false);
        if sf >= b.target {
            let (u, v) = study.load.axis().plane_axes();
            // For a beam, layers stacked along the load lie flat like the
            // leaves of a spring, which is how such parts are usually printed.
            let dir = study.load.load_dir().unwrap_or(if u == Axis::Z { u } else { v });
            out.push(Suggestion {
                kind: SuggestionKind::Reorient { layer_direction: dir },
                text: format!(
                    "Turn the part on the print bed so the layers stack along {} instead of {}; the stress then runs along the layers.",
                    dir.name(),
                    b.settings.layer_direction.name()
                ),
                predicted_safety_factor: sf,
                extra_mass_g: 0.0,
                extra_cost_usd: 0.0,
            });
        }
    }

    // Other materials for the same kind of printer, cheapest three.
    let mut others = Vec::new();
    for m in library() {
        if m.id == b.material.id || m.process != b.material.process || m.flexible != b.material.flexible {
            continue;
        }
        let sf = study.safety_factor(&now, m, b.across);
        if sf >= b.target {
            let (dm, dc) = priced(b.settings, m, 1.0)?;
            let mut text = format!("Switch to {}.", m.name);
            let mut needs = Vec::new();
            if m.needs_enclosure && !b.material.needs_enclosure {
                needs.push("an enclosed printer");
            }
            if m.abrasive && !b.material.abrasive {
                needs.push("a hardened nozzle");
            }
            if m.hygroscopic && !b.material.hygroscopic {
                needs.push("dry storage");
            }
            if !needs.is_empty() {
                text = format!("Switch to {} (needs {}).", m.name, needs.join(", "));
            }
            others.push(Suggestion {
                kind: SuggestionKind::SwitchMaterial { material_id: m.id.clone() },
                text,
                predicted_safety_factor: sf,
                extra_mass_g: dm,
                extra_cost_usd: dc,
            });
        }
    }
    others.sort_by(|a, b| a.extra_cost_usd.total_cmp(&b.extra_cost_usd));
    out.extend(others.into_iter().take(3));
    Ok(())
}

// ---------------------------------------------------------------------------
// Choosing a material
// ---------------------------------------------------------------------------

/// What a part has to put up with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Requirements {
    /// Highest temperature the part sees in use.
    pub min_temp_c: Option<f64>,
    /// Sun and weather.
    pub outdoor: bool,
    /// `Some(true)` for rubber-like, `Some(false)` for rigid, `None` for either.
    pub flexible: Option<bool>,
    /// Touches food or drink. No material is ever declared safe for this;
    /// asking only adds a warning to every recommendation.
    pub food_contact: bool,
    /// Highest acceptable cost class, 1 to 5.
    pub max_cost: Option<u8>,
    pub process: Option<Process>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recommendation {
    pub material: Material,
    /// Higher is a better match; only meaningful for comparing within one list.
    pub score: f64,
    pub reasons: Vec<String>,
    pub cautions: Vec<String>,
}

/// Built-in materials that meet the requirements, best match first.
pub fn recommend_materials(requirements: &Requirements) -> Vec<Recommendation> {
    recommend_from(library(), requirements)
}

/// Like [`recommend_materials`], over any list (for example the built-in
/// materials together with the user's own).
///
/// Materials are first filtered by the hard requirements: process, cost
/// class, flexibility, sunlight resistance outdoors, and a heat deflection
/// temperature at or above the service temperature (a material with no heat
/// figure is left out when a temperature is asked for). What remains is
/// ranked by low cost, ease of printing, strength and temperature margin.
pub fn recommend_from(materials: &[Material], requirements: &Requirements) -> Vec<Recommendation> {
    let r = requirements;
    let mut list = Vec::new();
    for m in materials {
        if r.process.is_some_and(|p| p != m.process)
            || r.max_cost.is_some_and(|c| m.relative_cost > c)
            || r.flexible.is_some_and(|f| f != m.flexible)
            || (r.outdoor && !m.uv_resistant)
        {
            continue;
        }
        let mut reasons = Vec::new();
        let mut cautions = Vec::new();
        let mut score = 100.0 - 12.0 * f64::from(m.relative_cost);
        if let Some(t) = r.min_temp_c {
            let Some(hdt) = m.heat_deflection_c.filter(|h| *h >= t) else { continue };
            reasons.push(format!(
                "Keeps its shape up to about {} °C, {} °C above the {} °C asked for.",
                num(hdt),
                num(hdt - t),
                num(t)
            ));
            if hdt - t < 15.0 {
                cautions.push("The temperature margin is small; under steady load it will slowly deform near that temperature.".to_string());
            }
            score += ((hdt - t) / 5.0).min(8.0);
        }
        if r.outdoor {
            reasons.push("Stands up to sunlight and weather.".to_string());
        }
        if let Some(f) = r.flexible {
            reasons.push(if f {
                format!("Rubber-like: stretches about {} % before breaking.", num(m.elongation_percent))
            } else {
                format!("Rigid, with a stiffness of about {} MPa.", num(m.tensile_modulus_mpa))
            });
        }
        reasons.push(format!(
            "Cost class {} of 5 (about {} USD per kg) with a typical strength of {} MPa.",
            m.relative_cost,
            num(m.price_per_kg_usd()),
            num(m.tensile_strength_mpa)
        ));
        score += (m.tensile_strength_mpa / 10.0).min(10.0);
        if m.needs_enclosure {
            score -= 8.0;
            cautions.push("Needs an enclosed, warm printer to avoid warping and weak layers.".to_string());
        }
        if m.abrasive {
            score -= 4.0;
            cautions.push("Needs a hardened nozzle.".to_string());
        }
        if m.hygroscopic {
            score -= 3.0;
            cautions.push("Absorbs moisture; keep it dry before and during printing.".to_string());
        }
        if !m.needs_enclosure && !m.abrasive && !m.hygroscopic {
            reasons.push("Easy to print: no enclosure, special nozzle or drying needed.".to_string());
        }
        if m.process == Process::Fdm && m.layer_adhesion_factor < 0.6 {
            cautions.push(format!(
                "Only about {} % as strong across layers as along them; orient the part with that in mind.",
                num(m.layer_adhesion_factor * 100.0)
            ));
        }
        if r.food_contact {
            cautions.push("Food contact cannot be confirmed from this data: it depends on the exact product, its colourants and the printer, and printed surfaces trap residue. Use a material and process certified for food contact by their maker.".to_string());
        }
        list.push(Recommendation { material: m.clone(), score, reasons, cautions });
    }
    list.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.material.id.cmp(&b.material.id)));
    list
}
