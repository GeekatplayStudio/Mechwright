//! Command search (Ctrl+K) and the form that runs any command of the API
//! from the window: every field of the command's description becomes an
//! input, so mechanisms, checks and exports all get a dialog.

use std::collections::HashMap;
use std::sync::OnceLock;

use eframe::egui::{self, Align, Key, KeyboardShortcut, Layout, Modifiers, RichText, Ui};
use egui_phosphor::regular as icon;
use serde_json::{Map, Value, json};

use gp_kernel::export::{FORMATS, Format};
use gp_kernel::mesh::BoolOp;
use gp_kernel::scene::JointKind;

use gp_kernel::shape::Shape;

use crate::app::{App, Flag, Pending, TOOLS, ToastKind, ViewLayout};
use crate::camera::ViewKind;
use crate::dock::{MODULES, Place};
use crate::i18n::{LANGUAGES, tr, tr_in, trf};

/// Commands of the API that only make sense for a program driving the app.
const HIDDEN: [&str; 14] = [
    "new_project", "open_project", "save_project", "undo", "redo", "checkpoint", "restore_checkpoint", "batch", "run_script", "save_script", "show_in_window", "send_to_meshwright", "snapshot", "list_fonts",
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Number,
    Integer,
    Text,
    Flag,
    Vec3,
    Ids,
    Json,
    File,
    Folder,
    /// One of a fixed set of values, listed in the input's `options`.
    Choice,
}

struct Input {
    name: String,
    about: String,
    kind: Kind,
    required: bool,
    text: String,
    /// For yes/no inputs: 0 leaves it out, 1 yes, 2 no.
    choice: u8,
    /// For an input with a fixed set of values: the values.
    options: Vec<String>,
}

pub struct Form {
    tool: &'static str,
    about: &'static str,
    reads: bool,
    inputs: Vec<Input>,
    result: String,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    query: String,
    cursor: usize,
    focus: bool,
    pub form: Option<Form>,
}

const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
const NONE: Modifiers = Modifiers::NONE;

/// How many commands the search remembers.
const RECENT: usize = 8;

type Shortcut = Option<(Modifiers, Key)>;
type Run = Box<dyn Fn(&mut App, &egui::Context)>;

/// A command of the window itself, by the locale key of its menu item.
struct Action {
    menu: &'static str,
    key: &'static str,
    shortcut: Shortcut,
    /// For a setting that is on or off: whether it is on.
    on: Option<fn(&App) -> bool>,
    run: fn(&mut App, &egui::Context),
}

const fn act(menu: &'static str, key: &'static str, shortcut: Shortcut, run: fn(&mut App, &egui::Context)) -> Action {
    Action { menu, key, shortcut, on: None, run }
}

const fn toggle_of(menu: &'static str, key: &'static str, on: fn(&App) -> bool, run: fn(&mut App, &egui::Context)) -> Action {
    Action { menu, key, shortcut: None, on: Some(on), run }
}

/// The menu items that are always there. Those that depend on what is
/// found on this computer or chosen in the settings are made in `entries`.
const ACTIONS: &[Action] = &[
    act("menu-file", "file-new", Some((CMD, Key::N)), |a, c| a.guarded(Pending::New, c)),
    act("menu-file", "file-open", Some((CMD, Key::O)), |a, c| a.guarded(Pending::Open, c)),
    act("menu-file", "file-recent-clear", None, |a, _| a.settings.recent.clear()),
    act("menu-file", "file-import-mesh", None, |a, _| a.import_mesh()),
    act("menu-file", "file-close-tab", Some((CMD, Key::W)), |a, c| a.guarded(Pending::CloseTab(a.active_tab), c)),
    act("menu-file", "file-save", Some((CMD, Key::S)), |a, _| {
        a.save(false);
    }),
    act("menu-file", "file-save-as", Some((CMD_SHIFT, Key::S)), |a, _| {
        a.save(true);
    }),
    toggle_of("menu-file", "file-autosave", |a| a.settings.autosave, |a, _| a.settings.autosave ^= true),
    act("menu-file", "file-export-3mf", Some((CMD, Key::E)), |a, _| a.export(Format::ThreeMf)),
    act("menu-file", "file-export-stl", None, |a, _| a.export(Format::Stl)),
    act("menu-file", "file-export-bambu", None, |a, _| a.export_bambu()),
    act("menu-file", "file-export-colours", None, |a, _| a.export_by_colour()),
    act("menu-file", "file-record-turntable", None, |a, _| a.record_turntable("gif")),
    act("menu-file", "file-record-video", None, |a, _| a.record_turntable("mp4")),
    act("menu-file", "file-drawing", None, |a, _| a.drawing_sheet()),
    act("menu-file", "file-send-meshwright", Some((CMD_SHIFT, Key::E)), |a, _| a.send_to_meshwright()),
    act("menu-file", "file-send-blender", None, |a, _| a.send_to_blender()),
    act("menu-file", "file-run-script", None, |a, _| a.run_script()),
    act("menu-file", "file-quit", Some((CMD, Key::Q)), |a, c| a.guarded(Pending::Quit, c)),
    act("menu-edit", "edit-undo", Some((CMD, Key::Z)), |a, _| a.undo()),
    act("menu-edit", "edit-redo", Some((CMD, Key::Y)), |a, _| a.redo()),
    act("menu-edit", "edit-copy", Some((CMD, Key::C)), |a, _| a.copy_selection()),
    act("menu-edit", "edit-cut", Some((CMD, Key::X)), |a, _| a.cut_selection()),
    act("menu-edit", "edit-paste", Some((CMD, Key::V)), |a, _| a.paste()),
    act("menu-edit", "edit-hide", Some((NONE, Key::H)), |a, _| a.hide_selection()),
    act("menu-edit", "edit-show-all", Some((Modifiers::SHIFT, Key::H)), |a, _| a.show_all()),
    act("menu-edit", "edit-isolate", Some((Modifiers::ALT, Key::H)), |a, _| a.isolate_selection()),
    act("menu-edit", "edit-lock", Some((CMD, Key::L)), |a, _| a.lock_selection()),
    act("menu-edit", "edit-unlock-all", Some((CMD_SHIFT, Key::L)), |a, _| a.set_flag(Flag::Locked, None, false)),
    act("menu-edit", "edit-see-through", None, |a, _| a.see_through_selection()),
    act("menu-edit", "parts-all-hide", None, |a, _| a.set_flag(Flag::Hidden, None, true)),
    act("menu-edit", "parts-all-lock", None, |a, _| a.set_flag(Flag::Locked, None, true)),
    act("menu-edit", "parts-all-see-through", None, |a, _| a.set_flag(Flag::SeeThrough, None, true)),
    act("menu-edit", "parts-all-solid", None, |a, _| a.set_flag(Flag::SeeThrough, None, false)),
    act("menu-edit", "edit-duplicate", Some((CMD, Key::D)), |a, _| a.duplicate_selection()),
    act("menu-edit", "edit-delete", Some((NONE, Key::Delete)), |a, _| a.delete_selection()),
    act("menu-edit", "edit-select-all", Some((CMD, Key::A)), |a, _| a.select_all()),
    act("menu-view", "view-fit", Some((NONE, Key::F)), |a, _| a.zoom_fit()),
    toggle_of("menu-view", "view-grid", |a| a.settings.show_grid, |a, _| a.settings.show_grid ^= true),
    toggle_of("menu-view", "view-edges", |a| a.settings.show_edges, |a, _| a.settings.show_edges ^= true),
    toggle_of("menu-view", "view-snap", |a| a.settings.snap, |a, _| a.settings.snap ^= true),
    toggle_of("menu-view", "view-handles", |a| a.settings.show_handles, |a, _| a.settings.show_handles ^= true),
    act("menu-add", "add-gear", Some((NONE, Key::G)), |a, _| crate::ui::open_gear_dialog(a)),
    act("dock-tools", "add-fastener", None, |a, _| crate::library::open_fastener_dialog(a)),
    act("dock-tools", "add-device", None, |a, _| crate::library::open_device_dialog(a)),
    act("menu-tools", "bool-union", Some((CMD, Key::U)), |a, _| a.combine(BoolOp::Add)),
    act("menu-tools", "bool-subtract", Some((CMD_SHIFT, Key::X)), |a, _| a.combine(BoolOp::Subtract)),
    act("menu-tools", "bool-intersect", Some((CMD, Key::I)), |a, _| a.combine(BoolOp::Intersect)),
    act("menu-tools", "bool-separate", Some((CMD_SHIFT, Key::U)), |a, _| a.separate()),
    act("menu-tools", "joint-add-hinge", None, |a, _| a.add_joint(JointKind::Hinge)),
    act("menu-tools", "joint-add-slider", None, |a, _| a.add_joint(JointKind::Slider)),
    toggle_of("menu-tools", "clash-check", |a| a.check_clashes, |a, _| a.check_clashes ^= true),
    act("menu-tools", "tool-drop", None, |a, _| a.drop_to_plate()),
    act("menu-tools", "tool-split", None, |a, _| a.split_parts()),
    act("menu-tools", "tool-check-print", None, |a, _| a.check_print()),
    act("menu-tools", "tool-check-clearance", None, |a, _| a.check_clearance()),
    act("menu-tools", "tool-check-walls", None, |a, _| a.check_walls()),
    act("menu-tools", "tool-parts-list", None, |a, _| a.parts_list()),
    act("menu-tools", "tool-clear-marks", None, |a, _| a.marks.clear()),
    act("menu-plugins", "plugins-install", None, |a, _| a.install_plugin()),
    act("menu-plugins", "plugins-open-folder", None, |a, _| a.open_plugins_folder()),
    act("menu-plugins", "plugins-reload", None, |a, _| a.reload_plugins()),
    toggle_of("menu-window", "window-side-panel", |a| a.settings.show_right_panel, |a, _| a.settings.show_right_panel ^= true),
    act("menu-window", "dock-reset", None, |a, _| crate::dock::usual_arrangement(a)),
    toggle_of("menu-window", "window-accept-files", |a| a.settings.accept_files, |a, _| a.settings.accept_files ^= true),
    act("menu-help", "help-commands", Some((CMD, Key::K)), |a, _| toggle(a)),
    act("menu-help", "help-manual", None, |a, _| crate::manual::open(a, "")),
    act("menu-help", "help-tour", None, |a, _| a.show_tour = true),
    act("menu-help", "help-shortcuts", Some((NONE, Key::F1)), |a, _| a.show_shortcuts = true),
    act("menu-help", "help-about", None, |a, _| a.show_about = true),
];

/// The mechanisms of the Add menu: name, command, and the usual sizes its
/// form opens with.
pub fn mechanisms() -> [(&'static str, &'static str, Value); 11] {
    [
        ("add-planetary", "add_planetary_gears", json!({"module": 1.5, "sun_teeth": 12, "planet_teeth": 18})),
        ("add-cam", "add_cam", json!({"base_radius": 12, "lift": 5})),
        ("add-ratchet", "add_ratchet", json!({"teeth": 16, "diameter": 40})),
        ("add-geneva", "add_geneva", json!({"slots": 6, "crank_radius": 15})),
        ("add-pin-hinge", "add_pin_hinge", json!({"length": 40})),
        ("add-dovetail", "add_dovetail", json!({"length": 30})),
        ("add-boss", "add_boss", json!({"size": "M3"})),
        ("add-escapement", "add_escapement", json!({"diameter": 40, "teeth": 30})),
        ("add-four-bar", "add_four_bar", json!({"crank": 20, "coupler": 60, "rocker": 45, "ground": 65})),
        ("add-crank-slider", "add_crank_slider", json!({"crank": 12, "rod": 50})),
        ("add-cam-follower", "add_cam_follower", json!({"direction": [1, 0, 0]})),
    ]
}

/// Why the menu item with this locale key cannot be used now, as a short
/// sentence. None when it can.
pub fn why_not(app: &App, key: &str) -> Option<String> {
    let chosen = app.selection.len();
    let (blocked, reason) = match key {
        "edit-undo" => (!app.can_undo(), "why-nothing-to-undo"),
        "edit-redo" => (!app.can_redo(), "why-nothing-to-redo"),
        "edit-paste" => (app.clipboard.is_empty(), "why-nothing-copied"),
        "edit-copy" | "edit-cut" | "edit-hide" | "edit-isolate" | "edit-duplicate" | "edit-delete" | "edit-lock" | "edit-see-through" | "tool-drop" => (chosen == 0, "why-select-any"),
        // Only what was combined can be taken apart.
        "bool-separate" => (!app.doc.parts.iter().any(|p| app.selection.contains(&p.id) && matches!(p.shape, Shape::Group { .. })), "why-not-combined"),
        "bool-union" | "bool-subtract" | "bool-intersect" => (chosen < 2, "why-select-two"),
        "joint-add-hinge" | "joint-add-slider" => (chosen != 1, "why-select-one"),
        "file-record-turntable" | "file-record-video" | "file-drawing" | "tool-split" | "tool-check-print" | "tool-check-clearance" | "tool-check-walls" | "tool-parts-list" => (app.doc.parts.is_empty(), "why-no-parts"),
        "parts-all-hide" | "parts-all-lock" | "parts-all-see-through" => (app.doc.parts.is_empty(), "why-no-parts"),
        "edit-unlock-all" => (!app.doc.parts.iter().any(|p| p.locked), "why-none-locked"),
        "parts-all-solid" => (!app.doc.parts.iter().any(|p| p.see_through), "why-none-see-through"),
        "tool-clear-marks" => (app.marks.is_empty(), "why-no-marks"),
        "file-recent-clear" => (app.settings.recent.is_empty(), "why-no-recent"),
        "file-open-in-slicer" => (app.slicers.is_empty(), "file-slicer-none"),
        _ => (false, ""),
    };
    blocked.then(|| tr(reason))
}

/// One thing the search can find and run.
struct Entry {
    /// What it is remembered by in the list of recent commands.
    id: String,
    name: String,
    /// The menu it is in. Empty for a command that is only here.
    place: String,
    about: String,
    /// Its name in this language and in English, as compared with the query.
    names: [String; 2],
    /// Everything it is found by, as compared with the query.
    words: String,
    shortcut: Shortcut,
    on: Option<bool>,
    why: Option<String>,
    run: Run,
}

impl Entry {
    /// `name` gives the name in the language with the given code.
    fn new(lang: &str, menu: &str, id: impl Into<String>, name: impl Fn(&str) -> String, run: impl Fn(&mut App, &egui::Context) + 'static) -> Entry {
        let place = if menu.is_empty() { String::new() } else { tr_in(lang, menu) };
        let names = [fold(&name(lang)), fold(&name("en"))];
        let words = format!("{} {} {}", names[0], names[1], fold(&place));
        Entry { id: id.into(), name: name(lang), place, about: String::new(), names, words, shortcut: None, on: None, why: None, run: Box::new(run) }
    }

    fn also(mut self, words: &str) -> Entry {
        self.words.push(' ');
        self.words.push_str(&fold(words));
        self
    }

    fn about(mut self, text: &str) -> Entry {
        self.about = text.to_owned();
        self.also(text)
    }

    fn shortcut(mut self, shortcut: Shortcut) -> Entry {
        self.shortcut = shortcut;
        self
    }

    fn on(mut self, on: Option<bool>) -> Entry {
        self.on = on;
        self
    }

    fn why(mut self, why: Option<String>) -> Entry {
        self.why = why;
        self
    }
}

/// Text as the search compares it: small letters, and ё counts as е.
fn fold(text: &str) -> String {
    text.to_lowercase().replace('ё', "е")
}

/// Everything the search can find, named in the given language.
fn entries(app: &App, lang: &str) -> Vec<Entry> {
    // One of several: marked only when it is the one in use.
    let lit = |yes: bool| yes.then_some(true);
    // "Theme: Dark", "Export as: OBJ…": an item with the submenu it is in.
    let under = |menu: &str, item: String| {
        let menu = menu.to_owned();
        move |l: &str| format!("{}: {item}", tr_in(l, &menu))
    };
    let both = |menu: &'static str, key: &'static str| move |l: &str| format!("{}: {}", tr_in(l, menu), tr_in(l, key));
    let mut list = Vec::new();

    for t in TOOLS {
        let menu = match t.group {
            0 if t.key == "tool-measure" => "menu-tools",
            0 => "dock-tools",
            _ => "menu-add",
        };
        list.push(Entry::new(lang, menu, t.key, |l| tr_in(l, t.key), |a, _| a.set_tool(t.tool)).shortcut(t.shortcut.map(|k| (NONE, k))).on(lit(app.tool == t.tool)));
    }
    for c in ACTIONS {
        list.push(Entry::new(lang, c.menu, c.key, |l| tr_in(l, c.key), c.run).shortcut(c.shortcut).on(c.on.map(|on| on(app))).why(why_not(app, c.key)));
    }

    // File: recent projects, slicers, and the formats three ways.
    for path in &app.settings.recent {
        let file = std::path::PathBuf::from(path);
        let name = file.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
        let why = (!file.exists()).then(|| tr("why-file-missing"));
        list.push(Entry::new(lang, "menu-file", format!("file-recent:{path}"), under("file-recent", name), move |a, _| a.load(&file)).about(path).why(why));
    }
    if app.slicers.is_empty() {
        list.push(Entry::new(lang, "menu-file", "file-open-in-slicer", |l| tr_in(l, "file-open-in-slicer"), |_, _| {}).why(why_not(app, "file-open-in-slicer")));
    }
    for (index, slicer) in app.slicers.iter().enumerate() {
        list.push(Entry::new(lang, "menu-file", format!("file-open-in-slicer:{}", slicer.name), under("file-open-in-slicer", slicer.name.to_owned()), move |a, _| a.open_in_slicer(index)).about(&tr_in(lang, "file-slicer-hint")));
    }
    for (n, (format, ext, _)) in FORMATS.iter().enumerate() {
        let upper = ext.to_uppercase();
        if n >= 2 {
            list.push(Entry::new(lang, "menu-file", format!("file-export-as:{ext}"), under("file-export-other", format!("{upper}…")), |a, _| a.export(*format)).about(&tr_in(lang, &format!("format-{ext}"))));
        }
        list.push(Entry::new(lang, "menu-file", format!("file-export-each:{ext}"), under("file-export-each", upper.clone()), |a, _| a.export_each(*format)).about(&tr_in(lang, "file-export-each-hint")));
        list.push(Entry::new(lang, "menu-file", format!("file-export-pack:{ext}"), under("file-export-pack", upper), |a, _| a.export_pack(*format)).about(&tr_in(lang, "file-export-pack-hint")));
    }

    // View: the menu item is named after what it changes to.
    let other = if app.settings.four_views { "view-single" } else { "view-four" };
    list.push(Entry::new(lang, "menu-view", "view-four", |l| tr_in(l, other), |a, _| a.settings.four_views ^= true).shortcut(Some((NONE, Key::Space))));
    for kind in ViewKind::ALL {
        let on = lit(app.views[app.active_view].kind == kind);
        list.push(Entry::new(lang, "menu-view", kind.key(), |l| tr_in(l, kind.key()), move |a, _| a.views[a.active_view].kind = kind).on(on));
    }
    for step in crate::ui::GRID_STEPS {
        let on = lit(app.settings.snap && app.settings.grid_step == step);
        list.push(Entry::new(lang, "menu-view", format!("grid-step:{step}"), under("grid-menu", format!("{step} mm")), move |a, _| a.set_grid(step)).on(on));
    }
    list.push(Entry::new(lang, "menu-view", "view-layout-one", both("view-layout", "view-layout-one"), |a, _| a.settings.four_views = false).on(lit(!app.settings.four_views)));
    for layout in ViewLayout::ALL {
        let on = lit(app.settings.four_views && app.settings.view_layout == layout);
        let run = move |a: &mut App, _: &egui::Context| {
            a.settings.view_layout = layout;
            a.settings.four_views = true;
        };
        list.push(Entry::new(lang, "menu-view", layout.key(), both("view-layout", layout.key()), run).on(on));
    }

    // Plugins, each command with the name of its plugin.
    for (p, plugin) in app.plugins.iter().enumerate() {
        for (c, command) in plugin.commands.iter().enumerate() {
            let name = format!("{}: {}", plugin.name, command.title);
            // Scripts run at once; only one program can work at a time.
            let why = (command.script.is_none() && app.plugin_running.is_some()).then(|| tr("plugins-busy"));
            list.push(Entry::new(lang, "menu-plugins", format!("plugin:{name}"), |_| name.clone(), move |a, _| a.run_plugin(p, c)).about(&command.description).why(why));
        }
    }

    // Window: where each piece is, workspaces, themes and languages.
    for module in MODULES {
        let slot = app.settings.dock.slot(module);
        let mut piece = |key: &'static str, on: Option<bool>, run: Run| {
            list.push(Entry::new(lang, "menu-window", format!("{}:{key}", module.key()), both(module.key(), key), run).on(on));
        };
        for place in Place::SHOWN {
            piece(place.key(), lit(slot.place == place), Box::new(move |a, _| a.settings.dock.put(module, place)));
        }
        if slot.place == Place::Hidden {
            piece("dock-show", None, Box::new(move |a, _| a.settings.dock.send_home(module)));
        } else {
            piece("dock-hide", None, Box::new(move |a, _| a.settings.dock.put(module, Place::Hidden)));
        }
        if slot.place.docked() {
            piece(if slot.collapsed { "dock-unfold" } else { "dock-fold" }, None, Box::new(move |a, _| a.settings.dock.toggle_fold(module)));
        }
    }
    for (index, w) in app.settings.workspaces.iter().enumerate() {
        list.push(Entry::new(lang, "menu-window", format!("workspace:{}", w.name), under("workspace", w.name.clone()), move |a, _| a.set_workspace(index)).on(lit(app.settings.workspace == index)));
    }
    for theme in &app.themes {
        let id = theme.id.clone();
        list.push(Entry::new(lang, "menu-window", format!("window-theme:{id}"), under("window-theme", theme.name.clone()), move |a, c| a.set_theme(c, &id)).on(lit(app.settings.theme == theme.id)));
    }
    for (code, name, _) in LANGUAGES {
        list.push(Entry::new(lang, "menu-window", format!("window-language:{code}"), under("window-language", name.to_owned()), move |a, _| a.set_language(code)).on(lit(app.settings.language == code)));
    }

    // The commands of the API, each with its form. A mechanism has one
    // entry, which opens the form with the usual sizes as the menu does.
    let mechanisms = mechanisms();
    for spec in gp_kernel::api::tools() {
        if HIDDEN.contains(&spec.name) {
            continue;
        }
        let tool = spec.name;
        let (name, about) = named(lang, tool, spec.description);
        let entry = match mechanisms.iter().find(|m| m.1 == tool) {
            Some((key, _, sizes)) => {
                let sizes = sizes.clone();
                Entry::new(lang, "menu-add", *key, |l| format!("{}…", tr_in(l, key)), move |a, _| open_form(a, tool, &sizes)).also(&name)
            }
            None => Entry::new(lang, "", format!("form:{tool}"), |l| format!("{}…", named(l, tool, "").0), move |a, _| open_form(a, tool, &json!({}))),
        };
        list.push(entry.about(about).also(&label(tool)).also(spec.description));
    }
    list
}

/// How well a name answers the query; less is better.
fn rank(name: &str, query: &str) -> u8 {
    let name = name.trim_end_matches('…');
    if name == query.trim_end_matches('…') {
        0
    } else if name.starts_with(query) {
        1
    } else if name.split(|c: char| !c.is_alphanumeric()).any(|w| w == query) {
        2
    } else if name.contains(query) {
        3
    } else if query.split_whitespace().all(|w| name.contains(w)) {
        4
    } else {
        5
    }
}

/// The entries that have every word of the query, best match first.
fn find(list: &[Entry], query: &str) -> Vec<usize> {
    let query = fold(query.trim());
    let mut found: Vec<usize> = (0..list.len()).filter(|i| query.split_whitespace().all(|w| list[*i].words.contains(w))).collect();
    found.sort_by_key(|i| list[*i].names.iter().map(|n| rank(n, &query)).min());
    found
}

/// What an empty search shows: the commands used lately, then the drawing
/// tools and the libraries. Also how many of them are recent.
fn suggestions(app: &App, list: &[Entry]) -> (Vec<usize>, usize) {
    let at = |id: &str| list.iter().position(|e| e.id == id);
    let mut rows: Vec<usize> = app.settings.recent_commands.iter().filter_map(|id| at(id)).collect();
    let recent = rows.len();
    let drawing = TOOLS.iter().filter(|t| t.group > 0).map(|t| t.key);
    for row in drawing.chain(["add-gear", "add-fastener", "add-device"]).filter_map(at) {
        if !rows.contains(&row) {
            rows.push(row);
        }
    }
    (rows, recent)
}

/// Run what was chosen and remember it. Does nothing if it cannot run now.
fn choose(app: &mut App, ctx: &egui::Context, entry: &Entry) -> bool {
    if entry.why.is_some() {
        return false;
    }
    app.command.open = false;
    // Opening the search from the search is not worth remembering.
    if entry.id != "help-commands" {
        let recent = &mut app.settings.recent_commands;
        recent.retain(|id| *id != entry.id);
        recent.insert(0, entry.id.clone());
        recent.truncate(RECENT);
    }
    (entry.run)(app, ctx);
    true
}

/// `add_planetary_gears` → "Add planetary gears".
fn label(name: &str) -> String {
    let mut s = name.replace('_', " ");
    if let Some(first) = s.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    s
}

/// Names and short descriptions of the commands in Russian.
fn russian() -> &'static HashMap<&'static str, (&'static str, &'static str)> {
    static NAMES: OnceLock<HashMap<&'static str, (&'static str, &'static str)>> = OnceLock::new();
    NAMES.get_or_init(|| {
        crate::i18n::parse(include_str!("../locales/commands.ru.txt")).into_iter().filter_map(|(tool, text)| {
            let (name, about) = text.split_once('|')?;
            Some((tool, (name.trim(), about.trim())))
        }).collect()
    })
}

/// A command's name and what it does, in the given language.
fn named(lang: &str, tool: &str, about: &'static str) -> (String, &'static str) {
    match russian().get(tool) {
        Some((name, text)) if lang == "ru" => ((*name).to_string(), text),
        _ => (label(tool), about),
    }
}

fn title(tool: &str) -> String {
    named(crate::i18n::language(), tool, "").0
}

fn kind_of(name: &str, prop: &Value) -> Kind {
    let about = prop["description"].as_str().unwrap_or("");
    match prop["type"].as_str().unwrap_or("") {
        _ if prop["enum"].is_array() => Kind::Choice,
        "number" => Kind::Number,
        "integer" => Kind::Integer,
        "boolean" => Kind::Flag,
        "string" if name == "folder" => Kind::Folder,
        "string" if name == "path" || about.starts_with("Absolute path") => Kind::File,
        "string" => Kind::Text,
        "array" if prop["items"]["type"] == "integer" => Kind::Ids,
        "array" if prop["items"]["type"] == "number" && prop["maxItems"] == 3 => Kind::Vec3,
        _ => Kind::Json,
    }
}

fn as_text(kind: Kind, v: &Value) -> String {
    match (kind, v) {
        (Kind::Vec3 | Kind::Ids, Value::Array(items)) => items.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "),
        (_, Value::String(s)) => s.clone(),
        (_, v) => v.to_string(),
    }
}

/// Open the form for one command, with some inputs already filled in.
pub fn open_form(app: &mut App, tool: &str, defaults: &Value) {
    let Some(spec) = gp_kernel::api::tools().into_iter().find(|t| t.name == tool) else { return };
    let required: Vec<&str> = spec.input_schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut inputs: Vec<Input> = spec.input_schema["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, prop)| {
            let kind = kind_of(name, prop);
            let given = defaults.get(name);
            let mut input = Input {
                name: name.clone(),
                about: prop["description"].as_str().unwrap_or("").to_string(),
                kind,
                required: required.contains(&name.as_str()),
                text: given.map(|v| as_text(kind, v)).unwrap_or_default(),
                choice: match given {
                    Some(Value::Bool(true)) => 1,
                    Some(Value::Bool(false)) => 2,
                    _ => 0,
                },
                options: prop["enum"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
            };
            // What is selected is what the command most likely means.
            if input.text.is_empty() && !app.selection.is_empty() {
                if kind == Kind::Ids && (input.required || name == "ids") {
                    input.text = app.selection.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
                } else if kind == Kind::Integer && input.required && ["part", "body", "id"].contains(&name.as_str()) {
                    input.text = app.selection[0].to_string();
                }
            }
            input
        })
        .collect();
    inputs.sort_by_key(|i| !i.required);
    app.command.form = Some(Form { tool: spec.name, about: named(crate::i18n::language(), spec.name, spec.description).1, reads: spec.read_only, inputs, result: String::new() });
    app.command.open = false;
}

fn numbers(text: &str) -> Option<Vec<f64>> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).filter(|s| !s.is_empty()).map(|s| s.parse().ok()).collect()
}

/// The inputs as the command's arguments, or the name of the input that
/// cannot be read.
fn arguments(form: &Form) -> Result<Value, String> {
    let mut args = Map::new();
    for input in &form.inputs {
        let text = input.text.trim();
        let value = match input.kind {
            Kind::Flag => match input.choice {
                1 => Some(json!(true)),
                2 => Some(json!(false)),
                _ => None,
            },
            _ if text.is_empty() => None,
            Kind::Number => Some(json!(text.replace(',', ".").parse::<f64>().map_err(|_| input.name.clone())?)),
            Kind::Integer => Some(json!(text.parse::<i64>().map_err(|_| input.name.clone())?)),
            Kind::Vec3 => Some(json!(numbers(text).filter(|n| n.len() == 3).ok_or_else(|| input.name.clone())?)),
            Kind::Ids => Some(json!(numbers(text).filter(|n| n.iter().all(|v| *v >= 0.0 && v.fract() == 0.0)).ok_or_else(|| input.name.clone())?.iter().map(|n| *n as u64).collect::<Vec<_>>())),
            Kind::Json => Some(serde_json::from_str(text).map_err(|_| input.name.clone())?),
            Kind::Text | Kind::File | Kind::Folder | Kind::Choice => Some(json!(text)),
        };
        match value {
            Some(v) => {
                args.insert(input.name.clone(), v);
            }
            None if input.required => return Err(input.name.clone()),
            None => {}
        }
    }
    Ok(Value::Object(args))
}

fn browse(tool: &str, input: &Input) -> Option<String> {
    let dialog = rfd::FileDialog::new();
    let picked = if input.kind == Kind::Folder {
        dialog.pick_folder()
    } else if tool.starts_with("import") {
        dialog.pick_file()
    } else {
        // The description names the kind of file: "ending in .gif".
        let ext: Vec<String> = input.about.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.')).filter(|w| w.starts_with('.') && w.len() > 2).map(|w| w.trim_matches('.').to_string()).collect();
        match ext.first() {
            Some(first) => dialog.add_filter(first.to_uppercase(), &ext).set_file_name(format!("{}.{first}", tr("untitled"))).save_file(),
            None => dialog.save_file(),
        }
    };
    picked.map(|p| p.display().to_string())
}

/// One row of the search: the name, where it is or why it cannot be used,
/// and its key.
fn row(ui: &mut Ui, entry: &Entry, chosen: bool) -> egui::Response {
    let mark = match entry.on {
        Some(true) => format!("{}  ", icon::CHECK),
        Some(false) => format!("{}  ", icon::SQUARE),
        None => String::new(),
    };
    let note = entry.why.as_ref().unwrap_or(&entry.place);
    let mut button = egui::Button::selectable(chosen, (format!("{mark}{}", entry.name), RichText::new(note).weak().small())).truncate();
    if let Some((mods, key)) = entry.shortcut {
        button = button.shortcut_text(ui.ctx().format_shortcut(&KeyboardShortcut::new(mods, key)));
    }
    let row = ui.add_enabled(entry.why.is_none(), button);
    match &entry.why {
        Some(why) => row.on_disabled_hover_text(why),
        None if entry.about.is_empty() => row,
        None => row.on_hover_text(&entry.about),
    }
}

/// The search box and what it found.
fn search(app: &mut App, ctx: &egui::Context, frame: egui::Frame) {
    let list = entries(app, crate::i18n::language());
    let mut run = None;
    let mut close = false;
    egui::Window::new("command-search").title_bar(false).frame(frame).resizable(false).collapsible(false).anchor(egui::Align2::CENTER_TOP, [0.0, 90.0]).show(ctx, |ui| {
        ui.set_width(560.0);
        let field = ui.add(egui::TextEdit::singleline(&mut app.command.query).hint_text(tr("cmd-hint")).desired_width(f32::INFINITY));
        // The keyboard stays in the search while it is open.
        field.request_focus();
        app.command.focus = false;
        if field.changed() {
            app.command.cursor = 0;
        }
        let empty = app.command.query.trim().is_empty();
        let (rows, recent) = if empty { suggestions(app, &list) } else { (find(&list, &app.command.query), 0) };
        let (up, down, enter, esc) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if !rows.is_empty() {
            let last = rows.len() - 1;
            if down {
                app.command.cursor = (app.command.cursor + 1).min(last);
            }
            if up {
                app.command.cursor = app.command.cursor.saturating_sub(1);
            }
            app.command.cursor = app.command.cursor.min(last);
        }
        close = esc;
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                if rows.is_empty() {
                    ui.label(RichText::new(tr("cmd-none")).weak());
                }
                for (i, index) in rows.iter().enumerate() {
                    if empty && i == recent {
                        ui.label(RichText::new(tr("cmd-start")).weak().small());
                    } else if empty && i == 0 {
                        ui.label(RichText::new(tr("cmd-recent")).weak().small());
                    }
                    let chosen = i == app.command.cursor;
                    let row = row(ui, &list[*index], chosen);
                    if chosen && (up || down) {
                        row.scroll_to_me(None);
                    }
                    if row.clicked() || (chosen && enter) {
                        run = Some(*index);
                    }
                }
            });
        });
    });
    let ran = run.is_some_and(|index| choose(app, ctx, &list[index]));
    if close && !ran {
        app.command.open = false;
    }
}

/// The search box and the command form, drawn over everything else.
pub fn show(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let frame = app.skin.window();
    if app.command.open {
        search(app, &ctx, frame);
    }

    let Some(mut form) = app.command.form.take() else { return };
    let mut open = !ctx.input(|i| i.key_pressed(Key::Escape));
    let mut run = false;
    egui::Window::new(format!("{}  {}", icon::TERMINAL_WINDOW, title(form.tool))).id(egui::Id::unique("command-form")).frame(frame).collapsible(false).resizable(false).open(&mut open).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(&ctx, |ui| {
        ui.set_max_width(460.0);
        ui.label(RichText::new(form.about).weak());
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
            egui::Grid::new("command-inputs").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                for input in &mut form.inputs {
                    let name = label(&input.name);
                    let label = if input.required { RichText::new(format!("{name} *")).strong() } else { RichText::new(name) };
                    ui.label(label).on_hover_text(input.about.as_str());
                    ui.horizontal(|ui| match input.kind {
                        Kind::Flag => {
                            for (value, key) in [(0, "cmd-default"), (1, "cmd-yes"), (2, "cmd-no")] {
                                ui.selectable_value(&mut input.choice, value, tr(key));
                            }
                        }
                        Kind::Choice => {
                            let shown = if input.text.is_empty() { tr("cmd-default") } else { input.text.clone() };
                            egui::ComboBox::from_id_salt(("command-choice", input.name.as_str())).width(150.0).selected_text(shown).show_ui(ui, |ui| {
                                if !input.required {
                                    ui.selectable_value(&mut input.text, String::new(), tr("cmd-default"));
                                }
                                for option in input.options.iter().filter(|o| !o.is_empty()) {
                                    ui.selectable_value(&mut input.text, option.clone(), option.as_str());
                                }
                            }).response.on_hover_text(input.about.as_str());
                        }
                        Kind::File | Kind::Folder => {
                            ui.add(egui::TextEdit::singleline(&mut input.text).desired_width(200.0));
                            if ui.button(tr("cmd-browse")).clicked() {
                                if let Some(path) = browse(form.tool, input) {
                                    input.text = path;
                                }
                            }
                        }
                        kind => {
                            let hint = match kind {
                                Kind::Vec3 => "x, y, z",
                                Kind::Ids => "1, 2, 3",
                                Kind::Json if input.about.contains("[[") => "[[0, 0, 0], [10, 0, 0]]",
                                Kind::Json => "[\"a\", \"b\"]",
                                _ => "",
                            };
                            ui.add(egui::TextEdit::singleline(&mut input.text).hint_text(hint).desired_width(if matches!(kind, Kind::Number | Kind::Integer) { 90.0 } else { 240.0 })).on_hover_text(input.about.as_str());
                        }
                    });
                    ui.end_row();
                }
            });
        });
        if !form.result.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new(tr("cmd-result")).weak().small());
            egui::ScrollArea::vertical().id_salt("command-result").max_height(180.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut form.result.as_str()).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
            });
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr("cmd-required")).weak().small());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if crate::ui::primary_button(ui, &app.skin, &tr(if form.reads { "cmd-run" } else { "cmd-apply" })).clicked() {
                    run = true;
                }
            });
        });
    });
    if run {
        match arguments(&form) {
            Err(name) => app.toast(trf("cmd-bad-input", &[&label(&name)]), ToastKind::Bad),
            Ok(args) => {
                if let Some(done) = app.run_command(form.tool, args) {
                    form.result = serde_json::to_string_pretty(&done).unwrap_or_default();
                    if !form.reads {
                        // Done: a second Apply would do it twice.
                        app.toast(trf("cmd-done", &[&title(form.tool)]), ToastKind::Good);
                        open = false;
                    }
                }
            }
        }
    }
    if open {
        app.command.form = Some(form);
    }
}

/// Ctrl+K opens the search with the keyboard in it.
pub fn toggle(app: &mut App) {
    app.command.open = !app.command.open;
    app.command.focus = app.command.open;
    app.command.query.clear();
    app.command.cursor = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_window_command_has_a_name_and_every_tool_gets_inputs() {
        for c in ACTIONS {
            assert_ne!(tr(c.key), c.key, "no text for {}", c.key);
            assert_ne!(tr(c.menu), c.menu, "no text for {}", c.menu);
        }
        for spec in gp_kernel::api::tools() {
            for (name, prop) in spec.input_schema["properties"].as_object().unwrap() {
                // Every input has a kind the form can show.
                let _ = kind_of(name, prop);
            }
        }
        assert_eq!(label("add_planetary_gears"), "Add planetary gears");
        // Every command the search offers has a Russian name, and no name is left over.
        let offered: Vec<&str> = gp_kernel::api::tools().iter().map(|t| t.name).filter(|n| !HIDDEN.contains(n)).collect();
        let missing: Vec<&&str> = offered.iter().filter(|n| !russian().contains_key(**n)).collect();
        assert!(missing.is_empty(), "no Russian name for {missing:?}");
        let extra: Vec<&&str> = russian().keys().filter(|n| !offered.contains(*n)).collect();
        assert!(extra.is_empty(), "Russian names for unknown commands {extra:?}");
        // An input with a fixed set of values becomes a drop-down.
        let tools = gp_kernel::api::tools();
        let cam = tools.iter().find(|t| t.name == "add_cam").unwrap();
        assert!(kind_of("kind", &cam.input_schema["properties"]["kind"]) == Kind::Choice);
    }

    #[test]
    fn inputs_become_arguments() {
        let input = |name: &str, kind, required, text: &str, choice| Input { name: name.into(), about: String::new(), kind, required, text: text.into(), choice, options: Vec::new() };
        let mut form = Form {
            tool: "x",
            about: "",
            reads: true,
            inputs: vec![
                input("size", Kind::Number, true, "2,5", 0),
                input("teeth", Kind::Integer, false, "12", 0),
                input("position", Kind::Vec3, false, "1 2, 3", 0),
                input("ids", Kind::Ids, false, "4, 5", 0),
                input("grille", Kind::Flag, false, "", 2),
                input("points", Kind::Json, false, "[[0,0,0],[1,0,0]]", 0),
                input("name", Kind::Text, false, "", 0),
            ],
            result: String::new(),
        };
        assert_eq!(arguments(&form).unwrap(), json!({"size": 2.5, "teeth": 12, "position": [1.0, 2.0, 3.0], "ids": [4, 5], "grille": false, "points": [[0, 0, 0], [1, 0, 0]]}));
        form.inputs[0].text.clear();
        assert_eq!(arguments(&form), Err("size".to_string()));
        form.inputs[0].text = "5".into();
        form.inputs[2].text = "1, 2".into();
        assert_eq!(arguments(&form), Err("position".to_string()));
    }

    /// An app in a folder of its own, with one plugin, slicer and recent file.
    fn app(name: &str) -> (App, egui::Context) {
        let dir = std::env::temp_dir().join(format!("mechwright-command-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let settings = crate::app::Settings { language: "en".into(), autosave: false, recent: vec!["/nowhere/clock.gpb".into()], ..Default::default() };
        let mut app = App::build(&ctx, false, dir, settings);
        app.slicers = vec![crate::slicers::Slicer { name: "OrcaSlicer", exe: "orca".into(), project: false }];
        app.plugins = vec![crate::plugins::Plugin { name: "Honeycomb".into(), commands: vec![crate::plugins::Command { title: "Fill with cells".into(), ..Default::default() }], ..Default::default() }];
        (app, ctx)
    }

    fn cubes(app: &mut App, count: usize) {
        for i in 0..count {
            app.run_command("add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [i * 20, 0, 0]})).unwrap();
        }
        app.selection.clear();
    }

    /// The source of the menu bar.
    fn menu_source() -> &'static str {
        let source = include_str!("ui.rs");
        let from = source.find("pub fn menu_bar").expect("the menu bar is in ui.rs");
        &source[from..from + source[from..].find("\n}").unwrap()]
    }

    /// The locale keys written in a piece of source.
    fn keys_in(source: &str) -> Vec<&str> {
        let texts = crate::i18n::parse(LANGUAGES[0].2);
        source.split('"').filter(|s| texts.contains_key(s)).collect()
    }

    /// Text in the menus that is not a command: headings, the names of
    /// submenus, tooltips, and what an empty submenu says.
    const NOT_COMMANDS: [&str; 26] = [
        "parts-all", "grid-menu",
        "menu-file", "menu-edit", "menu-view", "menu-add", "menu-tools", "menu-plugins", "menu-window", "menu-help",
        "file-recent", "file-open-in-slicer", "file-export-other", "file-export-as", "file-export-each", "file-export-pack", "add-mechanisms", "window-theme", "window-language",
        "file-autosave-hint", "file-slicer-hint", "file-export-each-hint", "file-export-pack-hint", "view-handles-hint", "window-accept-files-hint",
        "file-recent-empty",
    ];
    const EMPTY_TEXTS: [&str; 2] = ["file-slicer-none", "plugins-none"];

    #[test]
    fn every_menu_item_and_tool_is_found_by_its_name() {
        let (mut app, _) = app("names");
        let mut keys: Vec<&str> = keys_in(menu_source()).into_iter().filter(|k| !NOT_COMMANDS.contains(k) && !EMPTY_TEXTS.contains(k) && !k.starts_with("why-")).collect();
        assert!(keys.len() > 50, "the menu bar was not read: {keys:?}");
        keys.extend(TOOLS.iter().map(|t| t.key));
        keys.extend(ViewKind::ALL.iter().map(|k| k.key()));
        keys.extend(mechanisms().iter().map(|m| m.0));
        keys.extend(["dock-reset", "add-fastener", "add-device"]);
        for lang in ["en", "ru"] {
            // The item that changes the number of views has a name for each state.
            let mut found: Vec<&str> = Vec::new();
            for four in [false, true] {
                app.settings.four_views = four;
                let list = entries(&app, lang);
                let has = |query: &str, name: &str| find(&list, query).iter().any(|i| list[*i].name.trim_end_matches('…') == name.trim_end_matches('…'));
                found.extend(keys.iter().filter(|k| {
                    let name = tr_in(lang, k);
                    has(&name, &name) && has(&tr_in("en", k), &name)
                }));
            }
            let missing: Vec<&&str> = keys.iter().filter(|k| !found.contains(k)).collect();
            assert!(missing.is_empty(), "not found in the search ({lang}): {missing:?}");
        }
    }

    #[test]
    fn what_submenus_list_is_found_too() {
        let (app, _) = app("lists");
        for lang in ["en", "ru"] {
            let list = entries(&app, lang);
            let ids = |query: &str| find(&list, query).into_iter().map(|i| list[i].id.as_str()).collect::<Vec<_>>();
            let has = |query: &str, id: String| assert!(ids(query).contains(&id.as_str()), "{query} does not find {id} ({lang})");
            for theme in &app.themes {
                has(&theme.name, format!("window-theme:{}", theme.id));
            }
            for (code, name, _) in LANGUAGES {
                has(name, format!("window-language:{code}"));
            }
            for (n, (_, ext, _)) in FORMATS.iter().enumerate() {
                has(&tr_in(lang, "file-export-each"), format!("file-export-each:{ext}"));
                has(&format!("{} {ext}", tr_in(lang, "file-export-pack")), format!("file-export-pack:{ext}"));
                if n >= 2 {
                    has(&format!("{}…", ext.to_uppercase()), format!("file-export-as:{ext}"));
                }
            }
            for module in MODULES {
                for place in Place::SHOWN {
                    has(&format!("{} {}", tr_in(lang, module.key()), tr_in("en", place.key())), format!("{}:{}", module.key(), place.key()));
                }
            }
            has("orcaslicer", "file-open-in-slicer:OrcaSlicer".into());
            has("clock", "file-recent:/nowhere/clock.gpb".into());
            has("fill with cells", "plugin:Honeycomb: Fill with cells".into());
            // The tool comes before the commands that only mention it.
            assert_eq!(ids("box")[0], "tool-box");
            assert_eq!(ids(&tr_in(lang, "tool-text"))[0], "tool-text");
            // No two entries share an id, or the recent ones could mix them up.
            let mut all: Vec<&str> = list.iter().map(|e| e.id.as_str()).collect();
            let count = all.len();
            all.sort_unstable();
            all.dedup();
            assert_eq!(all.len(), count);
        }
        // With no slicer the item is still there and says why.
        let mut app = app;
        app.slicers.clear();
        let list = entries(&app, "en");
        let row = find(&list, "open in slicer")[0];
        assert_eq!(list[row].why, Some(tr("file-slicer-none")));
    }

    #[test]
    fn the_search_shows_the_keys_the_menus_show() {
        let (app, _) = app("keys");
        let list = entries(&app, "en");
        let mut seen = 0;
        for line in menu_source().lines() {
            let Some(key) = line.split("Key::").nth(1).map(|k| k.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("")) else { continue };
            for id in keys_in(line) {
                let Some(entry) = list.iter().find(|e| e.id == id) else { continue };
                let mods = if line.contains("CMD_SHIFT") {
                    CMD_SHIFT
                } else if line.contains("CMD") {
                    CMD
                } else if line.contains("Modifiers::SHIFT") {
                    Modifiers::SHIFT
                } else if line.contains("Modifiers::ALT") {
                    Modifiers::ALT
                } else {
                    NONE
                };
                assert_eq!(entry.shortcut.map(|(m, k)| (m, format!("{k:?}"))), Some((mods, key.to_owned())), "the key of {id}");
                seen += 1;
            }
        }
        let shown = ACTIONS.iter().filter(|c| c.shortcut.is_some()).count();
        assert!(seen >= shown, "only {seen} of {shown} keys were compared");
    }

    #[test]
    fn items_say_why_they_cannot_be_used() {
        let (mut app, ctx) = app("why");
        let any = ["edit-copy", "edit-cut", "edit-hide", "edit-isolate", "edit-duplicate", "edit-delete", "edit-lock", "tool-drop"];
        let two = ["bool-union", "bool-subtract", "bool-intersect"];
        let one = ["joint-add-hinge", "joint-add-slider"];
        let parts = ["file-record-turntable", "file-record-video", "file-drawing", "tool-split", "tool-check-print", "tool-check-clearance", "tool-check-walls", "tool-parts-list"];
        let all = |app: &App, keys: &[&str], reason: Option<&str>| {
            for key in keys {
                assert_eq!(why_not(app, key), reason.map(tr), "{key}");
            }
        };
        all(&app, &any, Some("why-select-any"));
        all(&app, &two, Some("why-select-two"));
        all(&app, &one, Some("why-select-one"));
        all(&app, &parts, Some("why-no-parts"));
        all(&app, &["edit-undo"], Some("why-nothing-to-undo"));
        all(&app, &["edit-redo"], Some("why-nothing-to-redo"));
        all(&app, &["edit-paste"], Some("why-nothing-copied"));
        all(&app, &["tool-clear-marks"], Some("why-no-marks"));
        all(&app, &["file-new", "file-export-3mf", "edit-select-all", "edit-show-all", "tool-measure", "file-recent-clear"], None);

        cubes(&mut app, 2);
        app.end_frame(&ctx);
        all(&app, &parts, None);
        all(&app, &["edit-undo"], None);
        app.selection = vec![app.doc.parts[0].id];
        all(&app, &any, None);
        all(&app, &one, None);
        all(&app, &two, Some("why-select-two"));
        app.copy_selection();
        app.select_all();
        app.marks.push(Default::default());
        all(&app, &two, None);
        all(&app, &one, Some("why-select-one"));
        all(&app, &["edit-paste", "tool-clear-marks"], None);
        app.undo();
        all(&app, &["edit-redo"], None);
        app.settings.recent.clear();
        all(&app, &["file-recent-clear"], Some("why-no-recent"));
    }

    #[test]
    fn choosing_runs_the_command_and_remembers_it() {
        let (mut app, ctx) = app("recent");
        let pick = |app: &mut App, id: &str| {
            let list = entries(app, "en");
            app.command.open = true;
            choose(app, &ctx, list.iter().find(|e| e.id == id).unwrap())
        };
        // Nothing used yet: the drawing tools, and no file commands.
        let list = entries(&app, "en");
        let (rows, recent) = suggestions(&app, &list);
        assert_eq!((list[rows[0]].id.as_str(), recent), ("tool-wall", 0));
        assert!(rows.iter().all(|r| !list[*r].id.starts_with("file-")));
        // What cannot run does nothing and leaves the search open.
        cubes(&mut app, 2);
        assert!(!pick(&mut app, "edit-delete"));
        assert!(app.command.open && app.doc.parts.len() == 2 && app.settings.recent_commands.is_empty());
        assert!(!pick(&mut app, "file-recent:/nowhere/clock.gpb"));

        assert!(pick(&mut app, "tool-cylinder"));
        assert!(!app.command.open && app.tool == crate::app::Tool::Cylinder);
        let grid = app.settings.show_grid;
        assert!(pick(&mut app, "view-grid"));
        assert_eq!(app.settings.show_grid, !grid);
        assert_eq!(entries(&app, "en").iter().find(|e| e.id == "view-grid").unwrap().on, Some(!grid));
        assert!(pick(&mut app, "add-gear") && app.gear_dialog.is_some());
        assert!(pick(&mut app, "add-cam") && app.command.form.as_ref().is_some_and(|f| f.inputs.iter().any(|i| i.name == "lift" && i.text == "5")));
        assert!(pick(&mut app, "tool-cylinder"));
        assert_eq!(app.settings.recent_commands, ["tool-cylinder", "add-cam", "add-gear", "view-grid"]);
        let list = entries(&app, "en");
        let (rows, recent) = suggestions(&app, &list);
        assert_eq!((list[rows[0]].id.as_str(), recent), ("tool-cylinder", 4));
        assert_eq!(rows.iter().filter(|r| list[**r].id == "tool-cylinder").count(), 1);
        for kind in ViewKind::ALL {
            assert!(pick(&mut app, kind.key()));
        }
        assert!(pick(&mut app, "tool-box") && pick(&mut app, "help-commands"));
        assert_eq!(app.settings.recent_commands.len(), RECENT);
        assert_eq!(app.settings.recent_commands[0], "tool-box");
        assert!(app.command.open, "the search opens again");
    }

    #[test]
    fn the_search_is_drawn_and_runs_what_is_typed() {
        let (mut app, ctx) = app("drawn");
        toggle(&mut app);
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), events, ..Default::default() };
            ctx.run_ui(input, |ui| show(app, ui)).textures_delta.clear();
        };
        frame(&mut app, Vec::new());
        frame(&mut app, vec![egui::Event::Text("sphere".into())]);
        frame(&mut app, Vec::new());
        assert_eq!(app.command.query, "sphere");
        let enter = egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        frame(&mut app, vec![enter]);
        assert!(!app.command.open);
        assert!(app.tool == crate::app::Tool::Sphere);
    }
}
