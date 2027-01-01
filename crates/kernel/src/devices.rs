//! Reference library of electronics boards and the cases that fit them.
//!
//! # The data
//!
//! Every device is one JSON file in `crates/kernel/data/devices/`, compiled
//! into the program. [`load_folder`] reads more files of the same format from
//! a folder at run time (a file holds one device object or an array of them).
//!
//! ```json
//! { "id": "example-board", "name": "Example Board", "maker": "Example Corp",
//!   "family": "esp32", "aliases": ["example"],
//!   "board": { "width": 50, "depth": 25, "thickness": 1.6, "corner_radius": 0 },
//!   "holes": [ { "x": 2.5, "y": 2.5, "diameter": 3.0, "plated": false } ],
//!   "components": [ { "kind": "usb_micro", "name": "USB", "x": -1, "y": 8.5,
//!       "w": 6, "d": 8, "h": 2.8, "side": "top", "exits": "-x", "overhang": 1 } ],
//!   "max_height_top": 4.5, "max_height_bottom": 2.0,
//!   "source": "https://...", "accuracy": "official-drawing", "notes": "..." }
//! ```
//!
//! `accuracy` says how far the numbers can be trusted: `official-drawing`
//! (outline and holes from the maker's own drawing or board file),
//! `measured-by-third-party`, or `approximate` (generic parts that differ
//! between vendors). `notes` lists every value that did not come from the
//! source. Show both to the user before they print.
//!
//! # Board coordinates
//!
//! Millimetres. The board is seen from above, component side up. The origin
//! is the lower-left corner of the outline's bounding rectangle, +X runs along
//! `width`, +Y along `depth`, +Z out of the top face. In [`device_solid`] the
//! underside of the board is Z = 0 and the top face is Z = `thickness`;
//! bottom-side parts hang below zero.
//!
//! A hole's `x`,`y` is its centre. A component's `x`,`y` is the lower-left
//! corner of its whole body footprint, `w` runs along X, `d` along Y and `h`
//! is its height above the face it sits on (`z` lifts it off that face).
//! A body may stick out past one board edge; `overhang` says by how much and
//! must agree with the footprint. `exits` is where a plug, finger or eye
//! reaches the part: through a side wall (`+x`, `-x`, `+y`, `-y`), through the
//! lid (`up`) or not at all (`none`). A `screen` may carry `active`, the
//! visible area, in board coordinates. Panel-mounted parts carry
//! `panel_cutout`, the hole to cut for them.
//!
//! # Case coordinates
//!
//! [`fit_into`] and [`posts_and_cutouts`] work relative to the *inner floor
//! centre* of a box: X and Y are zero in the middle of the cavity and Z = 0
//! is the top surface of the floor. The inner wall faces are at
//! X = ±`inner_width`/2 and Y = ±`inner_depth`/2.
//!
//! [`enclosure`] returns parts in print orientation, resting on Z = 0 and
//! centred on the Z axis. A part's `position_hint` moves it to where it sits
//! in the assembled case, in the coordinates of the base (whose floor centre
//! is at `[0, 0, floor]`). `Enclosure::board` places [`device_solid`] on its
//! posts in those same coordinates.
//!
//! The board is not rotated: board +X is case +X.

use std::f64::consts::{PI, TAU};
use std::path::Path;
use std::sync::OnceLock;

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::OpType;
use serde::{Deserialize, Serialize};

use crate::bought::{self, Bought};
use crate::mesh::Solid;
use crate::profile::Profile;
use crate::shape::Transform;
use crate::{KernelError, Result, guarded, positive};

// ---------------------------------------------------------------------------
// Data model
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Family {
    RaspberryPi,
    Arduino,
    Esp32,
    Esp8266,
    Pico,
    Display,
    Sensor,
    Module,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Accuracy {
    OfficialDrawing,
    MeasuredByThirdParty,
    Approximate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    UsbC,
    UsbMicro,
    UsbMini,
    UsbA,
    UsbB,
    Hdmi,
    MicroHdmi,
    MiniHdmi,
    Ethernet,
    AudioJack,
    BarrelJack,
    SdCard,
    GpioHeader,
    PinHeader,
    Button,
    Switch,
    Led,
    Screen,
    CameraConnector,
    Antenna,
    SensorWindow,
    HeatsinkKeepout,
    TerminalBlock,
    BatteryConnector,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Top,
    Bottom,
}

/// Where a plug, finger or eye reaches a component from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Exit {
    #[serde(rename = "+x")]
    PlusX,
    #[serde(rename = "-x")]
    MinusX,
    #[serde(rename = "+y")]
    PlusY,
    #[serde(rename = "-y")]
    MinusY,
    #[serde(rename = "up")]
    Up,
    #[serde(rename = "none")]
    None,
}

impl Exit {
    /// Index into per-side arrays ordered -x, +x, -y, +y.
    fn side_index(self) -> Option<usize> {
        match self {
            Exit::MinusX => Some(0),
            Exit::PlusX => Some(1),
            Exit::MinusY => Some(2),
            Exit::PlusY => Some(3),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub width: f64,
    pub depth: f64,
    pub thickness: f64,
    #[serde(default)]
    pub corner_radius: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hole {
    pub x: f64,
    pub y: f64,
    pub diameter: f64,
    #[serde(default)]
    pub plated: bool,
}

/// A rectangle on the board, in board coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub d: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    pub kind: ComponentKind,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub d: f64,
    pub h: f64,
    /// Gap between the board face and the part.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub z: f64,
    pub side: Side,
    pub exits: Exit,
    #[serde(default)]
    pub overhang: f64,
    /// Visible area of a screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<Area>,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CutoutShape {
    Round,
    Rect,
}

/// The hole a panel-mounted part needs. For `Round`, `width` is the diameter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelCutout {
    pub shape: CutoutShape,
    pub width: f64,
    pub depth: f64,
    #[serde(default)]
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub maker: String,
    pub family: Family,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub board: Board,
    #[serde(default)]
    pub holes: Vec<Hole>,
    #[serde(default)]
    pub components: Vec<Component>,
    #[serde(default)]
    pub max_height_top: f64,
    #[serde(default)]
    pub max_height_bottom: f64,
    pub source: String,
    pub accuracy: Accuracy,
    #[serde(default)]
    pub notes: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_cutout: Option<PanelCutout>,
}

/// Slack allowed when comparing data values that should agree.
const DATA_TOL: f64 = 0.05;

impl Component {
    /// How far the body sticks out past each board edge: -x, +x, -y, +y.
    pub fn protrusion(&self, board: &Board) -> [f64; 4] {
        [
            -self.x,
            self.x + self.w - board.width,
            -self.y,
            self.y + self.d - board.depth,
        ]
    }
}

impl Device {
    /// Tallest thing above the top face.
    pub fn top_height(&self) -> f64 {
        self.side_height(Side::Top, self.max_height_top)
    }

    /// Tallest thing below the underside.
    pub fn bottom_height(&self) -> f64 {
        self.side_height(Side::Bottom, self.max_height_bottom)
    }

    fn side_height(&self, side: Side, stated: f64) -> f64 {
        self.components
            .iter()
            .filter(|c| c.side == side)
            .map(|c| c.z + c.h)
            .fold(stated.max(0.0), f64::max)
    }
}

/// Check a device description. Returns one sentence per problem; empty means
/// the data is usable.
pub fn validate(dev: &Device) -> Vec<String> {
    let mut out = Vec::new();
    let id = &dev.id;
    let ok_id = !id.is_empty()
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !ok_id {
        out.push(format!("Device id \"{id}\" may only use lowercase letters, digits and dashes."));
    }
    let b = &dev.board;
    let good = |v: f64| v.is_finite() && v > 0.0;
    if !(good(b.width) && good(b.depth) && good(b.thickness)) {
        out.push(format!("{id}: board width, depth and thickness must be greater than 0."));
        return out;
    }
    if !(b.corner_radius.is_finite() && b.corner_radius >= 0.0)
        || b.corner_radius > b.width.min(b.depth) / 2.0 + DATA_TOL
    {
        out.push(format!("{id}: corner radius must be between 0 and half the shorter board side."));
    }
    if dev.source.trim().is_empty() {
        out.push(format!("{id}: add the source the dimensions come from."));
    }
    if !(dev.max_height_top.is_finite() && dev.max_height_top >= 0.0)
        || !(dev.max_height_bottom.is_finite() && dev.max_height_bottom >= 0.0)
    {
        out.push(format!("{id}: the maximum heights cannot be negative."));
    }
    for (i, h) in dev.holes.iter().enumerate() {
        let r = h.diameter / 2.0;
        if !(good(h.diameter) && h.x.is_finite() && h.y.is_finite()) {
            out.push(format!("{id}: hole {} needs a position and a diameter greater than 0.", i + 1));
        } else if h.x - r < -DATA_TOL
            || h.y - r < -DATA_TOL
            || h.x + r > b.width + DATA_TOL
            || h.y + r > b.depth + DATA_TOL
        {
            out.push(format!("{id}: hole {} lies outside the board outline.", i + 1));
        }
    }
    for c in &dev.components {
        let n = &c.name;
        if !(good(c.w) && good(c.d) && good(c.h) && c.x.is_finite() && c.y.is_finite())
            || !(c.z.is_finite() && c.z >= 0.0)
            || !(c.overhang.is_finite() && c.overhang >= 0.0)
        {
            out.push(format!("{id}: \"{n}\" needs a position and sizes greater than 0."));
            continue;
        }
        if c.exits == Exit::Up && c.side == Side::Bottom {
            out.push(format!("{id}: \"{n}\" is on the underside, so it cannot exit upward."));
        }
        let p = c.protrusion(b);
        let sides_out = p.iter().filter(|v| **v > DATA_TOL).count();
        let most = p.iter().copied().fold(0.0, f64::max);
        if p.iter().any(|v| *v > c.w.max(c.d) + DATA_TOL) || sides_out > 1 {
            out.push(format!("{id}: \"{n}\" may stick out past one board edge only."));
        } else if (most - c.overhang).abs() > DATA_TOL {
            out.push(format!(
                "{id}: \"{n}\" sticks out {most:.2} mm but its overhang says {:.2} mm.",
                c.overhang
            ));
        } else if let (Some(s), true) = (c.exits.side_index(), sides_out == 1)
            && p[s] <= DATA_TOL {
                out.push(format!("{id}: \"{n}\" sticks out past a different edge than it exits from."));
            }
        if let Some(a) = c.active {
            let inside = good(a.w)
                && good(a.d)
                && a.x >= c.x - DATA_TOL
                && a.y >= c.y - DATA_TOL
                && a.x + a.w <= c.x + c.w + DATA_TOL
                && a.y + a.d <= c.y + c.d + DATA_TOL;
            if !inside {
                out.push(format!("{id}: the active area of \"{n}\" must lie inside its footprint."));
            }
        }
        let stated = if c.side == Side::Top { dev.max_height_top } else { dev.max_height_bottom };
        if c.z + c.h > stated + DATA_TOL {
            out.push(format!("{id}: \"{n}\" is taller than the stated maximum height on its side."));
        }
    }
    if let Some(pc) = &dev.panel_cutout
        && !(good(pc.width) && good(pc.depth)) {
            out.push(format!("{id}: the panel cutout needs sizes greater than 0."));
        }
    out
}

// ---------------------------------------------------------------------------
// Library
// ---------------------------------------------------------------------------

macro_rules! embed {
    ($($id:literal),* $(,)?) => {
        &[$(($id, include_str!(concat!("../data/devices/", $id, ".json")))),*]
    };
}

/// (file stem, JSON text) of every device compiled into the program.
pub const EMBEDDED: &[(&str, &str)] = embed![
    "adafruit-bme280", "adafruit-feather-huzzah32", "adafruit-microsd", "adafruit-oled-096",
    "adafruit-st7789-13-tft", "adafruit-st7789-154-tft", "ai-thinker-esp32-cam",
    "arduino-leonardo", "arduino-mega-2560-r3", "arduino-micro", "arduino-mkr-wifi-1010",
    "arduino-nano-33-iot", "arduino-nano-esp32", "arduino-nano", "arduino-uno-r3",
    "arduino-uno-r4-minima", "arduino-uno-r4-wifi", "barrel-jack-panel-5521",
    "battery-holder-18650", "dht11-module", "dht22-bare", "dht22-module", "ds3231-zs042",
    "esp32-c3-devkitm-1", "esp32-c6-devkitc-1", "esp32-devkitc-v4", "esp32-s3-devkitc-1", "gy-521",
    "gy-bme280", "hc-sr04", "hc-sr501", "lcd1602-i2c", "lcd1602", "lcd2004-i2c", "lcd2004",
    "led-3mm", "led-5mm", "lolin-d1-mini", "lolin-s2-mini", "lolin-s3-mini", "m5stack-atom-lite",
    "m5stack-core-basic", "microsd-module", "nema17-face", "nodemcu-esp8266-amica",
    "oled-sh1106-13-i2c", "oled-ssd1306-096-i2c", "raspberry-pi-3b-plus", "raspberry-pi-4b",
    "raspberry-pi-5", "raspberry-pi-pico-2", "raspberry-pi-pico-w", "raspberry-pi-pico",
    "raspberry-pi-zero-2w", "raspberry-pi-zero-w", "relay-module-1ch", "relay-module-2ch",
    "relay-module-4ch", "rocker-switch-kcd1", "rocker-switch-kcd4", "seeed-xiao-esp32c3",
    "seeed-xiao-esp32s3", "sg90-servo", "tactile-switch-12x12", "tactile-switch-6x6",
    "tft-ili9341-24-spi", "tft-ili9341-28-spi", "tft-st7789-13-generic",
];

/// Read devices from JSON text: one object or an array of objects.
pub fn parse(json: &str) -> std::result::Result<Vec<Device>, String> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if value.is_array() {
        serde_json::from_value::<Vec<Device>>(value).map_err(|e| e.to_string())
    } else {
        serde_json::from_value::<Device>(value).map(|d| vec![d]).map_err(|e| e.to_string())
    }
}

/// The built-in devices, sorted by id. A file that fails to parse or to
/// validate is left out (the tests keep that from happening).
pub fn library() -> &'static [Device] {
    static LIB: OnceLock<Vec<Device>> = OnceLock::new();
    LIB.get_or_init(|| {
        let mut all: Vec<Device> = EMBEDDED
            .iter()
            .filter_map(|(_, text)| parse(text).ok())
            .flatten()
            .filter(|d| validate(d).is_empty())
            .collect();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all.dedup_by(|a, b| a.id == b.id);
        all
    })
}

/// Read every `*.json` in `path` (not its sub-folders). Returns the usable
/// devices and one sentence for each thing that went wrong.
pub fn load_folder(path: impl AsRef<Path>) -> (Vec<Device>, Vec<String>) {
    let path = path.as_ref();
    let mut devices: Vec<Device> = Vec::new();
    let mut problems = Vec::new();
    let entries = match std::fs::read_dir(path) {
        Ok(e) => e,
        Err(e) => {
            problems.push(format!("The device folder {} could not be read: {e}.", path.display()));
            return (devices, problems);
        }
    };
    let mut files: Vec<_> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();
    for file in files {
        let label = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) => {
                problems.push(format!("{label} could not be read: {e}."));
                continue;
            }
        };
        match parse(&text) {
            Err(e) => problems.push(format!("{label} is not a valid device file: {e}.")),
            Ok(list) => {
                for d in list {
                    let issues = validate(&d);
                    if !issues.is_empty() {
                        problems.extend(issues.into_iter().map(|i| format!("{label}: {i}")));
                    } else if devices.iter().any(|o| o.id == d.id) {
                        problems.push(format!("{label}: the id \"{}\" is used twice.", d.id));
                    } else {
                        devices.push(d);
                    }
                }
            }
        }
    }
    (devices, problems)
}

/// Lowercase letters and digits only, so "Pi 4B", "pi-4b" and "pi4b" agree.
fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Look a device up by id, name or alias in any list.
pub fn find_in<'a>(devices: &'a [Device], id_or_alias: &str) -> Option<&'a Device> {
    let q = squash(id_or_alias);
    if q.is_empty() {
        return None;
    }
    devices
        .iter()
        .find(|d| squash(&d.id) == q)
        .or_else(|| devices.iter().find(|d| squash(&d.name) == q))
        .or_else(|| devices.iter().find(|d| d.aliases.iter().any(|a| squash(a) == q)))
}

/// Look a built-in device up by id, name or alias.
pub fn find(id_or_alias: &str) -> Option<&'static Device> {
    find_in(library(), id_or_alias)
}

/// Devices matching every word of `text`, best match first.
pub fn search_in<'a>(devices: &'a [Device], text: &str) -> Vec<&'a Device> {
    let words: Vec<String> = text.split_whitespace().map(squash).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return devices.iter().collect();
    }
    let whole = squash(text);
    let mut hits: Vec<(u32, &Device)> = Vec::new();
    for d in devices {
        let family = serde_json::to_value(d.family)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let names: Vec<String> = std::iter::once(&d.id)
            .chain(std::iter::once(&d.name))
            .chain(d.aliases.iter())
            .map(|s| squash(s))
            .collect();
        let hay = format!("{} {} {}", names.join(" "), squash(&d.maker), squash(&family));
        if !words.iter().all(|w| hay.contains(w.as_str())) {
            continue;
        }
        let score = if names.contains(&whole) {
            0
        } else if names.iter().any(|n| n.starts_with(&whole)) {
            1
        } else if names.iter().any(|n| n.contains(&whole)) {
            2
        } else {
            3
        };
        hits.push((score, d));
    }
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
    hits.into_iter().map(|(_, d)| d).collect()
}

/// Built-in devices matching every word of `text`, best match first.
pub fn search(text: &str) -> Vec<&'static Device> {
    search_in(library(), text)
}

// ---------------------------------------------------------------------------
// Small geometry helpers
// ---------------------------------------------------------------------------

const ONE: Vec2 = Vec2 { x: 1.0, y: 1.0 };
const ROUND_SEGS: u32 = 32;

fn slab(cs: &CrossSection, z0: f64, z1: f64) -> Manifold {
    Manifold::extrude(&cs.to_polygons(), z1 - z0, 0, 0.0, ONE).translate(Vec3::new(0.0, 0.0, z0))
}

fn rect_cs(x0: f64, y0: f64, x1: f64, y1: f64) -> CrossSection {
    CrossSection::square_vec2(Vec2::new(x1 - x0, y1 - y0), true)
        .translate(Vec2::new((x0 + x1) / 2.0, (y0 + y1) / 2.0))
}

fn block(lo: [f64; 3], hi: [f64; 3]) -> Manifold {
    slab(&rect_cs(lo[0], lo[1], hi[0], hi[1]), lo[2], hi[2])
}

fn circle_cs(cx: f64, cy: f64, r: f64) -> CrossSection {
    let pts = (0..ROUND_SEGS)
        .map(|i| {
            let a = TAU * i as f64 / ROUND_SEGS as f64;
            Vec2::new(cx + r * a.cos(), cy + r * a.sin())
        })
        .collect();
    CrossSection::new(vec![pts])
}

/// Radius for a many-sided hole that must not be tighter than a true circle.
fn around(r: f64) -> f64 {
    r / (PI / ROUND_SEGS as f64).cos()
}

fn cylinder(cx: f64, cy: f64, r: f64, z0: f64, z1: f64) -> Manifold {
    slab(&circle_cs(cx, cy, r), z0, z1)
}

/// Rectangle centred on (cx, cy) with rounded corners.
fn rounded_cs(cx: f64, cy: f64, w: f64, d: f64, radius: f64) -> Result<CrossSection> {
    let cs = Profile::Rect { w, h: d, radius: radius.max(0.0) }.section(ROUND_SEGS)?;
    Ok(cs.translate(Vec2::new(cx, cy)))
}

fn union_all(parts: &[Manifold]) -> Option<Manifold> {
    match parts.len() {
        0 => None,
        1 => Some(parts[0].clone()),
        _ => Some(Manifold::batch_boolean(parts, OpType::Add)),
    }
}

fn lift(m: &Manifold, z: f64) -> Manifold {
    m.translate(Vec3::new(0.0, 0.0, z))
}

fn bad(msg: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(msg.into())
}

// ---------------------------------------------------------------------------
// Stand-in model
// ---------------------------------------------------------------------------

/// A simple model of the device for fit and collision checks: the board plate
/// with its holes and one block per component. Board coordinates, underside
/// at Z = 0.
pub fn device_solid(dev: &Device) -> Result<Solid> {
    guarded(|| {
        let b = &dev.board;
        let (w, d) = (positive("board width", b.width)?, positive("board depth", b.depth)?);
        let t = positive("board thickness", b.thickness)?;
        let mut outline = rounded_cs(w / 2.0, d / 2.0, w, d, b.corner_radius)?;
        let holes: Vec<CrossSection> = dev
            .holes
            .iter()
            .filter(|h| h.diameter.is_finite() && h.diameter > 0.0)
            .map(|h| circle_cs(h.x, h.y, around(h.diameter / 2.0)))
            .collect();
        if !holes.is_empty() {
            outline = outline.difference(&CrossSection::batch_boolean(&holes, OpType::Add));
        }
        let mut parts = vec![slab(&outline, 0.0, t)];
        // Blocks sink a hair into the plate so everything fuses into one body.
        let sink = (t / 4.0).min(0.05);
        for c in &dev.components {
            positive("component width", c.w)?;
            positive("component depth", c.d)?;
            positive("component height", c.h)?;
            let (z0, z1) = match c.side {
                Side::Top => (t + c.z.max(0.0), t + c.z.max(0.0) + c.h),
                Side::Bottom => (-c.z.max(0.0) - c.h, -c.z.max(0.0)),
            };
            let (z0, z1) = match (c.side, c.z > 0.0) {
                (_, true) => (z0, z1),
                (Side::Top, false) => (z0 - sink, z1),
                (Side::Bottom, false) => (z0, z1 + sink),
            };
            parts.push(block([c.x, c.y, z0], [c.x + c.w, c.y + c.d, z1]));
        }
        Solid::checked(union_all(&parts).ok_or(KernelError::Empty)?)
    })
}

/// The body to subtract from a panel of `panel_thickness` so the part mounts
/// in it: centred on the Z axis, running from below Z = 0 to above the panel.
/// `margin` widens the hole all round.
pub fn panel_cutout_solid(dev: &Device, panel_thickness: f64, margin: f64) -> Result<Solid> {
    guarded(|| {
        let pc = dev
            .panel_cutout
            .as_ref()
            .ok_or_else(|| bad(format!("{} is not a panel-mounted part, so it has no cutout", dev.name)))?;
        let t = positive("panel thickness", panel_thickness)?;
        if !(margin.is_finite() && margin >= 0.0) {
            return Err(bad("cutout margin cannot be negative"));
        }
        let cs = match pc.shape {
            CutoutShape::Round => circle_cs(0.0, 0.0, around(positive("cutout width", pc.width)? / 2.0 + margin)),
            CutoutShape::Rect => rect_cs(
                -positive("cutout width", pc.width)? / 2.0 - margin,
                -positive("cutout depth", pc.depth)? / 2.0 - margin,
                pc.width / 2.0 + margin,
                pc.depth / 2.0 + margin,
            ),
        };
        Solid::checked(slab(&cs, -1.0, t + 1.0))
    })
}

// ---------------------------------------------------------------------------
// Options
// ---------------------------------------------------------------------------

/// How the board is held at its mounting holes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PostStyle {
    /// Blind hole in the post for a self-tapping screw from above.
    PilotHole,
    /// Clearance hole through post and floor for a bolt and nut.
    ThroughHoleForBolt,
    /// A peg on the post that goes through the board hole; no screw.
    PegSnap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LidStyle {
    None,
    /// A plate that lies on the walls.
    Flat,
    /// A plate with a rim that drops inside the walls and locates it.
    Lipped,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EnclosureOptions {
    /// Wall thickness. For [`posts_and_cutouts`]: of the box being modified.
    pub wall: f64,
    /// Floor thickness; the lid is as thick.
    pub floor: f64,
    /// Gap between the board edge and the wall.
    pub clearance: f64,
    /// Board underside above the floor. `None`: 3 mm, or the tallest
    /// underside part plus 1 mm when that is more.
    pub standoff_height: Option<f64>,
    /// Post diameter. `None`: hole diameter plus 3 mm.
    pub standoff_outer: Option<f64>,
    /// Metric screw size (2.0, 2.5, 3.0 ...). `None`: the largest that
    /// passes through each hole.
    pub screw: Option<f64>,
    pub post_style: PostStyle,
    pub lid: LidStyle,
    /// Corner lugs with screws holding the lid.
    pub lid_screws: bool,
    /// Which component kinds get an opening. `None`: every component that
    /// has an exit direction.
    pub cutouts: Option<Vec<ComponentKind>>,
    /// Extra room around each opening.
    pub cutout_margin: f64,
    /// Space between the tallest component and the lid.
    pub top_clearance: f64,
    /// Outer corner radius of the case.
    pub corner_radius: f64,
    /// Openings as large as the plug, not the connector, where the wall
    /// would hold the plug off.
    pub plug_room: bool,
    /// Ventilation slots: in the lid, or in the floor when there is no lid.
    pub vents: bool,
    /// Loose caps over the buttons and light pipes over the lamps that point
    /// up, in round holes instead of plain openings.
    pub caps: bool,
}

impl Default for EnclosureOptions {
    fn default() -> Self {
        Self {
            wall: 2.0,
            floor: 2.0,
            clearance: 0.5,
            standoff_height: None,
            standoff_outer: None,
            screw: None,
            post_style: PostStyle::PilotHole,
            lid: LidStyle::Lipped,
            lid_screws: false,
            cutouts: None,
            cutout_margin: 0.5,
            top_clearance: 2.0,
            corner_radius: 2.0,
            plug_room: true,
            vents: false,
            caps: false,
        }
    }
}

/// Screw sizes the automatic choice picks from.
const SCREWS: [f64; 5] = [1.6, 2.0, 2.5, 3.0, 4.0];
/// Posts and rails reach this far into the floor so they fuse with it.
const ROOT: f64 = 0.05;
/// Material left under a blind pilot hole.
const SKIN: f64 = 0.8;
/// Gap between a lid rim and the wall, and the rim's thickness.
const LIP_FIT: f64 = 0.2;
const LIP_WALL: f64 = 1.2;
/// Width of the rails that carry a board without mounting holes.
const RAIL: f64 = 1.5;
/// Walls thinner than this beside an opening for a plug are left out.
const THIN: f64 = 1.2;
/// Gap kept between posts or rails and parts under the board.
const UNDER_GAP: f64 = 0.3;

/// Hole for a self-tapping screw in printed plastic.
fn pilot_diameter(screw: f64) -> f64 {
    const TABLE: [(f64, f64); 5] = [(1.6, 1.3), (2.0, 1.6), (2.5, 2.05), (3.0, 2.5), (4.0, 3.3)];
    TABLE
        .iter()
        .find(|(s, _)| (s - screw).abs() < 1e-6)
        .map(|(_, p)| *p)
        .unwrap_or(screw * 0.83)
}

/// A nut of this size, mm.
fn nut_thickness(screw: f64) -> f64 {
    crate::fasteners::MetricSize::from_diameter(screw).map_or(0.8 * screw, |s| crate::fasteners::info(s).nut_thickness)
}

fn clearance_diameter(screw: f64) -> f64 {
    screw + 0.4
}

fn check_options(o: &EnclosureOptions) -> Result<()> {
    positive("wall thickness", o.wall)?;
    positive("floor thickness", o.floor)?;
    let non_negative = |name: &str, v: f64| {
        if v.is_finite() && v >= 0.0 { Ok(()) } else { Err(bad(format!("{name} cannot be negative"))) }
    };
    non_negative("clearance", o.clearance)?;
    non_negative("cutout margin", o.cutout_margin)?;
    non_negative("top clearance", o.top_clearance)?;
    non_negative("corner radius", o.corner_radius)?;
    if let Some(h) = o.standoff_height {
        positive("standoff height", h)?;
    }
    if let Some(d) = o.standoff_outer {
        positive("standoff diameter", d)?;
    }
    if let Some(s) = o.screw
        && !(s.is_finite() && (1.0..=8.0).contains(&s)) {
            return Err(bad("screw size must be between M1 and M8"));
        }
    Ok(())
}

// ---------------------------------------------------------------------------
// Layout: where everything goes inside a cavity
// ---------------------------------------------------------------------------

/// One mounting post. Positions are relative to the inner floor centre.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PostPlan {
    pub x: f64,
    pub y: f64,
    /// Top of the post above the floor: where the board rests.
    pub height: f64,
    pub outer_diameter: f64,
    /// Diameter of the hole in the post; 0 for a peg.
    pub hole_diameter: f64,
    /// Diameter of the peg on top; 0 when there is none.
    pub peg_diameter: f64,
    /// Metric screw size; 0 for a peg.
    pub screw: f64,
    pub style: PostStyle,
}

/// One opening. `min`/`max` bound the window on the inner face it is cut in
/// (for `Up` on the underside of the lid), so one axis has zero extent.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CutoutPlan {
    pub component: String,
    pub kind: ComponentKind,
    /// Which wall (`±x`, `±y`) or the lid (`Up`).
    pub face: Exit,
    pub min: [f64; 3],
    pub max: [f64; 3],
    /// A round hole as wide as the window.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub round: bool,
}

/// Where a device sits in a cavity and what has to be added and cut for it.
/// Everything is relative to the inner floor centre.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FitReport {
    /// Places [`device_solid`] on its posts.
    pub board: Transform,
    /// Gap from the board edge to the wall: -x, +x, -y, +y.
    pub margins: [f64; 4],
    /// Free height above the tallest component.
    pub headroom: f64,
    /// Smallest cavity the device needs with these options: width, depth, height.
    pub required_inner: [f64; 3],
    /// Board underside above the floor.
    pub standoff_height: f64,
    pub posts: Vec<PostPlan>,
    /// True when the board rests on rails along its short edges because it
    /// has fewer than three mounting holes.
    pub rails: bool,
    pub cutouts: Vec<CutoutPlan>,
    /// The screws, and nuts, that hold the board on the posts.
    #[serde(skip)]
    pub buy: Vec<Bought>,
    /// Things the user should know; one sentence each.
    pub warnings: Vec<String>,
}

struct Laid {
    report: FitReport,
    /// Posts, pegs and rails.
    add: Vec<Manifold>,
    /// Screw holes in the posts (and through the floor for bolts).
    holes: Vec<Manifold>,
}

/// Room the device needs on each side beyond the board outline because a
/// part sticks out there and gets no opening: -x, +x, -y, +y.
fn side_room(dev: &Device, opts: &EnclosureOptions) -> [f64; 4] {
    let mut room = [0.0f64; 4];
    for c in &dev.components {
        let p = c.protrusion(&dev.board);
        for s in 0..4 {
            if p[s] > 1e-9 && !(wants_cutout(c, opts) && c.exits.side_index() == Some(s)) {
                room[s] = room[s].max(p[s]);
            }
        }
    }
    room
}

fn wants_cutout(c: &Component, opts: &EnclosureOptions) -> bool {
    c.exits != Exit::None && opts.cutouts.as_ref().is_none_or(|kinds| kinds.contains(&c.kind))
}

fn standoff_for(dev: &Device, opts: &EnclosureOptions) -> Result<f64> {
    let under = dev.bottom_height();
    match opts.standoff_height {
        // Lower than this and the parts under the board sit in the floor.
        Some(h) if h < under - 1e-9 => Err(bad(format!(
            "standoff height {} mm leaves no room for the parts under the board, which need {} mm; use at least that, or leave it out",
            mm(h),
            mm(under)
        ))),
        Some(h) => Ok(h),
        None => Ok((under + 1.0).max(3.0)),
    }
}

/// Free height the tallest part and the plugs need above the board. A plug
/// is often taller than a small board with all its parts.
fn above_board(dev: &Device, opts: &EnclosureOptions, room: &[f64; 4]) -> f64 {
    let plugs = dev.components.iter().filter(|c| opts.plug_room && wants_cutout(c, opts)).filter_map(|c| {
        let s = c.exits.side_index()?;
        let out = opts.clearance + opts.wall + room[s] - c.protrusion(&dev.board)[s];
        let [_, hi] = crate::plugs::face(dev, c)?;
        (out > crate::plugs::SLACK).then_some(hi[1] - dev.board.thickness + opts.cutout_margin)
    });
    plugs.fold(dev.top_height() + opts.top_clearance, f64::max)
}

fn mm(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Work out the layout of `dev` in a cavity of the given inner size.
fn lay_out(dev: &Device, opts: &EnclosureOptions, inner: [f64; 3], exact: bool) -> Result<Laid> {
    check_options(opts)?;
    let issues = validate(dev);
    if let Some(first) = issues.first() {
        return Err(bad(format!("the device data needs fixing first: {first}")));
    }
    let b = &dev.board;
    let (bw, bd, t) = (b.width, b.depth, b.thickness);
    let [iw, idp, ih] = inner;
    let standoff = standoff_for(dev, opts)?;
    let top = dev.top_height();
    let room = side_room(dev, opts);
    let need = [bw + room[0] + room[1], bd + room[2] + room[3], standoff + t + top];
    let required = [
        need[0] + 2.0 * opts.clearance,
        need[1] + 2.0 * opts.clearance,
        standoff + t + above_board(dev, opts, &room),
    ];
    let name = &dev.name;
    if !exact {
        for v in inner {
            positive("inner box size", v)?;
        }
        if iw < need[0] - 1e-9 || idp < need[1] - 1e-9 {
            return Err(bad(format!(
                "the box is too small for {name}: make the inside at least {} x {} mm (it is {} x {} mm)",
                mm(required[0]), mm(required[1]), mm(iw), mm(idp)
            )));
        }
        if ih < need[2] - 1e-9 {
            return Err(bad(format!(
                "the box is too low for {name}: make the inside at least {} mm high (it is {} mm)",
                mm(required[2]), mm(ih)
            )));
        }
    }
    // Share spare room equally between opposite sides.
    let spare = [(iw - need[0]) / 2.0, (idp - need[1]) / 2.0];
    let margins = [room[0] + spare[0], room[1] + spare[0], room[2] + spare[1], room[3] + spare[1]];
    let (ox, oy) = (-iw / 2.0 + margins[0], -idp / 2.0 + margins[2]);
    let mut warnings = Vec::new();
    if !exact {
        if spare[0] < opts.clearance - 1e-9 || spare[1] < opts.clearance - 1e-9 {
            warnings.push(format!(
                "The board has less than the {} mm clearance to the walls; it may be a tight fit.",
                mm(opts.clearance)
            ));
        }
        if ih - need[2] < opts.top_clearance - 1e-9 {
            warnings.push(format!(
                "Only {} mm is left above the tallest part.",
                mm(ih - need[2])
            ));
        }
    }

    // Posts under the mounting holes.
    let mut add = Vec::new();
    let mut holes = Vec::new();
    let mut posts = Vec::new();
    let mut buy = Vec::new();
    let peg_rise = (top + 0.2).min(1.0);
    let mut too_small = false;
    let mut trimmed = 0;
    for h in &dev.holes {
        let (x, y) = (ox + h.x, oy + h.y);
        let auto = SCREWS.iter().copied().filter(|s| *s <= h.diameter + DATA_TOL).fold(0.0, f64::max);
        let (style, screw) = match (opts.post_style, opts.screw) {
            (PostStyle::PegSnap, _) => (PostStyle::PegSnap, 0.0),
            (style, Some(s)) => {
                if s > h.diameter + DATA_TOL {
                    let hint = if auto > 0.0 { format!("choose M{} or smaller", mm(auto)) } else { "use pegs instead".into() };
                    return Err(bad(format!(
                        "an M{} screw does not pass through the {} mm mounting holes of {name}: {hint}",
                        mm(s), mm(h.diameter)
                    )));
                }
                (style, s)
            }
            (style, None) if auto > 0.0 => (style, auto),
            (_, None) => {
                too_small = true;
                (PostStyle::PegSnap, 0.0)
            }
        };
        let hole_d = match style {
            PostStyle::PilotHole => pilot_diameter(screw),
            PostStyle::ThroughHoleForBolt => clearance_diameter(screw),
            PostStyle::PegSnap => 0.0,
        };
        let peg_d = if style == PostStyle::PegSnap { (h.diameter - 0.3).max(h.diameter * 0.7) } else { 0.0 };
        // Parts under the board (pin rows, card slots) limit how wide the
        // post can be. It shrinks to fit, and whatever still reaches under
        // such a part is cut away.
        let below: Vec<&Component> = dev.components.iter().filter(|c| c.side == Side::Bottom).collect();
        let free = below
            .iter()
            .map(|c| {
                let (nx, ny) = (h.x.clamp(c.x, c.x + c.w), h.y.clamp(c.y, c.y + c.d));
                (nx - h.x).hypot(ny - h.y) - UNDER_GAP
            })
            .fold(f64::INFINITY, f64::min);
        let least = (hole_d + 1.6).max(h.diameter + 0.8);
        let wanted = opts.standoff_outer.unwrap_or(h.diameter + 3.0).max(least);
        let outer = wanted.min((2.0 * free).max(least));
        let mut post = cylinder(x, y, outer / 2.0, -ROOT.min(opts.floor / 2.0), standoff);
        if 2.0 * free < outer {
            let near: Vec<Manifold> = below
                .iter()
                .map(|c| {
                    block(
                        [ox + c.x - UNDER_GAP, oy + c.y - UNDER_GAP, -1.0],
                        [ox + c.x + c.w + UNDER_GAP, oy + c.y + c.d + UNDER_GAP, standoff + 1.0],
                    )
                })
                .collect();
            if let Some(k) = union_all(&near) {
                post = post.difference(&k);
            }
            trimmed += 1;
        }
        if !post.is_empty() {
            add.push(post);
        }
        match style {
            PostStyle::PilotHole => {
                let into_floor = (opts.floor - SKIN).max(0.0);
                holes.push(cylinder(x, y, hole_d / 2.0, -into_floor, standoff + 0.5));
            }
            PostStyle::ThroughHoleForBolt => {
                holes.push(cylinder(x, y, hole_d / 2.0, -opts.floor - 1.0, standoff + 0.5));
            }
            PostStyle::PegSnap => {
                // A part lying over the hole stops the peg short of the top face.
                let covered = dev.components.iter().any(|c| {
                    c.side == Side::Top && {
                        let (nx, ny) = (h.x.clamp(c.x, c.x + c.w), h.y.clamp(c.y, c.y + c.d));
                        (nx - h.x).hypot(ny - h.y) < h.diameter / 2.0
                    }
                });
                let peg_top = if covered { t - (t / 2.0).min(0.1) } else { t + peg_rise };
                add.push(cylinder(x, y, peg_d / 2.0, standoff - ROOT.min(standoff / 2.0), standoff + peg_top));
            }
        }
        match style {
            PostStyle::PilotHole => bought::add(&mut buy, &[bought::tapping(screw, t, standoff + (opts.floor - SKIN).max(0.0), 1)]),
            // Through the board, the post and the floor, into a nut below.
            PostStyle::ThroughHoleForBolt => bought::add(&mut buy, &bought::bolted(screw, t + standoff + opts.floor + nut_thickness(screw), 1)),
            PostStyle::PegSnap => {}
        }
        posts.push(PostPlan {
            x,
            y,
            height: standoff,
            outer_diameter: outer,
            hole_diameter: hole_d,
            peg_diameter: peg_d,
            screw,
            style,
        });
    }
    if trimmed > 0 {
        warnings.push(format!(
            "{trimmed} mounting post(s) are cut back to clear parts under the board; they support the board on one side of the hole only."
        ));
    }
    if too_small {
        warnings.push("Some mounting holes are too small for a screw, so those posts carry a peg instead.".into());
    }

    // A board with fewer than three holes rests on rails under its short
    // edges, cut away wherever an underside part is in the way.
    let rails = dev.holes.len() < 3;
    if rails {
        let along_y = bw >= bd;
        let (len_across, lo_m, hi_m) = if along_y { (bw, margins[0], margins[1]) } else { (bd, margins[2], margins[3]) };
        let rail = RAIL.min(len_across / 4.0);
        // Reach the wall when it is close, so the rail is part of it.
        let reach = |m: f64| if m <= 1.0 + 1e-9 { m + ROOT } else { 1.0 };
        let z0 = -ROOT.min(opts.floor / 2.0);
        let mut bars = Vec::new();
        if along_y {
            bars.push(block([ox - reach(lo_m), oy, z0], [ox + rail, oy + bd, standoff]));
            bars.push(block([ox + bw - rail, oy, z0], [ox + bw + reach(hi_m), oy + bd, standoff]));
        } else {
            bars.push(block([ox, oy - reach(lo_m), z0], [ox + bw, oy + rail, standoff]));
            bars.push(block([ox, oy + bd - rail, z0], [ox + bw, oy + bd + reach(hi_m), standoff]));
        }
        let keep_out: Vec<Manifold> = dev
            .components
            .iter()
            .filter(|c| c.side == Side::Bottom)
            .map(|c| {
                block(
                    [ox + c.x - UNDER_GAP, oy + c.y - UNDER_GAP, -1.0],
                    [ox + c.x + c.w + UNDER_GAP, oy + c.y + c.d + UNDER_GAP, standoff + 1.0],
                )
            })
            .collect();
        let mut body = Manifold::batch_boolean(&bars, OpType::Add);
        if let Some(k) = union_all(&keep_out) {
            body = body.difference(&k);
        }
        if body.is_empty() {
            warnings.push("Parts under the board leave no room for support rails; the board rests on those parts.".into());
        } else {
            add.push(body);
        }
        if dev.holes.is_empty() {
            warnings.push("This board has no mounting holes: it rests on two rails and needs the lid, glue or tape to hold it down.".into());
        }
    }

    // Openings.
    let m = opts.cutout_margin;
    let face_at = [-iw / 2.0, iw / 2.0, -idp / 2.0, idp / 2.0];
    let mut cutouts = Vec::new();
    let mut widened = Vec::new();
    for c in dev.components.iter().filter(|c| wants_cutout(c, opts)) {
        let (z0, z1) = match c.side {
            Side::Top => (standoff + t + c.z - m, standoff + t + c.z + c.h + m),
            Side::Bottom => ((standoff - c.z - c.h - m).max(0.0), standoff - c.z + m),
        };
        let (x0, x1) = (ox + c.x - m, ox + c.x + c.w + m);
        let (y0, y1) = (oy + c.y - m, oy + c.y + c.d + m);
        match c.exits.side_index() {
            Some(s) => {
                let f = face_at[s];
                let (mut min, mut max) = if s < 2 { ([f, y0, z0], [f, y1, z1]) } else { ([x0, f, z0], [x1, f, z1]) };
                let p = c.protrusion(b)[s];
                let gap = margins[s] - p;
                // A wall this far in front of the mouth stops the body of
                // the plug, so the body has to pass through it.
                let plug = crate::plugs::face(dev, c).filter(|_| opts.plug_room && gap + opts.wall > crate::plugs::SLACK);
                if let Some([lo, hi]) = plug {
                    let (across, from) = if s < 2 { (1, oy) } else { (0, ox) };
                    min[across] = min[across].min(from + lo[0] - m);
                    max[across] = max[across].max(from + hi[0] + m);
                    min[2] = min[2].min(standoff + lo[1] - m);
                    max[2] = max[2].max(standoff + hi[1] + m);
                    // No strip that is too thin to print above or below it.
                    if standoff + lo[1] < 0.0 {
                        // A notch in the edge of the floor.
                        min[2] = -opts.floor - 1.0;
                    } else if min[2] < THIN {
                        min[2] = 0.0;
                    }
                    if standoff + hi[1] > ih + 1e-9 && opts.lid != LidStyle::None {
                        warnings.push(format!(
                            "The plug of \"{}\" is taller than the inside: make it {} mm higher, or the top stops the plug.",
                            c.name, mm(standoff + hi[1] - ih)
                        ));
                    }
                    if max[2] > ih - THIN {
                        max[2] = ih.max(z1);
                    }
                    widened.push(cutouts.len());
                }
                cutouts.push(CutoutPlan { component: c.name.clone(), kind: c.kind, face: c.exits, min, max, round: false });
                if gap > 3.0 && plug.is_none() {
                    warnings.push(format!(
                        "\"{}\" sits {} mm behind the wall; a plug may not reach it.",
                        c.name, mm(gap)
                    ));
                } else if p > margins[s] + 1e-9 {
                    warnings.push(format!(
                        "\"{}\" reaches {} mm into its wall opening, so the board goes in tilted, that edge first.",
                        c.name, mm(p - margins[s])
                    ));
                }
            }
            None if opts.lid != LidStyle::None => {
                let a = c.active.unwrap_or(Area { x: c.x, y: c.y, w: c.w, d: c.d });
                cutouts.push(CutoutPlan {
                    component: c.name.clone(),
                    kind: c.kind,
                    face: Exit::Up,
                    min: [ox + a.x - m, oy + a.y - m, ih],
                    max: [ox + a.x + a.w + m, oy + a.y + a.d + m, ih],
                    round: false,
                });
            }
            None => {}
        }
    }

    // Nor between two openings.
    for i in widened {
        for j in 0..cutouts.len() {
            if i == j || cutouts[i].face != cutouts[j].face || cutouts[i].min[2] >= cutouts[j].max[2] || cutouts[j].min[2] >= cutouts[i].max[2] {
                continue;
            }
            let across = if cutouts[i].face.side_index() < Some(2) { 1 } else { 0 };
            let between = cutouts[j].min[across] - cutouts[i].max[across];
            if between > 0.0 && between < THIN {
                cutouts[i].max[across] = cutouts[j].min[across];
            }
            let between = cutouts[i].min[across] - cutouts[j].max[across];
            if between > 0.0 && between < THIN {
                cutouts[i].min[across] = cutouts[j].max[across];
            }
        }
    }

    Ok(Laid {
        report: FitReport {
            board: Transform::at([ox, oy, standoff]),
            margins,
            headroom: ih - need[2],
            required_inner: required,
            standoff_height: standoff,
            posts,
            rails,
            cutouts,
            buy,
            warnings,
        },
        add,
        holes,
    })
}

/// The body that cuts one opening. `inward` and `outward` say how far it
/// reaches from the inner face on each side.
fn cutter(c: &CutoutPlan, inward: f64, outward: f64) -> Manifold {
    let (mut lo, mut hi) = (c.min, c.max);
    match c.face {
        Exit::MinusX => {
            lo[0] -= outward;
            hi[0] += inward;
        }
        Exit::PlusX => {
            lo[0] -= inward;
            hi[0] += outward;
        }
        Exit::MinusY => {
            lo[1] -= outward;
            hi[1] += inward;
        }
        Exit::PlusY => {
            lo[1] -= inward;
            hi[1] += outward;
        }
        Exit::Up | Exit::None => {
            lo[2] -= inward;
            hi[2] += outward;
        }
    }
    if c.round {
        return cylinder((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, around((hi[0] - lo[0]) / 2.0), lo[2], hi[2]);
    }
    block(lo, hi)
}

/// Check whether `device` fits a box whose cavity is `inner_width` (X) by
/// `inner_depth` (Y) by `inner_height`, and plan the posts and openings.
/// The board is centred and not rotated. A box that is too small is an error
/// that says how big it has to be.
pub fn fit_into(
    inner_width: f64,
    inner_depth: f64,
    inner_height: f64,
    device: &Device,
    options: &EnclosureOptions,
) -> Result<FitReport> {
    guarded(|| Ok(lay_out(device, options, [inner_width, inner_depth, inner_height], false)?.report))
}

/// What to add to and cut from an existing box so it takes the device.
/// Apply as `(box ∪ add) − subtract`.
#[derive(Clone)]
pub struct Features {
    /// Posts, pegs and rails. They start 0.05 mm inside the floor so the
    /// union fuses them with it.
    pub add: Option<Solid>,
    /// Screw holes and openings. Wall openings reach `options.wall` + 1 mm
    /// outward, lid openings `options.floor` + 1 mm upward.
    pub subtract: Option<Solid>,
    pub report: FitReport,
}

/// The solids for [`fit_into`]'s plan, relative to the box's inner floor
/// centre. `options.wall` and `options.floor` must be the wall and floor (and
/// lid) thickness of the box, so the cuts go all the way through.
pub fn posts_and_cutouts(
    inner_width: f64,
    inner_depth: f64,
    inner_height: f64,
    device: &Device,
    options: &EnclosureOptions,
) -> Result<Features> {
    guarded(|| {
        let laid = lay_out(device, options, [inner_width, inner_depth, inner_height], false)?;
        let mut cuts = laid.holes.clone();
        for c in &laid.report.cutouts {
            let out = if c.face == Exit::Up { options.floor + 1.0 } else { options.wall + 1.0 };
            cuts.push(cutter(c, 0.01, out));
        }
        let wrap = |m: Option<Manifold>| m.map(Solid::checked).transpose();
        Ok(Features {
            add: wrap(union_all(&laid.add))?,
            subtract: wrap(union_all(&cuts))?,
            report: laid.report,
        })
    })
}

// ---------------------------------------------------------------------------
// Complete enclosure
// ---------------------------------------------------------------------------

/// One printable part of a case.
#[derive(Clone)]
pub struct EnclosurePart {
    /// "base", "lid", or "button cap" or "light pipe" and what it is for.
    pub name: String,
    /// Print orientation: resting on Z = 0, centred on the Z axis.
    pub solid: Solid,
    /// Moves `solid` to its place in the assembled case.
    pub position_hint: Transform,
}

impl EnclosurePart {
    /// The part where it sits in the assembled case.
    pub fn assembled(&self) -> Solid {
        self.solid.transformed(&self.position_hint.matrix())
    }
}

#[derive(Clone)]
pub struct Enclosure {
    /// The base first, then the lid when one was asked for, then loose parts.
    pub parts: Vec<EnclosurePart>,
    /// Places [`device_solid`] on its posts, in the base's coordinates.
    pub board: Transform,
    /// Inner cavity: width, depth, height.
    pub inner: [f64; 3],
    /// Outer size of the assembled case: width, depth, height (lugs for lid
    /// screws stick out beyond width and depth).
    pub outer: [f64; 3],
    /// The layout, relative to the inner floor centre, which is at
    /// `[0, 0, floor]` in the base's coordinates.
    pub layout: FitReport,
    /// The screws that hold the lid.
    pub lid_screws: Vec<Bought>,
}

/// Build a case around `device`: a tray with a post under every mounting
/// hole, wall openings where edge connectors exit and, with a lid, openings
/// above buttons, LEDs and screens.
pub fn enclosure(device: &Device, options: &EnclosureOptions) -> Result<Enclosure> {
    guarded(|| build_enclosure(device, options))
}

fn build_enclosure(dev: &Device, o: &EnclosureOptions) -> Result<Enclosure> {
    check_options(o)?;
    let room = side_room(dev, o);
    let standoff = standoff_for(dev, o)?;
    let iw = dev.board.width + room[0] + room[1] + 2.0 * o.clearance;
    let idp = dev.board.depth + room[2] + room[3] + 2.0 * o.clearance;
    let ih = standoff + dev.board.thickness + above_board(dev, o, &room);
    let laid = lay_out(dev, o, [iw, idp, ih], true)?;
    let mut report = laid.report;

    let (fl, wall) = (o.floor, o.wall);
    let top = fl + ih;
    let (ow, od) = (iw + 2.0 * wall, idp + 2.0 * wall);
    // The cavity corners may be rounded only as far as the board corner
    // still clears them.
    // (A part that sticks out may sit right in a corner, so then only the
    // clearance counts.)
    let rb = if room.iter().all(|r| *r < 1e-9) { dev.board.corner_radius.max(0.0) } else { 0.0 };
    let c = o.clearance;
    let limit = ((c + rb) * 2f64.sqrt() - rb) / (2f64.sqrt() - 1.0);
    let r_out = o.corner_radius.min(ow.min(od) / 2.0);
    let r_in = (r_out - wall).min(limit).clamp(0.0, iw.min(idp) / 2.0);

    // Lid screws go into lugs at the corners, outside the cavity, so they
    // can never meet the board.
    let lid_screws = o.lid_screws && o.lid != LidStyle::None;
    let lid_screw = o.screw.unwrap_or(2.5).max(2.0);
    let lug_pilot = pilot_diameter(lid_screw);
    let lug_off = clearance_diameter(lid_screw) / 2.0 + 0.4;
    let lug_r = clearance_diameter(lid_screw) / 2.0 + 1.8;
    let lug_at: Vec<(f64, f64)> = if lid_screws {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .iter()
            .map(|(sx, sy)| (sx * (iw / 2.0 + lug_off), sy * (idp / 2.0 + lug_off)))
            .collect()
    } else {
        Vec::new()
    };
    let mut footprint = rounded_cs(0.0, 0.0, ow, od, r_out)?;
    if lid_screws {
        let mut all = vec![footprint];
        all.extend(lug_at.iter().map(|(x, y)| circle_cs(*x, *y, lug_r)));
        footprint = CrossSection::batch_boolean(&all, OpType::Add);
    }
    let cavity_cs = rounded_cs(0.0, 0.0, iw, idp, r_in)?;

    let mut caps = Vec::new();
    if o.caps && o.lid != LidStyle::None {
        caps = crate::caps::plan(dev, o, report.board.pos, [iw, idp, ih], &cavity_cs, &mut report.cutouts, &mut report.warnings)?;
    }
    let collars: Vec<CrossSection> = caps.iter().map(crate::caps::collar_room).collect::<Result<_>>()?;

    // Vent slots run along Y across the middle of the case.
    let mut slots = Vec::new();
    if o.vents {
        let count = ((iw * 0.6) / 5.0).floor() as i64;
        if count >= 1 && idp >= 10.0 {
            for i in 0..count {
                let x = (i as f64 - (count - 1) as f64 / 2.0) * 5.0;
                // A collar needs a whole lid over it.
                let slot = collars.iter().fold(rect_cs(x - 1.0, -idp * 0.3, x + 1.0, idp * 0.3), |s, c| s.difference(c));
                if !slot.is_empty() {
                    slots.push(slot);
                }
            }
        } else {
            report.warnings.push("The case is too small for ventilation slots.".into());
        }
    }
    let slot_body = |z0: f64, z1: f64| union_all(&slots.iter().map(|s| slab(s, z0, z1)).collect::<Vec<_>>());

    // Base.
    let reach_out = wall + lug_r * 2.0 + 2.0;
    let mut base = slab(&footprint, 0.0, top).difference(&slab(&cavity_cs, fl, top + 1.0));
    if o.lid == LidStyle::None
        && let Some(s) = slot_body(-1.0, fl + 1.0) {
            base = base.difference(&s);
        }
    if let Some(a) = union_all(&laid.add) {
        base = base.union(&lift(&a, fl));
    }
    let mut cuts: Vec<Manifold> = laid.holes.iter().map(|h| lift(h, fl)).collect();
    let side_cuts: Vec<&CutoutPlan> = report.cutouts.iter().filter(|c| c.face != Exit::Up).collect();
    cuts.extend(side_cuts.iter().map(|c| lift(&cutter(c, 0.01, reach_out), fl)));
    let lug_depth = (top - 1.0).min(8.0);
    cuts.extend(lug_at.iter().map(|(x, y)| cylinder(*x, *y, lug_pilot / 2.0, top - lug_depth, top + 1.0)));
    if let Some(cut) = union_all(&cuts) {
        base = base.difference(&cut);
    }
    let mut parts = vec![EnclosurePart {
        name: "base".into(),
        solid: Solid::checked(base)?,
        position_hint: Transform::default(),
    }];

    // Lid, built where it sits and then turned over for printing.
    let mut outer_h = top;
    if o.lid != LidStyle::None {
        let lt = fl;
        outer_h = top + lt;
        let mut lid = slab(&footprint, top, top + lt);
        let mut lip_depth = 0.0;
        if o.lid == LidStyle::Lipped {
            // The rim stays above the tallest component.
            lip_depth = (o.top_clearance - 0.3).min(2.5);
            if lip_depth < 0.6 {
                return Err(bad("a lipped lid needs a top clearance of at least 0.9 mm"));
            }
            let (lw, ld) = (iw - 2.0 * LIP_FIT, idp - 2.0 * LIP_FIT);
            if lw <= 1.0 || ld <= 1.0 {
                return Err(bad("the case is too small for a lipped lid; use a flat lid"));
            }
            let mut rim = rounded_cs(0.0, 0.0, lw, ld, (r_in - LIP_FIT).max(0.0))?;
            let (hw, hd) = (lw - 2.0 * LIP_WALL, ld - 2.0 * LIP_WALL);
            if hw > 1.0 && hd > 1.0 {
                rim = rim.difference(&rounded_cs(0.0, 0.0, hw, hd, (r_in - LIP_FIT - LIP_WALL).max(0.0))?);
            }
            lid = lid.union(&slab(&rim, top - lip_depth, top + lt.min(0.05)));
        }
        let mut lid_cuts: Vec<Manifold> = Vec::new();
        let reach_in = LIP_FIT + LIP_WALL + 0.2;
        for c in &report.cutouts {
            lid_cuts.push(lift(
                &if c.face == Exit::Up {
                    cutter(c, lip_depth + 0.1, lt + 1.0)
                } else {
                    cutter(c, reach_in, reach_out)
                },
                fl,
            ));
        }
        lid_cuts.extend(collars.iter().map(|c| slab(c, top - lip_depth - 1.0, top)));
        let clear_r = clearance_diameter(lid_screw) / 2.0;
        lid_cuts.extend(lug_at.iter().map(|(x, y)| cylinder(*x, *y, clear_r, top - 1.0, top + lt + 1.0)));
        if let Some(s) = slot_body(top - lip_depth - 1.0, top + lt + 1.0) {
            lid_cuts.push(s);
        }
        if let Some(cut) = union_all(&lid_cuts) {
            lid = lid.difference(&cut);
        }
        // Printed outer face down: turn over about X.
        let hint = Transform { pos: [0.0, 0.0, top + lt], rot_deg: [180.0, 0.0, 0.0] };
        let printed = Solid::checked(lid)?.transformed(&hint.matrix().inverse());
        parts.push(EnclosurePart { name: "lid".into(), solid: printed, position_hint: hint });
    }
    parts.extend(caps.into_iter().map(|c| EnclosurePart { name: c.name, solid: c.solid, position_hint: Transform::at([c.at[0], c.at[1], c.at[2] + fl]) }));

    let seat = report.board.pos;
    Ok(Enclosure {
        parts,
        board: Transform::at([seat[0], seat[1], seat[2] + fl]),
        inner: [iw, idp, ih],
        outer: [ow, od, outer_h],
        layout: report,
        lid_screws: if lid_screws { vec![bought::tapping(lid_screw, fl, lug_depth, lug_at.len())] } else { Vec::new() },
    })
}
