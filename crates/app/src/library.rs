//! Ready-made things to add: fasteners and materials, with the strength
//! estimate that goes with a material.

use eframe::egui::{self, Align, Layout, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::devices::{self, Accuracy, EnclosureOptions, Family, LidStyle, PostStyle};
use gp_kernel::fasteners::{FastenerKind, FastenerSpec, Head, MetricSize};
use gp_kernel::materials::{self, Axis, FixedEnd, LoadCase, PrintSettings, StrengthReport, Verdict};
use gp_kernel::scene::Id;
use gp_kernel::shape::{Fill, Shape, Transform};

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};
use crate::ui::mm;

/// What the library dialogs remember between frames.
pub struct State {
    /// The fastener being set up, while its dialog is open.
    pub fastener: Option<FastenerSpec>,
    pub strength: Strength,
    pub devices: Option<DeviceDialog>,
}

impl Default for State {
    fn default() -> Self {
        State { fastener: None, strength: Strength::default(), devices: None }
    }
}

/// The device browser and its case settings.
pub struct DeviceDialog {
    search: String,
    family: Option<Family>,
    picked: Option<String>,
    options: EnclosureOptions,
    /// Which groups of openings to cut, in the order of `OPENING_GROUPS`.
    openings: [bool; 6],
    resize: bool,
    with_board: bool,
    assembled: bool,
    warnings: Vec<String>,
}

pub fn open_device_dialog(app: &mut App) {
    if app.library.devices.is_none() {
        app.library.devices = Some(DeviceDialog { search: String::new(), family: None, picked: None, options: EnclosureOptions::default(), openings: [true; 6], resize: true, with_board: true, assembled: false, warnings: Vec::new() });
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

pub fn open_fastener_dialog(app: &mut App) {
    app.library.fastener = Some(FastenerSpec::default());
}

/// Extra toolbar buttons for the libraries.
pub fn toolbar(app: &mut App, ui: &mut Ui) {
    let open = app.library.fastener.is_some();
    if crate::ui::tool_button(app, ui, icon::NUT, &tr("tools-fastener"), open).on_hover_text(tr("add-fastener")).clicked() {
        open_fastener_dialog(app);
    }
    let open = app.library.devices.is_some();
    if crate::ui::tool_button(app, ui, icon::CPU, &tr("tools-device"), open).on_hover_text(tr("add-device")).clicked() {
        open_device_dialog(app);
    }
}

fn axis_combo(ui: &mut Ui, salt: &str, value: &mut usize) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(salt).width(48.0).selected_text(AXES[*value].1).show_ui(ui, |ui| {
        for (i, (_, name)) in AXES.iter().enumerate() {
            ui.selectable_value(value, i, *name);
        }
    });
    before != *value
}

/// The fields of a fastener, shared by the dialog and the properties panel.
pub fn fastener_fields(ui: &mut Ui, spec: &mut FastenerSpec) {
    let kinds: [(&str, FastenerKind); 4] = [
        ("fastener-bolt", FastenerKind::Bolt { head: Head::SocketCap, length: spec.size.diameter() * 4.0 }),
        ("fastener-nut", FastenerKind::Nut),
        ("fastener-washer", FastenerKind::Washer),
        ("fastener-standoff", FastenerKind::Standoff { height: 6.0, outer: spec.size.diameter() + 3.0 }),
    ];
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
        if ui.checkbox(&mut real, tr("fastener-real-thread")).on_hover_text(tr("fastener-real-thread-hint")).changed() {
            spec.simplified = !real;
        }
        ui.end_row();
    });
    if let Err(e) = spec.build() {
        ui.label(RichText::new(format!("{}  {e}", icon::WARNING)).small().weak());
    }
}

fn device_dialog(app: &mut App, ui: &mut Ui) {
    if app.library.devices.is_none() {
        return;
    }
    enum Do {
        Board,
        Case,
        Fit(Id),
    }
    let ctx = ui.ctx().clone();
    let frame = app.skin.window();
    let skin = app.skin.clone();
    let target = match app.selection.as_slice() {
        [one] if !matches!(app.doc.part(*one).map(|p| &p.shape), Some(Shape::Device(_) | Shape::Fastener(_))) => Some(*one),
        _ => None,
    };
    let mut open = true;
    let mut act = None;
    let at = app.dialog_pos();
    egui::Window::new(format!("{}  {}", icon::CPU, tr("device-title"))).default_pos(at).frame(frame).collapsible(false).resizable(false).open(&mut open).show(&ctx, |ui| {
        let Some(d) = app.library.devices.as_mut() else { return };
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut d.search).hint_text(tr("device-search")).desired_width(210.0));
            let label = d.family.and_then(|f| FAMILIES.iter().find(|x| x.0 == f)).map_or_else(|| tr("device-all"), |f| if f.1.contains('-') { tr(f.1) } else { f.1.to_string() });
            egui::ComboBox::from_id_salt("device_family").selected_text(label).show_ui(ui, |ui| {
                ui.selectable_value(&mut d.family, None, tr("device-all"));
                for (family, name) in FAMILIES {
                    ui.selectable_value(&mut d.family, Some(family), if name.contains('-') { tr(name) } else { name.to_string() });
                }
            });
        });
        let found: Vec<&devices::Device> = if d.search.trim().is_empty() { devices::library().iter().collect() } else { devices::search(&d.search) };
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(250.0);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for dev in found.iter().filter(|x| d.family.is_none_or(|f| x.family == f)) {
                        let on = d.picked.as_deref() == Some(dev.id.as_str());
                        let mark = if dev.accuracy == Accuracy::Approximate { "  ≈" } else { "" };
                        if ui.selectable_label(on, format!("{}{mark}", dev.name)).on_hover_text(format!("{} · {} × {} mm", dev.maker, dev.board.width, dev.board.depth)).clicked() {
                            d.picked = Some(dev.id.clone());
                            d.warnings.clear();
                        }
                    }
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(300.0);
                let Some(id) = d.picked.clone() else {
                    ui.label(RichText::new(tr("device-pick")).weak());
                    return;
                };
                // The buttons under the settings stay in reach in a low window.
                let room = (ctx.content_rect().height() - 330.0).clamp(120.0, 480.0);
                egui::ScrollArea::vertical().id_salt("device-settings").max_height(room).show(ui, |ui| {
                    device_facts(ui, &id);
                    ui.add_space(6.0);
                    ui.label(RichText::new(tr("device-openings")).color(skin.accent).small().strong());
                    ui.horizontal_wrapped(|ui| {
                        for (i, group) in gp_kernel::api::OPENING_GROUPS.iter().enumerate() {
                            ui.checkbox(&mut d.openings[i], tr(&format!("opening-{group}")));
                        }
                    });
                    egui::Grid::new("device_opts").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        ui.label(tr("device-posts"));
                        let posts = [(PostStyle::PilotHole, "posts-pilot"), (PostStyle::ThroughHoleForBolt, "posts-bolt"), (PostStyle::PegSnap, "posts-peg")];
                        let current = posts.iter().find(|p| p.0 == d.options.post_style).map_or("posts-pilot", |p| p.1);
                        egui::ComboBox::from_id_salt("device_posts").selected_text(tr(current)).show_ui(ui, |ui| {
                            for (style, key) in posts {
                                ui.selectable_value(&mut d.options.post_style, style, tr(key));
                            }
                        });
                        ui.end_row();
                        ui.label(tr("device-clearance"));
                        mm(ui, &mut d.options.clearance);
                        ui.end_row();
                        ui.label(tr("label-wall")).on_hover_text(tr("device-wall-hint"));
                        mm(ui, &mut d.options.wall);
                        ui.end_row();
                        ui.label(tr("device-lid")).on_hover_text(tr("device-wall-hint"));
                        let lids = [(LidStyle::Lipped, "lid-lipped"), (LidStyle::Flat, "lid-flat"), (LidStyle::None, "lid-none")];
                        let current = lids.iter().find(|l| l.0 == d.options.lid).map_or("lid-lipped", |l| l.1);
                        egui::ComboBox::from_id_salt("device_lid").selected_text(tr(current)).show_ui(ui, |ui| {
                            for (style, key) in lids {
                                ui.selectable_value(&mut d.options.lid, style, tr(key));
                            }
                        });
                        ui.end_row();
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut d.options.lid_screws, tr("device-lid-screws"));
                        ui.checkbox(&mut d.options.vents, tr("device-vents"));
                        ui.checkbox(&mut d.assembled, tr("device-assembled"));
                    });
                    ui.checkbox(&mut d.with_board, tr("device-with-board"));
                    ui.checkbox(&mut d.resize, tr("device-resize")).on_hover_text(tr("device-resize-hint"));
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(target.is_some(), egui::Button::new(format!("{}  {}", icon::ARROWS_IN, tr("device-fit")))).on_hover_text(tr("device-fit-hint")).on_disabled_hover_text(tr("device-fit-hint")).clicked() {
                        act = target.map(Do::Fit);
                    }
                    if crate::ui::primary_button(ui, &skin, &tr("device-case")).on_hover_text(tr("device-case-hint")).clicked() {
                        act = Some(Do::Case);
                    }
                    if ui.button(tr("device-board")).on_hover_text(tr("device-board-hint")).clicked() {
                        act = Some(Do::Board);
                    }
                    crate::ui::help_button(ui, "boards-displays-and-sensors");
                });
                for w in &d.warnings {
                    ui.label(RichText::new(format!("{}  {w}", icon::WARNING)).color(skin.warning).small());
                }
            });
        });
    });
    if !open {
        app.library.devices = None;
        return;
    }
    let Some(act) = act else { return };
    let Some(d) = app.library.devices.as_ref() else { return };
    let Some(device) = d.picked.as_deref().and_then(devices::find) else { return };
    let mut options = d.options.clone();
    options.floor = options.wall;
    let groups: Vec<String> = gp_kernel::api::OPENING_GROUPS.iter().zip(d.openings).filter(|g| g.1).map(|g| g.0.to_string()).collect();
    options.cutouts = if groups.len() == 6 { None } else { gp_kernel::api::opening_kinds(&groups).ok() };
    let (resize, with_board, assembled) = (d.resize, d.with_board, d.assembled);
    let before = app.doc.clone();
    let result = match act {
        Do::Board => {
            let id = app.doc.add_device(device, Transform::at([0.0, 0.0, 0.0]));
            app.selection = vec![id];
            Ok(Vec::new())
        }
        Do::Case => app.doc.add_enclosure(device, &options, [0.0; 3], assembled, with_board && assembled).map(|(parts, _, report)| {
            app.selection = parts;
            report.warnings
        }),
        Do::Fit(target) => app.doc.fit_device(target, device, &options, resize, with_board, &app.fonts).map(|(id, _, report)| {
            app.selection = vec![id];
            report.warnings
        }),
    };
    match result {
        Ok(warnings) => {
            app.toast(tr("toast-device-done"), ToastKind::Good);
            if let Some(d) = app.library.devices.as_mut() {
                d.warnings = warnings;
            }
            if !matches!(act, Do::Fit(_)) {
                app.zoom_fit();
            }
        }
        Err(e) => {
            app.doc = before;
            app.fail(e);
        }
    }
}

/// The library windows.
pub fn dialogs(app: &mut App, ui: &mut Ui) {
    device_dialog(app, ui);
    if app.library.fastener.is_none() {
        return;
    }
    let ctx = ui.ctx().clone();
    let frame = app.skin.window();
    let skin = app.skin.clone();
    let mut open = true;
    let mut add = false;
    let at = app.dialog_pos();
    egui::Window::new(format!("{}  {}", icon::NUT, tr("fastener-title"))).default_pos(at).frame(frame).collapsible(false).resizable(false).open(&mut open).show(&ctx, |ui| {
        let Some(spec) = app.library.fastener.as_mut() else { return };
        fastener_fields(ui, spec);
        let i = gp_kernel::fasteners::info(spec.size);
        ui.add_space(4.0);
        ui.label(RichText::new(trf("fastener-facts", &[&i.pitch, &i.tap_drill, &i.clearance_normal])).weak().small());
        ui.label(RichText::new(tr("fastener-place-hint")).weak().small());
        ui.add_space(10.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if crate::ui::primary_button(ui, &skin, &tr("fastener-add")).clicked() {
                add = true;
            }
            crate::ui::help_button(ui, "bolts-nuts-and-threads");
        });
    });
    if add {
        add_fastener(app);
    } else if !open {
        app.library.fastener = None;
    }
}

/// Add the fastener from the dialog. With one part selected a bolt lands on
/// the middle of its top face, ready for its hole to be cut.
fn add_fastener(app: &mut App) {
    let Some(spec) = app.library.fastener.take() else { return };
    if let Err(e) = spec.build() {
        app.fail(e);
        app.library.fastener = Some(spec);
        return;
    }
    let length = match spec.kind {
        FastenerKind::Bolt { length, .. } => length,
        _ => 0.0,
    };
    let on_part = match app.selection.as_slice() {
        [one] => app.scene.bounds(&app.doc, Some(&[*one])),
        _ => None,
    };
    let at = match on_part {
        Some((lo, hi)) => [(lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, hi.z],
        // Standing on the plate, tip down.
        None => [0.0, 0.0, length],
    };
    let id = app.doc.add(Shape::Fastener(spec), Fill::Solid, Transform::at(at));
    app.selection = vec![id];
    if on_part.is_some() {
        app.toast(tr("toast-bolt-placed"), ToastKind::Info);
    } else {
        app.zoom_fit();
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

/// Properties of the selected part that come from the libraries: the hole
/// buttons of a bolt, the material and the strength estimate.
pub fn part_section(app: &mut App, ui: &mut Ui, id: Id) {
    let skin = app.skin.clone();
    if is_bolt(app, id) {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("{}  {}", icon::NUT, tr("bolt-cut-thread"))).on_hover_text(tr("bolt-cut-thread-hint")).clicked() {
                cut_fastener_holes(app, true);
            }
            if ui.button(tr("bolt-cut-clearance")).on_hover_text(tr("bolt-cut-clearance-hint")).clicked() {
                cut_fastener_holes(app, false);
            }
        });
    }

    ui.add_space(8.0);
    ui.label(RichText::new(tr("props-material")).color(skin.accent).small().strong());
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
                changed |= ui.add(egui::DragValue::new(&mut s.force_n).speed(1.0).range(0.0..=1.0e6).suffix(" N")).changed();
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
            changed |= ui.add(egui::Slider::new(&mut s.settings.infill_percent, 0.0..=100.0).suffix(" %").max_decimals(0)).changed();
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
