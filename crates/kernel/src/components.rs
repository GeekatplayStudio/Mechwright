//! Bought parts to design around: bearings, motors, servos, shafts, lead
//! screws, magnets and aluminium profiles, and the seat each of them needs
//! in the part that holds it.
//!
//! The dimensions are in `data/components.json`, each with its source and
//! how far it can be trusted. A bought part is kept in a project as
//! `Shape::Device` with the component's id, like a circuit board; stock that
//! is cut to length carries it after an `@`: `shaft-8@120`.
//!
//! # A component's own axes
//!
//! The origin lies on the face it is mounted with, and +Z is the way into
//! the part that holds it: a bearing fills Z = 0 to its width, a motor lies
//! below Z = 0 with its shaft pointing up, a servo hangs its body into +Z
//! with its lugs resting on Z = 0.

use std::f64::consts::TAU;
use std::sync::OnceLock;

use glam::DMat4;
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::OpType;
use serde::{Deserialize, Serialize};

use crate::devices::Accuracy;
use crate::fasteners::{FastenerKind, FastenerSpec, MetricSize, info};
use crate::mesh::Solid;
use crate::shape::Shape;
use crate::{KernelError, Result, guarded};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flange {
    pub outer: f64,
    pub thickness: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Groove {
    /// Between the outer edges of the two grooves.
    pub spacing: f64,
    pub width: f64,
    pub diameter: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Boss {
    pub diameter: f64,
    pub height: f64,
}

/// A motor shaft, measured from the mounting face. `flat` is the size across
/// the flat, 0 for a round shaft.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotorShaft {
    pub diameter: f64,
    pub length: f64,
    #[serde(default)]
    pub flat: f64,
    #[serde(default)]
    pub flat_length: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServoHoles {
    /// Distance between the holes along the servo.
    pub along: f64,
    /// Distance across it; 0 when there is one hole on each side.
    pub across: f64,
    pub diameter: f64,
    /// Diameter of the hole to make in the part.
    pub cut: f64,
}

/// A hollow in each corner of a profile, `inset` from both outer faces.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CornerHole {
    pub size: f64,
    pub inset: f64,
    pub square: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Geometry {
    Bearing {
        bore: f64,
        outer: f64,
        width: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        flange: Option<Flange>,
    },
    LinearBearing {
        bore: f64,
        outer: f64,
        length: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        groove: Option<Groove>,
    },
    Stepper {
        frame: f64,
        length: f64,
        hole_spacing: f64,
        screw: String,
        /// Depth of the threads in the motor; 0 when its holes go through.
        thread_depth: f64,
        boss: Boss,
        shaft: MotorShaft,
        #[serde(default)]
        flange_thickness: f64,
    },
    GearMotorN20 { width: f64, height: f64, gearbox: f64, motor: f64, tail: f64, hole_spacing: f64, screw: String, boss: Boss, shaft: MotorShaft },
    GearMotorTt { width: f64, thickness: f64, length: f64, tab: f64, shaft_from_end: f64, shaft: MotorShaft, hole: f64, hole_spacing: f64, holes_from_end: f64, tab_hole: f64 },
    Servo { length: f64, width: f64, below_tabs: f64, above_tabs: f64, tabs: f64, tab_thickness: f64, shaft_from_end: f64, shaft: MotorShaft, holes: ServoHoles },
    Shaft {
        diameter: f64,
        #[serde(default)]
        flat: f64,
    },
    LeadScrew { diameter: f64, pitch: f64, lead: f64 },
    LeadNut { bore: f64, flange: Flange, outer: f64, front: f64, back: f64, hole_circle: f64, hole: f64, screw: String },
    MagnetDisc { diameter: f64, height: f64 },
    MagnetBlock { width: f64, depth: f64, height: f64 },
    Profile {
        width: f64,
        depth: f64,
        /// One slot to a side of this much.
        cell: f64,
        slot: f64,
        lip: f64,
        inner: f64,
        straight: f64,
        slot_depth: f64,
        slot_bottom: f64,
        bore: f64,
        corner: f64,
        screw: String,
        area: f64,
        kg_per_m: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cavity: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner_hole: Option<CornerHole>,
    },
}

/// Basic load ratings of a rolling bearing, newtons.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Load {
    pub dynamic_n: f64,
    pub static_n: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    pub id: String,
    /// The trade designation, the same in every language: 608, LM8UU.
    pub name: String,
    pub geometry: Geometry,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub source: String,
    pub accuracy: Accuracy,
    #[serde(default)]
    pub notes: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<Load>,
    /// Pull of a magnet on a thick steel plate without a gap, newtons.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds_n: Option<f64>,
}

/// The kinds of component, in the order they are listed.
pub const KINDS: [&str; 11] = ["bearing", "linear_bearing", "stepper", "gear_motor", "servo", "shaft", "lead_screw", "lead_nut", "magnet", "profile", "nut"];

/// Shortest and longest piece of stock.
pub const LENGTHS: [f64; 2] = [2.0, 3000.0];

pub fn library() -> &'static [Component] {
    static LIB: OnceLock<Vec<Component>> = OnceLock::new();
    LIB.get_or_init(|| serde_json::from_str(include_str!("../data/components.json")).unwrap_or_default())
}

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric() || *c == '.').flat_map(char::to_lowercase).map(|c| if c == '×' { 'x' } else { c }).collect()
}

/// A component by its exact id.
pub fn by_id(id: &str) -> Option<&'static Component> {
    library().iter().find(|c| c.id == id)
}

/// The component and length behind a part's device id.
pub fn resolve(key: &str) -> Option<(&'static Component, f64)> {
    let (id, length) = match key.split_once('@') {
        Some((id, l)) => (id, l.parse::<f64>().ok().filter(|l| l.is_finite())?),
        None => (key, 0.0),
    };
    let c = by_id(id)?;
    Some((c, if c.is_stock() { if length > 0.0 { length } else { 100.0 } } else { 0.0 }))
}

/// A component by id, designation or another name for it.
pub fn find(name: &str) -> Option<&'static Component> {
    let q = squash(name);
    if q.is_empty() {
        return None;
    }
    let all = library();
    all.iter()
        .find(|c| squash(&c.id) == q)
        .or_else(|| all.iter().find(|c| squash(&c.name) == q))
        .or_else(|| all.iter().find(|c| c.aliases.iter().any(|a| squash(a) == q)))
}

/// Components with every word of `text` in their names, best first. Words
/// may be English or Russian: "skate bearing", "nema 17", "подшипник 608".
/// A number with its unit is one of the sizes: "8 mm".
pub fn search(text: &str) -> Vec<&'static Component> {
    let mut words: Vec<String> = Vec::new();
    let mut sizes: Vec<f64> = Vec::new();
    for word in text.to_lowercase().split_whitespace() {
        match word.strip_suffix("mm").or_else(|| word.strip_suffix("мм")) {
            // The unit after a space belongs to the number before it.
            Some("") => sizes.extend(words.pop_if(|w| w.parse::<f64>().is_ok()).and_then(|w| w.parse::<f64>().ok())),
            Some(size) if size.replace(',', ".").parse::<f64>().is_ok() => sizes.extend(size.replace(',', ".").parse::<f64>()),
            _ => words.push(word.replace(',', ".")),
        }
    }
    let words: Vec<String> = words.iter().map(|w| squash(w)).filter(|w| !w.is_empty() && w != "x").collect();
    let whole = squash(text);
    let mut hits: Vec<(u8, usize, &Component)> = library()
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let names: Vec<String> = [&c.id, &c.name].into_iter().chain(&c.aliases).map(|s| squash(s)).collect();
            let hay = format!("{} {} {}", names.join(" "), squash(&c.size_text()), c.words());
            let size = c.size_text();
            let has = |want: &f64| size.split_whitespace().filter_map(|t| t.parse::<f64>().ok()).any(|v| (v - want).abs() < 1e-6);
            if !words.iter().all(|w| hay.contains(w.as_str())) || !sizes.iter().all(has) {
                return None;
            }
            let rank = if names.contains(&whole) { 0 } else if names.iter().any(|n| n.starts_with(&whole)) { 1 } else { 2 };
            Some((rank, i, c))
        })
        .collect();
    hits.sort_by_key(|h| (h.0, h.1));
    hits.into_iter().map(|h| h.2).collect()
}

/// Numbers without needless zeros.
fn n(v: f64) -> String {
    format!("{}", (v * 100.0).round() / 100.0)
}

impl Component {
    pub fn kind(&self) -> &'static str {
        match self.geometry {
            Geometry::Bearing { .. } => "bearing",
            Geometry::LinearBearing { .. } => "linear_bearing",
            Geometry::Stepper { .. } => "stepper",
            Geometry::GearMotorN20 { .. } | Geometry::GearMotorTt { .. } => "gear_motor",
            Geometry::Servo { .. } => "servo",
            Geometry::Shaft { .. } => "shaft",
            Geometry::LeadScrew { .. } => "lead_screw",
            Geometry::LeadNut { .. } => "lead_nut",
            Geometry::MagnetDisc { .. } | Geometry::MagnetBlock { .. } => "magnet",
            Geometry::Profile { .. } => "profile",
        }
    }

    /// Words people look this kind of part up by.
    fn words(&self) -> &'static str {
        match self.kind() {
            "bearing" => "ball bearing deep groove flanged подшипник шариковый фланец фланцевый",
            "linear_bearing" => "linear bearing bushing rod slide линейный подшипник втулка каретка",
            "stepper" => "stepper motor step nema шаговый двигатель мотор",
            "gear_motor" => "gear motor geared dc gearbox мотор двигатель редуктор мотор-редуктор",
            "servo" => "servo motor rc сервопривод серво сервомашинка",
            "shaft" => "shaft rod axle smooth steel вал ось стержень пруток направляющая",
            "lead_screw" => "lead screw leadscrew trapezoidal threaded rod ходовой винт трапецеидальный",
            "lead_nut" => "lead screw nut brass flange гайка ходового винта латунная",
            "magnet" => "magnet neodymium disc block round магнит неодимовый диск круглый прямоугольный",
            _ => "aluminium aluminum profile extrusion t-slot tslot frame алюминиевый профиль конструкционный станочный",
        }
    }

    /// Stock is bought by the metre and cut to length.
    pub fn is_stock(&self) -> bool {
        matches!(self.geometry, Geometry::Shaft { .. } | Geometry::LeadScrew { .. } | Geometry::Profile { .. })
    }

    /// The device id of a piece of this component.
    pub fn key(&self, length: f64) -> String {
        if self.is_stock() { format!("{}@{}", self.id, n(length)) } else { self.id.clone() }
    }

    /// What to write on an order: `Ø8 × 120`.
    pub fn label(&self, length: f64) -> String {
        if self.is_stock() { format!("{} × {}", self.name, n(length)) } else { self.name.clone() }
    }

    /// The main sizes in mm: bore × outside × width for a bearing.
    pub fn size_text(&self) -> String {
        let list: Vec<f64> = match &self.geometry {
            Geometry::Bearing { bore, outer, width, .. } => vec![*bore, *outer, *width],
            Geometry::LinearBearing { bore, outer, length, .. } => vec![*bore, *outer, *length],
            Geometry::Stepper { frame, length, .. } => vec![*frame, *frame, *length],
            Geometry::GearMotorN20 { width, height, gearbox, motor, tail, .. } => vec![*width, *height, r2(gearbox + motor + tail)],
            Geometry::GearMotorTt { length, width, thickness, .. } => vec![*length, *width, *thickness],
            Geometry::Servo { length, width, below_tabs, above_tabs, .. } => vec![*length, *width, r2(below_tabs + above_tabs)],
            Geometry::Shaft { diameter, flat } if *flat > 0.0 => vec![*diameter, *flat],
            Geometry::Shaft { diameter, .. } => vec![*diameter],
            Geometry::LeadScrew { diameter, lead, .. } => vec![*diameter, *lead],
            Geometry::LeadNut { flange, front, back, .. } => vec![flange.outer, r2(flange.thickness + front + back)],
            Geometry::MagnetDisc { diameter, height } => vec![*diameter, *height],
            Geometry::MagnetBlock { width, depth, height } => vec![*width, *depth, *height],
            Geometry::Profile { width, depth, .. } => vec![*width, *depth],
        };
        list.iter().map(|v| n(*v)).collect::<Vec<_>>().join(" × ")
    }

    /// Every size worth showing, by a stable name, in mm.
    pub fn numbers(&self) -> Vec<(&'static str, f64)> {
        let shaft = |s: &MotorShaft, out: &mut Vec<(&'static str, f64)>| {
            out.push(("shaft", s.diameter));
            out.push(("shaft_length", s.length));
        };
        let mut out = Vec::new();
        match &self.geometry {
            Geometry::Bearing { bore, outer, width, flange } => {
                out.extend([("bore", *bore), ("outer", *outer), ("width", *width)]);
                if let Some(f) = flange {
                    out.extend([("flange", f.outer), ("flange_thickness", f.thickness)]);
                }
            }
            Geometry::LinearBearing { bore, outer, length, .. } => out.extend([("bore", *bore), ("outer", *outer), ("length", *length)]),
            Geometry::Stepper { frame, length, hole_spacing, boss, shaft: s, .. } => {
                out.extend([("frame", *frame), ("length", *length), ("hole_spacing", *hole_spacing), ("boss", boss.diameter)]);
                shaft(s, &mut out);
            }
            Geometry::GearMotorN20 { gearbox, motor, tail, hole_spacing, shaft: s, .. } => {
                out.extend([("length", gearbox + motor + tail), ("hole_spacing", *hole_spacing)]);
                shaft(s, &mut out);
            }
            Geometry::GearMotorTt { length, hole_spacing, shaft: s, .. } => {
                out.extend([("length", *length), ("hole_spacing", *hole_spacing)]);
                shaft(s, &mut out);
            }
            Geometry::Servo { length, width, tabs, holes, .. } => out.extend([("length", *length), ("width", *width), ("tabs", *tabs), ("hole_spacing", holes.along)]),
            Geometry::Shaft { diameter, flat } => {
                out.push(("diameter", *diameter));
                if *flat > 0.0 {
                    out.push(("flat", *flat));
                }
            }
            Geometry::LeadScrew { diameter, pitch, lead } => out.extend([("diameter", *diameter), ("pitch", *pitch), ("lead", *lead)]),
            Geometry::LeadNut { flange, outer, hole_circle, .. } => out.extend([("flange", flange.outer), ("outer", *outer), ("hole_circle", *hole_circle)]),
            Geometry::MagnetDisc { diameter, height } => out.extend([("diameter", *diameter), ("height", *height)]),
            Geometry::MagnetBlock { width, depth, height } => out.extend([("width", *width), ("depth", *depth), ("height", *height)]),
            Geometry::Profile { width, depth, slot, .. } => out.extend([("width", *width), ("depth", *depth), ("slot", *slot)]),
        }
        out
    }

    /// Display colour: steel, black, blue, silver.
    pub fn color(&self) -> [u8; 3] {
        match self.kind() {
            "stepper" => [70, 72, 78],
            "servo" => [52, 98, 170],
            "gear_motor" if self.id.ends_with("tt") => [222, 184, 60],
            "lead_nut" => [196, 164, 84],
            "magnet" => [150, 156, 166],
            "profile" => [186, 192, 200],
            _ => [168, 174, 182],
        }
    }

    /// How it stands on the build plate: as modelled, or turned over so that
    /// a servo's shaft points up.
    pub fn standing(&self) -> DMat4 {
        if self.kind() == "servo" { DMat4::from_rotation_x(std::f64::consts::PI) } else { DMat4::IDENTITY }
    }

    /// The stand-in itself. `length` counts for stock only.
    pub fn solid(&self, length: f64) -> Result<Solid> {
        if self.is_stock() && !(LENGTHS[0]..=LENGTHS[1]).contains(&length) {
            return bad(format!("`length` is {} to {} mm", LENGTHS[0], LENGTHS[1]));
        }
        guarded(|| Solid::checked(self.build(length)))
    }

    fn build(&self, length: f64) -> Manifold {
        match &self.geometry {
            Geometry::Bearing { bore, outer, width, flange } => {
                let (r, big) = (bore / 2.0, outer / 2.0);
                let wall = big - r;
                let mut body = rod(*outer, flange.map_or(0.0, |f| -f.thickness / 2.0), *width);
                if let Some(f) = flange {
                    body = body.union(&rod(f.outer, -f.thickness, 0.0));
                }
                let low = flange.map_or(0.0, |f| -f.thickness);
                // The shields lie a little lower than the two rings.
                let ring = disc(2.0 * (big - wall * 0.28)).difference(&disc(2.0 * (r + wall * 0.28)));
                let dip = 0.3_f64.min(width / 8.0);
                body = body.difference(&rod(*bore, low - 1.0, width + 1.0));
                body = body.difference(&pull(&ring, low - 1.0, low + dip));
                body.difference(&pull(&ring, width - dip, width + 1.0))
            }
            Geometry::LinearBearing { bore, outer, length, groove } => {
                let mut body = rod(*outer, 0.0, *length).difference(&rod(*bore, -1.0, length + 1.0));
                if let Some(g) = groove {
                    let ring = disc(outer + 2.0).difference(&disc(g.diameter));
                    let at = (length - g.spacing) / 2.0;
                    body = body.difference(&pull(&ring, at, at + g.width));
                    body = body.difference(&pull(&ring, length - at - g.width, length - at));
                }
                body
            }
            Geometry::Stepper { frame, length, hole_spacing, screw, thread_depth, boss, shaft, flange_thickness } => {
                let cut = frame * 0.09;
                let square = chamfered(*frame, *frame, cut);
                let hole = if *thread_depth > 0.0 { screw_diameter(screw) } else { 5.0 };
                let holes = at_corners(&disc(hole), hole_spacing / 2.0, hole_spacing / 2.0);
                let mut body = if *flange_thickness > 0.0 {
                    let core = disc(frame * 1.0).intersection(&chamfered(*frame, *frame, frame * 0.22));
                    pull(&chamfered(*frame, *frame, frame * 0.04).difference(&holes), -flange_thickness, 0.0).union(&pull(&core.difference(&holes_room(&holes, hole)), -length, -flange_thickness + 0.01))
                } else {
                    pull(&square, -length, 0.0).difference(&pull(&holes, -thread_depth, 1.0))
                };
                body = body.union(&rod(boss.diameter, -0.01, boss.height));
                body.union(&axle(shaft, false))
            }
            Geometry::GearMotorN20 { width, height, gearbox, motor, tail, hole_spacing, screw, boss, shaft } => {
                let holes = row(&disc(screw_diameter(screw)), *hole_spacing);
                let face = boxy(*width, *height).difference(&holes);
                let round = disc(*width).intersection(&boxy(*width, *height));
                pull(&face, -gearbox, 0.0)
                    .union(&pull(&round, -gearbox - motor, -gearbox + 0.01))
                    .union(&rod(width * 0.4, -gearbox - motor - tail, -gearbox - motor + 0.01))
                    .union(&rod(boss.diameter, -0.01, boss.height))
                    .union(&axle(shaft, false))
            }
            Geometry::GearMotorTt { width, thickness, length, tab, shaft_from_end, shaft, hole, .. } => {
                let end = -shaft_from_end;
                let gearbox = length * 0.58;
                let box_ = boxy(gearbox, *width).translate(Vec2::new(end + gearbox / 2.0, 0.0));
                let lug = boxy(tab + 0.02, 5.0).translate(Vec2::new(end - tab / 2.0 + 0.01, 0.0));
                let holes = self.tt_holes(*hole);
                let motor = boxy(length - gearbox + 0.02, width * 0.86).translate(Vec2::new(end + (length + gearbox) / 2.0 - 0.01, 0.0));
                pull(&box_.union(&lug).difference(&holes), -thickness, 0.0).union(&pull(&motor, -thickness * 0.9, -thickness * 0.1)).union(&axle(shaft, true))
            }
            Geometry::Servo { length, width, below_tabs, above_tabs, tabs, tab_thickness, shaft_from_end, shaft, holes } => {
                let x = shaft_from_end - length / 2.0;
                let lugs = boxy(*tabs, *width).difference(&servo_holes(holes, holes.diameter));
                let out = MotorShaft { ..*shaft };
                pull(&boxy(*length, *width), -above_tabs, *below_tabs)
                    .union(&pull(&lugs, -tab_thickness, 0.0))
                    .union(&rod(width * 0.9, -above_tabs - shaft.length * 0.3, -above_tabs + 0.01).translate(Vec3::new(x.max(width * 0.45 - length / 2.0), 0.0, 0.0)))
                    .union(&rod(out.diameter, -above_tabs - out.length, -above_tabs + 0.01).translate(Vec3::new(x, 0.0, 0.0)))
            }
            Geometry::Shaft { diameter, flat } => pull(&bore_shape(*diameter, *flat, false).intersection(&disc(*diameter)), 0.0, length),
            Geometry::LeadScrew { diameter, .. } => rod(*diameter, 0.0, length),
            Geometry::LeadNut { bore, flange, outer, front, back, hole_circle, hole, .. } => {
                let plate = disc(flange.outer).difference(&circle_of(&disc(*hole), *hole_circle, 4));
                pull(&plate, -flange.thickness, 0.0)
                    .union(&rod(*outer, -flange.thickness - front, *back))
                    .difference(&rod(*bore, -flange.thickness - front - 1.0, back + 1.0))
            }
            Geometry::MagnetDisc { diameter, height } => rod(*diameter, 0.0, *height),
            Geometry::MagnetBlock { width, depth, height } => pull(&boxy(*width, *depth), 0.0, *height),
            Geometry::Profile { .. } => pull(&self.profile_section(), 0.0, length),
        }
    }

    fn tt_holes(&self, hole: f64) -> CrossSection {
        let Geometry::GearMotorTt { shaft_from_end, hole_spacing, holes_from_end, tab_hole, .. } = &self.geometry else { return CrossSection::default() };
        let x = holes_from_end - shaft_from_end;
        let d = disc(hole);
        d.translate(Vec2::new(x, hole_spacing / 2.0)).union(&d.translate(Vec2::new(x, -hole_spacing / 2.0))).union(&d.translate(Vec2::new(-shaft_from_end - tab_hole, 0.0)))
    }

    /// The cut face of an aluminium profile.
    fn profile_section(&self) -> CrossSection {
        let Geometry::Profile { width, depth, cell, slot, lip, inner, straight, slot_depth, slot_bottom, bore, corner, cavity, corner_hole, .. } = &self.geometry else {
            return CrossSection::default();
        };
        let mut body = rounded(*width, *depth, *corner);
        let cells = (depth / cell).round().max(1.0) as i32;
        let half = |v: f64| v / 2.0;
        // One slot, open to +Y at the top of a cell around the origin.
        let top = cell / 2.0;
        let under = |lip_open: bool| {
            let mut pts = vec![(half(*slot_bottom), top - slot_depth), (half(*inner), top - lip - straight), (half(*inner), top - lip)];
            if lip_open {
                pts.extend([(half(*slot), top - lip), (half(*slot), top + 1.0)]);
            } else {
                pts.push((half(*inner), top + 0.01));
            }
            let mut all: Vec<Vec2> = pts.iter().map(|p| Vec2::new(p.0, p.1)).collect();
            all.extend(pts.iter().rev().map(|p| Vec2::new(-p.0, p.1)));
            CrossSection::new(vec![all])
        };
        for i in 0..cells {
            let y = (f64::from(i) - f64::from(cells - 1) / 2.0) * cell;
            let at = Vec2::new(0.0, y);
            body = body.difference(&disc(*bore).translate(at));
            for (turn, open) in [(0.0, i == cells - 1), (180.0, i == 0), (90.0, true), (270.0, true)] {
                let cut = if open { under(true) } else { under(false).difference(&boxy(cell * 2.0, 2.0 * lip).translate(Vec2::new(0.0, top))) };
                body = body.difference(&cut.rotate(turn).translate(at));
            }
        }
        if let Some(w) = cavity {
            body = body.difference(&boxy(*w, 2.0 * lip + 0.02));
        }
        if let Some(h) = corner_hole {
            let shape = if h.square { boxy(h.size, h.size) } else { disc(h.size) };
            body = body.difference(&at_corners(&shape, width / 2.0 - h.inset, depth / 2.0 - h.inset));
        }
        body
    }
}

/// The fit a printed seat for a kind of part usually wants.
pub fn usual_fit(kind: &str) -> &'static str {
    match kind {
        "bearing" => "press",
        "linear_bearing" | "magnet" | "nut" => "snug",
        _ => "slide",
    }
}

fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

// Small shapes. Every circle runs outside its true size by less than the
// facets would take away, so holes are never tighter than asked.

fn segments(d: f64) -> i32 {
    ((TAU * d / 2.0 / 0.5).ceil() as i32 / 4 * 4).clamp(24, 128)
}

pub(crate) fn disc(d: f64) -> CrossSection {
    CrossSection::circle(d / 2.0, segments(d))
}

/// A circle whose flats, not its corners, are on the diameter: for holes.
pub(crate) fn hole_disc(d: f64) -> CrossSection {
    let k = segments(d);
    CrossSection::circle(d / 2.0 / (TAU / 2.0 / f64::from(k)).cos(), k)
}

pub(crate) fn pull(cs: &CrossSection, z0: f64, z1: f64) -> Manifold {
    Manifold::extrude(&cs.to_polygons(), z1 - z0, 0, 0.0, Vec2::new(1.0, 1.0)).translate(Vec3::new(0.0, 0.0, z0))
}

pub(crate) fn rod(d: f64, z0: f64, z1: f64) -> Manifold {
    pull(&disc(d), z0, z1)
}

pub(crate) fn boxy(w: f64, d: f64) -> CrossSection {
    CrossSection::square_vec2(Vec2::new(w, d), true)
}

fn chamfered(w: f64, d: f64, c: f64) -> CrossSection {
    let (x, y) = (w / 2.0, d / 2.0);
    let pts = [(x, y - c), (x - c, y), (c - x, y), (-x, y - c), (-x, c - y), (c - x, -y), (x - c, -y), (x, c - y)];
    CrossSection::new(vec![pts.iter().map(|p| Vec2::new(p.0, p.1)).collect()])
}

pub(crate) fn rounded(w: f64, d: f64, r: f64) -> CrossSection {
    crate::profile::Profile::Rect { w, h: d, radius: r }.section(24).unwrap_or_else(|_| boxy(w, d))
}

pub(crate) fn at_corners(cs: &CrossSection, x: f64, y: f64) -> CrossSection {
    [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].iter().fold(CrossSection::default(), |a, s| a.union(&cs.translate(Vec2::new(s.0 * x, s.1 * y))))
}

fn row(cs: &CrossSection, apart: f64) -> CrossSection {
    cs.translate(Vec2::new(apart / 2.0, 0.0)).union(&cs.translate(Vec2::new(-apart / 2.0, 0.0)))
}

pub(crate) fn circle_of(cs: &CrossSection, circle: f64, count: u32) -> CrossSection {
    (0..count).fold(CrossSection::default(), |a, i| {
        let t = TAU * (f64::from(i) + 0.5) / f64::from(count);
        a.union(&cs.translate(Vec2::new(circle / 2.0 * t.cos(), circle / 2.0 * t.sin())))
    })
}

fn holes_room(holes: &CrossSection, hole: f64) -> CrossSection {
    crate::profile::offset(holes, hole * 0.6)
}

fn servo_holes(h: &ServoHoles, d: f64) -> CrossSection {
    if h.across > 0.0 { at_corners(&disc(d), h.along / 2.0, h.across / 2.0) } else { row(&disc(d), h.along) }
}

/// Round, or with one flat (or two) that leaves `flat` across it.
pub(crate) fn bore_shape(d: f64, flat: f64, both: bool) -> CrossSection {
    let round = hole_disc(d);
    if flat <= 0.0 || flat >= d {
        return round;
    }
    let keep = if both {
        boxy(2.0 * d, flat)
    } else {
        boxy(2.0 * d, 2.0 * d).translate(Vec2::new(0.0, flat - d / 2.0 - d))
    };
    round.intersection(&keep)
}

/// A motor shaft from its mounting face up, its flat near the end.
fn axle(s: &MotorShaft, both: bool) -> Manifold {
    let from = (s.length - s.flat_length).max(0.0);
    let round = rod(s.diameter, -0.5, if s.flat > 0.0 { from + 0.01 } else { s.length });
    if s.flat > 0.0 { round.union(&pull(&bore_shape(s.diameter, s.flat, both), from.max(-0.5), s.length)) } else { round }
}

fn screw_diameter(size: &str) -> f64 {
    MetricSize::parse(size).map_or(3.0, MetricSize::diameter)
}

fn screw_clearance(size: &str) -> f64 {
    MetricSize::parse(size).map_or(3.4, |s| info(s).clearance_normal)
}

// ---------------------------------------------------------------------------
// Seats
// ---------------------------------------------------------------------------

/// What is taken out of the part that holds a component, in the component's
/// own axes.
pub struct Seat {
    /// The room the component itself takes, with the gap around it.
    pub body: Manifold,
    /// Openings that lead on from it. Each starts at a height and goes one
    /// way, and only cuts what it meets first: a far wall stays whole.
    pub reach: Vec<Reach>,
    /// The body has to lie inside the part for the seat to hold it.
    pub inside: bool,
    /// Sizes to tell the user, by a stable name, mm.
    pub sizes: Vec<(&'static str, f64)>,
}

pub struct Reach {
    pub shape: CrossSection,
    pub from: f64,
    /// Up along +Z, or down.
    pub up: bool,
    /// How far at most.
    pub far: f64,
    /// How far it starts inside the component's own room, so that no skin
    /// is left between; 0 where it is wider than that room.
    pub inside_by: f64,
}

const FAR: f64 = 400.0;
/// How near an opening's own start material must be to be cut.
const NEAR: f64 = 0.3;

/// The hole left behind a bearing: the shaft and the inner ring turn free,
/// the outer ring still has a shoulder to rest on.
pub fn shoulder_opening(bore: f64, outer: f64) -> f64 {
    outer - 2.0 * (0.12 * (outer - bore)).max(1.2)
}

impl Component {
    /// The seat with this much space all round, mm per side.
    pub fn seat(&self, length: f64, g: f64) -> Result<Seat> {
        let around = |cs: &CrossSection| crate::profile::offset(cs, g);
        let hole = |d: f64| hole_disc(d);
        let go = |shape: CrossSection, from: f64, up: bool| Reach { shape, from, up, far: FAR, inside_by: NEAR };
        let wide_go = |shape: CrossSection, from: f64, up: bool| Reach { shape, from, up, far: FAR, inside_by: 0.0 };
        Ok(match &self.geometry {
            Geometry::Bearing { bore, outer, width, flange } => {
                let pocket = outer + 2.0 * g;
                let open = shoulder_opening(*bore, *outer);
                let wide = flange.map_or(pocket, |f| f.outer + 2.0 * g);
                Seat {
                    body: pull(&hole(pocket), 0.0, *width),
                    reach: vec![if flange.is_some() { wide_go(hole(wide), 0.0, false) } else { go(hole(wide), 0.0, false) }, go(hole(open), *width, true)],
                    inside: true,
                    sizes: vec![("pocket", pocket), ("pocket_depth", *width), ("shaft_opening", open)],
                }
            }
            Geometry::LinearBearing { outer, length: l, .. } => {
                let pocket = outer + 2.0 * g;
                let open = outer - 2.4;
                Seat {
                    body: pull(&hole(pocket), 0.0, *l),
                    reach: vec![go(hole(pocket), 0.0, false), go(hole(open), *l, true)],
                    inside: true,
                    sizes: vec![("pocket", pocket), ("pocket_depth", *l), ("shaft_opening", open)],
                }
            }
            Geometry::Stepper { frame, length: l, hole_spacing, screw, boss, .. } => {
                let screw = screw_clearance(screw);
                let through = boss.diameter + 2.0 * g;
                Seat {
                    body: pull(&boxy(frame + 2.0 * g, frame + 2.0 * g), -l - g, -0.02),
                    reach: vec![go(hole(through).union(&at_corners(&hole(screw), hole_spacing / 2.0, hole_spacing / 2.0)), 0.0, true)],
                    inside: false,
                    sizes: vec![("boss_opening", through), ("screw_hole", screw), ("hole_spacing", *hole_spacing)],
                }
            }
            Geometry::GearMotorN20 { width, height, gearbox, motor, tail, hole_spacing, screw, boss, .. } => {
                let (screw, through) = (screw_clearance(screw), boss.diameter + 2.0 * g);
                Seat {
                    body: pull(&boxy(width + 2.0 * g, height + 2.0 * g), -(gearbox + motor + tail) - g, -0.02),
                    reach: vec![go(hole(through).union(&row(&hole(screw), *hole_spacing)), 0.0, true)],
                    inside: false,
                    sizes: vec![("boss_opening", through), ("screw_hole", screw), ("hole_spacing", *hole_spacing)],
                }
            }
            Geometry::GearMotorTt { width, thickness, length: l, tab, shaft_from_end, shaft, hole_spacing, .. } => {
                // M2.5 passes the 2.8 mm holes of the motor.
                let (screw, through) = (screw_clearance("M2.5"), shaft.diameter + 1.0 + 2.0 * g);
                let long = l + tab;
                Seat {
                    body: pull(&boxy(long + 2.0 * g, width + 2.0 * g).translate(Vec2::new(long / 2.0 - tab - shaft_from_end, 0.0)), -thickness - g, -0.02),
                    reach: vec![go(hole(through).union(&self.tt_holes(screw)), 0.0, true)],
                    inside: false,
                    sizes: vec![("boss_opening", through), ("screw_hole", screw), ("hole_spacing", *hole_spacing)],
                }
            }
            Geometry::Servo { length: l, width, below_tabs, tabs, holes, .. } => {
                let body = around(&boxy(*l, *width));
                let lugs = around(&boxy(*tabs, *width));
                Seat {
                    body: pull(&body, 0.0, below_tabs + g),
                    // Above the lugs everything has to be free for the servo
                    // to go in; below the body it lies in the opening.
                    reach: vec![go(body, 0.0, true), wide_go(lugs, 0.0, false), Reach { shape: servo_holes(holes, holes.cut), from: 0.0, up: true, far: below_tabs.max(10.0), inside_by: NEAR }],
                    inside: false,
                    sizes: vec![("opening_length", l + 2.0 * g), ("opening_width", width + 2.0 * g), ("screw_hole", holes.cut), ("hole_spacing", holes.along)],
                }
            }
            Geometry::Shaft { diameter, flat } => {
                let shape = bore_shape(diameter + 2.0 * g, if *flat > 0.0 { flat + 2.0 * g } else { 0.0 }, false);
                Seat { body: pull(&shape, 0.0, length), reach: Vec::new(), inside: true, sizes: vec![("pocket", diameter + 2.0 * g)] }
            }
            Geometry::LeadScrew { diameter, .. } => Seat { body: pull(&hole(diameter + 2.0 * g), 0.0, length), reach: Vec::new(), inside: true, sizes: vec![("pocket", diameter + 2.0 * g)] },
            Geometry::LeadNut { flange, outer, hole_circle, screw, .. } => {
                let (screw, through) = (screw_clearance(screw), outer + 2.0 * g);
                Seat {
                    body: pull(&hole(flange.outer + 2.0 * g), -flange.thickness, -0.02),
                    reach: vec![go(hole(through).union(&circle_of(&hole(screw), *hole_circle, 4)), 0.0, true), wide_go(hole(flange.outer + 2.0 * g), 0.0, false)],
                    inside: false,
                    sizes: vec![("boss_opening", through), ("screw_hole", screw), ("hole_circle", *hole_circle)],
                }
            }
            Geometry::MagnetDisc { diameter, height } => {
                let d = diameter + 2.0 * g;
                Seat { body: pull(&hole(d), 0.0, *height), reach: vec![go(hole(d), 0.0, false)], inside: true, sizes: vec![("pocket", d), ("pocket_depth", *height)] }
            }
            Geometry::MagnetBlock { width, depth, height } => {
                let cs = around(&boxy(*width, *depth));
                Seat {
                    body: pull(&cs, 0.0, *height),
                    reach: vec![go(cs, 0.0, false)],
                    inside: true,
                    sizes: vec![("opening_length", width + 2.0 * g), ("opening_width", depth + 2.0 * g), ("pocket_depth", *height)],
                }
            }
            Geometry::Profile { width, depth, corner, .. } => Seat {
                body: pull(&around(&rounded(*width, *depth, *corner)), 0.0, length),
                reach: Vec::new(),
                inside: true,
                sizes: vec![("opening_length", width + 2.0 * g), ("opening_width", depth + 2.0 * g)],
            },
        })
    }
}

/// The trap for a nut, with the hole for its screw. `opens_up`: the way the
/// nut goes in.
pub fn nut_seat(spec: &FastenerSpec, gap: f64, opens_up: bool) -> Result<Seat> {
    if spec.kind != FastenerKind::Nut {
        return bad("a nut trap is cut for a nut; for a bolt use “Cut the holes for a bolt”");
    }
    let i = info(spec.size);
    let across = i.nut_across_flats + 2.0 * gap;
    let hex = CrossSection::circle(across / 3.0_f64.sqrt(), 6);
    let (lo, hi) = spec.build()?.bounds();
    // The nut's own hexagon has its corners where the shape puts them.
    let turn = if hi.x - lo.x > hi.y - lo.y { 0.0 } else { 90.0 };
    let hex = hex.rotate(turn);
    let screw = i.clearance_normal;
    let t = i.nut_thickness;
    Ok(Seat {
        body: pull(&hex, 0.0, t),
        reach: vec![
            Reach { shape: hex, from: if opens_up { t } else { 0.0 }, up: opens_up, far: FAR, inside_by: NEAR },
            Reach { shape: hole_disc(screw), from: 0.0, up: false, far: FAR, inside_by: NEAR },
            Reach { shape: hole_disc(screw), from: t, up: true, far: FAR, inside_by: NEAR },
        ],
        inside: true,
        sizes: vec![("across_flats", across), ("pocket_depth", t), ("screw_hole", screw)],
    })
}

/// The farthest a clamping slit may have to reach through the housing.
pub const SLIT_WALL: f64 = 12.0;
const SLIT: f64 = 2.0;

impl Seat {
    /// Everything to take out of `target`, given in the component's axes.
    pub fn cutter(&self, target: &Solid) -> Result<Solid> {
        guarded(|| {
            let mut all = vec![self.body.clone()];
            if self.inside {
                let held = target.0.intersection(&self.body).volume();
                if held < 0.02 * self.body.volume() {
                    return bad("the component does not lie inside this part; move it to where it is held first");
                }
            }
            for r in &self.reach {
                // Start a little inside, so that no skin is left between.
                let (z0, z1) = if r.up { (r.from - r.inside_by, r.from + r.far) } else { (r.from - r.far, r.from + r.inside_by) };
                let met = target.0.intersection(&pull(&r.shape, z0, z1));
                for piece in met.decompose() {
                    let b = piece.bounding_box();
                    let near = if r.up { b.min.z <= r.from + NEAR && b.max.z > r.from + 1e-6 } else { b.max.z >= r.from - NEAR && b.min.z < r.from - 1e-6 };
                    if near {
                        // Cut the whole prism over the piece's height: the
                        // piece itself would share its walls with the part.
                        let (lo, hi) = (b.min.z - 0.01, b.max.z + 0.01);
                        let (lo, hi) = if r.up { (lo.max(z0), hi) } else { (lo, hi.min(z1)) };
                        all.push(pull(&r.shape, lo, hi).intersection(&piece_room(&piece)));
                    }
                }
            }
            let tool = Manifold::batch_boolean(&all, OpType::Add);
            Solid::checked(tool)
        })
    }

    /// Add a slit from the bore out along +Y, right through the housing.
    pub fn slit(&mut self, target: &Solid, radius: f64, length: f64) -> Result<()> {
        let reach = radius + SLIT_WALL;
        let cs = boxy(SLIT, reach).translate(Vec2::new(0.0, reach / 2.0));
        let all = target.0.intersection(&pull(&cs, -FAR, length + FAR));
        let mut cut = false;
        for piece in all.decompose() {
            let b = piece.bounding_box();
            if b.max.z < -NEAR || b.min.z > length + NEAR {
                continue;
            }
            if b.max.y > reach - 1e-6 {
                return bad(format!("the wall beside the bearing is thicker than {SLIT_WALL} mm, so a slit cannot open it; make the housing narrower on that side, or leave the slit out"));
            }
            let room = boxy(SLIT, b.max.y + 1.0).translate(Vec2::new(0.0, (b.max.y + 1.0) / 2.0));
            self.body = self.body.union(&pull(&room, b.min.z - 0.5, b.max.z + 0.5));
            cut = true;
        }
        if cut { Ok(()) } else { bad("there is no wall beside the bearing to slit") }
    }
}

/// The box around a piece, a hair larger: keeps an opening from cutting
/// anything that is not joined to the piece it starts in.
fn piece_room(piece: &Manifold) -> Manifold {
    let b = piece.bounding_box();
    let e = 0.01;
    let (w, d) = (b.max.x - b.min.x + 2.0 * e, b.max.y - b.min.y + 2.0 * e);
    pull(&boxy(w, d).translate(Vec2::new((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0)), b.min.z - e, b.max.z + e)
}

/// Which way a nut goes in: the side with less of the part above it.
pub fn nut_opens_up(spec: &FastenerSpec, target: &Solid) -> bool {
    let i = info(spec.size);
    let r = i.nut_across_flats / 3.0_f64.sqrt();
    let side = |z0: f64, z1: f64| target.0.intersection(&rod(2.0 * r, z0, z1)).volume();
    side(i.nut_thickness, i.nut_thickness + 40.0) <= side(-40.0, 0.0)
}

/// The kind of component behind a shape, if it is one that has a seat.
pub fn seat_kind(shape: &Shape) -> Option<&'static str> {
    match shape {
        Shape::Device(key) => resolve(key).map(|c| c.0.kind()),
        Shape::Fastener(s) if s.kind == FastenerKind::Nut => Some("nut"),
        _ => None,
    }
}

/// The diameter a round pocket is made around; `None` when the seat is not
/// a round one.
pub fn around(shape: &Shape) -> Option<f64> {
    let Shape::Device(key) = shape else { return None };
    match &resolve(key)?.0.geometry {
        Geometry::Bearing { outer, .. } | Geometry::LinearBearing { outer, .. } | Geometry::LeadNut { outer, .. } => Some(*outer),
        Geometry::Stepper { boss, .. } | Geometry::GearMotorN20 { boss, .. } => Some(boss.diameter),
        Geometry::GearMotorTt { shaft, .. } => Some(shaft.diameter),
        Geometry::Shaft { diameter, .. } | Geometry::LeadScrew { diameter, .. } | Geometry::MagnetDisc { diameter, .. } => Some(*diameter),
        Geometry::Servo { .. } | Geometry::MagnetBlock { .. } | Geometry::Profile { .. } => None,
    }
}

/// What to take out of `target` for a component that stands `at` this place
/// in the target's axes, and its sizes for the user.
pub fn seat_tool(of: &Shape, target: &Solid, at: &DMat4, gap: f64, slit: bool) -> Result<(Solid, Vec<(&'static str, f64)>)> {
    let here = target.transformed(&at.inverse());
    let seat = match of {
        Shape::Device(key) => {
            let Some((c, length)) = resolve(key) else { return bad("this board has no seat; build a case for it instead") };
            let mut seat = c.seat(length, gap)?;
            if slit {
                let Geometry::LinearBearing { outer, length, .. } = &c.geometry else { return bad("only the housing of a linear bearing gets a slit") };
                seat.slit(&here, outer / 2.0, *length)?;
            }
            seat
        }
        Shape::Fastener(spec) => nut_seat(spec, gap, nut_opens_up(spec, &here))?,
        _ => return bad("this part has no seat: choose a component from the library, or a nut"),
    };
    Ok((seat.cutter(&here)?.transformed(at), seat.sizes))
}

/// Change the length of a placed piece of stock.
pub fn set_length(part: &mut crate::scene::Part, length: f64) -> Result<()> {
    let Shape::Device(key) = &part.shape else { return bad("this part has no length to set") };
    let Some((c, old)) = resolve(key).filter(|c| c.0.is_stock()) else { return bad("this part has no length to set") };
    if !(LENGTHS[0]..=LENGTHS[1]).contains(&length) {
        return bad(format!("`length` is {} to {} mm", LENGTHS[0], LENGTHS[1]));
    }
    // The name says the length too, perhaps after a word for what it is.
    if let Some(what) = part.name.strip_suffix(&c.label(old)) {
        part.name = format!("{what}{}", c.label(length));
    }
    part.shape = Shape::Device(c.key(length));
    Ok(())
}
