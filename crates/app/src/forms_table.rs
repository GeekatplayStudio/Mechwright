//! What each form asks for: its fields with their limits and usual values,
//! and what is said beside a field when the numbers cannot work.

use gp_kernel::components;
use gp_kernel::fasteners::{MetricSize, info};
use gp_kernel::gears::{GearKind, GearSpec, mesh_pair};
use gp_kernel::glam::DVec3;
use gp_kernel::scene::{Document, Id};
use gp_kernel::shape::Shape;
use gp_kernel::springs::Problem;
use serde_json::{Map, Value, json};

use crate::i18n::{tr, trf};

pub type Values = Map<String, Value>;

/// The control a value is set with.
#[derive(Clone, Copy, PartialEq)]
pub enum Ctl {
    /// Millimetres, from and to.
    Mm(f64, f64),
    /// A gap per side, from and to: a kind of fit, or a number.
    Gap(f64, f64),
    /// The same around something bought: a shaft, a bearing.
    GapAround(f64, f64),
    /// A bought component of one of these kinds.
    Component(&'static [&'static str]),
    /// Any other number: from, to, and the unit after it.
    Num(f64, f64, &'static str),
    Count(i64, i64),
    /// Only odd numbers.
    Odd(i64, i64),
    Flag,
    /// One of these: the value and the locale key of its name. An empty
    /// value is left out.
    Choice(&'static [(&'static str, &'static str)]),
    /// One of these numbers, mm.
    Sizes(&'static [f64]),
    /// A thread size.
    Thread,
    /// Either, yes or no: the names of yes and no.
    Either(&'static str, &'static str),
    Color,
    Text,
    LongText,
    /// Words with commas between them.
    Tags,
    Point,
    /// Where a cable begins or ends: a connector, or a place.
    CableEnd,
    /// One of the six directions.
    Way,
    /// One of the three axes.
    Axis,
    /// A list of points, at least this many.
    Points(usize),
    Part,
    /// A part that turns on a hinge.
    TurningPart,
    /// A gear.
    Gear,
    /// A spring that is a part of its own.
    SpringPart,
    /// A part that was drawn and pulled up.
    DrawnPart,
    /// A component of the board that is chosen at `part`.
    OnBoard,
    /// Room around an axis: how wide, and from where to where along it.
    Room,
    Parts,
    Joint,
    /// A joint that follows another.
    LinkedJoint,
    Material,
    /// Sizes that add up to a gap, each with what it can be off by.
    Chain,
    /// A motion that repeats every turn: angles, and the value at each.
    Motion,
    /// The bins of a drawer, seen from above.
    Drawer,
    /// What materials, electricity and bought parts cost.
    Prices,
    /// A printing material, or a metal that springs are bought in.
    SpringMaterial,
    Folder,
    /// A file with this ending.
    File(&'static str),
    /// A photo.
    Photo,
    /// The sheet of paper in that photo, and what lies on it.
    Sheet,
    /// What makes it this thing and not another. Sent, but not shown.
    Fixed,
}

impl Ctl {
    /// The limits of a gap that a kind of fit can be chosen for.
    pub fn gap(self) -> Option<(f64, f64)> {
        if let Ctl::Gap(from, to) | Ctl::GapAround(from, to) = self { Some((from, to)) } else { None }
    }
}

#[derive(Clone, Copy)]
pub struct Field {
    /// The name of the value in the command.
    pub name: &'static str,
    /// The locale key of its name on the screen.
    pub label: &'static str,
    pub ctl: Ctl,
    /// Kept under More.
    pub more: bool,
    /// May be left to the program.
    pub auto: bool,
    /// Shown only while another field has one of these values. For a list
    /// of parts: `NONE` while it is empty, `SOME` while it is not.
    pub when: Option<(&'static str, &'static [&'static str])>,
}

const NONE: &[&str] = &["(none)"];
const SOME: &[&str] = &["(some)"];
/// While no part is chosen in another field.
const UNSET: &[&str] = &["(unset)"];
/// And while one is.
const SET: &[&str] = &["(set)"];

const fn f(name: &'static str, label: &'static str, ctl: Ctl) -> Field {
    Field { name, label, ctl, more: false, auto: false, when: None }
}

impl Field {
    const fn more(self) -> Field {
        Field { more: true, ..self }
    }
    const fn auto(self) -> Field {
        Field { auto: true, ..self }
    }
    const fn when(self, name: &'static str, values: &'static [&'static str]) -> Field {
        Field { when: Some((name, values)), ..self }
    }
    pub fn shown(&self, v: &Values) -> bool {
        self.when.is_none_or(|(name, values)| {
            let empty = v.get(name).and_then(Value::as_array).is_none_or(Vec::is_empty);
            match values {
                NONE => empty,
                SOME => !empty,
                UNSET => v.get(name).is_none_or(Value::is_null),
                SET => v.get(name).is_some_and(|n| !n.is_null()),
                _ => v.get(name).and_then(|now| if now == &Value::Bool(true) { Some("true") } else { now.as_str() }).is_some_and(|now| values.contains(&now)),
            }
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Does {
    /// Makes new parts. Their place is chosen in the form.
    Adds,
    /// Changes parts that are there.
    Changes,
    /// Changes nothing and gives an answer.
    Answers,
    /// Writes files.
    Writes,
}

/// What is wrong: the field, and what to do about it.
pub type Wrong = Option<(&'static str, String)>;

pub struct Spec {
    /// The command of the window that opens it.
    pub key: &'static str,
    /// The command of the API that does it.
    pub tool: &'static str,
    pub does: Does,
    /// The locale key of the main button.
    pub button: &'static str,
    pub fields: &'static [Field],
    pub check: fn(&Document, &Values) -> Wrong,
}

impl Spec {
    /// Whether a field has a meaning with these values. One that depends on
    /// a hidden field is hidden with it.
    pub fn shows(&self, field: &Field, v: &Values) -> bool {
        field.shown(v) && field.when.is_none_or(|(name, _)| self.fields.iter().find(|f| f.name == name).is_none_or(|f| f.shown(v)))
    }
}

const COLOR: Field = f("color", "form-color", Ctl::Color).more().auto();
const THICK: Field = f("thickness", "gear-thickness", Ctl::Mm(0.5, 200.0));
const BORE: Field = f("bore", "gear-bore", Ctl::Mm(0.0, 200.0));
const PIN: Field = f("pin_diameter", "form-pin", Ctl::Mm(0.5, 50.0));
const TOOTHED: &[&str] = &["gt2", "htd5m"];
const DISTANCE: Field = f("center_distance", "form-shaft-distance", Ctl::Mm(5.0, 2000.0)).when("shafts", NONE);
const ON_SHAFTS: Field = f("shafts", "form-on-shafts", Ctl::Parts).auto();
const MOVE_SECOND: Field = f("move_second", "form-move-second", Ctl::Flag).when("shafts", SOME);
const IDLER: Field = f("idler", "form-idler", Ctl::Flag).more();
const SIDES: Ctl = Ctl::Choice(&[("top", "side-top"), ("bottom", "side-bottom"), ("left", "side-left"), ("right", "side-right"), ("front", "side-front"), ("back", "side-back")]);
const CONNECTORS: Ctl = Ctl::Choice(&[
    ("usb-c", "plug-usb-c"),
    ("micro-usb", "plug-micro-usb"),
    ("mini-usb", "plug-mini-usb"),
    ("usb-a", "plug-usb-a"),
    ("hdmi", "plug-hdmi"),
    ("mini-hdmi", "plug-mini-hdmi"),
    ("micro-hdmi", "plug-micro-hdmi"),
    ("rj45", "plug-rj45"),
    ("sd", "plug-sd"),
    ("micro-sd", "plug-micro-sd"),
    ("audio-3.5", "plug-audio"),
    ("barrel-5.5", "plug-barrel"),
]);
const POSTS: &[Field] = &[
    f("size", "form-screw", Ctl::Thread),
    f("kind", "form-hole-for", Ctl::Choice(&[("heat_set", "hole-insert"), ("self_tap", "hole-self-tap"), ("through", "hole-through")])),
    f("height", "label-height", Ctl::Mm(2.0, 200.0)).auto(),
    f("wall", "form-wall-around", Ctl::Mm(0.9, 20.0)),
    COLOR,
];

/// What a spring is made of: printed, or bought of metal.
const SPRING_OF: Field = f("material", "form-material", Ctl::SpringMaterial);
const WIRE: Field = f("wire", "form-wire", Ctl::Mm(0.2, 20.0));
const OUTSIDE: Field = f("diameter", "form-outside", Ctl::Mm(2.0, 200.0));
const TURNS: Field = f("turns", "form-turns", Ctl::Num(1.0, 60.0, ""));
const MOVES: Field = f("travel", "form-movement", Ctl::Mm(0.0, 500.0));
const TWISTS: Field = f("travel", "form-twist", Ctl::Num(0.0, 7200.0, "°"));
const SECTION: Field = f("section", "form-section", Ctl::Choice(&[("flat", "wire-flat"), ("round", "wire-round")])).more();
const WIRE_HEIGHT: Field = f("wire_height", "form-wire-height", Ctl::Mm(0.2, 30.0)).more().auto().when("section", &["flat"]);
const TURN_GAP: Field = f("gap", "form-turn-gap", Ctl::Mm(0.1, 10.0)).more().auto();

const fn spec(key: &'static str, tool: &'static str, does: Does, button: &'static str, fields: &'static [Field], check: fn(&Document, &Values) -> Wrong) -> Spec {
    Spec { key, tool, does, button, fields, check }
}

fn fine(_: &Document, _: &Values) -> Wrong {
    None
}

const MOUNT: Field = f("mount", "form-mount", Ctl::Choice(&[("plate", "mount-plate"), ("face", "mount-face")]));
const HOLDER: Field = f("body", "form-holder", Ctl::Part).auto().when("mount", &["face"]);
const HOLDER_WAY: Field = f("direction", "form-goes-in", Ctl::Way).when("mount", &["face"]);
const WITH_SEAT: Field = f("seat", "form-seat", Ctl::Flag).when("mount", &["face"]);
const SEAT_ROOM: Field = f("clearance", "form-seat-fit", Ctl::GapAround(0.0, 1.0)).when("mount", &["face"]).more();
const STOCK: Field = f("length", "label-length", Ctl::Mm(2.0, 3000.0));
const SHAFT: Field = f("bore", "form-on-shaft", Ctl::Mm(1.0, 60.0));
const SHAFT_FIT: Field = f("clearance", "form-shaft-fit", Ctl::GapAround(0.0, 1.0));
const SHAFT_SHAPE: Field = f("bore_kind", "form-shaft-shape", Ctl::Choice(&[("round", "shaft-round"), ("d", "shaft-d"), ("double_d", "shaft-double-d"), ("hex", "shaft-hex"), ("square", "shaft-square"), ("keyway", "shaft-keyway"), ("spline", "shaft-spline")])).more();
/// Room for the shaft where the play is another field.
const SHAFT_ROOM: Field = f("shaft_clearance", "form-shaft-room", Ctl::Mm(0.0, 1.0)).more().auto();
/// Shafts that can be printed: a key is a piece of its own.
const PRINTED_SHAFTS: Ctl = Ctl::Choice(&[("spline", "shaft-spline"), ("hex", "shaft-hex"), ("square", "shaft-square"), ("d", "shaft-d"), ("double_d", "shaft-double-d"), ("round", "shaft-round")]);
const SHAFT_FLAT: Field = f("shaft_flat", "gear-flat", Ctl::Mm(0.5, 60.0)).when("bore_kind", &["d", "double_d"]).more().auto();
const SCREW: Field = f("screw", "form-screw", Ctl::Thread);

/// A bought part of one size, on the plate or in a wall.
const fn bought(key: &'static str, button: &'static str, fields: &'static [Field]) -> Spec {
    spec(key, "add_component", Does::Adds, button, fields, held)
}

// Storage: containers, holders and grids.
const BOX_WIDTH: Field = f("width", "label-width", Ctl::Mm(10.0, 1000.0));
const BOX_DEPTH: Field = f("depth", "label-depth", Ctl::Mm(10.0, 1000.0));
const BOX_HEIGHT: Field = f("height", "label-height", Ctl::Mm(5.0, 1000.0));
const BOX_WALL: Field = f("wall", "label-wall", Ctl::Mm(0.8, 10.0)).more();
const ACROSS: Field = f("columns", "form-side-by-side", Ctl::Count(1, 30));
const ALONG: Field = f("rows", "form-rows-deep", Ctl::Count(1, 30));
const SCOOP: Field = f("scoop", "form-scoop", Ctl::Flag).more();
const TAB: Field = f("label", "form-label-tab", Ctl::Flag);
const HANG: Field = f("mount", "form-hangs-by", Ctl::Choice(&[("none", "hang-none"), ("screws", "hang-screws"), ("keyhole", "hang-keyhole"), ("opengrid", "hang-opengrid")]));
const HELD: Field = f("clearance", "form-room", Ctl::Gap(0.0, 2.0));
const KIND: Field = f("kind", "fastener-kind", Ctl::Fixed).more();
const FRAME: Field = f("frame", "form-face-frame", Ctl::Mm(2.0, 100.0));
const HOUSE_WALL: Field = f("wall", "label-wall", Ctl::Mm(1.0, 10.0)).more();
const TEST_PRINT: &[Field] = &[f("test", "form-test", Ctl::Fixed).more(), f("material", "form-material", Ctl::Material), COLOR];
const TILES: Field = f("columns", "form-tiles-across", Ctl::Count(1, 20));
const TILE_ROWS: Field = f("rows", "form-tiles-along", Ctl::Count(1, 20));
// Nozzles and adapters for hoses.
const HOSE_SIDES: Ctl = Ctl::Choice(&[("over", "hose-over"), ("into", "hose-into")]);
const HOSE: Field = f("hose", "form-hose", Ctl::Mm(5.0, 200.0));
const HOSE_SIDE: Field = f("side", "form-hose-side", HOSE_SIDES);
const CUFF: Field = f("cuff", "form-cuff", Ctl::Mm(8.0, 100.0)).more();
const HOSE_GAP: Field = f("clearance", "form-hose-gap", Ctl::Gap(0.0, 1.0)).more();
const HOSE_WALL: Field = f("wall", "label-wall", Ctl::Mm(1.2, 6.0)).more();
const HOSE_HOLD: Field = f("hold", "form-hose-hold", Ctl::Choice(&[("plain", "hose-plain"), ("taper", "hose-taper")])).more();
const RACK: &[Field] = &[
    KIND,
    f("size", "form-hole-size", Ctl::Mm(2.0, 120.0)),
    f("count", "form-side-by-side", Ctl::Count(1, 30)),
    f("slot", "form-slot-front", Ctl::Mm(0.0, 120.0)),
    HANG,
    HELD,
    f("spacing", "form-between", Ctl::Mm(1.6, 60.0)).more(),
    f("thickness", "form-shelf-thick", Ctl::Mm(3.0, 40.0)).more(),
    COLOR,
];

const JOINS: Ctl = Ctl::Choice(&[("pins", "join-pins"), ("pegs", "join-pegs"), ("clips", "join-clips"), ("dovetail", "join-dovetail"), ("magnets", "join-magnets"), ("none", "join-none")]);

pub const SPECS: &[Spec] = &[
    spec("add-planetary", "add_planetary_gears", Does::Adds, "do-add-gears", &[
        f("module", "gear-module", Ctl::Mm(0.5, 20.0)),
        f("sun_teeth", "form-sun-teeth", Ctl::Count(6, 120)),
        f("planet_teeth", "form-planet-teeth", Ctl::Count(6, 120)),
        f("planets", "form-planets", Ctl::Count(2, 8)),
        THICK,
        BORE.more(),
        f("rim", "form-rim", Ctl::Mm(1.0, 50.0)).more(),
        COLOR,
    ], planetary),
    spec("add-compound-gear", "add_compound_gear", Does::Adds, "gear-add", &[
        f("teeth_1", "form-wheel-low", Ctl::Count(6, 400)),
        f("teeth_2", "form-wheel-second", Ctl::Count(6, 400)),
        f("teeth_3", "form-wheel-third", Ctl::Count(0, 400)),
        f("module", "gear-module", Ctl::Mm(0.5, 20.0)),
        f("width", "form-tooth-width", Ctl::Mm(1.0, 200.0)),
        BORE,
        f("module_2", "form-module-second", Ctl::Mm(0.5, 20.0)).more().auto(),
        f("width_2", "form-width-second", Ctl::Mm(1.0, 200.0)).more().auto(),
        f("module_3", "form-module-third", Ctl::Mm(0.5, 20.0)).more().auto(),
        f("width_3", "form-width-third", Ctl::Mm(1.0, 200.0)).more().auto(),
        SHAFT_SHAPE, SHAFT_FLAT, SHAFT_ROOM,
        f("gap", "form-beside-wheel", Ctl::Mm(0.0, 20.0)).more(),
        f("backlash", "gear-backlash", Ctl::Mm(0.0, 1.0)).more().auto(),
        COLOR,
    ], compound),
    spec("add-boss", "add_boss", Does::Adds, "do-add-post", POSTS, post),
    spec("add-insert", "add_boss", Does::Adds, "do-add-post", POSTS, post),
    spec("add-board-outline", "import_board_outline", Does::Adds, "do-add-board", &[
        f("path", "form-board-file", Ctl::File("kicad_pcb")),
        THICK,
    ], fine),
    spec("add-connector", "cut_connector", Does::Changes, "do-cut-opening", &[
        f("kind", "form-connector", CONNECTORS),
        f("body", "form-into", Ctl::Part),
        f("position", "form-middle", Ctl::Point),
        f("direction", "form-through", Ctl::Way),
        f("clearance", "form-room", Ctl::Gap(0.0, 3.0)),
        f("depth", "form-cut-depth", Ctl::Mm(1.0, 200.0)).more(),
    ], fine),
    spec("add-fan", "cut_fan_mount", Does::Changes, "do-cut-fan", &[
        f("size", "form-fan-size", Ctl::Sizes(&[25.0, 30.0, 40.0, 50.0, 60.0, 80.0, 92.0, 120.0, 140.0])),
        f("body", "form-into", Ctl::Part),
        f("position", "form-middle", Ctl::Point),
        f("direction", "form-through", Ctl::Way),
        f("grille", "form-grille", Ctl::Flag),
        f("depth", "form-cut-depth", Ctl::Mm(1.0, 200.0)).more(),
    ], fine),
    spec("add-pin-hinge", "add_pin_hinge", Does::Adds, "do-add-hinge", &[
        f("length", "label-length", Ctl::Mm(5.0, 500.0)),
        f("leaf_width", "form-leaf", Ctl::Mm(2.0, 200.0)),
        THICK,
        f("knuckles", "form-knuckles", Ctl::Odd(3, 21)),
        PIN,
        f("clearance", "form-play", Ctl::Gap(0.1, 2.0)),
        COLOR,
    ], hinge),
    spec("add-dovetail", "add_dovetail", Does::Adds, "do-add-slide", &[
        f("length", "label-length", Ctl::Mm(2.0, 500.0)),
        f("width", "form-tail-width", Ctl::Mm(3.0, 200.0)),
        f("depth", "form-tail-depth", Ctl::Mm(0.5, 100.0)),
        f("angle", "form-angle", Ctl::Num(40.0, 85.0, "°")),
        f("clearance", "form-play", Ctl::Gap(0.0, 1.0)),
        COLOR,
    ], dovetail),
    spec("add-cam", "add_cam", Does::Adds, "do-add-cam", &[
        f("kind", "form-cam-kind", Ctl::Choice(&[("harmonic", "cam-harmonic"), ("eccentric", "cam-eccentric"), ("snail", "cam-snail")])),
        f("base_radius", "form-base-radius", Ctl::Mm(2.0, 200.0)),
        f("lift", "form-lift", Ctl::Mm(0.2, 100.0)),
        f("lobes", "form-lobes", Ctl::Count(1, 12)).when("kind", &["harmonic", "snail"]),
        THICK,
        BORE.more(),
        COLOR,
    ], cam),
    spec("add-curve-cam", "add_curve_cam", Does::Adds, "do-add-cam", &[
        f("points", "form-cam-curve", Ctl::Motion),
        f("between", "form-curve-between", Ctl::Choice(&[("stop", "between-stop"), ("through", "between-through"), ("straight", "between-straight")])),
        f("follower", "form-rides", Ctl::Choice(&[("roller", "rides-roller"), ("flat", "rides-flat")])),
        f("base_radius", "form-base-radius", Ctl::Mm(2.0, 500.0)),
        f("roller", "form-roller", Ctl::Mm(6.0, 100.0)).when("follower", &["roller"]),
        f("length", "form-follower-length", Ctl::Mm(4.0, 500.0)),
        THICK.more(),
        f("assembled", "form-together", Ctl::Flag).more(),
        BORE.more(),
        f("clearance", "form-pin-room", Ctl::Gap(0.0, 1.0)).more().when("follower", &["roller"]),
        COLOR,
    ], |_, v| bore_at_most(v, 2.0 * num(v, "base_radius") - 2.4)),
    spec("add-cam-follower", "add_cam_follower", Does::Adds, "do-add-follower", &[
        f("cam", "form-cam", Ctl::TurningPart),
        f("direction", "form-slides", Ctl::Way),
        f("follower", "form-rides", Ctl::Choice(&[("flat", "rides-flat"), ("roller", "rides-roller")])),
        f("length", "label-length", Ctl::Mm(2.0, 500.0)),
        f("width", "label-width", Ctl::Mm(1.0, 200.0)).when("follower", &["flat"]),
        f("roller", "form-roller", Ctl::Mm(6.0, 100.0)).when("follower", &["roller"]),
        f("clearance", "form-pin-room", Ctl::Gap(0.0, 1.0)).more().when("follower", &["roller"]),
        COLOR.more(),
    ], follower),
    spec("add-ratchet", "add_ratchet", Does::Adds, "do-add-ratchet", &[
        f("teeth", "gear-teeth", Ctl::Count(6, 120)),
        f("diameter", "form-wheel", Ctl::Mm(6.0, 500.0)),
        THICK,
        BORE,
        f("tooth_depth", "form-tooth-depth", Ctl::Mm(0.3, 100.0)).more().auto(),
        COLOR,
    ], ratchet),
    spec("add-geneva", "add_geneva", Does::Adds, "do-add-geneva", &[
        f("slots", "form-slots", Ctl::Count(3, 12)),
        f("crank_radius", "form-crank-radius", Ctl::Mm(3.0, 200.0)),
        THICK,
        BORE,
        PIN.more().auto(),
        f("clearance", "form-play", Ctl::Gap(0.0, 1.0)),
        COLOR,
    ], geneva),
    spec("add-escapement", "add_escapement", Does::Adds, "do-add-escapement", &[
        f("teeth", "gear-teeth", Ctl::Count(8, 60)),
        f("diameter", "form-wheel", Ctl::Mm(8.0, 500.0)),
        THICK,
        BORE,
        COLOR,
    ], escapement),
    spec("add-four-bar", "add_four_bar", Does::Adds, "do-add-linkage", &[
        f("crank", "form-crank", Ctl::Mm(2.0, 500.0)),
        f("coupler", "form-coupler", Ctl::Mm(4.0, 1000.0)),
        f("rocker", "form-rocker", Ctl::Mm(4.0, 1000.0)),
        f("ground", "form-ground", Ctl::Mm(4.0, 1000.0)),
        f("pen", "form-pen", Ctl::Flag),
        f("point_along", "form-point-along", Ctl::Mm(-1000.0, 1000.0)).when("pen", &["true"]),
        f("point_out", "form-point-out", Ctl::Mm(-1000.0, 1000.0)).when("pen", &["true"]),
        f("width", "form-bar-width", Ctl::Mm(3.5, 100.0)).more(),
        f("thickness", "form-bar-thickness", Ctl::Mm(0.8, 50.0)).more(),
        PIN.more(),
        COLOR,
    ], four_bar),
    spec("add-crank-slider", "add_crank_slider", Does::Adds, "do-add-linkage", &[
        f("crank", "form-crank", Ctl::Mm(2.0, 500.0)),
        f("rod", "form-rod", Ctl::Mm(5.0, 2000.0)),
        f("width", "form-bar-width", Ctl::Mm(3.5, 100.0)),
        f("thickness", "form-bar-thickness", Ctl::Mm(0.8, 50.0)),
        PIN,
        COLOR,
    ], crank_slider),
    spec("add-path-bar", "add_path_bar", Does::Adds, "do-add-bar", &[
        f("follow", "form-bar-along", Ctl::DrawnPart).auto(),
        f("points", "form-path", Ctl::Points(2)).when("follow", UNSET),
        f("section", "form-bar-section", Ctl::Choice(&[("round", "mouth-round"), ("rectangle", "tool-rect"), ("oval", "mouth-oval"), ("outline", "section-drawn")])),
        f("diameter", "label-diameter", Ctl::Mm(0.5, 200.0)).when("section", &["round"]),
        f("outline", "form-bar-outline", Ctl::DrawnPart).when("section", &["outline"]),
        f("width", "label-width", Ctl::Mm(0.2, 200.0)).when("section", &["rectangle", "oval"]),
        f("height", "label-height", Ctl::Mm(0.2, 200.0)).when("section", &["rectangle", "oval"]),
        f("bend", "form-bar-bend", Ctl::Mm(0.0, 1000.0)),
        f("closed", "form-bar-closed", Ctl::Flag).when("follow", UNSET).more(),
        f("raise", "form-bar-raise", Ctl::Mm(-1000.0, 1000.0)).when("follow", SET).more(),
        f("corner", "form-bar-corner", Ctl::Mm(0.0, 100.0)).when("section", &["rectangle"]).more(),
        f("turn", "form-bar-turn", Ctl::Num(-180.0, 180.0, "°")).more(),
        f("cut_from", "form-channel", Ctl::Part).more().auto(),
        COLOR,
    ], fine),
    spec("modify-follow", "add_following_plate", Does::Adds, "do-add-plate", &[
        f("of", "form-follow-of", Ctl::Part),
        f("height", "form-strip", Ctl::Mm(0.2, 200.0)),
        f("offset", "outline-outside", Ctl::Mm(-200.0, 200.0)),
        f("at", "form-follow-at", Ctl::Choice(&[("on_top", "follow-on-top"), ("inside", "follow-inside-top"), ("below", "follow-below"), ("same", "follow-same")])),
        f("width", "form-follow-rim", Ctl::Mm(0.4, 200.0)).auto(),
        f("gap", "form-gap", Ctl::Mm(-200.0, 200.0)).more(),
        f("holes", "outline-with-holes", Ctl::Flag).when("width", UNSET).more(),
        f("cutouts", "outline-with-cutouts", Ctl::Flag).when("width", UNSET).more(),
    ], fine),
    spec("add-cable", "lay_cable", Does::Adds, "do-lay-cable", &[
        f("from", "form-cable-from", Ctl::CableEnd),
        f("to", "form-cable-to", Ctl::CableEnd),
        f("diameter", "form-cable-thick", Ctl::Mm(0.3, 50.0)),
        f("through", "form-cable-through", Ctl::Parts).auto(),
        f("bend", "form-cable-bend", Ctl::Mm(0.2, 500.0)).more().auto(),
        f("gap", "form-cable-gap", Ctl::Mm(0.0, 50.0)).more(),
        f("cable", "form-cable-from", Ctl::Fixed).auto(),
        COLOR,
    ], cable),
    spec("add-hull", "add_hull", Does::Adds, "do-add-shape", &[
        f("points", "label-points", Ctl::Points(4)),
        COLOR,
    ], fine),
    spec("add-rock", "add_rock", Does::Adds, "do-add-rock", &[
        f("width", "label-width", Ctl::Mm(1.0, 1000.0)),
        f("depth", "label-depth", Ctl::Mm(1.0, 1000.0)),
        f("height", "label-height", Ctl::Mm(1.0, 1000.0)),
        f("roughness", "form-rough", Ctl::Num(0.0, 0.9, "")),
        f("seed", "form-seed", Ctl::Count(1, 9999)),
        f("facets", "form-facets", Ctl::Count(8, 400)).more(),
        COLOR,
    ], fine),
    spec("add-box-lid", "add_box_with_lid", Does::Adds, "do-add-box-lid", &[
        f("width", "label-width", Ctl::Mm(8.0, 1000.0)),
        f("depth", "label-depth", Ctl::Mm(8.0, 1000.0)),
        f("height", "label-height", Ctl::Mm(4.0, 1000.0)),
        f("wall", "label-wall", Ctl::Mm(0.8, 10.0)),
        f("rim", "form-lid-rim", Ctl::Mm(0.5, 50.0)).more(),
        f("clearance", "form-lid-gap", Ctl::Gap(0.0, 2.0)),
        f("assembled", "form-lid-on", Ctl::Flag).more(),
        COLOR,
    ], box_lid),
    spec("modify-circle", "circular_copy", Does::Changes, "do-copy", &[
        f("ids", "form-parts", Ctl::Parts),
        f("count", "form-copies", Ctl::Count(1, 100)),
        f("origin", "form-round", Ctl::Point),
        f("axis", "joint-axis", Ctl::Axis),
        f("angle", "form-covers", Ctl::Num(1.0, 360.0, "°")),
        f("linked", "props-copies-linked", Ctl::Flag),
    ], fine),
    spec("modify-snap", "snap_parts", Does::Changes, "do-move", &[
        f("part", "form-moves", Ctl::Part),
        f("to", "form-against", Ctl::Part),
        f("side", "form-side", SIDES),
        f("gap", "form-gap", Ctl::Mm(-100.0, 500.0)),
        f("center", "form-centred", Ctl::Flag),
    ], |_, v| other_part(v, "part", "to")),
    spec("modify-cut-plane", "cut_plane", Does::Changes, "do-cut-two", &[
        f("part", "form-part", Ctl::Part),
        f("normal", "form-across", Ctl::Axis),
        f("offset", "form-cut-at", Ctl::Mm(-5000.0, 5000.0)),
    ], fine),
    spec("modify-split", "split_model", Does::Changes, "do-split", &[
        f("part", "form-part", Ctl::Part),
        f("printer", "form-printer-room", Ctl::Point),
        f("join", "form-join", JOINS),
        f("size", "form-join-size", Ctl::Mm(2.5, 60.0)).when("join", &["pins", "pegs", "clips", "dovetail", "magnets"]).auto(),
        f("magnet_height", "form-magnet-high", Ctl::Mm(1.0, 10.0)).when("join", &["magnets"]),
        f("clearance", "form-join-gap", Ctl::Gap(0.0, 0.6)).when("join", &["pins", "pegs", "clips", "dovetail", "magnets"]),
        f("count", "form-join-count", Ctl::Count(0, 12)).when("join", &["pins", "pegs", "clips", "dovetail", "magnets"]).more(),
        f("pieces_x", "form-pieces-x", Ctl::Count(0, 100)).more(),
        f("pieces_y", "form-pieces-y", Ctl::Count(0, 100)).more(),
        f("pieces_z", "form-pieces-z", Ctl::Count(0, 100)).more(),
        f("numbers", "form-piece-numbers", Ctl::Flag).more(),
        f("assembled", "form-pieces-stay", Ctl::Flag).more(),
    ], splits),
    spec("modify-cut-clearance", "cut_with_clearance", Does::Changes, "do-cut-pocket", &[
        f("body", "form-into", Ctl::Part),
        f("tools", "form-shapes", Ctl::Parts),
        f("clearance", "form-room", Ctl::Gap(0.0, 5.0)),
        f("keep_tools", "form-keep", Ctl::Flag),
    ], |_, v| {
        let body = v.get("body")?;
        v.get("tools")?.as_array()?.contains(body).then(|| ("tools", tr("err-other-part")))
    }),
    spec("joint-ball", "add_ball_joint", Does::Changes, "do-add-ball", &[
        f("ball_part", "form-ball-part", Ctl::Part),
        f("socket_part", "form-socket-part", Ctl::Part),
        f("center", "form-ball-middle", Ctl::Point),
        f("direction", "form-stem-way", Ctl::Way),
        f("diameter", "form-ball", Ctl::Mm(2.0, 200.0)),
        f("clearance", "form-play", Ctl::Gap(0.0, 1.0)),
        f("opening_deg", "form-mouth", Ctl::Num(10.0, 84.0, "°")).more(),
        f("stem_diameter", "form-stem", Ctl::Mm(0.5, 100.0)).more().auto(),
        f("stem_length", "form-stem-length", Ctl::Mm(0.0, 200.0)).more().auto(),
        f("slots", "form-flex", Ctl::Count(0, 6)).more(),
        f("slot_width", "form-flex-width", Ctl::Mm(0.2, 10.0)).more(),
        f("socket_moves", "form-socket-moves", Ctl::Flag).more(),
    ], ball),
    spec("joint-link", "link_joints", Does::Changes, "do-link", &[
        f("driver", "form-driver", Ctl::Joint),
        f("driven", "form-driven", Ctl::Joint),
        f("ratio", "form-ratio", Ctl::Num(-1000.0, 1000.0, "")),
        f("swing", "form-swing", Ctl::Num(0.0, 1000.0, "")).more(),
        f("cycles", "form-cycles", Ctl::Num(0.0, 1000.0, "")).more(),
        f("phase", "form-phase", Ctl::Num(-360.0, 360.0, "°")).more(),
        f("offset", "form-offset", Ctl::Num(-10000.0, 10000.0, "")).more().auto(),
    ], |_, v| (v.get("driver")? == v.get("driven")?).then(|| ("driven", tr("err-other-joint")))),
    spec("joint-curve", "set_cam_curve", Does::Changes, "do-link", &[
        f("driver", "form-driver-turns", Ctl::Joint),
        f("driven", "form-driven", Ctl::Joint),
        f("points", "form-curve", Ctl::Motion),
        f("between", "form-curve-between", Ctl::Choice(&[("stop", "between-stop"), ("through", "between-through"), ("straight", "between-straight")])),
    ], |_, v| (v.get("driver")? == v.get("driven")?).then(|| ("driven", tr("err-other-joint")))),
    spec("joint-unlink", "unlink_joint", Does::Changes, "do-unlink", &[f("joint", "form-frees", Ctl::LinkedJoint)], fine),
    spec("joint-attach", "set_parent", Does::Changes, "do-attach", &[
        f("ids", "form-parts", Ctl::Parts),
        f("parent", "form-follow", Ctl::Part).auto(),
    ], |_, v| {
        let parent = v.get("parent")?;
        v.get("ids")?.as_array()?.contains(parent).then(|| ("parent", tr("err-other-part")))
    }),
    spec("joint-spring", "attach_spring", Does::Changes, "do-attach-spring", &[
        f("joint", "form-pushes", Ctl::Joint),
        f("part", "form-spring-part", Ctl::SpringPart).auto(),
        f("loaded", "form-loaded", Ctl::Num(0.0, 100_000.0, "")),
        f("rate", "form-rate", Ctl::Num(0.0001, 100_000.0, "")).when("part", UNSET),
        f("most", "form-most", Ctl::Num(0.01, 100_000.0, "")).when("part", UNSET).auto(),
        f("released", "form-released", Ctl::Flag).when("part", UNSET),
        f("room", "form-spring-room", Ctl::Room).when("part", UNSET).more().auto(),
        f("spring", "joint-spring", Ctl::Fixed).more().auto(),
    ], fine),
    spec("print-run", "run_mechanism", Does::Answers, "", &[
        f("joint", "form-leads", Ctl::Joint),
        f("wind", "form-wind", Ctl::Num(0.0, 100_000.0, "")).auto(),
        f("push", "form-push", Ctl::Num(-1_000_000.0, 1_000_000.0, "")),
        f("friction", "form-friction", Ctl::Num(0.0, 1.5, "")).auto(),
        f("material", "form-material-usual", Ctl::Material),
        f("wheels", "form-wheels", Ctl::Parts).auto(),
        f("wheel_diameter", "form-wheel-size", Ctl::Mm(1.0, 2000.0)).when("wheels", SOME).more().auto(),
        f("weight", "form-carries", Ctl::Num(0.1, 1_000_000.0, " g")).when("wheels", SOME).more().auto(),
        f("down", "form-falls", Ctl::Way).more(),
        f("to", "form-stops-at", Ctl::Num(-1_000_000.0, 1_000_000.0, "")).more().auto(),
        f("seconds", "form-at-most", Ctl::Num(0.1, 3600.0, " s")).more(),
        f("went", "form-went", Ctl::Num(0.01, 1_000_000.0, "")).more().auto(),
        f("took", "form-took", Ctl::Num(0.01, 3600.0, " s")).more().auto(),
        f("points", "form-leads", Ctl::Fixed).more(),
    ], runs),
    spec("print-compare", "compare_test_print", Does::Answers, "", &[
        f("test", "form-test", Ctl::Choice(&[("bend", "test-bend"), ("break", "test-break"), ("layers", "test-layers"), ("slide", "test-slide"), ("spring", "test-spring")])),
        f("spring", "form-spring-part", Ctl::SpringPart).when("test", &["spring"]),
        f("material", "form-material", Ctl::Material).when("test", &["bend", "break", "layers", "slide"]),
        f("weight", "form-test-weight", Ctl::Num(0.1, 100_000.0, " g")).when("test", &["bend", "break", "layers", "spring"]).auto(),
        f("moved", "form-test-moved", Ctl::Num(0.1, 10_000.0, "")).when("test", &["bend", "spring"]).auto(),
        f("raised", "form-test-raised", Ctl::Mm(1.0, 149.0)).when("test", &["slide"]).auto(),
        f("arm", "form-test-arm", Ctl::Mm(1.0, 1000.0)).when("test", &["spring"]),
        f("thickness", "form-test-thick", Ctl::Mm(1.5, 4.5)).when("test", &["bend", "break", "layers"]).more().auto(),
        f("length", "form-test-length", Ctl::Mm(10.0, 150.0)).when("test", &["bend"]).more().auto(),
    ], tried),
    spec("print-parts", "parts_list", Does::Answers, "", &[
        f("wall", "form-print-wall", Ctl::Mm(0.0, 20.0)),
        f("infill", "label-infill", Ctl::Num(0.0, 100.0, " %")),
        f("flow", "form-flow", Ctl::Num(0.5, 100.0, " mm³/s")),
        f("material", "form-material-usual", Ctl::Material),
        f("prices", "form-prices", Ctl::Prices).more(),
    ], fine),
    spec("print-material", "recommend_material", Does::Answers, "", &[
        f("process", "form-process", Ctl::Choice(&[("", "form-any"), ("fdm", "process-fdm"), ("resin", "process-resin"), ("sls", "process-sls")])),
        f("flexible", "form-bends", Ctl::Either("bends-yes", "bends-no")),
        f("max_temp_c", "form-heat", Ctl::Num(20.0, 300.0, " °C")).auto(),
        f("outdoor", "form-outdoor", Ctl::Flag),
        f("food_contact", "form-food", Ctl::Flag),
        f("max_cost", "form-cost", Ctl::Count(1, 5)),
    ], fine),
    spec("print-fits", "fit_clearance", Does::Answers, "", &[
        f("nozzle", "print-nozzle", Ctl::Mm(0.1, 2.0)),
        f("layer_height", "print-layer", Ctl::Mm(0.04, 1.0)),
        f("material", "form-material", Ctl::Material),
        f("correction", "fit-correction", Ctl::Mm(-0.3, 0.5)),
        f("diameter", "form-bought-round", Ctl::Mm(0.5, 200.0)).auto(),
    ], fine),
    spec("print-stack", "tolerance_stack", Does::Answers, "", &[
        f("sizes", "stack-sizes", Ctl::Chain),
        f("least", "stack-least", Ctl::Mm(0.0, 100.0)),
        f("nozzle", "print-nozzle", Ctl::Mm(0.1, 2.0)).more(),
    ], |_, v| (v.get("sizes").and_then(Value::as_array).map_or(0, Vec::len) < 2).then(|| ("sizes", tr("stack-too-few")))),
    spec("print-gap-between", "measure_gap", Does::Answers, "", &[
        f("a", "form-first", Ctl::Part),
        f("b", "form-second", Ctl::Part),
    ], |_, v| other_part(v, "a", "b")),
    spec("print-heat", "check_heat", Does::Answers, "", &[
        f("part", "form-hot-part", Ctl::Part),
        f("component", "form-hot-component", Ctl::OnBoard).auto().when("point", UNSET),
        f("point", "form-hot-point", Ctl::Point).auto(),
        f("temperature", "form-hot-c", Ctl::Num(30.0, 400.0, " °C")),
        f("gap", "form-hot-gap", Ctl::Mm(0.0, 200.0)),
        f("material", "form-material-usual", Ctl::Material).more(),
    ], fine),
    spec("file-publish", "export_package", Does::Writes, "do-write", &[
        f("folder", "form-folder", Ctl::Folder),
        f("title", "form-title", Ctl::Text),
        f("summary", "form-summary", Ctl::Text),
        f("author", "form-author", Ctl::Text),
        f("price", "form-price", Ctl::Text),
        f("tags", "form-tags", Ctl::Tags),
        f("description", "form-description", Ctl::LongText).more(),
        f("print_notes", "form-print-notes", Ctl::LongText).more(),
        f("license", "form-license", Ctl::Text).more(),
        f("moving", "form-moving", Ctl::Flag).more(),
        f("drawing", "form-with-drawing", Ctl::Flag).more(),
    ], fine),
    spec("add-belt-drive", "add_belt_drive", Does::Adds, "do-add-belt-drive", &[
        f("kind", "form-belt", Ctl::Choice(&[("gt2", "belt-gt2"), ("htd5m", "belt-htd5m"), ("round", "belt-round")])),
        f("driver_teeth", "form-driver-teeth", Ctl::Count(12, 150)).when("kind", TOOTHED),
        f("driven_teeth", "form-driven-teeth", Ctl::Count(12, 150)).when("kind", TOOTHED),
        f("driver_diameter", "form-driver-wheel", Ctl::Mm(4.0, 300.0)).when("kind", &["round"]),
        f("driven_diameter", "form-driven-wheel", Ctl::Mm(4.0, 300.0)).when("kind", &["round"]),
        DISTANCE,
        ON_SHAFTS,
        MOVE_SECOND,
        f("clearance", "form-belt-play", Ctl::Gap(0.0, 0.3)),
        f("width", "form-belt-width", Ctl::Mm(3.0, 50.0)).more().when("kind", TOOTHED),
        f("cord", "form-cord", Ctl::Mm(1.0, 12.0)).more().when("kind", &["round"]),
        BORE.more(),
        IDLER,
        f("rims", "form-rims", Ctl::Flag).more().when("kind", TOOTHED),
        f("printed_belt", "form-printed-belt", Ctl::Flag).more().when("kind", TOOTHED),
        COLOR,
    ], belt),
    spec("add-chain-drive", "add_chain_drive", Does::Adds, "do-add-chain-drive", &[
        f("chain", "form-chain", Ctl::Choice(&[("25", "chain-25"), ("35", "chain-35")])),
        f("driver_teeth", "form-driver-teeth", Ctl::Count(9, 120)),
        f("driven_teeth", "form-driven-teeth", Ctl::Count(9, 120)),
        DISTANCE,
        ON_SHAFTS,
        MOVE_SECOND,
        f("clearance", "form-chain-play", Ctl::Gap(0.0, 0.4)),
        BORE.more(),
        IDLER,
        COLOR,
    ], belt),
    spec("add-cycloidal", "add_cycloidal_drive", Does::Adds, "do-add-reducer", &[
        f("ratio", "form-reduction", Ctl::Count(5, 60)),
        f("diameter", "form-housing", Ctl::Mm(25.0, 400.0)),
        f("discs", "form-discs", Ctl::Count(1, 2)),
        f("thickness", "form-disc-thickness", Ctl::Mm(2.0, 40.0)),
        f("clearance", "form-play", Ctl::Gap(0.0, 0.6)),
        f("assembled", "form-together", Ctl::Flag),
        BORE.more(),
        COLOR,
    ], cycloidal),
    spec("add-strain-wave", "add_strain_wave_drive", Does::Adds, "do-add-reducer", &[
        f("ratio", "form-reduction", Ctl::Count(15, 80)),
        f("diameter", "form-ring-outside", Ctl::Mm(25.0, 400.0)),
        f("width", "form-tooth-width", Ctl::Mm(3.0, 50.0)),
        f("wall", "form-cup-wall", Ctl::Mm(0.4, 4.0)),
        f("clearance", "form-play", Ctl::Gap(0.0, 0.4)),
        f("assembled", "form-together", Ctl::Flag),
        BORE.more(),
        COLOR,
    ], strain_wave),
    spec("add-gearbox", "add_gearbox", Does::Adds, "do-add-gearbox", &[
        f("motor_rpm", "form-motor-rpm", Ctl::Num(1.0, 100_000.0, "")),
        f("output_rpm", "form-output-rpm", Ctl::Num(0.1, 100_000.0, "")),
        f("torque", "form-torque", Ctl::Num(0.1, 200.0, "")),
        f("material", "form-material", Ctl::Material),
        f("plan", "form-plan", Ctl::Choice(&[("small", "plan-small"), ("few", "plan-few"), ("exact", "plan-exact")])),
        f("bore", "gear-bore", Ctl::Mm(0.0, 40.0)),
        COLOR,
    ], gearbox),
    spec("add-planetary-gearbox", "add_planetary_gearbox", Does::Adds, "do-add-gearbox", &[
        f("sun_teeth", "form-sun-teeth", Ctl::Count(6, 120)),
        f("planet_teeth", "form-planet-teeth", Ctl::Count(6, 120)),
        f("module", "gear-module", Ctl::Mm(0.5, 10.0)),
        f("bore", "form-motor-shaft", Ctl::Mm(2.0, 60.0)),
        f("output", "form-output-shaft", Ctl::Mm(3.0, 100.0)),
        f("assembled", "form-together", Ctl::Flag),
        f("planets", "form-planets", Ctl::Count(2, 8)).more(),
        f("thickness", "form-tooth-width", Ctl::Mm(4.0, 100.0)).more(),
        SHAFT_SHAPE, SHAFT_FLAT, SHAFT_ROOM,
        f("output_kind", "form-output-shape", PRINTED_SHAFTS).more(),
        f("output_length", "form-output-length", Ctl::Mm(3.0, 200.0)).more(),
        f("wall", "label-wall", Ctl::Mm(2.0, 20.0)).more(),
        f("pins", "form-pins", Ctl::Choice(&[("printed", "pins-printed"), ("metal", "pins-metal")])).more(),
        f("clearance", "form-play", Ctl::Gap(0.05, 0.6)).more(),
        COLOR,
    ], planetary_box),
    spec("add-spring", "design_spring", Does::Adds, "do-add-spring", &[
        f("kind", "form-spring-kind", Ctl::Choice(&[("coil", "spring-coil"), ("pull", "spring-pull"), ("zigzag", "spring-zigzag"), ("leaf", "spring-leaf")])),
        SPRING_OF,
        f("force", "form-force", Ctl::Num(0.1, 5000.0, "unit-force")),
        f("travel", "form-movement", Ctl::Mm(0.1, 500.0)),
        f("across", "form-room-across", Ctl::Mm(3.0, 300.0)),
        f("length", "form-room-along", Ctl::Mm(5.0, 500.0)),
        f("often", "form-often", Ctl::Choice(&[("once", "often-once"), ("sometimes", "often-sometimes"), ("many", "often-many")])).more(),
        COLOR,
    ], |_, v| springy("design_spring", v)),
    spec("add-coil-spring", "add_coil_spring", Does::Adds, "do-add-spring", &[
        SPRING_OF,
        WIRE,
        OUTSIDE,
        f("length", "form-free-length", Ctl::Mm(3.0, 500.0)),
        TURNS,
        MOVES,
        f("top_diameter", "label-top-diameter", Ctl::Mm(2.0, 200.0)).more().auto(),
        SECTION,
        WIRE_HEIGHT,
        f("ends", "form-ends", Ctl::Choice(&[("ground", "ends-ground"), ("closed", "ends-closed")])).more().when("section", &["round"]),
        f("shown_length", "form-shown-length", Ctl::Mm(1.0, 500.0)).more().auto(),
        COLOR,
    ], |_, v| springy("add_coil_spring", v)),
    spec("add-pull-spring", "add_pull_spring", Does::Adds, "do-add-spring", &[
        SPRING_OF,
        WIRE,
        OUTSIDE,
        TURNS,
        MOVES,
        SECTION,
        WIRE_HEIGHT,
        TURN_GAP,
        COLOR,
    ], |_, v| springy("add_pull_spring", v)),
    spec("add-torsion-spring", "add_torsion_spring", Does::Adds, "do-add-spring", &[
        SPRING_OF,
        WIRE,
        OUTSIDE,
        TURNS,
        f("leg", "form-leg", Ctl::Mm(1.0, 300.0)),
        TWISTS,
        SECTION,
        WIRE_HEIGHT,
        TURN_GAP,
        COLOR,
    ], |_, v| springy("add_torsion_spring", v)),
    spec("add-clock-spring", "add_clock_spring", Does::Adds, "do-add-spring", &[
        SPRING_OF,
        f("thickness", "form-strip", Ctl::Mm(0.2, 10.0)),
        f("width", "form-strip-width", Ctl::Mm(0.4, 100.0)),
        f("diameter", "form-outside", Ctl::Mm(8.0, 300.0)),
        f("turns", "form-turns", Ctl::Num(1.0, 40.0, "")),
        TWISTS,
        f("shaft", "form-shaft", Ctl::Mm(2.0, 50.0)).more(),
        COLOR,
    ], |_, v| springy("add_clock_spring", v)),
    spec("add-leaf-spring", "add_leaf_spring", Does::Adds, "do-add-spring", &[
        f("kind", "form-spring-kind", Ctl::Choice(&[("single", "spring-leaf"), ("arch", "spring-arch")])),
        SPRING_OF,
        f("thickness", "form-strip", Ctl::Mm(0.2, 30.0)),
        f("length", "form-strip-length", Ctl::Mm(3.0, 500.0)),
        f("rise", "form-bow-height", Ctl::Mm(0.5, 150.0)).when("kind", &["arch"]),
        MOVES,
        f("width", "form-strip-width", Ctl::Mm(0.4, 200.0)).more(),
        COLOR,
    ], |_, v| springy("add_leaf_spring", v)),
    spec("add-disc-spring", "add_disc_spring", Does::Adds, "do-add-spring", &[
        SPRING_OF,
        f("thickness", "form-strip", Ctl::Mm(0.3, 20.0)),
        f("diameter", "form-outside", Ctl::Mm(6.0, 300.0)),
        f("hole", "form-hole", Ctl::Mm(1.0, 250.0)),
        f("rise", "form-cone-height", Ctl::Mm(0.1, 30.0)),
        f("travel", "form-movement", Ctl::Mm(0.0, 30.0)),
        COLOR,
    ], |_, v| springy("add_disc_spring", v)),
    spec("add-wave-spring", "add_wave_spring", Does::Adds, "do-add-spring", &[
        SPRING_OF,
        f("thickness", "form-strip", Ctl::Mm(0.3, 10.0)),
        f("diameter", "form-outside", Ctl::Mm(8.0, 300.0)),
        f("waves", "form-waves", Ctl::Count(3, 12)),
        f("rise", "form-wave-height", Ctl::Mm(0.3, 50.0)),
        MOVES,
        f("rings", "form-rings", Ctl::Count(1, 20)).more(),
        f("ring", "form-ring-width", Ctl::Mm(0.4, 60.0)).more().auto(),
        COLOR,
    ], |_, v| springy("add_wave_spring", v)),
    spec("add-zigzag-spring", "add_zigzag_spring", Does::Adds, "do-add-spring", &[
        SPRING_OF,
        f("thickness", "form-strip", Ctl::Mm(0.2, 20.0)),
        f("across", "form-across-it", Ctl::Mm(4.0, 300.0)),
        f("length", "form-free-length", Ctl::Mm(10.0, 500.0)),
        f("folds", "form-folds", Ctl::Count(1, 40)),
        MOVES,
        f("width", "form-strip-width", Ctl::Mm(0.4, 200.0)).more(),
        COLOR,
    ], |_, v| springy("add_zigzag_spring", v)),
    spec("add-snap-hook", "add_snap_hook", Does::Adds, "do-add-snap", &[
        f("material", "form-material", Ctl::Material),
        f("length", "form-arm", Ctl::Mm(3.0, 200.0)),
        f("thickness", "form-arm-thickness", Ctl::Mm(0.4, 20.0)),
        f("width", "label-width", Ctl::Mm(1.0, 200.0)),
        f("depth", "form-hook-depth", Ctl::Mm(0.3, 20.0)),
        f("hold", "form-hook-hold", Ctl::Num(30.0, 90.0, "°")),
        f("lead", "form-hook-lead", Ctl::Num(15.0, 60.0, "°")).more(),
        f("taper", "form-hook-taper", Ctl::Flag).more(),
        f("catch", "form-hook-catch", Ctl::Flag).more(),
        f("clearance", "form-play", Ctl::Gap(0.05, 1.0)).more().when("catch", &["true"]),
        COLOR,
    ], |_, v| springy("add_snap_hook", v)),
    spec("add-snap-clip", "add_snap_clip", Does::Adds, "do-add-snap", &[
        f("material", "form-material", Ctl::Material),
        f("bar", "form-clip-bar", Ctl::Mm(2.0, 200.0)),
        f("wall", "form-clip-wall", Ctl::Mm(0.4, 30.0)),
        f("mouth", "form-clip-mouth", Ctl::Mm(1.0, 200.0)),
        f("width", "label-width", Ctl::Mm(1.0, 200.0)),
        COLOR,
    ], |_, v| springy("add_snap_clip", v)),
    spec("add-living-hinge", "add_living_hinge", Does::Adds, "do-add-hinge", &[
        f("material", "form-material", Ctl::Material),
        f("length", "form-fold-length", Ctl::Mm(2.0, 500.0)),
        f("leaf", "form-leaf", Ctl::Mm(2.0, 300.0)),
        f("web", "form-web", Ctl::Mm(0.2, 3.0)),
        f("gap", "form-web-length", Ctl::Mm(0.4, 100.0)),
        f("angle", "form-fold-angle", Ctl::Num(5.0, 180.0, "°")),
        f("thickness", "form-leaf-thickness", Ctl::Mm(0.6, 20.0)).more(),
        COLOR,
    ], |_, v| springy("add_living_hinge", v)),
    spec("add-fit-test", "add_fit_test", Does::Adds, "do-add-fit-test", &[COLOR], fine),
    spec("add-join-test", "add_join_test", Does::Adds, "do-add-fit-test", &[
        f("join", "form-join", Ctl::Choice(&[("pins", "join-pins"), ("pegs", "join-pegs"), ("clips", "join-clips"), ("dovetail", "join-dovetail"), ("magnets", "join-magnets")])),
        f("size", "form-join-size", Ctl::Mm(2.5, 60.0)).auto(),
        f("magnet_height", "form-magnet-high", Ctl::Mm(1.0, 10.0)).when("join", &["magnets"]),
        f("clearance", "form-join-gap", Ctl::Gap(0.0, 0.6)),
        COLOR,
    ], splits),
    spec("add-bend-test", "add_test_print", Does::Adds, "do-add-fit-test", TEST_PRINT, fine),
    spec("add-break-test", "add_test_print", Does::Adds, "do-add-fit-test", TEST_PRINT, breaks),
    spec("add-slide-test", "add_test_print", Does::Adds, "do-add-fit-test", TEST_PRINT, fine),
    bought("add-bearing", "do-add-bearing", &[f("component", "form-bearing", Ctl::Component(&["bearing"])), MOUNT, HOLDER, HOLDER_WAY, WITH_SEAT, SEAT_ROOM]),
    bought("add-linear-bearing", "do-add-linear-bearing", &[f("component", "form-linear-bearing", Ctl::Component(&["linear_bearing"])), MOUNT, HOLDER, HOLDER_WAY, WITH_SEAT, SEAT_ROOM]),
    bought("add-stepper", "do-add-stepper", &[f("component", "form-stepper", Ctl::Component(&["stepper"])), MOUNT, HOLDER, HOLDER_WAY, WITH_SEAT, SEAT_ROOM]),
    bought("add-gear-motor", "do-add-gear-motor", &[f("component", "form-gear-motor", Ctl::Component(&["gear_motor"])), MOUNT, HOLDER, HOLDER_WAY, WITH_SEAT, SEAT_ROOM]),
    bought("add-servo", "do-add-servo", &[f("component", "form-servo", Ctl::Component(&["servo"])), MOUNT, HOLDER, HOLDER_WAY, WITH_SEAT, SEAT_ROOM]),
    bought("add-shaft", "do-add-shaft", &[f("component", "form-shaft-size", Ctl::Component(&["shaft"])), STOCK, MOUNT, HOLDER, HOLDER_WAY, WITH_SEAT, SEAT_ROOM]),
    bought("add-lead-screw", "do-add-lead-screw", &[f("component", "form-lead-screw", Ctl::Component(&["lead_screw", "lead_nut"])), STOCK.when("component", &["leadscrew-t8"]), MOUNT, HOLDER, HOLDER_WAY, WITH_SEAT, SEAT_ROOM]),
    bought("add-magnet", "do-add-magnet", &[f("component", "form-magnet", Ctl::Component(&["magnet"])), MOUNT, HOLDER, HOLDER_WAY, WITH_SEAT, SEAT_ROOM]),
    bought("add-profile", "do-add-profile", &[f("component", "form-profile", Ctl::Component(&["profile"])), STOCK, MOUNT, HOLDER, HOLDER_WAY, WITH_SEAT, SEAT_ROOM]),
    spec("add-pulley", "add_pulley", Does::Adds, "do-add-pulley", &[
        f("kind", "form-belt-kind", Ctl::Choice(&[("gt2", "belt-gt2"), ("v", "belt-v"), ("round", "belt-round")])),
        f("teeth", "gear-teeth", Ctl::Count(12, 200)).when("kind", &["gt2"]),
        f("diameter", "label-diameter", Ctl::Mm(8.0, 400.0)).when("kind", &["v", "round"]),
        f("belt_width", "form-belt-width", Ctl::Mm(2.0, 30.0)),
        SHAFT,
        SHAFT_FIT,
        f("flanges", "form-flanges", Ctl::Flag).when("kind", &["gt2"]),
        SHAFT_SHAPE,
        SHAFT_FLAT,
        f("hub", "form-hub-height", Ctl::Mm(0.0, 50.0)).more(),
        SCREW.more(),
        f("ease", "form-groove-room", Ctl::Mm(0.0, 0.3)).when("kind", &["gt2"]).more(),
        COLOR,
    ], fine),
    spec("add-belt", "belt_length", Does::Answers, "", &[
        f("teeth_1", "form-teeth-first", Ctl::Count(8, 400)),
        f("teeth_2", "form-teeth-second", Ctl::Count(8, 400)),
        f("centre_distance", "form-shafts-apart", Ctl::Mm(2.0, 5000.0)),
        f("pitch", "form-belt-pitch", Ctl::Mm(1.0, 20.0)).more(),
    ], fine),
    spec("add-knob", "add_knob", Does::Adds, "do-add-knob", &[
        f("diameter", "label-diameter", Ctl::Mm(8.0, 120.0)),
        f("height", "label-height", Ctl::Mm(4.0, 100.0)),
        f("grips", "form-grips", Ctl::Count(0, 40)),
        f("hold", "form-held-by", Ctl::Choice(&[("nut", "knob-nut"), ("shaft", "knob-shaft")])),
        SCREW.when("hold", &["nut"]),
        SHAFT.when("hold", &["shaft"]),
        SHAFT_FIT.when("hold", &["shaft"]),
        SHAFT_SHAPE.when("hold", &["shaft"]),
        SHAFT_FLAT,
        COLOR,
    ], grips),
    spec("add-collar", "add_shaft_collar", Does::Adds, "do-add-collar", &[
        SHAFT,
        SHAFT_FIT,
        f("outer", "form-outer", Ctl::Mm(4.0, 150.0)),
        f("width", "form-along-shaft", Ctl::Mm(3.0, 100.0)),
        f("kind", "form-collar-kind", Ctl::Choice(&[("clamp", "collar-clamp"), ("set_screw", "collar-set-screw")])),
        SCREW,
        SHAFT_SHAPE,
        SHAFT_FLAT,
        COLOR,
    ], collar),
    spec("add-coupler", "add_coupler", Does::Adds, "do-add-coupler", &[
        f("bore_1", "form-shaft-first", Ctl::Mm(1.0, 60.0)),
        f("bore_2", "form-shaft-second", Ctl::Mm(1.0, 60.0)),
        SHAFT_FIT,
        f("outer", "form-outer", Ctl::Mm(6.0, 150.0)),
        f("length", "label-length", Ctl::Mm(8.0, 300.0)),
        f("kind", "form-coupler-kind", Ctl::Choice(&[("rigid", "coupler-rigid"), ("flexible", "coupler-flexible")])),
        SHAFT_SHAPE,
        SCREW.more(),
        COLOR,
    ], coupler),
    spec("add-printed-shaft", "add_printed_shaft", Does::Adds, "do-add-shaft", &[
        f("kind", "form-shaft-shape", PRINTED_SHAFTS),
        f("size", "form-print-shaft", Ctl::Mm(2.0, 100.0)),
        STOCK,
        f("lying", "form-shaft-lies", Ctl::Flag),
        Field { when: Some(("kind", &["d", "double_d"])), ..SHAFT_FLAT },
        COLOR,
    ], |_, v| limit(gp_kernel::api::printed_shaft(&Value::Object(v.clone())).ok()?.limit())),
    spec("add-crank", "add_crank", Does::Adds, "do-add-crank", &[
        f("radius", "form-crank-reach", Ctl::Mm(5.0, 400.0)),
        SHAFT,
        f("knob", "form-crank-knob", Ctl::Mm(10.0, 100.0)),
        f("knob_length", "form-crank-knob-long", Ctl::Mm(10.0, 200.0)),
        f("thickness", "form-crank-arm", Ctl::Mm(4.0, 60.0)),
        f("assembled", "form-together", Ctl::Flag),
        SHAFT_SHAPE, SHAFT_FLAT, SHAFT_ROOM,
        f("clearance", "form-play", Ctl::Gap(0.05, 0.6)).more(),
        COLOR,
    ], |_, v| limit(gp_kernel::api::crank(&Value::Object(v.clone())).ok()?.limit())),
    spec("add-hub", "add_hub", Does::Adds, "do-add-hub", &[
        SHAFT,
        SHAFT_FIT,
        f("flange", "form-flange", Ctl::Mm(10.0, 300.0)),
        f("hub", "form-neck", Ctl::Mm(4.0, 200.0)),
        f("height", "label-height", Ctl::Mm(4.0, 200.0)),
        f("screws", "form-screws", Ctl::Count(2, 12)),
        f("thickness", "form-flange-thick", Ctl::Mm(1.0, 50.0)).more(),
        SCREW.more(),
        SHAFT_SHAPE,
        SHAFT_FLAT,
        COLOR,
    ], flange),
    spec("add-foot", "add_foot", Does::Adds, "do-add-foot", &[
        f("diameter", "form-sole", Ctl::Mm(6.0, 150.0)),
        f("height", "label-height", Ctl::Mm(3.0, 100.0)),
        SCREW,
        COLOR,
    ], fine),
    spec("add-handle", "add_handle", Does::Adds, "do-add-handle", &[
        f("span", "form-screw-gap", Ctl::Mm(30.0, 400.0)),
        f("height", "form-stands-out", Ctl::Mm(12.0, 150.0)),
        f("thickness", "form-bow-thick", Ctl::Mm(3.0, 40.0)),
        f("width", "form-bow-wide", Ctl::Mm(6.0, 60.0)),
        SCREW,
        COLOR,
    ], bow),
    spec("add-cable-clip", "add_cable_clip", Does::Adds, "do-add-clip", &[
        f("cable", "form-cable", Ctl::Mm(1.5, 60.0)),
        f("width", "label-width", Ctl::Mm(4.0, 60.0)),
        f("wall", "label-wall", Ctl::Mm(0.8, 8.0)),
        SCREW,
        COLOR,
    ], fine),
    spec("add-beam", "add_beam", Does::Adds, "do-add-beam", &[
        f("section", "form-beam-section", Ctl::Choice(&[("i", "section-i"), ("l", "section-l"), ("t", "section-t"), ("u", "section-u"), ("round_tube", "section-round-tube"), ("box", "section-box"), ("solid", "section-solid")])),
        f("height", "label-height", Ctl::Mm(2.0, 500.0)).when("section", &["i", "l", "t", "u", "box", "solid"]),
        f("width", "form-width-or-tube", Ctl::Mm(2.0, 500.0)),
        f("wall", "label-wall", Ctl::Mm(0.4, 100.0)).when("section", &["i", "l", "t", "u", "round_tube", "box"]),
        f("length", "label-length", Ctl::Mm(5.0, 2000.0)),
        f("load", "form-load", Ctl::Num(0.1, 20000.0, "unit-force")),
        f("support", "form-support", Ctl::Choice(&[("both_ends", "support-both"), ("one_end", "support-one")])).more(),
        f("material", "form-material", Ctl::Material).more(),
        COLOR,
    ], fine),
    spec("add-corner-bracket", "add_corner_bracket", Does::Adds, "do-add-bracket", &[
        f("profile", "form-profile", Ctl::Component(&["profile"])),
        f("leg", "form-bracket-leg", Ctl::Mm(10.0, 150.0)).auto(),
        f("thickness", "gear-thickness", Ctl::Mm(2.0, 15.0)),
        COLOR,
    ], corner),
    spec("add-gusset", "add_gusset", Does::Adds, "do-add-gusset", &[
        f("first", "form-face-first", Ctl::Point),
        f("second", "form-face-second", Ctl::Point),
        f("length", "form-along-first", Ctl::Mm(2.0, 500.0)),
        f("height", "form-along-second", Ctl::Mm(2.0, 500.0)),
        f("thickness", "gear-thickness", Ctl::Mm(0.8, 100.0)),
        f("count", "form-how-many", Ctl::Count(1, 50)),
        f("spacing", "form-spacing", Ctl::Mm(1.0, 500.0)).more(),
        f("kind", "form-gusset-kind", Ctl::Choice(&[("straight", "gusset-straight"), ("curved", "gusset-curved")])).more(),
        f("body", "form-joined-to", Ctl::Part).more().auto(),
        f("first_way", "form-first-looks", Ctl::Way).more(),
        f("second_way", "form-second-looks", Ctl::Way).more(),
        COLOR,
    ], fine),
    spec("add-truss", "add_truss_plate", Does::Adds, "do-add-truss", &[
        f("length", "label-length", Ctl::Mm(20.0, 1000.0)),
        f("height", "label-height", Ctl::Mm(8.0, 500.0)),
        f("thickness", "gear-thickness", Ctl::Mm(0.8, 100.0)),
        f("bar", "form-truss-bar", Ctl::Mm(0.8, 50.0)),
        f("bays", "form-triangles", Ctl::Count(1, 60)),
        COLOR,
    ], fine),
    spec("add-pattern", "cut_pattern", Does::Changes, "do-cut-pattern", &[
        f("body", "form-plate", Ctl::Part),
        f("pattern", "form-pattern", Ctl::Choice(&[("isogrid", "pattern-isogrid"), ("hexagon", "pattern-hexagon")])),
        f("cell", "form-cell", Ctl::Mm(2.0, 200.0)),
        f("rib", "form-rib", Ctl::Mm(0.4, 50.0)),
        f("edge", "form-edge", Ctl::Mm(0.4, 100.0)),
    ], fine),
    spec("modify-cut-seat", "cut_seat", Does::Changes, "do-cut-seat", &[
        f("component", "form-component", Ctl::Part),
        f("target", "form-into", Ctl::Part),
        f("clearance", "form-seat-fit", Ctl::GapAround(0.0, 1.0)),
        f("slit", "form-slit", Ctl::Flag).more(),
    ], seat),
    spec("modify-gear-load", "gear_train_info", Does::Answers, "", &[
        f("gear", "load-gear", Ctl::Gear),
        f("speed", "load-speed", Ctl::Num(0.1, 100_000.0, "")),
        f("torque", "load-torque", Ctl::Num(0.1, 1_000_000.0, "")),
        f("material", "form-material", Ctl::Material),
    ], gear_load),
    spec("add-tray", "add_container", Does::Adds, "do-add-container", &[
        BOX_WIDTH, BOX_DEPTH, BOX_HEIGHT, ACROSS, ALONG,
        f("lid", "form-lid", Ctl::Choice(&[("none", "lid-none"), ("cap", "lid-cap")])),
        f("clearance", "form-lid-gap", Ctl::Gap(0.0, 1.0)).when("lid", &["cap"]).more(),
        BOX_WALL, f("radius", "form-rounding", Ctl::Mm(0.0, 100.0)).more(), SCOOP, TAB.more(), COLOR,
    ], fine),
    spec("add-case", "add_case", Does::Adds, "do-add-case", &[
        f("width", "label-width", Ctl::Mm(30.0, 1000.0)),
        f("depth", "label-depth", Ctl::Mm(30.0, 1000.0)),
        f("height", "form-height-closed", Ctl::Mm(15.0, 1000.0)),
        f("lid_height", "form-lid-height", Ctl::Mm(4.0, 500.0)),
        f("latch", "form-latch", Ctl::Choice(&[("toggle", "latch-toggle"), ("snap", "latch-snap"), ("magnets", "latch-magnets"), ("none", "latch-none")])),
        f("magnet", "form-magnet-wide", Ctl::Mm(3.0, 20.0)).when("latch", &["magnets"]),
        f("magnet_height", "form-magnet-high", Ctl::Mm(1.0, 10.0)).when("latch", &["magnets"]),
        f("handle", "form-case-handle", Ctl::Flag),
        f("latches", "form-latches", Ctl::Count(0, 2)).when("latch", &["toggle", "snap"]).more(),
        ACROSS.more(), ALONG.more(),
        f("seal", "form-seal", Ctl::Mm(0.0, 5.0)).more(),
        f("padlock", "form-padlock", Ctl::Flag).more(),
        f("hinge", "form-hinged", Ctl::Flag).more(),
        f("clearance", "form-play", Ctl::Gap(0.05, 0.6)).more(),
        f("pins", "form-pins", Ctl::Choice(&[("printed", "pins-printed"), ("metal", "pins-metal")])).more(),
        f("pin", "form-pin-wide", Ctl::Mm(1.7, 5.0)).more(),
        f("wall", "label-wall", Ctl::Mm(1.6, 6.0)).more(),
        f("radius", "form-rounding", Ctl::Mm(0.0, 100.0)).more(),
        f("assembled", "form-case-closed", Ctl::Flag).more(),
        COLOR,
    ], case),
    spec("add-traced-tray", "add_traced_tray", Does::Adds, "do-add-traced-tray", &[
        f("photo", "form-photo", Ctl::Photo),
        f("sheet", "form-sheet", Ctl::Choice(&[("a4", "sheet-a4"), ("letter", "sheet-letter"), ("a3", "sheet-a3"), ("tabloid", "sheet-tabloid")])),
        f("corners", "form-sheet-corners", Ctl::Sheet).auto(),
        f("leave_out", "form-sheet-corners", Ctl::Fixed).more().auto(),
        f("sensitivity", "form-sensitivity", Ctl::Num(0.0, 100.0, "")),
        f("clearance", "form-tool-room", Ctl::Mm(0.0, 10.0)),
        f("pocket_depth", "form-pocket-depth", Ctl::Mm(1.0, 100.0)),
        f("make", "form-traced-make", Ctl::Choice(&[("tray", "traced-tray"), ("outlines", "traced-outlines")])).more(),
        f("finger", "form-fingers", Ctl::Mm(0.0, 40.0)).when("make", &["tray"]).more(),
        f("border", "form-tray-border", Ctl::Mm(1.6, 50.0)).when("make", &["tray"]).more(),
        f("floor", "form-tray-floor", Ctl::Mm(0.6, 20.0)).when("make", &["tray"]).more(),
        f("radius", "form-rounding", Ctl::Mm(0.0, 30.0)).when("make", &["tray"]).more(),
        f("width", "form-tray-width", Ctl::Mm(10.0, 1000.0)).when("make", &["tray"]).more().auto(),
        f("depth", "form-tray-depth", Ctl::Mm(10.0, 1000.0)).when("make", &["tray"]).more().auto(),
        COLOR,
    ], |_, _| None),
    spec("add-drawer-bins", "add_drawer_bins", Does::Adds, "do-add-drawer-bins", &[
        f("width", "form-drawer-width", Ctl::Mm(40.0, 2000.0)),
        f("depth", "form-drawer-depth", Ctl::Mm(40.0, 2000.0)),
        f("height", "form-bins-height", Ctl::Mm(10.0, 400.0)),
        f("columns", "form-drawer-columns", Ctl::Count(1, 20)),
        f("rows", "form-drawer-rows", Ctl::Count(1, 20)),
        f("bins", "form-drawer-bins", Ctl::Drawer),
        TAB.more(), SCOOP,
        f("printer", "form-printer-room", Ctl::Point).more(),
        f("gap", "form-bins-gap", Ctl::Mm(0.0, 5.0)).more(),
        BOX_WALL, f("radius", "form-rounding", Ctl::Mm(0.0, 50.0)).more(),
        f("assembled", "form-in-drawer", Ctl::Flag).more(),
        COLOR,
    ], drawer),
    spec("add-nozzle", "add_nozzle", Does::Adds, "do-add-nozzle", &[
        HOSE, HOSE_SIDE,
        f("mouth", "form-nozzle-mouth", Ctl::Choice(&[("round", "mouth-round"), ("oval", "mouth-oval"), ("slot", "mouth-slot"), ("over", "mouth-over"), ("into", "mouth-into")])),
        f("width", "form-nozzle-mouth-wide", Ctl::Mm(2.0, 300.0)).when("mouth", &["round", "oval", "slot"]),
        f("width", "form-hose-second", Ctl::Mm(5.0, 200.0)).when("mouth", &["over", "into"]),
        f("height", "form-nozzle-mouth-high", Ctl::Mm(2.0, 200.0)).when("mouth", &["oval", "slot"]),
        f("bend", "form-nozzle-mouth-bend", Ctl::Num(0.0, 90.0, "°")),
        f("hold", "form-hose-hold", Ctl::Choice(&[("plain", "hose-plain"), ("taper", "hose-taper"), ("screw", "hose-screw")])).more(),
        CUFF,
        f("length", "form-hose-way", Ctl::Mm(8.0, 500.0)).more().auto(),
        HOSE_GAP, HOSE_WALL, COLOR,
    ], hosed),
    spec("add-hose-branch", "add_hose_branch", Does::Adds, "do-add-hose-branch", &[
        HOSE, HOSE_SIDE,
        f("out", "form-hose-out", Ctl::Mm(5.0, 200.0)),
        f("out_2", "form-hose-second", Ctl::Mm(5.0, 200.0)),
        f("out_side", "form-hose-out-side", HOSE_SIDES),
        f("angle", "form-hose-angle", Ctl::Num(30.0, 70.0, "°")),
        HOSE_HOLD, CUFF, HOSE_GAP, HOSE_WALL, COLOR,
    ], branched),
    spec("add-hose-coupling", "add_hose_coupling", Does::Adds, "do-add-hose-coupling", &[
        HOSE, HOSE_SIDE,
        f("hose_2", "form-hose-second", Ctl::Mm(5.0, 200.0)),
        f("side_2", "form-hose-second-side", HOSE_SIDES),
        f("magnet", "form-magnet-wide", Ctl::Mm(3.0, 20.0)),
        f("magnet_height", "form-magnet-high", Ctl::Mm(1.0, 10.0)),
        f("magnets", "form-magnets-half", Ctl::Count(2, 24)).more(),
        HOSE_HOLD, CUFF, HOSE_GAP, HOSE_WALL, COLOR,
    ], coupled),
    spec("add-hose-barb", "add_hose_barb", Does::Adds, "do-add-hose-barb", &[
        f("hose", "form-hose-inside", Ctl::Mm(5.0, 80.0)),
        f("end", "form-barb-end", Ctl::Choice(&[("barb", "barb-second"), ("branch", "barb-branch"), ("thread", "barb-thread"), ("plug", "barb-plug")])),
        f("hose_2", "form-hose-second-inside", Ctl::Mm(5.0, 80.0)).when("end", &["barb", "branch"]),
        f("hose_3", "form-hose-third-inside", Ctl::Mm(5.0, 80.0)).when("end", &["branch"]),
        f("bend", "form-nozzle-mouth-bend", Ctl::Num(0.0, 90.0, "°")).when("end", &["barb"]),
        f("angle", "form-hose-angle", Ctl::Num(30.0, 70.0, "°")).when("end", &["branch"]),
        f("thread", "form-pipe-thread", Ctl::Choice(&[("g1/8", "pipe-g18"), ("g1/4", "pipe-g14"), ("g3/8", "pipe-g38"), ("g1/2", "pipe-g12"), ("g3/4", "pipe-g34"), ("g1", "pipe-g1"), ("ght", "pipe-ght")])).when("end", &["thread"]),
        f("barbs", "form-barbs", Ctl::Count(2, 6)).more(),
        f("grip", "form-barb-grip", Ctl::Mm(0.3, 3.0)).more().auto(),
        HOSE_WALL, COLOR,
    ], barbed),
    spec("add-hose-test", "add_hose_test", Does::Adds, "do-add-hose-test", &[HOSE, HOSE_SIDE, HOSE_WALL, COLOR], ringed),
    spec("add-stack-bin", "add_container", Does::Adds, "do-add-container", &[
        BOX_WIDTH, BOX_DEPTH, BOX_HEIGHT, ACROSS,
        f("clearance", "form-foot-gap", Ctl::Gap(0.0, 1.0)),
        TAB, ALONG.more(), SCOOP, BOX_WALL, f("stack", "fastener-kind", Ctl::Fixed).more(), COLOR,
    ], fine),
    spec("add-wall-bin", "add_container", Does::Adds, "do-add-container", &[
        BOX_WIDTH, BOX_DEPTH, BOX_HEIGHT,
        f("front", "form-front", Ctl::Mm(0.0, 500.0)),
        HANG, ACROSS, SCOOP, BOX_WALL, COLOR,
    ], hung_box),
    spec("add-slide-box", "add_container", Does::Adds, "do-add-container", &[
        BOX_WIDTH, BOX_DEPTH, BOX_HEIGHT, ACROSS, ALONG,
        f("clearance", "form-slide-gap", Ctl::Gap(0.0, 1.0)),
        f("wall", "label-wall", Ctl::Mm(1.6, 10.0)).more(), f("lid", "fastener-kind", Ctl::Fixed).more(), COLOR,
    ], fine),
    spec("add-jar", "add_container", Does::Adds, "do-add-container", &[
        f("width", "label-diameter", Ctl::Mm(24.0, 300.0)),
        f("height", "label-height", Ctl::Mm(22.0, 500.0)),
        f("wall", "label-wall", Ctl::Mm(1.2, 10.0)),
        f("clearance", "form-thread-gap", Ctl::Gap(0.0, 1.0)),
        f("shape", "fastener-kind", Ctl::Fixed).more(), f("lid", "fastener-kind", Ctl::Fixed).more(), COLOR,
    ], fine),
    spec("add-sorter", "add_container", Does::Adds, "do-add-container", &[
        f("width", "label-diameter", Ctl::Mm(20.0, 500.0)),
        f("height", "label-height", Ctl::Mm(8.0, 300.0)),
        f("columns", "form-slices", Ctl::Count(1, 16)),
        f("clearance", "form-lid-gap", Ctl::Gap(0.0, 1.0)),
        BOX_WALL, f("shape", "fastener-kind", Ctl::Fixed).more(), f("lid", "fastener-kind", Ctl::Fixed).more(), COLOR,
    ], fine),
    spec("add-cup", "add_container", Does::Adds, "do-add-container", &[
        f("shape", "props-shape", Ctl::Choice(&[("round", "shape-round"), ("hexagon", "shape-hexagon")])),
        f("width", "form-width-across", Ctl::Mm(10.0, 500.0)),
        f("height", "label-height", Ctl::Mm(5.0, 500.0)),
        f("wall", "label-wall", Ctl::Mm(0.8, 10.0)),
        f("stack", "form-stacks", Ctl::Flag).more(),
        f("clearance", "form-foot-gap", Ctl::Gap(0.0, 1.0)).when("stack", &["true"]).more(),
        COLOR,
    ], fine),
    spec("add-hook", "add_holder", Does::Adds, "do-add-holder", &[
        KIND, f("size", "form-hook-room", Ctl::Mm(4.0, 200.0)),
        f("width", "label-width", Ctl::Mm(4.0, 200.0)),
        f("thickness", "form-arm-thick", Ctl::Mm(3.0, 40.0)),
        HANG, COLOR,
    ], fine),
    spec("add-pegs", "add_holder", Does::Adds, "do-add-holder", &[
        KIND, f("count", "form-pegs", Ctl::Count(1, 12)),
        f("gap", "form-between", Ctl::Mm(2.0, 300.0)),
        f("reach", "form-reach", Ctl::Mm(8.0, 250.0)),
        HANG,
        f("width", "form-peg-wide", Ctl::Mm(3.0, 60.0)).more(),
        f("thickness", "form-arm-thick", Ctl::Mm(3.0, 40.0)).more(),
        f("lip", "form-tip", Ctl::Mm(0.0, 40.0)).more(), COLOR,
    ], fine),
    spec("add-tool-rack", "add_holder", Does::Adds, "do-add-holder", RACK, fine),
    spec("add-cable-comb", "add_holder", Does::Adds, "do-add-holder", RACK, fine),
    spec("add-bit-holder", "add_holder", Does::Adds, "do-add-holder", &[
        KIND, f("pocket", "props-shape", Ctl::Choice(&[("hex", "shape-hexagon"), ("round", "shape-round")])),
        f("size", "form-pocket-size", Ctl::Mm(2.0, 120.0)),
        f("depth", "label-depth", Ctl::Mm(2.0, 200.0)),
        f("count", "form-side-by-side", Ctl::Count(1, 30)),
        f("rows", "form-rows-deep", Ctl::Count(1, 20)),
        HANG, HELD.more(), f("spacing", "form-between", Ctl::Mm(0.8, 60.0)).more(), COLOR,
    ], fine),
    spec("add-battery-holder", "add_holder", Does::Adds, "do-add-holder", &[
        KIND, f("cell", "form-battery", Ctl::Choice(&[("aa", "cell-aa"), ("aaa", "cell-aaa"), ("c", "cell-c"), ("d", "cell-d"), ("18650", "cell-18650")])),
        f("count", "form-side-by-side", Ctl::Count(1, 30)),
        f("rows", "form-rows-deep", Ctl::Count(1, 20)),
        HANG, HELD, f("spacing", "form-between", Ctl::Mm(0.8, 60.0)).more(), COLOR,
    ], fine),
    spec("add-ring-holder", "add_holder", Does::Adds, "do-add-holder", &[
        KIND, f("size", "form-held-size", Ctl::Mm(5.0, 300.0)),
        f("height", "label-height", Ctl::Mm(4.0, 200.0)),
        f("ledge", "form-ledge", Ctl::Mm(0.0, 149.0)),
        HANG, HELD, f("wall", "label-wall", Ctl::Mm(1.2, 15.0)).more(), COLOR,
    ], fine),
    spec("add-pipe-clamp", "add_pipe_clamp", Does::Adds, "do-add-pipe-clamp", &[
        f("pipe", "form-pipe", Ctl::Mm(4.0, 160.0)),
        f("kind", "form-clamp-kind", Ctl::Choice(&[("wall", "clamp-wall"), ("pair", "clamp-pair")])),
        f("count", "form-pipes-beside", Ctl::Count(1, 8)).when("kind", &["wall"]),
        f("width", "form-along-pipe", Ctl::Mm(5.0, 200.0)).when("kind", &["wall"]),
        f("pipe_2", "form-pipe-second", Ctl::Mm(4.0, 160.0)).when("kind", &["pair"]),
        f("crossed", "form-crossed", Ctl::Flag).when("kind", &["pair"]),
        SCREW,
        f("lining", "form-lining", Ctl::Mm(0.0, 8.0)).more(),
        f("gap", "form-clamp-gap", Ctl::Mm(0.4, 6.0)).more(),
        f("wall", "form-around-pipe", Ctl::Mm(2.4, 20.0)).more(),
        f("assembled", "form-clamp-closed", Ctl::Flag).more(),
        COLOR,
    ], clamped),
    spec("add-tube-clip", "add_holder", Does::Adds, "do-add-holder", &[
        KIND, f("size", "form-held-size", Ctl::Mm(5.0, 300.0)),
        f("mouth", "form-clip-open", Ctl::Mm(0.0, 285.0)),
        f("height", "label-height", Ctl::Mm(4.0, 200.0)),
        HANG, HELD, f("wall", "label-wall", Ctl::Mm(1.2, 15.0)).more(), COLOR,
    ], fine),
    spec("add-cradle", "add_holder", Does::Adds, "do-add-holder", &[
        KIND, f("width", "form-device-width", Ctl::Mm(8.0, 500.0)),
        f("depth", "form-device-depth", Ctl::Mm(3.0, 300.0)),
        f("height", "form-device-height", Ctl::Mm(10.0, 500.0)),
        f("cable", "form-plug-gap", Ctl::Mm(0.0, 498.0)),
        HANG, HELD, f("border", "form-window-frame", Ctl::Mm(0.0, 200.0)).more(), f("wall", "label-wall", Ctl::Mm(1.2, 10.0)).more(), COLOR,
    ], fine),
    spec("add-gauge-housing", "add_holder", Does::Adds, "do-add-holder", &[
        KIND, f("size", "form-gauge-hole", Ctl::Mm(5.0, 200.0)),
        f("depth", "label-depth", Ctl::Mm(3.0, 300.0)),
        FRAME, HELD, HOUSE_WALL, COLOR,
    ], fine),
    spec("add-display-housing", "add_holder", Does::Adds, "do-add-holder", &[
        KIND, f("width", "form-open-width", Ctl::Mm(5.0, 400.0)),
        f("height", "form-open-height", Ctl::Mm(5.0, 400.0)),
        f("depth", "label-depth", Ctl::Mm(3.0, 300.0)),
        FRAME, HELD, HOUSE_WALL, COLOR,
    ], fine),
    spec("add-spool", "add_holder", Does::Adds, "do-add-holder", &[
        KIND, f("size", "form-spool-bar", Ctl::Mm(6.0, 150.0)),
        f("length", "label-length", Ctl::Mm(10.0, 300.0)),
        f("lip", "form-spool-rim", Ctl::Mm(0.0, 40.0)),
        f("bore", "form-spool-bore", Ctl::Mm(0.0, 100.0)), COLOR,
    ], fine),
    spec("add-light-channel", "add_light_channel", Does::Adds, "do-add-channel", &[
        f("strip", "form-light-strip", Ctl::Mm(5.0, 30.0)),
        f("length", "label-length", Ctl::Mm(20.0, 1000.0)),
        f("kind", "props-shape", Ctl::Choice(&[("flat", "channel-flat"), ("corner", "channel-corner")])),
        f("screws", "form-screw-holes", Ctl::Flag).when("kind", &["flat"]),
        f("clearance", "form-cover-gap", Ctl::Gap(0.0, 1.0)), COLOR,
    ], fine),
    spec("add-opengrid-board", "add_grid_board", Does::Adds, "do-add-grid", &[
        f("system", "form-board-thick", Ctl::Choice(&[("opengrid", "opengrid-full"), ("opengrid_lite", "opengrid-lite")])),
        TILES, TILE_ROWS,
        f("screws", "form-screw-holes", Ctl::Flag),
        f("joiner", "form-joiner", Ctl::Flag).more(), COLOR,
    ], fine),
    spec("add-opengrid-snap", "add_grid_snap", Does::Adds, "do-add-snaps", &[
        f("count", "form-how-many", Ctl::Count(1, 50)),
        f("head", "form-snap-head", Ctl::Flag), COLOR,
    ], fine),
    spec("add-gridfinity-plate", "add_grid_board", Does::Adds, "do-add-grid", &[
        f("system", "fastener-kind", Ctl::Fixed).more(), TILES, TILE_ROWS,
        f("magnets", "form-magnets", Ctl::Flag), COLOR,
    ], fine),
    spec("add-drawer-base", "add_drawer_base", Does::Adds, "do-add-grid", &[
        f("width", "form-drawer-width", Ctl::Mm(43.0, 2000.0)),
        f("depth", "form-drawer-depth", Ctl::Mm(43.0, 2000.0)),
        f("printer", "form-printer-room", Ctl::Point),
        f("strips", "form-strips", Ctl::Flag),
        f("middle", "form-strips-round", Ctl::Flag).when("strips", &["true"]),
        f("magnets", "form-magnets", Ctl::Flag),
        f("gap", "form-drawer-gap", Ctl::Mm(0.0, 5.0)).more(),
        f("assembled", "form-in-drawer", Ctl::Flag).more(),
        COLOR,
    ], drawer_base),
    spec("add-gridfinity-bin", "add_grid_bin", Does::Adds, "do-add-container", &[
        TILES, TILE_ROWS,
        f("units", "form-bin-units", Ctl::Count(2, 30)),
        f("across", "form-side-by-side", Ctl::Count(1, 20)),
        f("along", "form-rows-deep", Ctl::Count(1, 20)),
        TAB, SCOOP, f("lip", "form-bin-lip", Ctl::Flag).more(), f("magnets", "form-magnets", Ctl::Flag).more(),
        f("wall", "label-wall", Ctl::Mm(0.8, 2.6)).more(), COLOR,
    ], fine),
    spec("modify-optimize-train", "optimize_gear_train", Does::Changes, "do-optimize-train", &[
        f("input", "train-input", Ctl::Gear),
        f("output", "train-output", Ctl::Gear),
        f("between", "train-between", Ctl::Parts).auto(),
        f("same_direction", "train-direction", Ctl::Either("train-same", "train-opposite")).auto(),
        f("ratio", "train-ratio", Ctl::Num(0.001, 1000.0, "")).more().auto(),
        f("keep_all", "train-keep-all", Ctl::Flag).more(),
    ], train),
    spec("modify-mount-gears", "mount_gears", Does::Changes, "do-mount-gears", &[
        f("gears", "form-gears", Ctl::Parts),
        f("pins", "form-pins", Ctl::Choice(&[("printed", "pins-printed"), ("metal", "pins-metal")])),
        f("board", "form-board", Ctl::Part).auto(),
        f("caps", "form-caps", Ctl::Flag),
        f("stops", "form-stops", Ctl::Flag),
        f("pin_diameter", "form-pin", Ctl::Mm(2.0, 50.0)).more().auto(),
        f("clearance", "form-pin-room", Ctl::Mm(0.0, 2.0)).more().auto(),
        f("thickness", "form-bars", Ctl::Mm(2.0, 50.0)).when("board", UNSET).more().auto(),
        f("other_side", "form-other-side", Ctl::Flag).when("board", UNSET).more(),
    ], mount),
];

pub fn find(key: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.key == key)
}

/// The values a form opens with. Those left out are chosen by the program
/// or taken from what is selected.
pub fn usual(key: &str) -> Value {
    match key {
        "add-planetary" => json!({"module": 1.5, "sun_teeth": 12, "planet_teeth": 18, "planets": 3, "thickness": 8, "bore": 3, "rim": 4}),
        "add-compound-gear" => json!({"teeth_1": 40, "teeth_2": 12, "teeth_3": 0, "module": 1.5, "width": 8, "bore": 5, "bore_kind": "round", "gap": 0.5}),
        "add-planetary-gearbox" => json!({"sun_teeth": 12, "planet_teeth": 18, "planets": 3, "module": 1.5, "thickness": 8, "bore": 5, "bore_kind": "round", "output": 8, "output_kind": "d", "output_length": 15, "wall": 3, "pins": "printed", "clearance": 0.2, "fit": "slide", "assembled": true}),
        "add-printed-shaft" => json!({"kind": "spline", "size": 10, "length": 60, "lying": true}),
        "add-crank" => json!({"radius": 50, "bore": 8, "bore_kind": "round", "knob": 22, "knob_length": 40, "thickness": 8, "clearance": 0.2, "fit": "slide", "assembled": true}),
        "add-cam" => json!({"kind": "harmonic", "base_radius": 12, "lift": 5, "lobes": 1, "thickness": 6, "bore": 5}),
        "add-curve-cam" => json!({"points": [[0, 0], [90, 8], [180, 8], [270, 0]], "between": "stop", "follower": "roller", "base_radius": 20, "roller": 10, "length": 40, "thickness": 6, "assembled": true, "bore": 5, "clearance": 0.2, "fit": "slide"}),
        "add-ratchet" => json!({"teeth": 16, "diameter": 40, "thickness": 6, "bore": 5}),
        "add-geneva" => json!({"slots": 6, "crank_radius": 15, "thickness": 5, "bore": 3, "clearance": 0.2, "fit": "slide"}),
        "add-pin-hinge" => json!({"length": 40, "leaf_width": 15, "thickness": 3, "knuckles": 5, "pin_diameter": 3, "clearance": 0.3, "fit": "print_in_place"}),
        "add-dovetail" => json!({"length": 30, "width": 12, "depth": 5, "angle": 60, "clearance": 0.2, "fit": "slide"}),
        "add-boss" => json!({"size": "M3", "kind": "self_tap", "wall": 1.6}),
        "add-insert" => json!({"size": "M3", "kind": "heat_set", "wall": 1.6}),
        "add-board-outline" => json!({"path": "", "thickness": 1.6}),
        "add-escapement" => json!({"diameter": 40, "teeth": 30, "thickness": 4, "bore": 3}),
        "add-four-bar" => json!({"crank": 20, "coupler": 60, "rocker": 45, "ground": 65, "pen": false, "point_along": 30, "point_out": 30, "width": 8, "thickness": 4, "pin_diameter": 3}),
        "add-crank-slider" => json!({"crank": 12, "rod": 50, "width": 8, "thickness": 4, "pin_diameter": 3}),
        "add-cam-follower" => json!({"direction": [1, 0, 0], "follower": "flat", "length": 30, "width": 6, "roller": 10, "clearance": 0.2, "fit": "slide"}),
        "add-connector" => json!({"kind": "usb-c", "position": [0, 0, 10], "direction": [0, 1, 0], "clearance": 0.3, "fit": "loose", "depth": 20}),
        "add-fan" => json!({"size": 40, "position": [0, 0, 25], "direction": [0, 1, 0], "grille": true, "depth": 20}),
        "add-spring" => json!({"kind": "coil", "material": "petg", "force": 5, "travel": 8, "across": 25, "length": 60, "often": "sometimes"}),
        "add-coil-spring" => json!({"material": "petg", "wire": 2.4, "diameter": 24, "length": 45, "turns": 6, "travel": 8, "section": "flat", "ends": "ground"}),
        "add-pull-spring" => json!({"material": "petg", "wire": 2.4, "diameter": 20, "turns": 8, "travel": 8, "section": "flat"}),
        "add-torsion-spring" => json!({"material": "petg", "wire": 2.4, "diameter": 20, "turns": 5, "leg": 20, "travel": 45, "section": "flat"}),
        "add-clock-spring" => json!({"material": "petg", "thickness": 1.2, "width": 8, "diameter": 50, "turns": 5, "travel": 180, "shaft": 5}),
        "add-leaf-spring" => json!({"kind": "single", "material": "petg", "thickness": 1.6, "length": 60, "rise": 8, "travel": 4, "width": 10}),
        "add-disc-spring" => json!({"material": "petg", "thickness": 1.6, "diameter": 40, "hole": 16, "rise": 1.6, "travel": 1}),
        "add-wave-spring" => json!({"material": "petg", "thickness": 1.2, "diameter": 40, "waves": 3, "rise": 4, "travel": 4, "rings": 3}),
        "add-zigzag-spring" => json!({"material": "petg", "thickness": 1.6, "across": 25, "length": 50, "folds": 6, "travel": 6, "width": 8}),
        "add-snap-hook" => json!({"material": "petg", "length": 20, "thickness": 2, "width": 8, "depth": 1.2, "hold": 90, "lead": 30, "taper": true, "catch": false, "clearance": 0.2, "fit": "slide"}),
        "add-snap-clip" => json!({"material": "petg", "bar": 10, "wall": 1.6, "mouth": 9.2, "width": 8}),
        "add-living-hinge" => json!({"material": "pp", "length": 40, "leaf": 20, "web": 0.4, "gap": 4, "angle": 90, "thickness": 2}),
        "add-cable" => json!({"from": {"point": [0, 0, 10], "way": [1, 0, 0]}, "to": {"point": [70, 40, 30], "way": [-1, 0, 0]}, "diameter": 4, "gap": 0.5}),
        "modify-follow" => json!({"height": 2, "offset": 0, "at": "on_top", "gap": 0, "holes": true, "cutouts": false}),
        "add-path-bar" => json!({"points": [[0, 0, 5], [30, 0, 5], [30, 30, 5]], "section": "round", "diameter": 5, "width": 8, "height": 4, "bend": 0, "closed": false, "raise": 0, "corner": 0, "turn": 0}),
        "add-hull" => json!({"points": [[0, 0, 0], [30, 0, 0], [30, 20, 0], [0, 20, 0], [0, 0, 15], [0, 20, 15]]}),
        "add-rock" => json!({"width": 40, "depth": 30, "height": 20, "roughness": 0.35, "seed": 1, "facets": 40}),
        "add-box-lid" => json!({"width": 60, "depth": 40, "height": 25, "wall": 2, "rim": 4, "clearance": 0.2, "fit": "slide", "assembled": false}),
        "add-tray" => json!({"width": 120, "depth": 80, "height": 25, "columns": 3, "rows": 2, "lid": "none", "clearance": 0.2, "fit": "slide", "wall": 1.6, "radius": 3, "scoop": false, "label": false}),
        "add-case" => json!({"width": 110, "depth": 80, "height": 60, "lid_height": 20, "latch": "toggle", "latches": 0, "magnet": 6, "magnet_height": 3, "handle": false, "columns": 1, "rows": 1, "seal": 0, "padlock": false, "hinge": true, "clearance": 0.2, "fit": "slide", "pins": "printed", "pin": 3, "wall": 2.4, "radius": 8, "assembled": false}),
        "add-traced-tray" => json!({"sheet": "a4", "sensitivity": 50, "clearance": 0.8, "pocket_depth": 12, "make": "tray", "finger": 18, "border": 6, "floor": 1.6, "radius": 4}),
        "file-publish" => json!({"moving": true, "drawing": true}),
        "add-drawer-bins" => json!({"width": 400, "depth": 300, "height": 50, "columns": 3, "rows": 2, "printer": [220, 220, 220], "label": false, "scoop": false, "gap": 0.4, "wall": 1.6, "radius": 4, "assembled": true}),
        "add-drawer-base" => json!({"width": 400, "depth": 300, "printer": [220, 220, 220], "strips": true, "middle": true, "magnets": false, "gap": 0.5, "assembled": true}),
        "add-nozzle" => json!({"hose": 32, "side": "over", "mouth": "slot", "width": 60, "height": 8, "bend": 0, "hold": "plain", "cuff": 30, "clearance": 0.2, "fit": "slide", "wall": 2}),
        "add-hose-branch" => json!({"hose": 32, "side": "over", "out": 32, "out_2": 32, "out_side": "over", "angle": 45, "hold": "plain", "cuff": 30, "clearance": 0.2, "fit": "slide", "wall": 2}),
        "add-hose-coupling" => json!({"hose": 32, "side": "over", "hose_2": 32, "side_2": "over", "magnet": 6, "magnet_height": 3, "magnets": 6, "hold": "plain", "cuff": 30, "clearance": 0.2, "fit": "slide", "wall": 2}),
        "add-hose-barb" => json!({"hose": 12, "end": "barb", "hose_2": 12, "hose_3": 12, "bend": 0, "angle": 45, "thread": "g1/2", "barbs": 3, "wall": 1.6}),
        "add-hose-test" => json!({"hose": 32, "side": "over", "wall": 2}),
        "add-stack-bin" => json!({"width": 100, "depth": 70, "height": 50, "columns": 2, "rows": 1, "clearance": 0.2, "fit": "slide", "wall": 1.6, "scoop": false, "label": true, "stack": true}),
        "add-wall-bin" => json!({"width": 110, "depth": 70, "height": 60, "front": 30, "mount": "keyhole", "columns": 1, "wall": 1.6, "scoop": false}),
        "add-slide-box" => json!({"width": 90, "depth": 60, "height": 30, "columns": 2, "rows": 1, "clearance": 0.2, "fit": "slide", "wall": 2, "lid": "slide"}),
        "add-jar" => json!({"shape": "round", "width": 60, "height": 60, "wall": 2, "clearance": 0.2, "fit": "slide", "lid": "screw"}),
        "add-sorter" => json!({"shape": "round", "width": 90, "height": 18, "columns": 7, "clearance": 0.2, "fit": "slide", "wall": 1.6, "lid": "cap"}),
        "add-cup" => json!({"shape": "round", "width": 75, "height": 100, "wall": 2, "stack": false, "clearance": 0.2, "fit": "slide"}),
        "add-hook" => json!({"kind": "hook", "size": 25, "width": 16, "thickness": 6, "mount": "screws"}),
        "add-pegs" => json!({"kind": "pegs", "count": 2, "gap": 30, "reach": 60, "width": 8, "thickness": 8, "lip": 6, "mount": "screws"}),
        "add-tool-rack" => json!({"kind": "rack", "size": 12, "count": 8, "slot": 7, "spacing": 10, "thickness": 8, "mount": "screws", "clearance": 0.2, "fit": "slide"}),
        "add-cable-comb" => json!({"kind": "rack", "size": 6, "count": 6, "slot": 4, "spacing": 5, "thickness": 5, "mount": "screws", "clearance": 0.2, "fit": "slide"}),
        "add-bit-holder" => json!({"kind": "pockets", "pocket": "hex", "size": 6.35, "depth": 12, "count": 8, "rows": 2, "spacing": 3, "mount": "none", "clearance": 0.2, "fit": "slide"}),
        "add-battery-holder" => json!({"kind": "pockets", "cell": "aa", "count": 6, "rows": 2, "spacing": 1.6, "mount": "none", "clearance": 0.3, "fit": "loose"}),
        "add-ring-holder" => json!({"kind": "ring", "size": 66, "height": 30, "ledge": 5, "wall": 2.4, "mount": "screws", "clearance": 0.3, "fit": "loose"}),
        "add-pipe-clamp" => json!({"pipe": 25, "kind": "wall", "count": 1, "width": 16, "pipe_2": 25, "crossed": true, "screw": "M4", "lining": 0, "gap": 1, "wall": 4, "assembled": false}),
        "add-tube-clip" => json!({"kind": "ring", "size": 25, "height": 20, "mouth": 20, "wall": 2.4, "mount": "screws", "clearance": 0.2, "fit": "slide"}),
        "add-cradle" => json!({"kind": "cradle", "width": 75, "depth": 12, "height": 60, "cable": 14, "border": 8, "wall": 2.4, "mount": "screws", "clearance": 0.3, "fit": "loose"}),
        "add-gauge-housing" => json!({"kind": "housing", "size": 45, "depth": 20, "frame": 8, "wall": 2.4, "clearance": 0.2, "fit": "slide"}),
        "add-display-housing" => json!({"kind": "housing", "width": 46, "height": 27, "depth": 20, "frame": 8, "wall": 2.4, "clearance": 0.2, "fit": "slide"}),
        "add-spool" => json!({"kind": "spool", "size": 28, "length": 70, "lip": 8, "bore": 8}),
        "add-light-channel" => json!({"strip": 10, "length": 180, "kind": "flat", "screws": false, "clearance": 0.2, "fit": "slide"}),
        "add-opengrid-board" => json!({"system": "opengrid", "columns": 6, "rows": 6, "screws": true, "joiner": false}),
        "add-opengrid-snap" => json!({"count": 4, "head": true}),
        "add-gridfinity-plate" => json!({"system": "gridfinity", "columns": 4, "rows": 3, "magnets": false}),
        "add-gridfinity-bin" => json!({"columns": 2, "rows": 1, "units": 6, "across": 2, "along": 1, "label": true, "scoop": false, "lip": true, "magnets": false, "wall": 1.2}),
        "modify-circle" => json!({"count": 3, "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 360, "linked": false}),
        "modify-snap" => json!({"side": "top", "gap": 0, "center": true}),
        "modify-split" => json!({"printer": [220, 220, 220], "join": "pins", "magnet_height": 3, "clearance": 0.1, "fit": "snug", "count": 0, "pieces_x": 0, "pieces_y": 0, "pieces_z": 0, "numbers": true, "assembled": false}),
        "add-join-test" => json!({"join": "pins", "magnet_height": 3, "clearance": 0.1, "fit": "snug"}),
        "modify-cut-plane" => json!({"normal": [0, 0, 1], "offset": 10}),
        "modify-cut-clearance" => json!({"clearance": 0.2, "fit": "slide", "keep_tools": true}),
        "joint-ball" => json!({"center": [0, 0, 10], "direction": [0, 0, 1], "diameter": 8, "clearance": 0.15, "fit": "snug", "opening_deg": 55, "slots": 2, "slot_width": 0.8, "socket_moves": false}),
        "joint-spring" => json!({"loaded": 0, "rate": 1, "released": false}),
        "print-run" => json!({"push": 0, "material": "pla", "down": [0, 0, -1], "seconds": 120, "points": 160}),
        "joint-link" => json!({"ratio": 1, "swing": 0, "cycles": 1, "phase": 0}),
        "joint-curve" => json!({"points": [[0, 0], [90, 5], [180, 5], [270, 0]], "between": "stop"}),
        "print-parts" => json!({"wall": 0.8, "infill": 15, "flow": 10, "material": "pla", "prices": {}}),
        "print-stack" => json!({"sizes": [{"name": tr("stack-space"), "size": 40}, {"name": tr("answer-part"), "size": -39.5}], "least": 0, "nozzle": 0.4}),
        "print-heat" => json!({"temperature": 80, "gap": 5}),
        "print-material" => json!({"process": "", "outdoor": false, "food_contact": false, "max_cost": 5}),
        "print-fits" => json!({"nozzle": 0.4, "layer_height": 0.2, "material": "pla", "correction": 0}),
        "add-fit-test" => json!({}),
        "add-bend-test" => json!({"test": "bend", "material": "pla"}),
        "add-break-test" => json!({"test": "break", "material": "pla"}),
        "add-slide-test" => json!({"test": "slide", "material": "pla"}),
        "print-compare" => json!({"test": "bend", "material": "pla", "arm": 50}),
        "add-bearing" => bought_values("bearing-608", "press"),
        "add-linear-bearing" => bought_values("linear-lm8uu", "snug"),
        "add-stepper" => bought_values("stepper-nema17-48", "slide"),
        "add-gear-motor" => bought_values("gearmotor-n20", "slide"),
        "add-servo" => bought_values("servo-sg90", "slide"),
        "add-shaft" => bought_values("shaft-8", "slide"),
        "add-lead-screw" => bought_values("leadscrew-t8", "slide"),
        "add-magnet" => bought_values("magnet-disc-10x3", "snug"),
        "add-profile" => bought_values("profile-2020", "slide"),
        "add-pulley" => json!({"kind": "gt2", "teeth": 20, "diameter": 40, "belt_width": 6, "bore": 5, "bore_kind": "round", "fit": "snug", "clearance": 0.1, "flanges": true, "hub": 7, "screw": "M3", "ease": 0.1}),
        "add-belt" => json!({"teeth_1": 20, "teeth_2": 60, "centre_distance": 100, "pitch": 2}),
        "add-knob" => json!({"diameter": 30, "height": 15, "grips": 7, "hold": "nut", "screw": "M5", "bore": 6, "bore_kind": "round", "fit": "snug", "clearance": 0.1}),
        "add-collar" => json!({"bore": 8, "outer": 20, "width": 10, "kind": "clamp", "screw": "M3", "bore_kind": "round", "fit": "snug", "clearance": 0.1}),
        "add-coupler" => json!({"bore_1": 5, "bore_2": 8, "outer": 20, "length": 36, "kind": "rigid", "screw": "M3", "bore_kind": "round", "fit": "snug", "clearance": 0.1}),
        "add-hub" => json!({"bore": 8, "flange": 36, "thickness": 4, "hub": 16, "height": 14, "screws": 4, "screw": "M3", "bore_kind": "round", "fit": "snug", "clearance": 0.1}),
        "add-foot" => json!({"diameter": 20, "height": 10, "screw": "M4"}),
        "add-handle" => json!({"span": 90, "height": 32, "thickness": 9, "width": 14, "screw": "M4"}),
        "add-cable-clip" => json!({"cable": 6, "width": 10, "wall": 2, "screw": "M3"}),
        "add-corner-bracket" => json!({"profile": "profile-2020", "thickness": 5}),
        "add-beam" => json!({"section": "i", "height": 20, "width": 15, "wall": 3, "length": 150, "load": 20, "support": "both_ends", "material": "pla"}),
        "add-gusset" => json!({"first": [10, 0, 0], "first_way": [0, 0, 1], "second": [0, 0, 10], "second_way": [1, 0, 0], "length": 20, "height": 20, "thickness": 3, "count": 1, "spacing": 20, "kind": "straight"}),
        "add-truss" => json!({"length": 120, "height": 35, "thickness": 4, "bar": 4, "bays": 4}),
        "add-pattern" => json!({"pattern": "isogrid", "cell": 10, "rib": 2, "edge": 4}),
        "modify-cut-seat" => json!({"slit": false}),
        "add-belt-drive" => json!({"kind": "gt2", "driver_teeth": 20, "driven_teeth": 40, "driver_diameter": 20, "driven_diameter": 40, "center_distance": 60, "move_second": false, "clearance": 0.1, "fit": "snug", "width": 6, "cord": 4, "bore": 5, "idler": false, "rims": true, "printed_belt": false}),
        "add-chain-drive" => json!({"chain": "25", "driver_teeth": 13, "driven_teeth": 26, "center_distance": 80, "move_second": false, "clearance": 0.1, "fit": "snug", "bore": 5, "idler": false}),
        "add-cycloidal" => json!({"ratio": 11, "diameter": 70, "discs": 2, "thickness": 6, "clearance": 0.2, "fit": "slide", "assembled": true, "bore": 5}),
        "add-strain-wave" => json!({"ratio": 30, "diameter": 70, "width": 8, "wall": 0.8, "clearance": 0.1, "fit": "snug", "assembled": true, "bore": 5}),
        "add-gearbox" => json!({"motor_rpm": 3000, "output_rpm": 100, "torque": 0.5, "material": "petg", "plan": "small", "bore": 5}),
        "modify-mount-gears" => json!({"pins": "printed", "caps": true, "stops": true, "other_side": false}),
        "modify-optimize-train" => json!({"keep_all": false}),
        "modify-gear-load" => json!({"speed": 300, "torque": 400, "material": "pla"}),
        _ => json!({}),
    }
}

/// A bought part stands on the plate until a wall is clicked, and then
/// gets its seat with the fit it usually wants.
fn bought_values(component: &str, fit: &str) -> Value {
    json!({"component": component, "length": 100, "mount": "plate", "direction": [0, 0, -1], "seat": true, "fit": fit, "clearance": 0.1})
}

fn held(_: &Document, v: &Values) -> Wrong {
    let on = |name: &str| v.get(name).and_then(Value::as_bool) == Some(true);
    let missing = v.get("mount").and_then(Value::as_str) == Some("face") && on("seat") && v.get("body").is_none_or(Value::is_null);
    missing.then(|| ("body", tr("err-holder")))
}

fn seat(doc: &Document, v: &Values) -> Wrong {
    let shape = |name: &str| doc.part(v.get(name)?.as_u64()?).map(|p| &p.shape);
    let kind = components::seat_kind(shape("component")?);
    if kind.is_none() {
        return Some(("component", tr("err-no-seat")));
    }
    if matches!(shape("target")?, Shape::Device(_)) {
        return Some(("target", tr("err-seat-bought")));
    }
    if v.get("slit").and_then(Value::as_bool) == Some(true) && kind != Some("linear_bearing") {
        return Some(("slit", tr("err-slit-only")));
    }
    other_part(v, "component", "target")
}

fn grips(_: &Document, v: &Values) -> Wrong {
    (1..3).contains(&count(v, "grips")).then(|| ("grips", tr("err-grips")))
}

fn screw_of(v: &Values) -> Option<gp_kernel::fasteners::FastenerInfo> {
    MetricSize::parse(v.get("screw")?.as_str()?).ok().map(info)
}

/// The hole of a part on a shaft, as the kernel makes it.
fn bore_of(v: &Values, name: &str) -> Option<gp_kernel::printed::Bore> {
    let flat = v.get("shaft_flat").and_then(Value::as_f64).filter(|_| name == "bore");
    gp_kernel::printed::Bore::parse(v.get("bore_kind")?.as_str()?, num(v, name), flat, num(v, "clearance")).ok()
}

/// Enough material around the shaft and beside the screw.
fn collar(_: &Document, v: &Values) -> Wrong {
    let clamp = v.get("kind").and_then(Value::as_str) == Some("clamp");
    let (outer, width) = gp_kernel::printed::collar_least(&bore_of(v, "bore")?, clamp, v.get("screw")?.as_str()?).ok()?;
    at_least(v, "outer", "form-at-least", outer).or_else(|| at_least(v, "width", "form-at-least", width))
}

fn coupler(_: &Document, v: &Values) -> Wrong {
    let bends = v.get("kind").and_then(Value::as_str) == Some("flexible");
    let (outer, length) = gp_kernel::printed::coupler_least(&bore_of(v, "bore_1")?, &bore_of(v, "bore_2")?, bends, v.get("screw")?.as_str()?).ok()?;
    at_least(v, "outer", "form-at-least", outer).or_else(|| at_least(v, "length", "form-at-least", length))
}

/// It cannot bend tighter than round its own side.
fn cable(_: &Document, v: &Values) -> Wrong {
    v.get("bend").filter(|b| b.is_number())?;
    at_least(v, "bend", "form-at-least", num(v, "diameter") / 2.0)
}

/// The legs hold their screws, and the hand goes between them.
fn bow(_: &Document, v: &Values) -> Wrong {
    let thin = screw_of(v)?.diameter + 2.4;
    let thick = num(v, "thickness");
    at_least(v, "thickness", "form-at-least", thin)
        .or_else(|| at_least(v, "width", "form-at-least", thin))
        .or_else(|| at_least(v, "span", "form-at-least", 2.0 * thick + 15.0))
        .or_else(|| at_least(v, "height", "form-at-least", thick + 15.0))
}

/// The screw heads lie on the flange beside the neck.
fn flange(_: &Document, v: &Values) -> Wrong {
    let head = screw_of(v)?.socket_head_diameter + 1.0;
    at_least(v, "height", "form-at-least", num(v, "thickness") + 5.0).or_else(|| at_least(v, "flange", "form-at-least", (num(v, "hub") + 2.0 * head + 2.0).ceil()))
}

/// So many bins must have room side by side.
fn drawer(_: &Document, v: &Values) -> Wrong {
    use gp_kernel::drawers::LEAST;
    if v.contains_key("bins") {
        return None;
    }
    [("columns", "width"), ("rows", "depth")].into_iter().find_map(|(n, all)| {
        let most = (num(v, all) / LEAST).floor();
        (num(v, n) > most).then(|| say(n, "err-case-many", most)).flatten()
    })
}

fn drawer_base(_: &Document, v: &Values) -> Wrong {
    use gp_kernel::drawers::LEAST_ROOM;
    let least = (gp_kernel::grids::GRIDFINITY + 2.0 * num(v, "gap")).ceil();
    if v.get("printer").and_then(Value::as_array).is_some_and(|p| p.iter().any(|n| n.as_f64().is_none_or(|n| n < LEAST_ROOM))) {
        return say("printer", "form-at-least", LEAST_ROOM);
    }
    at_least(v, "width", "form-at-least", least).or_else(|| at_least(v, "depth", "form-at-least", least))
}

/// Each joint comes in its own sizes.
fn splits(_: &Document, v: &Values) -> Wrong {
    use gp_kernel::splitting::{Join, LEAST_ROOM};
    if v.get("printer").and_then(Value::as_array).is_some_and(|p| p.iter().any(|n| n.as_f64().is_none_or(|n| n < LEAST_ROOM))) {
        return say("printer", "form-at-least", LEAST_ROOM);
    }
    let join = Join::parse(v.get("join")?.as_str()?).ok()?;
    let (least, most) = join.range();
    match num(v, "size") {
        _ if join == Join::None || !v.get("size").is_some_and(Value::is_number) => None,
        n if n < least => say("size", "form-at-least", least),
        n if n > most => say("size", "err-case-most", most),
        _ => None,
    }
}

/// Everything on a case needs its room; the kernel knows how much.
fn case(_: &Document, v: &Values) -> Wrong {
    let limit = gp_kernel::api::case(&Value::Object(v.clone())).ok()?.limit()?;
    let counted = ["columns", "rows", "latches"].contains(&limit.field);
    match limit.why {
        "hinge" => Some(("latch", tr("err-case-hinge"))),
        "handle" if limit.field == "latches" => Some(("latches", tr("err-case-two"))),
        "handle" => say(limit.field, "err-case-handle", limit.number),
        "base" => say(limit.field, "err-case-low", limit.number),
        "most" => say(limit.field, if counted { "err-case-many" } else { "err-case-most" }, limit.number),
        _ => say(limit.field, "form-at-least", limit.number),
    }
}

/// What the kernel cannot make of a part for hoses, and what it can.
fn hose_limit(limit: Option<gp_kernel::nozzles::Limit>) -> Wrong {
    let limit = limit?;
    match limit.why {
        "over" => Some((limit.field, tr("err-hose-screw"))),
        "most" => say(limit.field, if ["magnets", "barbs", "count"].contains(&limit.field) { "err-case-many" } else { "err-case-most" }, limit.number),
        _ => say(limit.field, "form-at-least", limit.number),
    }
}

fn hosed(_: &Document, v: &Values) -> Wrong {
    hose_limit(gp_kernel::api::nozzle(&Value::Object(v.clone())).ok()?.limit())
}

fn branched(_: &Document, v: &Values) -> Wrong {
    hose_limit(gp_kernel::api::hose_branch(&Value::Object(v.clone())).ok()?.limit())
}

fn coupled(_: &Document, v: &Values) -> Wrong {
    hose_limit(gp_kernel::api::hose_coupling(&Value::Object(v.clone())).ok()?.limit())
}

fn barbed(_: &Document, v: &Values) -> Wrong {
    hose_limit(gp_kernel::api::hose_barb(&Value::Object(v.clone())).ok()?.limit())
}

fn clamped(_: &Document, v: &Values) -> Wrong {
    hose_limit(gp_kernel::api::pipe_clamp(&Value::Object(v.clone())).ok()?.limit())
}

fn ringed(_: &Document, v: &Values) -> Wrong {
    let side = gp_kernel::api::hose_side(&Value::Object(v.clone()), "side", gp_kernel::nozzles::Side::Over).ok()?;
    hose_limit(gp_kernel::nozzles::rings_limit(num(v, "hose"), side, num(v, "wall")))
}

/// A wall mount needs a back that is large enough for it.
fn hung_box(_: &Document, v: &Values) -> Wrong {
    let (width, height) = gp_kernel::containers::Mount::parse(v.get("mount")?.as_str()?).ok()?.least();
    at_least(v, "width", "form-at-least", width).or_else(|| at_least(v, "height", "form-at-least", height))
}

/// Refusals with numbers in them: a piece of the kernel's sentence, the
/// fields it can be about, and what is said instead with those numbers.
const LIMITS: &[(&str, &[&str], &str)] = &[
    ("too sharp for this cam", &["base_radius"], "err-cam-sharp"),
    ("leaves no cam around it", &["bore"], "err-bore"),
    ("the spring is closed when", &["wind"], "err-run-closed"),
    ("flat of a D shaft", &["shaft_flat"], "err-between"),
    ("two flats must be less than", &["shaft_flat"], "err-flats"),
    ("shaft hole leaves too little", &["bore", "bore_1"], "err-bore"),
    ("the hub has to be at least", &["hub"], "err-hub-low"),
    ("too small for an", &["diameter"], "err-size-for-screw"),
    ("needs a foot at least", &["diameter"], "err-size-for-screw"),
    ("wide outside", &["outer"], "form-at-least"),
    ("`width` must be at least", &["width"], "form-at-least"),
    ("`depth` must be at least", &["depth"], "form-at-least"),
    ("needs a collar at least", &["width"], "form-at-least"),
    ("coupler has to be at least", &["length"], "form-at-least"),
    ("flange has to be at least", &["flange"], "form-at-least"),
    ("do not fit beside each other", &["screws"], "err-screws-crowd"),
    ("the pulleys would touch", &["centre_distance"], "form-at-least"),
    ("wall is too thick", &["wall"], "err-wall-section"),
    ("would run into each other", &["spacing", "count"], "err-gussets-close"),
    ("look the same way", &["second"], "err-gusset-parallel"),
    ("form an outer corner", &["second"], "err-gusset-outer"),
    ("do not touch the part", &["length"], "err-gusset-loose"),
    ("lie inside the part", &["length"], "err-gusset-inside"),
    ("this one is bought", &["body", "target"], "err-seat-bought"),
    ("this is a bought part", &["body"], "err-seat-bought"),
    ("the bars fill the plate", &["bar"], "err-bars-fill"),
    ("tens of thousands", &["cell"], "err-cells-many"),
    ("not a flat plate", &["body"], "err-not-plate"),
    ("too small for this edge", &["edge"], "err-edge-wide"),
    ("ribs leave no openings", &["cell"], "err-cell-small"),
    ("no opening of this size", &["cell"], "err-cell-large"),
    ("cut the plate apart", &["rib"], "err-rib-thin"),
    ("does not lie inside this part", &["target", "body"], "err-seat-outside"),
    ("the cut does not touch", &["target", "body"], "err-seat-outside"),
    ("so a slit cannot open it", &["slit"], "err-slit-thick"),
    ("no wall beside the bearing", &["slit"], "err-slit-none"),
    ("mount it needs a back at least", &["mount"], "err-back-small"),
    ("compartments would be narrower", &["columns", "across"], "err-rooms-narrow"),
    ("slices would be too narrow", &["columns"], "err-rooms-narrow"),
    ("too low for its floor and lid", &["height"], "err-box-low"),
    ("must be two gears", &["output"], "err-train-one"),
    ("a train is laid out between spur", &["input"], "err-train-kinds"),
    ("must stand on parallel shafts", &["output"], "err-train-parallel"),
    ("stand on one shaft: there is no room", &["output"], "err-train-shaft"),
    ("lean opposite ways, so they can only turn against", &["same_direction"], "err-train-hands-against"),
    ("lean the same way, so they can only turn the same", &["same_direction"], "err-train-hands-same"),
    ("Gears between cannot change that", &["ratio"], "err-train-ratio"),
    ("two gears on one shaft are needed between them", &["between"], "err-train-levels"),
    ("the two gears reach into each other", &["output"], "err-train-reach"),
    ("to turn the same way the two gears need a gear between", &["between"], "err-train-need-one"),
    ("an odd number of gears between is needed", &["between"], "err-train-odd"),
    ("or have an even number of gears between", &["between"], "err-train-even"),
    ("no gears of 12 to 120 teeth bridge", &["between"], "err-train-far"),
    ("no layout was found in which the gears between clear", &["between"], "err-train-none"),
    ("too low for its floor and the one that stands in it", &["height"], "err-box-low-stack"),
    ("the neck of this jar", &["wall", "width"], "err-jar-neck"),
    ("`frame` is at least", &["frame"], "form-at-least"),
    ("`bend` is at most", &["bend"], "err-bend-most"),
    ("too wide for a bend of the path", &["bend"], "err-bend-narrow"),
    ("the path turns back on itself", &["points"], "err-path-back"),
    ("too narrow for screws", &["screws"], "err-channel-screws"),
];

/// The numbers in a sentence, without those that belong to a name like M3.
fn numbers_in(text: &str) -> Vec<f64> {
    let word = |w: &str| w.trim_matches(|c: char| !c.is_ascii_alphanumeric()).parse::<f64>().ok();
    text.split_whitespace().filter_map(word).collect()
}

/// What a limit named by the kernel means for a form.
fn limits(spec: Option<&Spec>, error: &str) -> Option<(&'static str, String)> {
    let fields = spec?.fields;
    let has = |name: &str| fields.iter().find(|f| f.name == name).map(|f| f.name);
    let found = numbers_in(error);
    let text = |key: &str| {
        let list: Vec<&dyn std::fmt::Display> = found.iter().map(|n| n as &dyn std::fmt::Display).collect();
        trf(key, &list)
    };
    // `wall` is 0.8 to 5 mm
    if let (Some(name), 2, true) = (error.split('`').nth(1).and_then(has), found.len(), error.contains("` is ")) {
        return Some((name, text("err-between")));
    }
    LIMITS.iter().filter(|l| error.contains(l.0)).find_map(|(_, names, key)| Some((names.iter().find_map(|n| has(n))?, text(key))))
}

/// Refusals of the kernel that only its own work can find: a piece of the
/// sentence, the fields it can be about, and what is said instead.
const REFUSALS: &[(&str, &[&str], &str)] = &[
    ("that far inside or outside", &["offset"], "outline-no-far"),
    ("has no outline to follow", &["of"], "outline-no-other"),
    ("scaled or bent as a whole", &["of"], "outline-no-formed"),
    ("none of these parts can be mounted", &["gears"], "err-mount-none"),
    ("each other's pivots", &["ground"], "err-bars-meet"),
    ("would make a loop", &["driven"], "err-loop"),
    ("does not lie along the axis", &["part"], "err-spring-axis"),
    ("does not push along the joint", &["part"], "err-spring-along"),
    ("straight at the axis of the hinge", &["part"], "err-spring-straight"),
    ("works on a hinge, not on a slider", &["part"], "err-spring-twists"),
    ("`to` above `from`", &["room"], "err-spring-room"),
    ("does not turn: give it a hinge first", &["wheels"], "err-wheel-turns"),
    ("wheels have to be driven by it", &["wheels"], "err-wheel-driven"),
    ("must turn: give a hinge", &["driver"], "err-driver-turns"),
    ("have the same angle", &["points"], "err-curve-angles"),
    ("at 0 and 360 degrees must be the same", &["points"], "err-curve-ends"),
    ("attached to itself", &["parent"], "err-loop"),
    ("same place", &["points"], "err-points-same"),
    ("does not reach the follower", &["direction"], "err-no-reach"),
    ("along the cam's shaft", &["direction"], "err-along-shaft"),
    ("plane does not pass", &["offset"], "err-plane"),
    ("fits the printer as it is", &["printer"], "err-fits-already"),
    ("pieces, more than", &["printer"], "err-many-pieces"),
    ("more than 200 pieces", &["printer"], "err-many-pieces"),
    ("needs a hinge", &["cam"], "err-choose-part"),
    ("curve is level", &["points"], "err-cam-level"),
    ("changes its speed at once", &["between"], "err-cam-at-once"),
    ("no sheet of paper", &["corners"], "err-no-sheet"),
    ("do not make a sheet", &["corners"], "err-sheet-corners"),
    ("found on the sheet", &["sensitivity"], "err-nothing-traced"),
    ("photo is too small", &["photo"], "err-photo-small"),
    ("photo cannot be read", &["photo"], "err-read-photo"),
    ("cannot read", &["path"], "err-read-file"),
    ("Edge.Cuts", &["path"], "err-board-outline"),
    ("board file", &["path"], "err-read-file"),
    ("empty", &["points"], "err-points-flat"),
    ("fits these shafts", &["shafts"], "err-belt-shafts"),
    ("not parallel", &["shafts"], "err-shafts-parallel"),
    ("in the same line", &["shafts"], "err-shafts-line"),
    ("too close together", &["shafts"], "err-shafts-close"),
    ("at least two different", &["shafts"], "err-shafts-two"),
    ("no room for an idler", &["idler"], "err-idler-room"),
    ("inside the loop", &["shafts"], "err-shafts-inside"),
    ("already driven by the other", &["shafts"], "err-shafts-loop"),
    ("shaft hole is too wide", &["bore"], "err-bore-shafts"),
];

/// The refusal of a change to a part with a lock.
pub const LOCKED: &str = "a part is locked";

/// What a refusal means for a form: a field and a sentence, or only the
/// sentence of the kernel.
pub fn explain(spec: Option<&Spec>, error: &str) -> (&'static str, String) {
    if error == LOCKED {
        return ("", tr("why-locked"));
    }
    for (piece, fields, key) in REFUSALS {
        let field = spec.and_then(|s| fields.iter().find(|name| s.fields.iter().any(|f| f.name == **name)));
        if let (Some(field), true) = (field, error.to_lowercase().contains(&piece.to_lowercase())) {
            return (field, tr(key));
        }
    }
    limits(spec, error).unwrap_or_else(|| {
        // An input the kernel names is the field of that name.
        let named: Vec<&Field> = spec.map_or(&[][..], |s| s.fields).iter().filter(|f| error.contains(&format!("`{}`", f.name))).collect();
        let text = named.iter().fold(trf("form-refused", &[&error]), |text, f| text.replace(&format!("`{}`", f.name), &trf("quoted", &[&tr(f.label)])));
        (named.first().map_or("", |f| f.name), text)
    })
}

/// The first thing that is missing or cannot work.
pub fn wrong(spec: &Spec, doc: &Document, v: &Values) -> Wrong {
    for field in spec.fields.iter().filter(|f| !f.auto && spec.shows(f, v)) {
        let value = v.get(field.name);
        let none = value.is_none_or(Value::is_null);
        let empty = value.and_then(Value::as_array).is_none_or(Vec::is_empty);
        let blank = value.and_then(Value::as_str).is_none_or(|s| s.trim().is_empty());
        let say = match field.ctl {
            Ctl::Part | Ctl::TurningPart | Ctl::Gear | Ctl::SpringPart | Ctl::DrawnPart if none => "err-choose-part",
            Ctl::Parts if empty => "err-choose-parts",
            Ctl::Joint | Ctl::LinkedJoint if none => "err-choose-joint",
            Ctl::File(_) | Ctl::Photo if blank => "err-choose-file",
            Ctl::Folder if blank => "err-choose-folder",
            _ => continue,
        };
        return Some((field.name, tr(say)));
    }
    (spec.check)(doc, v)
}

pub fn num(v: &Values, name: &str) -> f64 {
    v.get(name).and_then(Value::as_f64).unwrap_or(0.0)
}

fn count(v: &Values, name: &str) -> u32 {
    num(v, name).max(0.0) as u32
}

/// Rounded down or up to a tenth, so that the number named does work.
fn down(v: f64) -> f64 {
    ((v * 10.0 + 1e-6).floor() / 10.0).max(0.0)
}

fn up(v: f64) -> f64 {
    (v * 10.0 - 1e-6).ceil() / 10.0
}

fn say(field: &'static str, key: &str, value: f64) -> Wrong {
    Some((field, trf(key, &[&value])))
}

/// The hole may be this wide at most; too small a part has no room for any.
fn bore_at_most(v: &Values, most: f64) -> Wrong {
    at_most(v, "bore", "err-bore", most)
}

/// The number compared with is the one named, or following the advice could
/// miss by a hair.
fn at_most(v: &Values, field: &'static str, key: &str, most: f64) -> Wrong {
    let most = down(most);
    (num(v, field) > most + 1e-6).then(|| (field, trf(key, &[&most])))
}

fn at_least(v: &Values, field: &'static str, key: &str, least: f64) -> Wrong {
    let least = up(least);
    (num(v, field) < least - 1e-6).then(|| (field, trf(key, &[&least])))
}

fn other_part(v: &Values, a: &str, b: &'static str) -> Wrong {
    (v.get(a)? == v.get(b)?).then(|| (b, tr("err-other-part")))
}

fn planetary(_: &Document, v: &Values) -> Wrong {
    let (module, sun, planet, planets) = (num(v, "module"), count(v, "sun_teeth"), count(v, "planet_teeth"), count(v, "planets").max(2));
    let even = |p: u32| (2 * (sun + p)).is_multiple_of(planets);
    if !even(planet) {
        let near = (1..=planets).flat_map(|d| [planet + d, planet.saturating_sub(d)]).find(|p| *p >= 6 && even(*p));
        return say("planet_teeth", "err-planets-even", f64::from(near.unwrap_or(planet)));
    }
    let gear = |teeth| GearSpec { kind: GearKind::Spur, module, teeth, ..GearSpec::default() };
    let apart = mesh_pair(&gear(sun), &gear(planet)).ok()?.center_distance;
    let fits = |n: u32| 2.0 * apart * (std::f64::consts::PI / f64::from(n)).sin() > 2.0 * gear(planet).outer_radius() + 0.3;
    if !fits(planets) {
        return match (2..planets).rev().find(|n| fits(*n)) {
            Some(n) => say("planets", "err-planets-touch", f64::from(n)),
            None => Some(("planet_teeth", tr("err-planets-large"))),
        };
    }
    // A small sun pushes the planets out, and the ring must follow them.
    let ring = |sun: u32| {
        let apart = mesh_pair(&gear(sun), &gear(planet)).ok()?.center_distance;
        gp_kernel::gears::ring_shift_for(&gear(planet), sun + 2 * planet, apart).filter(|x| x.abs() <= 1.2)
    };
    if ring(sun).is_none() {
        let next = (sun + 1..=120).find(|s| (2 * (s + planet)).is_multiple_of(planets) && ring(*s).is_some())?;
        return say("sun_teeth", "err-planets-ring", f64::from(next));
    }
    bore_at_most(v, module * (f64::from(sun) - 2.5) - 1.0)
}

/// What a part that goes with gears is short of.
fn limit(l: Option<gp_kernel::gear_parts::Limit>) -> Wrong {
    let l = l?;
    say(l.field, if !l.most { "form-at-least" } else if l.field == "bore" { "err-bore" } else { "err-case-most" }, l.number)
}

fn compound(_: &Document, v: &Values) -> Wrong {
    // None, or a wheel.
    let third = count(v, "teeth_3");
    if third > 0 && third < 6 {
        return say("teeth_3", "err-third-wheel", 6.0);
    }
    limit(gp_kernel::api::compound_gear(&Value::Object(v.clone())).ok()?.limit())
}

/// The teeth have to go together first, as without a housing.
fn planetary_box(doc: &Document, v: &Values) -> Wrong {
    planetary(doc, v).filter(|w| w.0 != "bore").or_else(|| limit(gp_kernel::api::planetary_gearbox(&Value::Object(v.clone())).ok()?.limit()))
}

/// The motor sits on a gear that turns others.
/// At least one part that turns, and a board that is no gear.
fn mount(doc: &Document, v: &Values) -> Wrong {
    let gear = |id: Id| doc.part(id).is_some_and(|p| matches!(p.shape, Shape::Gear(_)));
    if !v.get("gears")?.as_array()?.iter().filter_map(Value::as_u64).any(|id| gp_kernel::gear_mount::turns(doc, id)) {
        return Some(("gears", tr("err-mount-gears")));
    }
    let board = v.get("board").and_then(Value::as_u64)?;
    let part = doc.part(board)?;
    if gear(board) || part.shape.is_bought() {
        return Some(("board", tr("err-mount-board")));
    }
    part.locked.then(|| ("board", tr("err-mount-locked")))
}

fn train(_: &Document, v: &Values) -> Wrong {
    let (a, b) = (v.get("input").and_then(Value::as_u64)?, v.get("output").and_then(Value::as_u64)?);
    (a == b).then(|| ("output", tr("err-train-one")))
}

fn gear_load(doc: &Document, v: &Values) -> Wrong {
    let id = v.get("gear").and_then(Value::as_u64)?;
    let runs = gp_kernel::gear_loads::drives(doc, id);
    (!runs).then(|| ("gear", tr("err-gear-alone")))
}

/// The bars of a soft material do not break, and a strip or spring that did
/// not move, or lies on the floor, was read wrongly.
fn tried(doc: &Document, v: &Values) -> Wrong {
    match v.get("test")?.as_str()? {
        "break" | "layers" => breaks(doc, v),
        "bend" => {
            let m = gp_kernel::materials::find(v.get("material")?.as_str()?)?;
            let length = v.get("length").and_then(Value::as_f64).unwrap_or_else(|| gp_kernel::trials::reach(m));
            (num(v, "moved") >= length).then(|| ("moved", trf("err-test-longer", &[&length])))
        }
        _ => None,
    }
}

/// What bends round without breaking has no strength to be found this way.
fn breaks(_: &Document, v: &Values) -> Wrong {
    let m = gp_kernel::materials::find(v.get("material")?.as_str()?)?;
    m.flexible.then(|| ("material", trf("err-test-soft", &[&m.name])))
}

/// Only a spring can be wound.
fn runs(doc: &Document, v: &Values) -> Wrong {
    let joint = v.get("joint").and_then(Value::as_u64)?;
    let sprung = doc.springs.iter().any(|s| s.joint == crate::running::leader(doc, joint));
    (!sprung && v.get("wind").is_some_and(|w| !w.is_null())).then(|| ("wind", tr("err-run-no-spring")))
}

fn post(_: &Document, v: &Values) -> Wrong {
    let size = MetricSize::parse(v.get("size")?.as_str()?).ok()?;
    let insert = v.get("kind").and_then(Value::as_str) == Some("heat_set");
    (insert && info(size).heat_set_hole.is_none()).then(|| ("size", tr("err-insert-size")))
}

/// The walls must leave room inside, and the rim of the lid must fit into
/// what they leave.
fn box_lid(_: &Document, v: &Values) -> Wrong {
    let (wall, gap, height) = (num(v, "wall"), num(v, "clearance"), num(v, "height"));
    let narrow = if num(v, "width") <= num(v, "depth") { "width" } else { "depth" };
    at_most(v, "wall", "err-wall-thick", (num(v, narrow) - 2.0) / 2.0 - gap).or_else(|| at_least(v, "height", "form-at-least", wall + 1.5)).or_else(|| at_most(v, "rim", "err-rim-deep", height - wall))
}

fn hinge(_: &Document, v: &Values) -> Wrong {
    let (length, gap) = (num(v, "length"), num(v, "clearance"));
    let fits = |k: u32| (length - f64::from(k - 1) * gap) / f64::from(k) >= 1.5;
    if fits(count(v, "knuckles").max(3)) {
        return None;
    }
    match (3..=21).rev().step_by(2).find(|k| fits(*k)) {
        Some(k) => say("knuckles", "err-knuckles", f64::from(k)),
        None => say("length", "form-at-least", up(4.5 + 2.0 * gap)),
    }
}

fn dovetail(_: &Document, v: &Values) -> Wrong {
    let most = (num(v, "width") / 2.0 - 1.0) * num(v, "angle").to_radians().tan();
    at_most(v, "depth", "err-tail-depth", most)
}

fn cam(_: &Document, v: &Values) -> Wrong {
    bore_at_most(v, 2.0 * num(v, "base_radius") - 1.1)
}

fn follower(doc: &Document, v: &Values) -> Wrong {
    let joint = doc.joint_of(v.get("cam")?.as_u64()?)?;
    let way: [f64; 3] = serde_json::from_value(v.get("direction")?.clone()).ok()?;
    let across = DVec3::from_array(joint.axis).normalize_or_zero().cross(DVec3::from_array(way)).length();
    (across < 1e-6).then(|| ("direction", tr("err-along-shaft")))
}

/// The washer has to fit between the ribs, and the leg be long enough for it.
fn corner(_: &Document, v: &Values) -> Wrong {
    use gp_kernel::components::{Geometry, find};
    let Geometry::Profile { cell, screw, .. } = &find(v.get("profile")?.as_str()?)?.geometry else { return None };
    let (thickest, longer) = gp_kernel::printed::bracket_limits(*cell, screw).ok()?;
    at_most(v, "thickness", "err-bracket-thick", thickest)
        .or_else(|| v.contains_key("leg").then(|| at_least(v, "leg", "form-at-least", num(v, "thickness") + longer))?)
}

fn ratchet(_: &Document, v: &Values) -> Wrong {
    let (teeth, wide) = (f64::from(count(v, "teeth").max(6)), num(v, "diameter"));
    let depth = match v.get("tooth_depth").and_then(Value::as_f64) {
        Some(d) if !(0.3..wide / 4.0).contains(&d) => return Some(("tooth_depth", trf("err-between", &[&0.3, &down(wide / 4.0 - 0.05)]))),
        Some(d) => d,
        None => std::f64::consts::PI * wide / teeth * 0.3,
    };
    if depth <= 0.21 {
        return say("diameter", "err-wheel-small", up(0.22 * teeth / (0.3 * std::f64::consts::PI)));
    }
    let most = wide - 2.0 * depth - 2.1;
    if most < 0.0 {
        return say("diameter", "err-wheel-small", up((2.0 * depth + 2.2).max(wide + 1.0)));
    }
    bore_at_most(v, most)
}

fn geneva(_: &Document, v: &Values) -> Wrong {
    let (slots, radius, gap) = (f64::from(count(v, "slots").max(3)), num(v, "crank_radius"), num(v, "clearance"));
    let pin = |a: f64| v.get("pin_diameter").and_then(Value::as_f64).unwrap_or(a / 5.0);
    let grows = 1.0 / (std::f64::consts::PI / slots).sin() - 1.0;
    // The widest hole there is room for, in the wheel and in the driver.
    let room = |a: f64| (2.0 * (a * grows - pin(a) / 2.0 - gap - 1.0)).min(2.0 * (a - 1.5 * pin(a) - 1.0)) - 0.1;
    if v.contains_key("pin_diameter") && pin(radius) > down(radius / 2.5) + 1e-6 {
        return say("pin_diameter", "err-pin-thick", down(radius / 2.5));
    }
    if room(radius) < 0.0 {
        let least = (1..4000).map(|i| radius + f64::from(i) * 0.5).find(|a| room(*a) >= 0.0);
        return say("crank_radius", "err-crank-radius", up(least.unwrap_or(radius)));
    }
    bore_at_most(v, room(radius))
}

fn escapement(_: &Document, v: &Values) -> Wrong {
    let (teeth, wide) = (f64::from(count(v, "teeth").max(8)), num(v, "diameter"));
    let inside = |d: f64| d / 2.0 - (d / 2.0 * std::f64::consts::TAU / teeth * 0.9).min(d * 0.175);
    if inside(wide) < 2.0 {
        let least = (1..200).map(|i| wide + f64::from(i) * 0.5).find(|d| inside(*d) >= 2.0);
        return say("diameter", "err-wheel-small", up(least.unwrap_or(wide)));
    }
    bore_at_most(v, 2.0 * (inside(wide) - 1.0) - 0.1)
}

/// The bars have to be wide enough for the pins.
fn bars(v: &Values) -> Wrong {
    at_least(v, "width", "err-bar-narrow", num(v, "pin_diameter") + 2.81)
}

fn four_bar(_: &Document, v: &Values) -> Wrong {
    if let Some(wrong) = bars(v) {
        return Some(wrong);
    }
    let (coupler, rocker, ground) = (num(v, "coupler"), num(v, "rocker"), num(v, "ground"));
    // The crank goes round when it is the shortest bar, or when the base is:
    // then it may be this long, and the rocker goes round with it.
    let (reach, apart) = (coupler + rocker - ground, (coupler - rocker).abs());
    let most = down(reach.min(ground - apart) - 0.1);
    let (from, to) = (up(ground + apart + 0.1), down(reach - 0.1));
    let crank = num(v, "crank");
    let turns = (most >= 2.0 && crank <= most + 1e-6) || (from <= to && crank >= from - 1e-6 && crank <= to + 1e-6);
    if !turns {
        return Some(match (most >= 2.0, from <= to) {
            (true, true) => ("crank", trf("err-crank-two", &[&most, &from, &to])),
            (true, false) => ("crank", trf("err-crank-long", &[&most])),
            (false, true) => ("crank", trf("err-crank-between", &[&from, &to])),
            (false, false) => ("ground", tr("err-crank-none")),
        });
    }
    let (along, out) = (num(v, "point_along"), num(v, "point_out"));
    let clear = num(v, "pin_diameter") + 2.41;
    let close = v.get("pen") == Some(&json!(true)) && along.hypot(out).min((along - coupler).hypot(out)) < clear;
    close.then(|| ("point_out", trf("err-point-close", &[&up(clear)])))
}

fn crank_slider(_: &Document, v: &Values) -> Wrong {
    let least = 2.0 * num(v, "crank") + 1.5 * num(v, "width") + 1.01;
    bars(v).or_else(|| at_least(v, "rod", "err-rod-short", least))
}

/// The same rules as when it is made. The nozzle is that of the printer,
/// which is asked for in Print and not here.
fn springy(tool: &'static str, v: &Values) -> Wrong {
    thread_local! {
        /// The last question: a form asks it many times while it is drawn,
        /// and choosing a spring for a job takes a moment.
        static LAST: std::cell::RefCell<Option<(&'static str, Values, Option<Problem>)>> = const { std::cell::RefCell::new(None) };
    }
    let spec = SPECS.iter().find(|s| s.tool == tool)?;
    let names = spec.fields.iter().filter(|f| spec.shows(f, v)).map(|f| f.name).chain(["nozzle"]);
    let args: Values = names.filter_map(|name| Some((name.to_owned(), v.get(name).filter(|x| !x.is_null())?.clone()))).collect();
    let known = LAST.with_borrow(|last| last.as_ref().filter(|l| l.0 == tool && l.1 == args).map(|l| l.2.clone()));
    let problem = known.unwrap_or_else(|| {
        let found = gp_kernel::api::spring_problem(tool, &Value::Object(args.clone()));
        LAST.with_borrow_mut(|last| *last = Some((tool, args, found.clone())));
        found
    })?;
    Some((problem.field, trf(&format!("err-{}", problem.why), &[&problem.value])))
}

/// The belt or chain a form asks for.
fn belt_kind(v: &Values) -> gp_kernel::drives::Kind {
    use gp_kernel::drives::{ANSI25, ANSI35, GT2, HTD5M, Kind};
    let named = |name: &str| v.get(name).and_then(Value::as_str);
    match (named("chain"), named("kind")) {
        (Some("35"), _) => Kind::Chain(&ANSI35),
        (Some(_), _) => Kind::Chain(&ANSI25),
        (_, Some("round")) => Kind::Round(num(v, "cord")),
        (_, Some("htd5m")) => Kind::Toothed(&HTD5M),
        _ => Kind::Toothed(&GT2),
    }
}

fn belt(_: &Document, v: &Values) -> Wrong {
    use gp_kernel::drives::{Kind, Setup, largest_bore, least_distance};
    let kind = belt_kind(v);
    let fields = if matches!(kind, Kind::Round(_)) { ["driver_diameter", "driven_diameter"] } else { ["driver_teeth", "driven_teeth"] };
    for field in fields {
        match kind {
            Kind::Toothed(b) if count(v, field) < b.min_teeth => return say(field, "err-teeth-least", f64::from(b.min_teeth)),
            Kind::Round(cord) if num(v, field) < up(4.0 * cord) - 1e-6 => return say(field, "err-wheel-small", up(4.0 * cord)),
            _ => {}
        }
    }
    let sizes = fields.map(|f| num(v, f));
    let play = num(v, "clearance");
    if v.get("shafts").and_then(Value::as_array).is_some_and(|s| !s.is_empty()) {
        return None;
    }
    if let Some(wrong) = bore_at_most(v, largest_bore(kind, sizes[0].min(sizes[1]), play)) {
        return Some(wrong);
    }
    let setup = Setup { kind, sizes: sizes.to_vec(), shafts: Vec::new(), fixed: false, idler: false, bores: Vec::new(), width: 6.0, rims: true, play, printed: false };
    at_least(v, "center_distance", "err-shafts-near", least_distance(&setup).ok()?)
}

/// The smallest outside that works, when the one asked for does not.
fn outside(v: &Values, works: impl Fn(f64) -> bool) -> Wrong {
    let now = num(v, "diameter");
    if works(now) {
        return None;
    }
    let mut wide = now;
    while wide < 1200.0 {
        wide = (wide * 1.03).ceil();
        if works(wide) {
            return say("diameter", "err-drive-small", wide);
        }
    }
    Some(("ratio", tr("err-drive-none")))
}

fn cycloidal(_: &Document, v: &Values) -> Wrong {
    outside(v, |d| gp_kernel::reducers::Cycloid::plan(count(v, "ratio"), d, count(v, "discs"), num(v, "thickness"), num(v, "bore"), num(v, "clearance")).is_ok())
}

fn strain_wave(_: &Document, v: &Values) -> Wrong {
    outside(v, |d| gp_kernel::reducers::plan_cup(count(v, "ratio"), d, num(v, "width"), num(v, "wall"), num(v, "bore"), num(v, "clearance")).is_ok())
}

fn gearbox(_: &Document, v: &Values) -> Wrong {
    use gp_kernel::reducers::{Wanted, plan_gearbox};
    let (motor, out) = (num(v, "motor_rpm"), num(v, "output_rpm"));
    if out > motor {
        return say("output_rpm", "err-only-slower", down(motor));
    }
    if motor / out > 5000.0 {
        return say("output_rpm", "err-too-slow", up(motor / 5000.0));
    }
    let material = gp_kernel::materials::find(v.get("material")?.as_str()?)?;
    let works = |torque: f64| plan_gearbox(&Wanted { motor_rpm: motor, out_rpm: out, torque, strength: material.tensile_strength_mpa, bore: num(v, "bore"), printer: Default::default() }).is_ok();
    let torque = num(v, "torque");
    if works(torque) {
        return None;
    }
    let (mut lo, mut hi) = (0.0, torque);
    for _ in 0..12 {
        let t = (lo + hi) / 2.0;
        if works(t) { lo = t } else { hi = t }
    }
    if lo < 0.1 {
        return Some(("material", tr("err-torque-none")));
    }
    say("torque", "err-torque", down(lo))
}

/// Whether the printer's nozzle belongs to what this command is told.
pub fn wants_nozzle(tool: &str) -> bool {
    SPRINGY.contains(&tool)
}

/// The springs, snap fits and living hinges.
const SPRINGY: [&str; 12] = ["design_spring", "add_coil_spring", "add_pull_spring", "add_torsion_spring", "add_clock_spring", "add_leaf_spring", "add_disc_spring", "add_wave_spring", "add_zigzag_spring", "add_snap_hook", "add_snap_clip", "add_living_hinge"];

fn ball(_: &Document, v: &Values) -> Wrong {
    let size = num(v, "diameter");
    let stem = v.get("stem_diameter").and_then(Value::as_f64).unwrap_or(size / 2.0);
    if stem >= size * 0.89 {
        return say("stem_diameter", "err-stem-thick", down(size * 0.88));
    }
    let least = (stem / size).asin().to_degrees() + 1.5;
    if num(v, "opening_deg") < least {
        return Some(("opening_deg", trf("err-between", &[&least.ceil(), &84])));
    }
    other_part(v, "ball_part", "socket_part")
}

/// The parts a field of this kind can be.
pub fn parts_for(doc: &Document, ctl: Ctl) -> Vec<Id> {
    let turns = |id: Id| doc.joint_of(id).is_some_and(|j| j.kind == gp_kernel::scene::JointKind::Hinge);
    doc.parts.iter().map(|p| p.id).filter(|id| match ctl {
        Ctl::TurningPart => turns(*id),
        Ctl::Gear => doc.part(*id).is_some_and(|p| matches!(p.shape, gp_kernel::shape::Shape::Gear(_))),
        Ctl::SpringPart => doc.part(*id).is_some_and(|p| matches!(p.shape, gp_kernel::shape::Shape::Spring(_))),
        Ctl::DrawnPart => doc.part(*id).is_some_and(|p| p.form.is_plain() && gp_kernel::sweep::drawn(&p.shape, Default::default()).is_some()),
        _ => true,
    }).collect()
}

/// The joints a field of this kind can be.
pub fn joints_for(doc: &Document, ctl: Ctl) -> Vec<Id> {
    doc.joints.iter().map(|j| j.id).filter(|id| ctl != Ctl::LinkedJoint || doc.links.iter().any(|l| l.driven == *id)).collect()
}
