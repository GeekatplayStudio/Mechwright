//! The Library: one window for everything ready-made, from gears to boards.
//! Also materials, with the strength estimate that goes with them.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::devices::{self, Accuracy, EnclosureOptions, Family, LidStyle, PostStyle};
use gp_kernel::gears::GearKind;
use gp_kernel::fasteners::{FastenerKind, FastenerSpec, Head, MetricSize};
use gp_kernel::materials::{self, Axis, FixedEnd, LoadCase, PrintSettings, StrengthReport, Verdict};
use gp_kernel::scene::{Document, Id};
use gp_kernel::shape::{Shape, Transform};

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};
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
}

impl Default for State {
    fn default() -> Self {
        State { strength: Strength::default(), open: false, query: String::new(), group: GROUPS[0].1, picked: "" }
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

pub const GROUPS: [(&str, &str); 8] = [
    (icon::GEAR, "library-gears"),
    (icon::NUT, "library-fasteners"),
    (icon::CPU, "library-boards"),
    (icon::USB, "library-openings"),
    (icon::DOOR_OPEN, "library-slides"),
    (icon::ENGINE, "library-mechanisms"),
    (icon::WAVE_SINE, "library-springs"),
    (icon::ARCHIVE, "library-containers"),
];

const fn thing(group: &'static str, key: &'static str, icon: &'static str, make: Make) -> Thing {
    Thing { group, key, icon, make }
}

pub const THINGS: [Thing; 27] = [
    thing("library-gears", "add-gear", icon::GEAR, Make::Gear(GearKind::Spur)),
    thing("library-gears", "add-rack", icon::ROWS, Make::Gear(GearKind::Rack)),
    thing("library-gears", "add-worm", icon::SCREWDRIVER, Make::Gear(GearKind::Worm { diameter_factor: 10.0, length: 30.0 })),
    thing("library-gears", "add-bevel", icon::GEAR_FINE, Make::Gear(GearKind::Bevel { mate_teeth: 20 })),
    thing("library-gears", "add-planetary", icon::PLANET, Make::Form("add_planetary_gears")),
    thing("library-fasteners", "add-bolt", icon::PUSH_PIN, Make::Fastener(0)),
    thing("library-fasteners", "add-nut", icon::NUT, Make::Fastener(1)),
    thing("library-fasteners", "add-washer", icon::DISC, Make::Fastener(2)),
    thing("library-fasteners", "add-standoff", icon::CASTLE_TURRET, Make::Fastener(3)),
    thing("library-fasteners", "add-boss", icon::LIGHTHOUSE, Make::Form("add_boss")),
    thing("library-fasteners", "add-insert", icon::THERMOMETER, Make::Form("add_boss")),
    thing("library-boards", "add-device", icon::CPU, Make::Board),
    thing("library-boards", "add-board-outline", icon::CIRCUITRY, Make::Form("import_board_outline")),
    thing("library-openings", "add-connector", icon::USB, Make::Form("cut_connector")),
    thing("library-openings", "add-fan", icon::FAN, Make::Form("cut_fan_mount")),
    thing("library-slides", "add-pin-hinge", icon::DOOR_OPEN, Make::Form("add_pin_hinge")),
    thing("library-slides", "add-dovetail", icon::BIRD, Make::Form("add_dovetail")),
    thing("library-mechanisms", "add-cam", icon::DROP, Make::Form("add_cam")),
    thing("library-mechanisms", "add-cam-follower", icon::ARROWS_DOWN_UP, Make::Form("add_cam_follower")),
    thing("library-mechanisms", "add-ratchet", icon::GEAR_SIX, Make::Form("add_ratchet")),
    thing("library-mechanisms", "add-geneva", icon::STAR_FOUR, Make::Form("add_geneva")),
    thing("library-mechanisms", "add-escapement", icon::ANCHOR, Make::Form("add_escapement")),
    thing("library-mechanisms", "add-four-bar", icon::PARALLELOGRAM, Make::Form("add_four_bar")),
    thing("library-mechanisms", "add-crank-slider", icon::ENGINE, Make::Form("add_crank_slider")),
    thing("library-springs", "add-spring", icon::WAVE_SINE, Make::Form("spring_info")),
    thing("library-springs", "add-path-bar", icon::PATH, Make::Form("add_path_bar")),
    thing("library-containers", "add-box-lid", icon::ARCHIVE, Make::Form("add_box_with_lid")),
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
    lib.group = group_of(key).unwrap_or(GROUPS[0].1);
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

fn accuracy_key(a: Accuracy) -> &'static str {
    match a {
        Accuracy::OfficialDrawing => "device-official",
        Accuracy::MeasuredByThirdParty => "device-measured",
        Accuracy::Approximate => "device-approximate",
    }
}

/// What is known about a device, for the properties panel and the browser.
pub fn device_facts(ui: &mut Ui, id: &str) {
    let Some(d) = devices::find(id) else {
        ui.label(RichText::new(format!("{}  {id}", icon::WARNING)).weak());
        return;
    };
    ui.label(RichText::new(format!("{} · {}", d.name, d.maker)).strong());
    ui.label(RichText::new(format!("{} × {} × {} mm", d.board.width, d.board.depth, d.board.thickness)).monospace());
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
    settings: PrintSettings,
    report: Option<(Id, Result<StrengthReport, String>)>,
}

impl Default for Strength {
    fn default() -> Self {
        Strength { load: 2, force_n: 50.0, axis: 0, load_dir: 2, fixed_max: false, settings: PrintSettings::default(), report: None }
    }
}

const AXES: [(Axis, &str); 3] = [(Axis::X, "X"), (Axis::Y, "Y"), (Axis::Z, "Z")];
const LOADS: [&str; 4] = ["load-tension", "load-compression", "load-cantilever", "load-supported"];

fn axis_combo(ui: &mut Ui, salt: &str, value: &mut usize) -> bool {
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
pub fn fastener_fields(ui: &mut Ui, spec: &mut FastenerSpec) {
    let kinds = fastener_kinds(spec);
    let heads = [("head-socket", Head::SocketCap), ("head-hex", Head::Hex), ("head-countersunk", Head::Countersunk), ("head-pan", Head::Pan), ("head-none", Head::None)];
    let same = |a: &FastenerKind, b: &FastenerKind| std::mem::discriminant(a) == std::mem::discriminant(b);
    egui::Grid::new("fastener").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label(tr("fastener-size"));
        egui::ComboBox::from_id_salt("fastener_size").selected_text(spec.size.name()).show_ui(ui, |ui| {
            for size in MetricSize::ALL {
                ui.selectable_value(&mut spec.size, size, format!("{}  ·  {} mm", size.name(), size.pitch()));
            }
        });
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
                ui.label(tr("label-length"));
                mm(ui, length);
                ui.end_row();
            }
            FastenerKind::Standoff { height, outer } => {
                ui.label(tr("label-height"));
                mm(ui, height);
                ui.end_row();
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
        ui.label(RichText::new(format!("{}  {e}", icon::WARNING)).small().weak());
    }
}

/// The boards that match the search, to pick one from.
fn device_list(ui: &mut Ui, d: &mut DeviceDialog) {
    ui.add(egui::TextEdit::singleline(&mut d.query).hint_text(tr("device-search")).desired_width(ui.available_width() - 8.0));
    let label = d.family.and_then(|f| FAMILIES.iter().find(|x| x.0 == f)).map_or_else(|| tr("device-all"), |f| if f.1.contains('-') { tr(f.1) } else { f.1.to_string() });
    let family = egui::ComboBox::from_id_salt("device_family").width(ui.available_width() - 8.0).selected_text(label).show_ui(ui, |ui| {
        ui.selectable_value(&mut d.family, None, tr("device-all"));
        for (family, name) in FAMILIES {
            ui.selectable_value(&mut d.family, Some(family), if name.contains('-') { tr(name) } else { name.to_string() });
        }
    });
    family.response.accessible_name(tr("device-family"));
    let found: Vec<&devices::Device> = if d.query.trim().is_empty() { devices::library().iter().collect() } else { devices::search(&d.query) };
    egui::ScrollArea::vertical().id_salt("device-list").max_height(170.0).auto_shrink([false, true]).show(ui, |ui| {
        let mut none = true;
        for dev in found.iter().filter(|x| d.family.is_none_or(|f| x.family == f)) {
            none = false;
            let on = d.picked.as_deref() == Some(dev.id.as_str());
            let mark = if dev.accuracy == Accuracy::Approximate { "  ≈" } else { "" };
            let row = egui::Button::selectable(on, format!("{}{mark}", dev.name)).truncate();
            if ui.add(row).on_hover_text(format!("{} · {} · {} × {} mm", dev.name, dev.maker, dev.board.width, dev.board.depth)).clicked() {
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
        device_list(ui, d);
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
        crate::ui::checkbox(ui, &mut d.assembled, tr("device-assembled"));
    } else {
        crate::ui::checkbox(ui, &mut d.resize, tr("device-resize")).on_hover_text(tr("device-resize-hint"));
    }
    egui::CollapsingHeader::new(tr("form-more")).id_salt("device-more").show(ui, |ui| {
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
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::new(98.0, 78.0), egui::Sense::click());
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
    painter.text(rect.center_top() + egui::Vec2::new(0.0, 24.0), egui::Align2::CENTER_CENTER, thing.icon, skin.font(26.0), if chosen { skin.accent_2 } else { skin.muted });
    let mut job = egui::text::LayoutJob::simple(name.to_owned(), egui::FontId::proportional(skin.small_size()), ink, rect.width() - 8.0);
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 2;
    let galley = painter.layout_job(job);
    painter.galley(egui::pos2(rect.center().x, rect.bottom() - 20.0 - galley.size().y / 2.0), galley, ink);
    response.on_hover_text(name).clicked()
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
    let height = (room.height() - 200.0).clamp(200.0, 340.0);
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
                crate::ui::help_button(ui, "the-library");
            });
            ui.add_space(6.0);
            let searching = !app.library.query.trim().is_empty();
            ui.horizontal_top(|ui| {
                ui.set_height(height);
                ui.vertical(|ui| {
                    ui.set_width(168.0);
                    for (glyph, group) in GROUPS {
                        let on = !searching && app.library.group == group;
                        let row = egui::Button::selectable(on, format!("{glyph}   {}", tr(group))).truncate().min_size(egui::Vec2::new(164.0, 28.0));
                        if ui.add(row).clicked() {
                            app.library.query.clear();
                            app.library.group = group;
                        }
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(wide);
                    let query = app.library.query.clone();
                    let shown: Vec<&'static Thing> = THINGS.iter().filter(|t| if searching { matches(t, &query) } else { t.group == app.library.group }).collect();
                    // A board is searched for by its own name as well.
                    let boards = if searching { devices::search(&query) } else { Vec::new() };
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
                        for board in boards.iter().take(12) {
                            if ui.add(egui::Button::new(format!("{}   {}", icon::CPU, board.name)).frame(false).truncate()).clicked() {
                                choose = Some(("add-device", Some(board.id.clone())));
                            }
                        }
                        if shown.is_empty() && boards.is_empty() {
                            ui.label(RichText::new(tr("cmd-none")).weak());
                        }
                        crate::access::follow(ui);
                    });
                });
            });
        }));
    if let Some((key, board)) = choose {
        app.library.picked = key;
        // The menus grey these; here the reason is said when they are picked.
        if let Some(why) = crate::command::why_not(app, key) {
            app.toast(why, ToastKind::Info);
            return;
        }
        crate::forms::open(app, key);
        if let (Some(board), Some(crate::forms::Form { body: crate::forms::Body::Board(d), .. })) = (board, app.form.as_mut()) {
            d.picked = Some(board);
        }
    } else if !open {
        close(app);
    }
}

/// The form of a bolt, nut, washer or standoff.
pub fn fastener_form(ui: &mut Ui, spec: &mut FastenerSpec) {
    fastener_fields(ui, spec);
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
            let solid = app.scene.built(id)?.solid.as_ref().ok()?;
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

/// Properties of the selected part that come from the libraries: the
/// material and the strength estimate. The hole buttons of a bolt are with
/// its sizes, in `panels`.
pub fn part_section(app: &mut App, ui: &mut Ui, id: Id) {
    let skin = app.skin.clone();
    let current = app.doc.part(id).and_then(|p| p.material.clone());
    let name = current.as_deref().and_then(materials::find).map_or_else(|| tr("material-none"), |m| m.name.clone());
    let mut pick: Option<Option<String>> = None;
    egui::ComboBox::from_id_salt("material").width(190.0).selected_text(name).show_ui(ui, |ui| {
        if ui.selectable_label(current.is_none(), tr("material-none")).clicked() {
            pick = Some(None);
        }
        for m in materials::library() {
            let hint = format!("{:.0} MPa · {:.2} g/cm³\n{}", m.tensile_strength_mpa, m.density_g_cm3, m.good_for.join(", "));
            if ui.selectable_label(current.as_deref() == Some(m.id.as_str()), &m.name).on_hover_text(hint).clicked() {
                pick = Some(Some(m.id.clone()));
            }
        }
    });
    if let Some(choice) = pick {
        if let Some(p) = app.doc.part_mut(id) {
            p.material = choice;
        }
        app.library.strength.report = None;
    }
    let Some(material) = app.doc.part(id).and_then(|p| p.material.as_deref()).and_then(materials::find) else {
        ui.label(RichText::new(tr("material-hint")).weak().small());
        return;
    };
    let mut facts = format!("{:.0} MPa · {:.0} MPa", material.tensile_strength_mpa, material.tensile_modulus_mpa);
    if let Some(t) = material.heat_deflection_c {
        facts += &format!(" · {t:.0} °C");
    }
    ui.label(RichText::new(facts).monospace().small()).on_hover_text(tr("material-facts-hint"));
    if !material.notes.is_empty() {
        ui.label(RichText::new(&material.notes).weak().small());
    }

    egui::CollapsingHeader::new(tr("strength-title")).id_salt("strength").show(ui, |ui| {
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
                changed |= ui.add(crate::number::plain(&mut s.force_n).speed(1.0).range(0.0..=1.0e6).suffix(" N")).changed();
                ui.label(RichText::new(format!("≈ {:.1} kg", s.force_n / 9.81)).weak().small());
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
            ui.label(tr("strength-walls"));
            changed |= mm(ui, &mut s.settings.walls_mm).changed();
            ui.end_row();
            ui.label(tr("label-infill"));
            changed |= ui.add(egui::Slider::new(&mut s.settings.infill_percent, 0.0..=100.0).custom_parser(crate::number::number).suffix(" %").max_decimals(0)).changed();
            ui.end_row();
            ui.label(tr("strength-layers")).on_hover_text(tr("strength-layers-hint"));
            let mut layers = s.settings.layer_direction.index();
            if axis_combo(ui, "strength_layers", &mut layers) {
                s.settings.layer_direction = AXES[layers].0;
                changed = true;
            }
            ui.end_row();
        });
        if changed || s.report.as_ref().is_some_and(|r| r.0 != id) {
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
            let result = match app.scene.built(id).map(|b| &b.solid) {
                Some(Ok(solid)) => materials::analyse(solid, material, &s.settings, &load, None).map_err(|e| e.to_string()),
                Some(Err(e)) => Err(e.clone()),
                None => Err(tr("strength-not-built")),
            };
            s.report = Some((id, result));
        }
        match &s.report {
            Some((_, Ok(r))) => report(ui, &skin, r),
            Some((_, Err(e))) => drop(ui.label(RichText::new(format!("{}  {e}", icon::WARNING)).color(skin.danger))),
            None => {}
        }
        ui.label(RichText::new(tr("strength-disclaimer")).weak().small());
    });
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
        line("strength-stress", format!("{:.1} / {:.1} MPa", r.max_stress_mpa, r.allowable_stress_mpa));
        line("strength-deflection", format!("{:.2} mm", r.deflection_mm));
        if let Some(b) = r.buckling_load_n {
            line("strength-buckling", format!("{b:.0} N"));
        }
        line("strength-mass", format!("{:.1} g  ·  ${:.2}", r.mass_g, r.cost_usd));
    });
    if r.across_layers {
        ui.label(RichText::new(format!("{}  {}", icon::WARNING, tr("strength-across-layers"))).color(skin.warning).small());
    }
    if !r.suggestions.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(tr("strength-suggestions")).strong().small());
        for s in &r.suggestions {
            let extra = format!("→ {:.1}×,  {:+.1} g", s.predicted_safety_factor, s.extra_mass_g);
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
        assert!(found("mechanisms").len() == 7);
        assert!(found("no such thing").is_empty());
    }
}
