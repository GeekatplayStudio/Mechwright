//! The Library: one window for everything ready-made, from gears to boards.
//! Also materials, with the strength estimate that goes with them.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::components;
use gp_kernel::devices::{self, Accuracy, EnclosureOptions, Family, LidStyle, PostStyle};
use gp_kernel::gears::GearKind;
use gp_kernel::fasteners::{FastenerKind, FastenerSpec, Head, MetricSize};
use gp_kernel::materials::{self, Axis, FixedEnd, LoadCase, Material, PrintSettings, StrengthReport, Verdict};
use gp_kernel::scene::{Document, Id};
use gp_kernel::shape::{Shape, Transform};

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};
use crate::messages::said;
use crate::previews::{Of, row};
use crate::ui::mm;

/// What the library dialogs remember between frames.
pub struct State {
    pub strength: Strength,
    /// The Library window: whether it is open, what is searched for, the
    /// group shown and the thing last picked.
    pub open: bool,
    query: String,
    group: &'static str,
    picked: &'static str,
    /// The designs that others made and printed.
    pub proven: crate::proven::State,
}

impl Default for State {
    fn default() -> Self {
        State { strength: Strength::default(), open: false, query: String::new(), group: GROUPS[0].1, picked: "", proven: crate::proven::State::default() }
    }
}

/// What the form of a thing is.
#[derive(Clone, Copy, PartialEq)]
pub enum Make {
    Gear(GearKind),
    Fastener(usize),
    Board,
    /// The form of a command of the API.
    Form(&'static str),
}

/// Something ready-made: the group it is in, its name and its picture.
pub struct Thing {
    pub group: &'static str,
    pub key: &'static str,
    pub icon: &'static str,
    pub make: Make,
}

pub const GROUPS: [(&str, &str); 15] = [
    (icon::GEAR, "library-gears"),
    (icon::BICYCLE, "library-drives"),
    (icon::ENGINE, "library-mechanisms"),
    (icon::WAVE_SINE, "library-springs"),
    (icon::DOOR_OPEN, "library-slides"),
    (icon::NUT, "library-fasteners"),
    (icon::TOOLBOX, "library-components"),
    (icon::BRIDGE, "library-structure"),
    (icon::CPU, "library-boards"),
    (icon::USB, "library-openings"),
    (icon::ARCHIVE, "library-containers"),
    (icon::COAT_HANGER, "library-holders"),
    (icon::WALL, "library-grids"),
    (icon::WIND, "library-hoses"),
    (icon::TEST_TUBE, "library-tests"),
];

/// Where a line stands between the groups: what moves, what holds together,
/// electronics, things for the house, test pieces.
pub const BLOCKS: [&str; 4] = ["library-fasteners", "library-boards", "library-containers", "library-tests"];

/// The part of the Library with real designs, and the command that opens it.
pub const PROVEN: &str = "library-proven";

const fn thing(group: &'static str, key: &'static str, icon: &'static str, make: Make) -> Thing {
    Thing { group, key, icon, make }
}

pub const THINGS: [Thing; 115] = [
    thing("library-gears", "add-gear", icon::GEAR, Make::Gear(GearKind::Spur)),
    thing("library-gears", "add-ring", icon::FLOWER, Make::Gear(GearKind::Ring { rim: 4.0, smallest_mate: 12 })),
    thing("library-gears", "add-rack", icon::ROWS, Make::Gear(GearKind::Rack)),
    thing("library-gears", "add-worm", icon::SCREWDRIVER, Make::Gear(GearKind::Worm { diameter_factor: 10.0, length: 30.0 })),
    thing("library-gears", "add-worm-wheel", icon::STEERING_WHEEL, Make::Gear(GearKind::WormWheel { starts: 1, diameter_factor: 10.0 })),
    thing("library-gears", "add-bevel", icon::GEAR_FINE, Make::Gear(GearKind::Bevel { mate_teeth: 20 })),
    thing("library-gears", "add-spiral-bevel", icon::HURRICANE, Make::Gear(GearKind::Bevel { mate_teeth: 20 })),
    thing("library-gears", "add-crown-gear", icon::CROWN_SIMPLE, Make::Gear(GearKind::Crown { mate_teeth: 12 })),
    thing("library-gears", "add-compound-gear", icon::CAKE, Make::Form("add_compound_gear")),
    thing("library-gears", "add-planetary", icon::PLANET, Make::Form("add_planetary_gears")),
    thing("library-fasteners", "add-bolt", icon::PUSH_PIN, Make::Fastener(0)),
    thing("library-fasteners", "add-nut", icon::NUT, Make::Fastener(1)),
    thing("library-fasteners", "add-washer", icon::DISC, Make::Fastener(2)),
    thing("library-fasteners", "add-standoff", icon::CASTLE_TURRET, Make::Fastener(3)),
    thing("library-fasteners", "add-boss", icon::LIGHTHOUSE, Make::Form("add_boss")),
    thing("library-fasteners", "add-insert", icon::THERMOMETER, Make::Form("add_boss")),
    thing("library-boards", "add-device", icon::CPU, Make::Board),
    thing("library-boards", "add-board-outline", icon::CIRCUITRY, Make::Form("import_board_outline")),
    thing("library-boards", "add-cable", icon::PLUG_CHARGING, Make::Form("lay_cable")),
    thing("library-openings", "add-connector", icon::USB, Make::Form("cut_connector")),
    thing("library-openings", "add-fan", icon::FAN, Make::Form("cut_fan_mount")),
    thing("library-slides", "add-pin-hinge", icon::DOOR_OPEN, Make::Form("add_pin_hinge")),
    thing("library-slides", "add-dovetail", icon::BIRD, Make::Form("add_dovetail")),
    thing("library-slides", "add-snap-hook", icon::COAT_HANGER, Make::Form("add_snap_hook")),
    thing("library-slides", "add-snap-clip", icon::HAND_GRABBING, Make::Form("add_snap_clip")),
    thing("library-slides", "add-living-hinge", icon::NOTEBOOK, Make::Form("add_living_hinge")),
    thing("library-mechanisms", "add-cam", icon::DROP, Make::Form("add_cam")),
    thing("library-mechanisms", "add-curve-cam", icon::CHART_POLAR, Make::Form("add_curve_cam")),
    thing("library-mechanisms", "add-cam-follower", icon::ARROWS_DOWN_UP, Make::Form("add_cam_follower")),
    thing("library-mechanisms", "add-ratchet", icon::GEAR_SIX, Make::Form("add_ratchet")),
    thing("library-mechanisms", "add-geneva", icon::STAR_FOUR, Make::Form("add_geneva")),
    thing("library-mechanisms", "add-escapement", icon::ANCHOR, Make::Form("add_escapement")),
    thing("library-mechanisms", "add-four-bar", icon::PARALLELOGRAM, Make::Form("add_four_bar")),
    thing("library-mechanisms", "add-crank-slider", icon::ENGINE, Make::Form("add_crank_slider")),
    thing("library-drives", "add-belt-drive", icon::PILL, Make::Form("add_belt_drive")),
    thing("library-drives", "add-chain-drive", icon::LINK_SIMPLE, Make::Form("add_chain_drive")),
    thing("library-drives", "add-cycloidal", icon::COOKIE, Make::Form("add_cycloidal_drive")),
    thing("library-drives", "add-strain-wave", icon::COIN_VERTICAL, Make::Form("add_strain_wave_drive")),
    thing("library-drives", "add-gearbox", icon::CIRCLES_THREE_PLUS, Make::Form("add_gearbox")),
    thing("library-drives", "add-planetary-gearbox", icon::ATOM, Make::Form("add_planetary_gearbox")),
    thing("library-springs", "add-spring", icon::WAVE_SINE, Make::Form("design_spring")),
    thing("library-springs", "add-coil-spring", icon::ARROWS_IN_LINE_VERTICAL, Make::Form("add_coil_spring")),
    thing("library-springs", "add-pull-spring", icon::ARROWS_OUT_LINE_VERTICAL, Make::Form("add_pull_spring")),
    thing("library-springs", "add-torsion-spring", icon::COMPASS_TOOL, Make::Form("add_torsion_spring")),
    thing("library-springs", "add-clock-spring", icon::SPIRAL, Make::Form("add_clock_spring")),
    thing("library-springs", "add-leaf-spring", icon::RAINBOW, Make::Form("add_leaf_spring")),
    thing("library-springs", "add-disc-spring", icon::VINYL_RECORD, Make::Form("add_disc_spring")),
    thing("library-springs", "add-wave-spring", icon::WAVES, Make::Form("add_wave_spring")),
    thing("library-springs", "add-zigzag-spring", icon::WAVE_TRIANGLE, Make::Form("add_zigzag_spring")),
    thing("library-springs", "add-path-bar", icon::PATH, Make::Form("add_path_bar")),
    thing("library-containers", "add-box-lid", icon::ARCHIVE, Make::Form("add_box_with_lid")),
    thing("library-containers", "add-case", icon::SUITCASE_SIMPLE, Make::Form("add_case")),
    thing("library-containers", "add-tray", icon::TRAY, Make::Form("add_container")),
    thing("library-containers", "add-traced-tray", icon::CAMERA, Make::Form("add_traced_tray")),
    thing("library-containers", "add-drawer-bins", icon::KANBAN, Make::Form("add_drawer_bins")),
    thing("library-containers", "add-stack-bin", icon::CARDS_THREE, Make::Form("add_container")),
    thing("library-containers", "add-wall-bin", icon::BASKET, Make::Form("add_container")),
    thing("library-containers", "add-slide-box", icon::DRESSER, Make::Form("add_container")),
    thing("library-containers", "add-jar", icon::JAR, Make::Form("add_container")),
    thing("library-containers", "add-sorter", icon::CHART_PIE_SLICE, Make::Form("add_container")),
    thing("library-containers", "add-cup", icon::PINT_GLASS, Make::Form("add_container")),
    thing("library-holders", "add-hook", icon::ANCHOR_SIMPLE, Make::Form("add_holder")),
    thing("library-holders", "add-pegs", icon::HEADPHONES, Make::Form("add_holder")),
    thing("library-holders", "add-tool-rack", icon::WRENCH, Make::Form("add_holder")),
    thing("library-holders", "add-bit-holder", icon::GRID_NINE, Make::Form("add_holder")),
    thing("library-holders", "add-battery-holder", icon::BATTERY_FULL, Make::Form("add_holder")),
    thing("library-holders", "add-ring-holder", icon::FLASHLIGHT, Make::Form("add_holder")),
    thing("library-holders", "add-pipe-clamp", icon::BRACKETS_ROUND, Make::Form("add_pipe_clamp")),
    thing("library-holders", "add-tube-clip", icon::PIPE_WRENCH, Make::Form("add_holder")),
    thing("library-holders", "add-cradle", icon::DEVICE_MOBILE, Make::Form("add_holder")),
    thing("library-holders", "add-cable-comb", icon::PLUG, Make::Form("add_holder")),
    thing("library-holders", "add-gauge-housing", icon::THERMOMETER_SIMPLE, Make::Form("add_holder")),
    thing("library-holders", "add-display-housing", icon::MONITOR, Make::Form("add_holder")),
    thing("library-holders", "add-spool", icon::YARN, Make::Form("add_holder")),
    thing("library-holders", "add-light-channel", icon::LIGHTBULB, Make::Form("add_light_channel")),
    thing("library-hoses", "add-nozzle", icon::FUNNEL, Make::Form("add_nozzle")),
    thing("library-hoses", "add-hose-branch", icon::GIT_FORK, Make::Form("add_hose_branch")),
    thing("library-hoses", "add-hose-coupling", icon::CIRCLE_HALF, Make::Form("add_hose_coupling")),
    thing("library-hoses", "add-hose-barb", icon::PLUGS_CONNECTED, Make::Form("add_hose_barb")),
    thing("library-hoses", "add-hose-test", icon::CIRCLES_FOUR, Make::Form("add_hose_test")),
    thing("library-grids", "add-opengrid-board", icon::WALL, Make::Form("add_grid_board")),
    thing("library-grids", "add-opengrid-snap", icon::LEGO, Make::Form("add_grid_snap")),
    thing("library-grids", "add-gridfinity-plate", icon::TABLE, Make::Form("add_grid_board")),
    thing("library-grids", "add-drawer-base", icon::FRAME_CORNERS, Make::Form("add_drawer_base")),
    thing("library-grids", "add-gridfinity-bin", icon::CARDHOLDER, Make::Form("add_grid_bin")),
    thing("library-components", "add-bearing", icon::RADIO_BUTTON, Make::Form("add_component")),
    thing("library-components", "add-linear-bearing", icon::PIPE, Make::Form("add_component")),
    thing("library-components", "add-stepper", icon::STEPS, Make::Form("add_component")),
    thing("library-components", "add-gear-motor", icon::SPEEDOMETER, Make::Form("add_component")),
    thing("library-components", "add-servo", icon::ROBOT, Make::Form("add_component")),
    thing("library-components", "add-shaft", icon::LINE_VERTICAL, Make::Form("add_component")),
    thing("library-components", "add-lead-screw", icon::TORNADO, Make::Form("add_component")),
    thing("library-components", "add-magnet", icon::MAGNET_STRAIGHT, Make::Form("add_component")),
    thing("library-components", "add-profile", icon::HASH_STRAIGHT, Make::Form("add_component")),
    thing("library-components", "add-pulley", icon::FILM_REEL, Make::Form("add_pulley")),
    thing("library-components", "add-belt", icon::BELT, Make::Form("belt_length")),
    thing("library-components", "add-knob", icon::SEAL, Make::Form("add_knob")),
    thing("library-components", "add-collar", icon::LIFEBUOY, Make::Form("add_shaft_collar")),
    thing("library-components", "add-coupler", icon::PLUGS, Make::Form("add_coupler")),
    thing("library-components", "add-hub", icon::POKER_CHIP, Make::Form("add_hub")),
    thing("library-components", "add-printed-shaft", icon::ASTERISK, Make::Form("add_printed_shaft")),
    thing("library-components", "add-crank", icon::GLOBE_STAND, Make::Form("add_crank")),
    thing("library-components", "add-foot", icon::FOOTPRINTS, Make::Form("add_foot")),
    thing("library-components", "add-handle", icon::HANDBAG_SIMPLE, Make::Form("add_handle")),
    thing("library-components", "add-cable-clip", icon::PAPERCLIP_HORIZONTAL, Make::Form("add_cable_clip")),
    thing("library-structure", "add-beam", icon::CRANE, Make::Form("add_beam")),
    thing("library-structure", "add-corner-bracket", icon::ANGLE, Make::Form("add_corner_bracket")),
    thing("library-structure", "add-gusset", icon::NOTCHES, Make::Form("add_gusset")),
    thing("library-structure", "add-truss", icon::CRANE_TOWER, Make::Form("add_truss_plate")),
    thing("library-structure", "add-pattern", icon::CHECKERBOARD, Make::Form("cut_pattern")),
    thing("library-tests", "add-fit-test", icon::TEST_TUBE, Make::Form("add_fit_test")),
    thing("library-tests", "add-join-test", icon::PUZZLE_PIECE, Make::Form("add_join_test")),
    thing("library-tests", "add-bend-test", icon::ARROW_BEND_RIGHT_DOWN, Make::Form("add_test_print")),
    thing("library-tests", "add-break-test", icon::HAMMER, Make::Form("add_test_print")),
    thing("library-tests", "add-slide-test", icon::TREND_DOWN, Make::Form("add_test_print")),
];

pub fn group_of(key: &str) -> Option<&'static str> {
    THINGS.iter().find(|t| t.key == key).map(|t| t.group)
}

/// The API command whose form a thing opens.
pub fn tool_of(key: &str) -> Option<&'static str> {
    THINGS.iter().find(|t| t.key == key).and_then(|t| if let Make::Form(tool) = t.make { Some(tool) } else { None })
}

#[cfg(test)]
pub fn thing_of_tool(tool: &str) -> Option<&'static str> {
    THINGS.iter().find(|t| matches!(t.make, Make::Form(name) if name == tool)).map(|t| t.key)
}

/// Open the Library at the group a thing is in.
pub fn open(app: &mut App, key: &'static str) {
    let lib = &mut app.library;
    lib.open = true;
    lib.query.clear();
    lib.group = if key == PROVEN { PROVEN } else { group_of(key).unwrap_or(GROUPS[0].1) };
    lib.picked = key;
}

/// Close the Library, or open it where it was.
pub fn toggle(app: &mut App) {
    if app.library.open {
        close(app);
    } else {
        open(app, app.library.picked);
    }
}

pub fn close(app: &mut App) {
    app.library.open = false;
}

/// What is picked in the Library, while it is open.
pub fn open_at(app: &App) -> Option<&'static str> {
    app.library.open.then_some(app.library.picked)
}

/// The bolt, nut, washer or standoff a form opens with.
pub fn usual_fastener(kind: usize) -> FastenerSpec {
    let mut spec = FastenerSpec::default();
    spec.kind = fastener_kinds(&spec)[kind].1;
    spec
}

/// What is made of a board.
#[derive(Clone, Copy, PartialEq)]
pub enum What {
    Case,
    Board,
    /// Fit it into the part that is selected.
    Fit,
}

impl What {
    pub fn button(self) -> &'static str {
        match self {
            What::Case => "device-case",
            What::Board => "device-board",
            What::Fit => "device-fit",
        }
    }
}

/// Everything needed to make it.
#[derive(Clone, PartialEq)]
pub struct BoardDo {
    what: What,
    id: String,
    options: EnclosureOptions,
    resize: bool,
    with_board: bool,
    assembled: bool,
    target: Id,
}

/// Add a board or its case, or fit it into a part. Gives back what is
/// worth knowing about how it came out.
pub fn do_board(b: &BoardDo, at: [f64; 3], doc: &mut Document, fonts: &dyn gp_kernel::text::FontProvider) -> Result<Vec<String>, String> {
    let device = devices::find(&b.id).ok_or_else(|| b.id.clone())?;
    let made = match b.what {
        What::Board => {
            doc.add_device(device, Transform::at(at));
            return Ok(Vec::new());
        }
        What::Case => doc.add_enclosure(device, &b.options, at, b.assembled, b.with_board && b.assembled).map(|m| m.2),
        What::Fit => doc.fit_device(b.target, device, &b.options, b.resize, b.with_board, fonts).map(|m| m.2),
    };
    made.map(|report| report.warnings).map_err(|e| e.to_string())
}

/// The device browser and its case settings.
pub struct DeviceDialog {
    query: String,
    family: Option<Family>,
    pub picked: Option<String>,
    pub what: What,
    options: EnclosureOptions,
    /// Which groups of openings to cut, in the order of `OPENING_GROUPS`.
    openings: [bool; 6],
    resize: bool,
    with_board: bool,
    assembled: bool,
}

impl Default for DeviceDialog {
    fn default() -> Self {
        DeviceDialog { query: String::new(), family: None, picked: None, what: What::Case, options: EnclosureOptions::default(), openings: [true; 6], resize: true, with_board: true, assembled: false }
    }
}

impl DeviceDialog {
    /// The lid is held by screws.
    pub fn screwed(&self) -> bool {
        self.options.lid_screws
    }

    /// What is to be made, once a board has been chosen.
    pub fn order(&self, selected: Option<Id>) -> Option<BoardDo> {
        let mut options = self.options.clone();
        options.floor = options.wall;
        let groups: Vec<String> = gp_kernel::api::OPENING_GROUPS.iter().zip(self.openings).filter(|g| g.1).map(|g| g.0.to_string()).collect();
        options.cutouts = if groups.len() == 6 { None } else { gp_kernel::api::opening_kinds(&groups).ok() };
        Some(BoardDo { what: self.what, id: self.picked.clone()?, options, resize: self.resize, with_board: self.with_board, assembled: self.assembled, target: selected.unwrap_or(0) })
    }
}

const FAMILIES: [(Family, &str); 9] = [
    (Family::RaspberryPi, "Raspberry Pi"),
    (Family::Pico, "Pico"),
    (Family::Arduino, "Arduino"),
    (Family::Esp32, "ESP32"),
    (Family::Esp8266, "ESP8266"),
    (Family::Display, "family-display"),
    (Family::Sensor, "family-sensor"),
    (Family::Module, "family-module"),
    (Family::Other, "family-other"),
];

pub fn accuracy_key(a: Accuracy) -> &'static str {
    match a {
        Accuracy::OfficialDrawing => "device-official",
        Accuracy::MeasuredByThirdParty => "device-measured",
        Accuracy::Approximate => "device-approximate",
    }
}

/// What is known about a device, for the properties panel and the browser.
pub fn device_facts(ui: &mut Ui, id: &str) {
    if let Some(belt) = gp_kernel::drives::Strand::from_id(id) {
        ui.label(RichText::new(crate::forms_answers::belt_to_buy(&belt)).strong());
        ui.label(RichText::new(tr("belt-stand-in")).weak().small());
        return;
    }
    if let Some(cable) = gp_kernel::cables::Cable::from_id(id) {
        ui.label(RichText::new(crate::cables::to_buy(&cable)).strong());
        ui.label(RichText::new(tr("belt-stand-in")).weak().small());
        return;
    }
    if let Some((board, _)) = gp_kernel::plugs::of_key(id) {
        ui.label(RichText::new(&board.name).strong());
        ui.label(RichText::new(tr("plug-show-hint")).weak().small());
        return;
    }
    let Some(d) = devices::find(id) else {
        ui.label(RichText::new(format!("{}  {id}", icon::WARNING)).weak());
        return;
    };
    ui.label(RichText::new(format!("{} · {}", d.name, d.maker)).strong());
    ui.label(RichText::new(crate::measure!("{} × {} × {} mm", d.board.width, d.board.depth, d.board.thickness)).monospace());
    ui.label(trf("device-counts", &[&d.holes.len(), &d.components.len()]));
    ui.label(RichText::new(tr(accuracy_key(d.accuracy))).small()).on_hover_text(&d.source);
    if !d.notes.is_empty() {
        // Some makers' notes are long enough to push everything else away.
        egui::CollapsingHeader::new(RichText::new(tr("device-notes")).small()).id_salt(("device-notes", id)).show(ui, |ui| ui.label(RichText::new(&d.notes).weak().small()));
    }
}

/// The load case typed into the properties panel, and its last answer.
pub struct Strength {
    load: usize,
    force_n: f64,
    axis: usize,
    load_dir: usize,
    fixed_max: bool,
    /// What it is about: the part, its shape, its material and how it is printed.
    report: Option<((Id, u64, &'static str, PrintSettings), Result<StrengthReport, String>)>,
}

impl Default for Strength {
    fn default() -> Self {
        Strength { load: 2, force_n: 50.0, axis: 0, load_dir: 2, fixed_max: false, report: None }
    }
}

pub const AXES: [(Axis, &str); 3] = [(Axis::X, "X"), (Axis::Y, "Y"), (Axis::Z, "Z")];
const LOADS: [&str; 4] = ["load-tension", "load-compression", "load-cantilever", "load-supported"];

pub fn axis_combo(ui: &mut Ui, salt: &str, value: &mut usize) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(salt).width(48.0).selected_text(AXES[*value].1).show_ui(ui, |ui| {
        for (i, (_, name)) in AXES.iter().enumerate() {
            ui.selectable_value(value, i, *name);
        }
    });
    before != *value
}

fn fastener_kinds(spec: &FastenerSpec) -> [(&'static str, FastenerKind); 4] {
    [
        ("fastener-bolt", FastenerKind::Bolt { head: Head::SocketCap, length: spec.size.diameter() * 4.0 }),
        ("fastener-nut", FastenerKind::Nut),
        ("fastener-washer", FastenerKind::Washer),
        ("fastener-standoff", FastenerKind::Standoff { height: 6.0, outer: spec.size.diameter() + 3.0 }),
    ]
}

/// The fields of a fastener, shared by the Library and the properties panel.
/// What a screw is. `sizes` with its length, where that is not shown already.
pub fn fastener_fields(ui: &mut Ui, spec: &mut FastenerSpec, sizes: bool) {
    let kinds = fastener_kinds(spec);
    let heads = [("head-socket", Head::SocketCap), ("head-hex", Head::Hex), ("head-countersunk", Head::Countersunk), ("head-pan", Head::Pan), ("head-none", Head::None)];
    let same = |a: &FastenerKind, b: &FastenerKind| std::mem::discriminant(a) == std::mem::discriminant(b);
    egui::Grid::new("fastener").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label(tr("fastener-size"));
        let list = egui::ComboBox::from_id_salt("fastener_size").selected_text(spec.size.name()).show_ui(ui, |ui| {
            for size in MetricSize::ALL {
                ui.selectable_value(&mut spec.size, size, crate::measure!("{}  ·  {} mm", size.name(), size.pitch()));
            }
        });
        crate::start::seen(list.response, "bolt-size");
        ui.end_row();

        ui.label(tr("fastener-kind"));
        let current = kinds.iter().find(|k| same(&k.1, &spec.kind)).map_or("fastener-bolt", |k| k.0);
        egui::ComboBox::from_id_salt("fastener_kind").selected_text(tr(current)).show_ui(ui, |ui| {
            for (key, kind) in kinds {
                if ui.selectable_label(same(&kind, &spec.kind), tr(key)).clicked() && !same(&kind, &spec.kind) {
                    spec.kind = kind;
                }
            }
        });
        ui.end_row();

        match &mut spec.kind {
            FastenerKind::Bolt { head, length } => {
                ui.label(tr("fastener-head"));
                let current = heads.iter().find(|h| h.1 == *head).map_or("head-socket", |h| h.0);
                egui::ComboBox::from_id_salt("fastener_head").selected_text(tr(current)).show_ui(ui, |ui| {
                    for (key, h) in heads {
                        ui.selectable_value(head, h, tr(key));
                    }
                });
                ui.end_row();
                if sizes {
                    ui.label(tr("label-length"));
                    mm(ui, length);
                    ui.end_row();
                }
            }
            FastenerKind::Standoff { height, outer } => {
                if sizes {
                    ui.label(tr("label-height"));
                    mm(ui, height);
                    ui.end_row();
                }
                ui.label(tr("label-diameter"));
                mm(ui, outer);
                ui.end_row();
            }
            FastenerKind::Nut | FastenerKind::Washer => {}
        }

        ui.label(tr("fastener-thread"));
        let mut real = !spec.simplified;
        if crate::ui::checkbox(ui, &mut real, tr("fastener-real-thread")).on_hover_text(tr("fastener-real-thread-hint")).changed() {
            spec.simplified = !real;
        }
        ui.end_row();
    });
    if let Err(e) = spec.build() {
        ui.label(RichText::new(format!("{}  {}", icon::WARNING, said(&e.to_string()))).small().weak());
    }
}

/// Two stand-ins from before there were components: old projects have them,
/// new ones take the motor or the servo with its true sizes.
fn is_board(d: &devices::Device) -> bool {
    !["nema17-face", "sg90-servo"].contains(&d.id.as_str())
}

fn about_board(d: &devices::Device) -> String {
    crate::measure!("{} · {} · {} × {} mm", d.name, d.maker, d.board.width, d.board.depth)
}

/// The boards that match the search, to pick one from.
fn device_list(ui: &mut Ui, skin: &crate::skin::Skin, d: &mut DeviceDialog) {
    ui.add(egui::TextEdit::singleline(&mut d.query).hint_text(tr("device-search")).desired_width(ui.available_width() - 8.0)).accessible_name(tr("device-search"));
    let label = d.family.and_then(|f| FAMILIES.iter().find(|x| x.0 == f)).map_or_else(|| tr("device-all"), |f| if f.1.contains('-') { tr(f.1) } else { f.1.to_string() });
    let family = egui::ComboBox::from_id_salt("device_family").width(ui.available_width() - 8.0).selected_text(label).show_ui(ui, |ui| {
        ui.selectable_value(&mut d.family, None, tr("device-all"));
        for (family, name) in FAMILIES {
            ui.selectable_value(&mut d.family, Some(family), if name.contains('-') { tr(name) } else { name.to_string() });
        }
    });
    family.response.accessible_name(tr("device-family"));
    let mut found: Vec<&devices::Device> = if d.query.trim().is_empty() { devices::library().iter().collect() } else { devices::search(&d.query) };
    found.retain(|x| is_board(x));
    egui::ScrollArea::vertical().id_salt("device-list").max_height(230.0).auto_shrink([false, true]).show(ui, |ui| {
        let mut none = true;
        for dev in found.iter().filter(|x| d.family.is_none_or(|f| x.family == f)) {
            none = false;
            let on = d.picked.as_deref() == Some(dev.id.as_str());
            let mark = if dev.accuracy == Accuracy::Approximate { "  ≈" } else { "" };
            if row(ui, skin, Of::Board(&dev.id), icon::CPU, &format!("{}{mark}", dev.name), on, &about_board(dev)).clicked() {
                d.picked = Some(dev.id.clone());
            }
        }
        if none {
            ui.label(RichText::new(tr("cmd-none")).weak());
        }
    });
}

/// The form of a board: which one, and what to make of it.
pub fn board_form(app: &App, ui: &mut Ui, d: &mut DeviceDialog) {
    let Some(id) = d.picked.clone() else {
        device_list(ui, &app.skin, d);
        return;
    };
    ui.horizontal(|ui| {
        let name = devices::find(&id).map_or(id.as_str(), |x| x.name.as_str());
        if ui.button(format!("{}  {}", icon::ARROW_LEFT, tr("device-another"))).on_hover_text(name).clicked() {
            d.picked = None;
        }
    });
    device_facts(ui, &id);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for what in [What::Case, What::Board, What::Fit] {
            let hint = tr(match what { What::Case => "device-case-hint", What::Board => "device-board-hint", What::Fit => "device-fit-hint" });
            ui.selectable_value(&mut d.what, what, tr(what.button())).on_hover_text(hint);
        }
    });
    if d.what == What::Board {
        return;
    }
    egui::Grid::new("device_opts").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("device-posts"));
        let posts = [(PostStyle::PilotHole, "posts-pilot"), (PostStyle::ThroughHoleForBolt, "posts-bolt"), (PostStyle::PegSnap, "posts-peg")];
        let current = posts.iter().find(|p| p.0 == d.options.post_style).map_or("posts-pilot", |p| p.1);
        egui::ComboBox::from_id_salt("device_posts").truncate().selected_text(tr(current)).show_ui(ui, |ui| {
            for (style, key) in posts {
                ui.selectable_value(&mut d.options.post_style, style, tr(key));
            }
        });
        ui.end_row();
        if d.what == What::Case {
            ui.label(tr("device-lid")).on_hover_text(tr("device-wall-hint"));
            let lids = [(LidStyle::Lipped, "lid-lipped"), (LidStyle::Flat, "lid-flat"), (LidStyle::None, "lid-none")];
            let current = lids.iter().find(|l| l.0 == d.options.lid).map_or("lid-lipped", |l| l.1);
            egui::ComboBox::from_id_salt("device_lid").truncate().selected_text(tr(current)).show_ui(ui, |ui| {
                for (style, key) in lids {
                    ui.selectable_value(&mut d.options.lid, style, tr(key));
                }
            });
            ui.end_row();
        }
        ui.label(tr("label-wall")).on_hover_text(tr("device-wall-hint"));
        mm(ui, &mut d.options.wall);
        ui.end_row();
    });
    if d.what == What::Case {
        crate::ui::checkbox(ui, &mut d.options.lid_screws, tr("device-lid-screws"));
        let lid = d.options.lid != LidStyle::None;
        ui.add_enabled_ui(lid, |ui| crate::ui::checkbox(ui, &mut d.options.caps, tr("device-caps"))).inner.on_hover_text(tr("device-caps-hint")).on_disabled_hover_text(tr("device-caps-lid"));
        crate::ui::checkbox(ui, &mut d.assembled, tr("device-assembled"));
    } else {
        crate::ui::checkbox(ui, &mut d.resize, tr("device-resize")).on_hover_text(tr("device-resize-hint"));
    }
    let inside = crate::ui::names(&["device-openings", "device-clearance", "device-plug-room", "device-vents", "device-with-board"]);
    if !crate::ui::folded(ui, "device-more", &tr("form-more"), &inside) {
        return;
    }
    ui.indent("device-more", |ui| {
        ui.label(RichText::new(tr("device-openings")).color(app.skin.accent_2).small().strong());
        ui.horizontal_wrapped(|ui| {
            for (i, group) in gp_kernel::api::OPENING_GROUPS.iter().enumerate() {
                crate::ui::checkbox(ui, &mut d.openings[i], tr(&format!("opening-{group}")));
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr("device-clearance"));
            mm(ui, &mut d.options.clearance);
        });
        crate::ui::checkbox(ui, &mut d.options.plug_room, tr("device-plug-room")).on_hover_text(tr("device-plug-room-hint"));
        crate::ui::checkbox(ui, &mut d.options.vents, tr("device-vents"));
        crate::ui::checkbox(ui, &mut d.with_board, tr("device-with-board"));
    });
}

/// Whether a name answers what is typed in the search.
fn matches(thing: &Thing, query: &str) -> bool {
    let fold = |t: &str| t.to_lowercase().replace('ё', "е");
    let mut words = String::new();
    for (lang, _, _) in crate::i18n::LANGUAGES {
        for key in [thing.key, thing.group] {
            words.push_str(&fold(&crate::i18n::tr_in(lang, key)));
            words.push(' ');
        }
    }
    fold(query).split_whitespace().all(|w| words.contains(w))
}

/// One thing as a tile: its picture over its name.
fn tile(ui: &mut Ui, skin: &crate::skin::Skin, thing: &Thing, chosen: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(98.0, 100.0), egui::Sense::click());
    let name = tr(thing.key);
    let name = name.trim_end_matches('…');
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, name));
    let (fill, ink) = if chosen {
        (skin.tint(), skin.text)
    } else if response.hovered() {
        (skin.hover, skin.text)
    } else {
        (skin.elevated, skin.text)
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect.shrink(1.0), skin.radius, fill, egui::Stroke::new(1.0, if chosen || response.has_focus() { skin.accent } else { skin.border }), egui::StrokeKind::Inside);
    let picture = egui::Rect::from_min_size(rect.min + egui::Vec2::new(5.0, 5.0), egui::Vec2::new(rect.width() - 10.0, 56.0));
    if !crate::library_pictures::draw(ui, picture, thing.key) {
        painter.text(picture.center(), egui::Align2::CENTER_CENTER, thing.icon, skin.font(30.0), if chosen { skin.accent_2 } else { skin.muted });
    }
    let mut job = egui::text::LayoutJob::simple(name.to_owned(), egui::FontId::proportional(skin.small_size()), ink, rect.width() - 8.0);
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 2;
    let galley = painter.layout_job(job);
    painter.galley(egui::pos2(rect.center().x, rect.bottom() - 20.0 - galley.size().y / 2.0), galley, ink);
    // The same larger, with what it is for.
    response.on_hover_ui(|ui| {
        ui.set_max_width(310.0);
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::new(300.0, 178.0), egui::Sense::hover());
        if !crate::library_pictures::draw(ui, rect, thing.key) {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, thing.icon, skin.font(60.0), skin.muted);
        }
        ui.label(RichText::new(name).strong());
        ui.add(egui::Label::new(tr(&format!("{}-about", thing.key))).wrap());
    }).clicked()
}

/// The Library window: groups, and what is in the group. Picking one opens
/// its form beside the views.
pub fn dialogs(app: &mut App, ui: &mut Ui) {
    if !app.library.open {
        return;
    }
    let ctx = ui.ctx().clone();
    let frame = app.skin.window();
    let skin = app.skin.clone();
    let mut open = true;
    let mut choose = None;
    let room = ctx.content_rect();
    // At a large interface size the window is small: fewer tiles in a row.
    let height = (room.height() - 170.0).clamp(200.0, 520.0);
    let wide = (room.width() - 270.0).clamp(210.0, 424.0);
    let columns = ((wide + 6.0) / 104.0).floor().max(2.0) as usize;
    egui::Window::new(format!("{}  {}", icon::BOOKS, tr("library-title")))
        .id(egui::Id::unique("library"))
        .default_pos(room.center() - egui::Vec2::new(300.0, height / 2.0 + 60.0))
        .frame(frame)
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(&ctx, |ui| crate::access::kept(ui, "library", |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut app.library.query).hint_text(tr("library-search")).desired_width(340.0f32.min(wide + 80.0))).accessible_name(tr("library-search"));
                crate::ui::help_button(ui, "the-library", &tr("library-title"));
            });
            ui.add_space(6.0);
            let searching = !app.library.query.trim().is_empty();
            ui.horizontal_top(|ui| {
                ui.set_height(height);
                egui::ScrollArea::vertical().id_salt("library-groups").max_height(height).auto_shrink([true, false]).show(ui, |ui| ui.vertical(|ui| {
                    ui.set_width(174.0);
                    // All groups are in sight at once, where there is room.
                    let seen = egui::Id::unique("library-group-seen");
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (glyph, group) in GROUPS.into_iter().chain([(icon::SEAL_CHECK, PROVEN)]) {
                        if group == PROVEN || BLOCKS.contains(&group) {
                            ui.separator();
                        }
                        let on = !searching && app.library.group == group;
                        let row = egui::Button::selectable(on, format!("{glyph}   {}", tr(group))).truncate().min_size(egui::Vec2::new(164.0, 28.0));
                        let row = ui.add(row);
                        if on && ui.data(|d| d.get_temp::<&'static str>(seen)) != Some(group) {
                            row.scroll_to_me(None);
                            ui.data_mut(|d| d.insert_temp(seen, group));
                        }
                        if row.clicked() {
                            app.library.query.clear();
                            app.library.group = group;
                        }
                    }
                    crate::access::follow(ui);
                }));
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(wide);
                    let query = app.library.query.clone();
                    if !searching && app.library.group == PROVEN {
                        choose = crate::proven::page(app, ui, height).map(|key| (key, None));
                        return;
                    }
                    let shown: Vec<&'static Thing> = THINGS.iter().filter(|t| if searching { matches(t, &query) } else { t.group == app.library.group }).collect();
                    // A board is searched for by its own name as well.
                    let boards: Vec<_> = if searching { devices::search(&query).into_iter().filter(|d| is_board(d)).collect() } else { Vec::new() };
                    // And so is something bought: 608, nema 17.
                    let parts = if searching { components::search(&query) } else { Vec::new() };
                    egui::ScrollArea::vertical().id_salt("library-things").max_height(height).show(ui, |ui| {
                        egui::Grid::new("library-tiles").num_columns(columns).spacing([6.0, 6.0]).show(ui, |ui| {
                            for (i, thing) in shown.iter().enumerate() {
                                if tile(ui, &skin, thing, app.library.picked == thing.key) {
                                    choose = Some((thing.key, None));
                                }
                                if i % columns == columns - 1 {
                                    ui.end_row();
                                }
                            }
                        });
                        for c in parts.iter().take(12) {
                            let (key, name) = (crate::components::form_of(c), crate::components::title(c, 100.0));
                            let glyph = THINGS.iter().find(|t| t.key == key).map_or("", |t| t.icon);
                            let text = crate::measure!("{name}   {} mm", c.size_text());
                            if row(ui, &skin, Of::Component(&c.id), glyph, &text, false, &text).clicked() {
                                choose = Some((key, Some(c.id.clone())));
                            }
                        }
                        for board in boards.iter().take(12) {
                            if row(ui, &skin, Of::Board(&board.id), icon::CPU, &board.name, false, &about_board(board)).clicked() {
                                choose = Some(("add-device", Some(board.id.clone())));
                            }
                        }
                        // Designs of others come last: they are to look at.
                        let designs = if searching { gp_kernel::examples::search(&query) } else { Vec::new() };
                        if let Some(name) = crate::proven::found(ui, &skin, &designs, app.settings.design_pictures) {
                            app.library.query.clear();
                            app.library.group = PROVEN;
                            app.library.proven.show(name);
                        }
                        if shown.is_empty() && boards.is_empty() && parts.is_empty() && designs.is_empty() {
                            ui.label(RichText::new(tr("cmd-none")).weak());
                        }
                        crate::access::follow(ui);
                    });
                });
            });
        }));
    if let Some((key, exact)) = choose {
        app.library.picked = key;
        // The menus grey these; here the reason is said when they are picked.
        if let Some(why) = crate::command::why_not(app, key) {
            app.toast(why, ToastKind::Info);
            return;
        }
        match exact {
            Some(id) if key != "add-device" => crate::forms::open_with(app, key, &serde_json::json!({ "component": id })),
            exact => {
                crate::forms::open(app, key);
                if let (Some(board), Some(crate::forms::Form { body: crate::forms::Body::Board(d), .. })) = (exact, app.form.as_mut()) {
                    d.picked = Some(board);
                }
            }
        }
    } else if !open {
        close(app);
    }
}

/// The form of a bolt, nut, washer or standoff.
pub fn fastener_form(ui: &mut Ui, spec: &mut FastenerSpec) {
    fastener_fields(ui, spec, true);
    let i = gp_kernel::fasteners::info(spec.size);
    ui.add(egui::Label::new(RichText::new(trf("fastener-facts", &[&i.pitch, &i.tap_drill, &i.clearance_normal])).weak().small()).wrap());
}

pub fn fastener_button(spec: &FastenerSpec) -> &'static str {
    match spec.kind {
        FastenerKind::Bolt { .. } => "do-add-bolt",
        FastenerKind::Nut => "do-add-nut",
        FastenerKind::Washer => "do-add-washer",
        FastenerKind::Standoff { .. } => "do-add-standoff",
    }
}

/// Is this part a bolt (the only fastener that cuts holes)?
pub fn is_bolt(app: &App, id: Id) -> bool {
    matches!(app.doc.part(id).map(|p| &p.shape), Some(Shape::Fastener(FastenerSpec { kind: FastenerKind::Bolt { .. }, .. })))
}

/// Cut the hole for the selected bolt: into the other selected parts, or,
/// with only the bolt selected, into every part it passes through.
pub fn cut_fastener_holes(app: &mut App, thread: bool) {
    let Some(bolt) = app.selection.iter().copied().find(|id| is_bolt(app, *id)) else {
        app.toast(tr("toast-select-bolt"), ToastKind::Info);
        return;
    };
    let mut targets: Vec<Id> = app.selection.iter().copied().filter(|id| *id != bolt && !is_bolt(app, *id)).collect();
    if targets.is_empty() {
        let world = |id: Id| {
            let part = app.doc.part(id)?;
            let solid = app.scene.built(id)?.solid().ok()?;
            Some(solid.transformed(&app.doc.pose(part)))
        };
        if let Some(b) = world(bolt) {
            targets = app
                .doc
                .parts
                .iter()
                .filter(|p| p.id != bolt && p.visible && !p.locked && !matches!(p.shape, Shape::Fastener(_)))
                .filter(|p| world(p.id).is_some_and(|s| b.intersection_opt(&s).is_some_and(|i| i.volume() > 1e-6)))
                .map(|p| p.id)
                .collect();
        }
    }
    match app.doc.cut_for_fastener(bolt, &targets, thread) {
        Ok(cut) => {
            app.selection = vec![bolt];
            app.toast(trf(if thread { "toast-thread-cut" } else { "toast-hole-cut" }, &[&cut.len()]), ToastKind::Good);
        }
        Err(_) => app.toast(tr("toast-bolt-nothing"), ToastKind::Info),
    }
}

/// The quick estimate by hand formulas, in the Strength card.
pub fn quick(app: &mut App, ui: &mut Ui, id: Id, material: &'static Material) {
    let skin = app.skin.clone();
    let shape = app.scene.built(id).map_or(0, |b| b.key());
    let about = (id, shape, material.id.as_str(), app.stress.settings);
    let mut settings = app.stress.settings;
    let s = &mut app.library.strength;
    let mut changed = false;
    egui::Grid::new("strength_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(tr("strength-load"));
        egui::ComboBox::from_id_salt("strength_load").selected_text(tr(LOADS[s.load])).show_ui(ui, |ui| {
            for (i, key) in LOADS.iter().enumerate() {
                changed |= ui.selectable_value(&mut s.load, i, tr(key)).changed();
            }
        });
        ui.end_row();
        ui.label(tr("strength-force"));
        ui.horizontal(|ui| {
            changed |= ui.add(crate::number::plain(&mut s.force_n).speed(1.0).range(0.0..=1.0e6).suffix(format!(" {}", tr("unit-force")))).changed();
            ui.label(RichText::new(crate::measure!("≈ {:.1} kg", s.force_n / 9.81)).weak().small());
        });
        ui.end_row();
        ui.label(tr(if s.load < 2 { "strength-axis" } else { "strength-along" }));
        changed |= axis_combo(ui, "strength_axis", &mut s.axis);
        ui.end_row();
        if s.load >= 2 {
            if s.load_dir == s.axis {
                s.load_dir = (s.axis + 1) % 3;
            }
            ui.label(tr("strength-push"));
            changed |= axis_combo(ui, "strength_dir", &mut s.load_dir);
            ui.end_row();
        }
        if s.load == 2 {
            ui.label(tr("strength-fixed"));
            ui.horizontal(|ui| {
                changed |= ui.selectable_value(&mut s.fixed_max, false, "−").changed();
                changed |= ui.selectable_value(&mut s.fixed_max, true, "+").changed();
            });
            ui.end_row();
        }
    });
    crate::strength::printed(ui, &mut settings);
    if changed || s.report.as_ref().is_some_and(|r| r.0 != about) {
        s.report = None;
    }
    if ui.button(format!("{}  {}", icon::SCALES, tr("strength-run"))).clicked() {
        let (axis, dir) = (AXES[s.axis].0, AXES[s.load_dir].0);
        let load = match s.load {
            0 => LoadCase::Tension { force_n: s.force_n, axis },
            1 => LoadCase::Compression { force_n: s.force_n, axis },
            2 => LoadCase::Cantilever { force_n: s.force_n, along: axis, load_dir: dir, fixed_end: if s.fixed_max { FixedEnd::Max } else { FixedEnd::Min } },
            _ => LoadCase::SimplySupported { force_n: s.force_n, along: axis, load_dir: dir },
        };
        let result = match app.scene.built(id).map(|b| b.solid()) {
            Some(Ok(solid)) => materials::analyse(solid, material, &settings, &load, None).map_err(|e| e.to_string()),
            Some(Err(e)) => Err(e.clone()),
            None => Err(tr("strength-not-built")),
        };
        s.report = Some((about, result));
    }
    match &s.report {
        Some((_, Ok(r))) => report(ui, &skin, r),
        Some((_, Err(e))) => drop(ui.label(RichText::new(format!("{}  {}", icon::WARNING, said(e))).color(skin.danger))),
        None => {}
    }
    ui.add(egui::Label::new(RichText::new(tr("strength-disclaimer")).weak().small()).wrap());
    app.stress.settings = settings;
}

fn report(ui: &mut Ui, skin: &crate::skin::Skin, r: &StrengthReport) {
    let (color, glyph, key) = match r.verdict {
        Verdict::Ok => (skin.success, icon::CHECK_CIRCLE, "strength-ok"),
        Verdict::Marginal => (skin.warning, icon::WARNING, "strength-marginal"),
        Verdict::Fails => (skin.danger, icon::WARNING, "strength-fails"),
    };
    ui.add_space(4.0);
    ui.label(RichText::new(format!("{glyph}  {}", tr(key))).color(color).strong());
    egui::Grid::new("strength_report").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        let mut line = |label: &str, value: String| {
            ui.label(tr(label));
            ui.label(RichText::new(value).monospace());
            ui.end_row();
        };
        let factor = if r.safety_factor.is_finite() { format!("{:.2}  (≥ {:.1})", r.safety_factor, r.target_safety_factor) } else { "∞".into() };
        line("strength-factor", factor);
        line("strength-stress", crate::measure!("{:.1} / {:.1} MPa", r.max_stress_mpa, r.allowable_stress_mpa));
        line("strength-deflection", crate::measure!("{:.2} mm", r.deflection_mm));
        if let Some(b) = r.buckling_load_n {
            line("strength-buckling", crate::measure!("{b:.0} N"));
        }
        line("strength-mass", crate::measure!("{:.1} g  ·  ${:.2}", r.mass_g, r.cost_usd));
    });
    if r.across_layers {
        ui.label(RichText::new(format!("{}  {}", icon::WARNING, tr("strength-across-layers"))).color(skin.warning).small());
    }
    if !r.suggestions.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(tr("strength-suggestions")).strong().small());
        for s in &r.suggestions {
            let extra = crate::measure!("→ {:.1}×,  {:+.1} g", s.predicted_safety_factor, s.extra_mass_g);
            ui.label(RichText::new(format!("•  {}  ({extra})", s.text)).small());
        }
    }
    egui::CollapsingHeader::new(RichText::new(tr("strength-assumptions")).small()).id_salt("strength_assume").show(ui, |ui| {
        for a in &r.assumptions {
            ui.label(RichText::new(format!("•  {a}")).weak().small());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The search takes what is typed, and what it finds is clicked.
    #[test]
    fn the_search_is_typed_into_and_its_finds_are_clicked() {
        use eframe::egui::{Event, Modifiers, PointerButton};
        let mut b = crate::access::tests::Bench::new("library-search");
        crate::access::watch(&b.ctx);
        open(&mut b.app, "add-gear");
        b.settle();
        let click = |b: &mut crate::access::tests::Bench, name: &str| {
            let at = crate::access::find(&b.ctx, name).unwrap_or_else(|| panic!("{name}: {:#?}", crate::access::names(&b.ctx))).rect.center();
            b.frame(vec![Event::PointerMoved(at)]);
            for pressed in [true, false] {
                b.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
            }
            b.settle();
        };
        click(&mut b, &tr("library-search"));
        b.frame("raspberry pi 5".chars().map(|c| Event::Text(c.to_string())).collect());
        b.settle();
        assert_eq!(b.app.library.query, "raspberry pi 5");
        click(&mut b, "Raspberry Pi 5");
        assert!(matches!(b.app.form.as_ref().map(|f| &f.body), Some(crate::forms::Body::Board(d)) if d.picked.as_deref() == Some("raspberry-pi-5")), "the board is chosen");
        // A design of somebody else opens as a page, and goes back to all.
        open(&mut b.app, PROVEN);
        b.settle();
        click(&mut b, "32 Day Clock - Easy Build");
        assert_eq!(b.app.library.proven.shown(), Some("32 Day Clock - Easy Build"));
        click(&mut b, &tr("proven-back"));
        assert_eq!(b.app.library.proven.shown(), None);
    }

    #[test]
    fn everything_in_the_library_opens_its_form() {
        let (mut app, _) = crate::command::tests::app("library");
        for t in &THINGS {
            crate::forms::open(&mut app, t.key);
            assert!(!app.library.open && app.form.as_ref().is_some_and(|f| f.key == t.key), "{} has no form", t.key);
            assert!(GROUPS.iter().any(|g| g.1 == t.group));
        }
        toggle(&mut app);
        assert!(app.library.open);
        app.library.picked = "add-spring";
        close(&mut app);
        toggle(&mut app);
        assert_eq!(app.library.group, "library-springs", "it opens where it was");
    }

    #[test]
    fn the_library_is_searched_in_both_languages() {
        let found = |q: &str| THINGS.iter().filter(|t| matches(t, q)).map(|t| t.key).collect::<Vec<_>>();
        assert!(found("insert").contains(&"add-insert"));
        assert!(found("гайка").contains(&"add-nut"));
        assert!(found("mechanisms").len() == 8);
        assert!(found("no such thing").is_empty());
    }

    #[test]
    fn bought_parts_are_found_by_what_people_type() {
        let found = |q: &str| components::search(q).into_iter().map(|c| c.id.as_str()).collect::<Vec<_>>();
        for q in ["608", "skate", "skate bearing", "подшипник 608", "bearing 8 mm", "подшипник 8мм"] {
            assert!(found(q).contains(&"bearing-608"), "{q}: {:?}", found(q));
        }
        for q in ["nema 17", "nema17", "шаговый двигатель nema 17"] {
            assert!(found(q).iter().any(|id| id.starts_with("stepper-nema17")), "{q}: {:?}", found(q));
        }
        assert!(!found("bearing 8 mm").contains(&"bearing-626"));
        assert!(found("no such thing").is_empty());
    }
}
