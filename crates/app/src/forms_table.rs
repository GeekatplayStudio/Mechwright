//! What each form asks for: its fields with their limits and usual values,
//! and what is said beside a field when the numbers cannot work.

use gp_kernel::fasteners::{MetricSize, info};
use gp_kernel::gears::{GearKind, GearSpec, mesh_pair};
use gp_kernel::glam::DVec3;
use gp_kernel::scene::{Document, Id};
use serde_json::{Map, Value, json};

use crate::i18n::{tr, trf};

pub type Values = Map<String, Value>;

/// The control a value is set with.
#[derive(Clone, Copy, PartialEq)]
pub enum Ctl {
    /// Millimetres, from and to.
    Mm(f64, f64),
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
    /// One of the six directions.
    Way,
    /// One of the three axes.
    Axis,
    /// A list of points, at least this many.
    Points(usize),
    Part,
    /// A part that turns on a hinge.
    TurningPart,
    Parts,
    Joint,
    /// A joint that follows another.
    LinkedJoint,
    Material,
    Folder,
    /// A file with this ending.
    File(&'static str),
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
    /// Shown only while another field has one of these values.
    pub when: Option<(&'static str, &'static [&'static str])>,
}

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
        self.when.is_none_or(|(name, values)| v.get(name).and_then(Value::as_str).is_some_and(|now| values.contains(&now)))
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

const COLOR: Field = f("color", "form-color", Ctl::Color).more().auto();
const THICK: Field = f("thickness", "gear-thickness", Ctl::Mm(0.5, 200.0));
const BORE: Field = f("bore", "gear-bore", Ctl::Mm(0.0, 200.0));
const PIN: Field = f("pin_diameter", "form-pin", Ctl::Mm(0.5, 50.0));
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

const fn spec(key: &'static str, tool: &'static str, does: Does, button: &'static str, fields: &'static [Field], check: fn(&Document, &Values) -> Wrong) -> Spec {
    Spec { key, tool, does, button, fields, check }
}

fn fine(_: &Document, _: &Values) -> Wrong {
    None
}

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
        f("clearance", "form-room", Ctl::Mm(0.0, 3.0)).more(),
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
        f("clearance", "form-play", Ctl::Mm(0.1, 2.0)).more(),
        COLOR,
    ], hinge),
    spec("add-dovetail", "add_dovetail", Does::Adds, "do-add-slide", &[
        f("length", "label-length", Ctl::Mm(2.0, 500.0)),
        f("width", "form-tail-width", Ctl::Mm(3.0, 200.0)),
        f("depth", "form-tail-depth", Ctl::Mm(0.5, 100.0)),
        f("angle", "form-angle", Ctl::Num(40.0, 85.0, "°")),
        f("clearance", "form-play", Ctl::Mm(0.0, 1.0)).more(),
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
    spec("add-cam-follower", "add_cam_follower", Does::Adds, "do-add-follower", &[
        f("cam", "form-cam", Ctl::TurningPart),
        f("direction", "form-slides", Ctl::Way),
        f("length", "label-length", Ctl::Mm(2.0, 500.0)),
        f("width", "label-width", Ctl::Mm(1.0, 200.0)),
        COLOR,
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
        f("clearance", "form-play", Ctl::Mm(0.0, 1.0)).more(),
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
        f("width", "form-bar-width", Ctl::Mm(3.5, 100.0)),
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
    spec("add-spring", "spring_info", Does::Answers, "", &[
        f("kind", "form-spring-kind", Ctl::Choice(&[("leaf", "spring-leaf"), ("coil", "spring-coil"), ("spiral", "spring-spiral")])),
        f("material", "form-material", Ctl::Material),
        f("thickness", "form-strip", Ctl::Mm(0.2, 50.0)),
        f("width", "form-strip-width", Ctl::Mm(0.5, 200.0)).when("kind", &["leaf", "spiral"]),
        f("length", "form-strip-length", Ctl::Mm(1.0, 5000.0)).when("kind", &["leaf", "spiral"]),
        f("coil_diameter", "form-coil", Ctl::Mm(1.0, 500.0)).when("kind", &["coil"]),
        f("turns", "form-turns", Ctl::Num(0.5, 200.0, "")).when("kind", &["coil"]),
        f("movement", "form-movement", Ctl::Num(0.1, 2000.0, "")),
    ], spring),
    spec("add-path-bar", "add_path_bar", Does::Adds, "do-add-bar", &[
        f("points", "form-path", Ctl::Points(2)),
        f("diameter", "label-diameter", Ctl::Mm(0.5, 200.0)),
        f("cut_from", "form-channel", Ctl::Part).more().auto(),
        COLOR,
    ], fine),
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
        f("clearance", "form-lid-gap", Ctl::Mm(0.0, 2.0)).more(),
        f("assembled", "form-lid-on", Ctl::Flag).more(),
        COLOR,
    ], box_lid),
    spec("modify-circle", "circular_copy", Does::Changes, "do-copy", &[
        f("ids", "form-parts", Ctl::Parts),
        f("count", "form-copies", Ctl::Count(1, 100)),
        f("origin", "form-round", Ctl::Point),
        f("axis", "joint-axis", Ctl::Axis),
        f("angle", "form-covers", Ctl::Num(1.0, 360.0, "°")),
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
    spec("modify-cut-clearance", "cut_with_clearance", Does::Changes, "do-cut-pocket", &[
        f("body", "form-into", Ctl::Part),
        f("tools", "form-shapes", Ctl::Parts),
        f("clearance", "form-room", Ctl::Mm(0.0, 5.0)),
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
        f("clearance", "form-play", Ctl::Mm(0.0, 1.0)),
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
    spec("joint-unlink", "unlink_joint", Does::Changes, "do-unlink", &[f("joint", "form-frees", Ctl::LinkedJoint)], fine),
    spec("joint-attach", "set_parent", Does::Changes, "do-attach", &[
        f("ids", "form-parts", Ctl::Parts),
        f("parent", "form-follow", Ctl::Part).auto(),
    ], |_, v| {
        let parent = v.get("parent")?;
        v.get("ids")?.as_array()?.contains(parent).then(|| ("parent", tr("err-other-part")))
    }),
    spec("print-parts", "parts_list", Does::Answers, "", &[
        f("wall", "form-print-wall", Ctl::Mm(0.0, 20.0)),
        f("infill", "label-infill", Ctl::Num(0.0, 100.0, " %")),
        f("flow", "form-flow", Ctl::Num(0.5, 100.0, " mm³/s")),
    ], fine),
    spec("print-material", "recommend_material", Does::Answers, "", &[
        f("process", "form-process", Ctl::Choice(&[("", "form-any"), ("fdm", "process-fdm"), ("resin", "process-resin"), ("sls", "process-sls")])),
        f("flexible", "form-bends", Ctl::Either("bends-yes", "bends-no")),
        f("max_temp_c", "form-heat", Ctl::Num(20.0, 300.0, " °C")).auto(),
        f("outdoor", "form-outdoor", Ctl::Flag),
        f("food_contact", "form-food", Ctl::Flag),
        f("max_cost", "form-cost", Ctl::Count(1, 5)),
    ], fine),
    spec("print-fits", "fit_clearance", Does::Answers, "", &[f("nozzle", "print-nozzle", Ctl::Mm(0.1, 2.0))], fine),
    spec("print-gap-between", "measure_gap", Does::Answers, "", &[
        f("a", "form-first", Ctl::Part),
        f("b", "form-second", Ctl::Part),
    ], |_, v| other_part(v, "a", "b")),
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
    ], fine),
];

pub fn find(key: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.key == key)
}

/// The values a form opens with. Those left out are chosen by the program
/// or taken from what is selected.
pub fn usual(key: &str) -> Value {
    match key {
        "add-planetary" => json!({"module": 1.5, "sun_teeth": 12, "planet_teeth": 18, "planets": 3, "thickness": 8, "bore": 3, "rim": 4}),
        "add-cam" => json!({"kind": "harmonic", "base_radius": 12, "lift": 5, "lobes": 1, "thickness": 6, "bore": 5}),
        "add-ratchet" => json!({"teeth": 16, "diameter": 40, "thickness": 6, "bore": 5}),
        "add-geneva" => json!({"slots": 6, "crank_radius": 15, "thickness": 5, "bore": 3, "clearance": 0.2}),
        "add-pin-hinge" => json!({"length": 40, "leaf_width": 15, "thickness": 3, "knuckles": 5, "pin_diameter": 3, "clearance": 0.3}),
        "add-dovetail" => json!({"length": 30, "width": 12, "depth": 5, "angle": 60, "clearance": 0.2}),
        "add-boss" => json!({"size": "M3", "kind": "self_tap", "wall": 1.6}),
        "add-insert" => json!({"size": "M3", "kind": "heat_set", "wall": 1.6}),
        "add-board-outline" => json!({"path": "", "thickness": 1.6}),
        "add-escapement" => json!({"diameter": 40, "teeth": 30, "thickness": 4, "bore": 3}),
        "add-four-bar" => json!({"crank": 20, "coupler": 60, "rocker": 45, "ground": 65, "width": 8, "thickness": 4, "pin_diameter": 3}),
        "add-crank-slider" => json!({"crank": 12, "rod": 50, "width": 8, "thickness": 4, "pin_diameter": 3}),
        "add-cam-follower" => json!({"direction": [1, 0, 0], "length": 30, "width": 6}),
        "add-connector" => json!({"kind": "usb-c", "position": [0, 0, 10], "direction": [0, 1, 0], "clearance": 0.3, "depth": 20}),
        "add-fan" => json!({"size": 40, "position": [0, 0, 25], "direction": [0, 1, 0], "grille": true, "depth": 20}),
        "add-spring" => json!({"kind": "leaf", "thickness": 1.2, "width": 8, "length": 40, "material": "petg", "movement": 3, "coil_diameter": 15, "turns": 6}),
        "add-path-bar" => json!({"points": [[0, 0, 5], [30, 0, 5], [30, 30, 5]], "diameter": 5}),
        "add-hull" => json!({"points": [[0, 0, 0], [30, 0, 0], [30, 20, 0], [0, 20, 0], [0, 0, 15], [0, 20, 15]]}),
        "add-rock" => json!({"width": 40, "depth": 30, "height": 20, "roughness": 0.35, "seed": 1, "facets": 40}),
        "add-box-lid" => json!({"width": 60, "depth": 40, "height": 25, "wall": 2, "rim": 4, "clearance": 0.2, "assembled": false}),
        "modify-circle" => json!({"count": 3, "origin": [0, 0, 0], "axis": [0, 0, 1], "angle": 360}),
        "modify-snap" => json!({"side": "top", "gap": 0, "center": true}),
        "modify-cut-plane" => json!({"normal": [0, 0, 1], "offset": 10}),
        "modify-cut-clearance" => json!({"clearance": 0.2, "keep_tools": true}),
        "joint-ball" => json!({"center": [0, 0, 10], "direction": [0, 0, 1], "diameter": 8, "clearance": 0.15, "opening_deg": 55, "slots": 2, "slot_width": 0.8, "socket_moves": false}),
        "joint-link" => json!({"ratio": 1, "swing": 0, "cycles": 1, "phase": 0}),
        "print-parts" => json!({"wall": 0.8, "infill": 15, "flow": 10}),
        "print-material" => json!({"process": "", "outdoor": false, "food_contact": false, "max_cost": 5}),
        "print-fits" => json!({"nozzle": 0.4}),
        _ => json!({}),
    }
}

/// Refusals of the kernel that only its own work can find: a piece of the
/// sentence, the fields it can be about, and what is said instead.
const REFUSALS: &[(&str, &[&str], &str)] = &[
    ("each other's pivots", &["ground"], "err-bars-meet"),
    ("would make a loop", &["driven"], "err-loop"),
    ("attached to itself", &["parent"], "err-loop"),
    ("same place", &["points"], "err-points-same"),
    ("does not reach the follower", &["direction"], "err-no-reach"),
    ("along the cam's shaft", &["direction"], "err-along-shaft"),
    ("plane does not pass", &["offset"], "err-plane"),
    ("needs a hinge", &["cam"], "err-choose-part"),
    ("cannot read", &["path"], "err-read-file"),
    ("Edge.Cuts", &["path"], "err-board-outline"),
    ("board file", &["path"], "err-read-file"),
    ("empty", &["points"], "err-points-flat"),
];

/// What a refusal means for a form: a field and a sentence, or only the
/// sentence of the kernel.
pub fn explain(spec: Option<&Spec>, error: &str) -> (&'static str, String) {
    for (piece, fields, key) in REFUSALS {
        let field = spec.and_then(|s| fields.iter().find(|name| s.fields.iter().any(|f| f.name == **name)));
        if let (Some(field), true) = (field, error.to_lowercase().contains(&piece.to_lowercase())) {
            return (field, tr(key));
        }
    }
    ("", trf("form-refused", &[&error]))
}

/// The first thing that is missing or cannot work.
pub fn wrong(spec: &Spec, doc: &Document, v: &Values) -> Wrong {
    for field in spec.fields.iter().filter(|f| !f.auto && f.shown(v)) {
        let value = v.get(field.name);
        let none = value.is_none_or(Value::is_null);
        let empty = value.and_then(Value::as_array).is_none_or(Vec::is_empty);
        let blank = value.and_then(Value::as_str).is_none_or(|s| s.trim().is_empty());
        let say = match field.ctl {
            Ctl::Part | Ctl::TurningPart if none => "err-choose-part",
            Ctl::Parts if empty => "err-choose-parts",
            Ctl::Joint | Ctl::LinkedJoint if none => "err-choose-joint",
            Ctl::File(_) if blank => "err-choose-file",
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
    bore_at_most(v, module * (f64::from(sun) - 2.5) - 1.0)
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
    // The crank goes round when it stays shorter than each of these.
    let most = (coupler + rocker - ground).min(ground - (coupler - rocker).abs()).min(ground - num(v, "width") - 0.4) - 0.1;
    if down(most) < 2.0 {
        return Some(("ground", tr("err-crank-none")));
    }
    at_most(v, "crank", "err-crank-long", most)
}

fn crank_slider(_: &Document, v: &Values) -> Wrong {
    let least = 2.0 * num(v, "crank") + 1.5 * num(v, "width") + 1.01;
    bars(v).or_else(|| at_least(v, "rod", "err-rod-short", least))
}

fn spring(_: &Document, v: &Values) -> Wrong {
    let least = 1.5 * num(v, "thickness") + 0.1;
    let coil = v.get("kind").and_then(Value::as_str) == Some("coil");
    if coil { at_least(v, "coil_diameter", "err-coil-tight", least) } else { None }
}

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
    doc.parts.iter().map(|p| p.id).filter(|id| ctl != Ctl::TurningPart || turns(*id)).collect()
}

/// The joints a field of this kind can be.
pub fn joints_for(doc: &Document, ctl: Ctl) -> Vec<Id> {
    doc.joints.iter().map(|j| j.id).filter(|id| ctl != Ctl::LinkedJoint || doc.links.iter().any(|l| l.driven == *id)).collect()
}
