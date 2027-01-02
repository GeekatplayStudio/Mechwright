//! The menus, as one table. Each command has exactly one place in it, in
//! Settings or in the Library; the search, the ring and the keys refer to
//! commands by the same names. A command without a place fails a test.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;

use crate::app::{App, ViewLayout};
use crate::camera::ViewKind;
use crate::command::{self, why_not};
use crate::i18n::{tr, tr_in};

pub enum Row {
    /// A command, by its key.
    Do(&'static str),
    Sub(&'static str, &'static str, &'static [Row]),
    Line,
    /// What is found on this computer or in the project, listed.
    List(List),
}

#[derive(Clone, Copy, PartialEq)]
pub enum List {
    Recent,
    Slicers,
    Views,
    Counts,
    Grid,
    Beside,
    Arrangements,
    Panels,
    Steps,
    Plugins,
    Library,
}

use Row::{Do, Line, Sub};

pub const MENUS: [(&str, &[Row]); 9] = [
    ("menu-file", &[
        Do("file-new"),
        Do("file-open"),
        Sub(icon::CLOCK_COUNTER_CLOCKWISE, "file-recent", &[Row::List(List::Recent), Do("file-recent-clear")]),
        Do("file-save"),
        Do("file-save-as"),
        Line,
        Do("file-import-mesh"),
        Do("file-export"),
        Do("file-export-again"),
        Do("file-publish"),
        Sub(icon::PAPER_PLANE_TILT, "file-send", &[Do("file-send-blender"), Do("file-send-meshwright")]),
        Do("file-run-script"),
        Line,
        Do("settings-title"),
        Line,
        Do("file-close-tab"),
        Do("file-quit"),
    ]),
    ("menu-edit", &[
        Do("edit-undo"),
        Do("edit-redo"),
        Do("edit-steps"),
        Do("edit-variables"),
        Line,
        Do("edit-cut"),
        Do("edit-copy"),
        Do("edit-paste"),
        Do("edit-duplicate"),
        Do("edit-duplicate-linked"),
        Do("edit-unlink"),
        Do("edit-delete"),
        Do("edit-rename"),
        Line,
        Do("tool-select"),
        Do("tool-lasso"),
        Do("edit-select-all"),
        Do("edit-select-next"),
        Do("edit-select-previous"),
        Do("tool-measure"),
        Line,
        Do("edit-hide"),
        Do("edit-isolate"),
        Do("edit-show-all"),
        Do("edit-lock"),
        Do("edit-unlock-all"),
        Do("edit-see-through"),
        Sub(icon::STACK, "parts-all", &[Do("parts-all-hide"), Do("parts-all-lock"), Do("parts-all-see-through"), Do("parts-all-solid")]),
    ]),
    ("menu-view", &[
        Sub(icon::STEPS, "flow", &[Row::List(List::Steps)]),
        Do("step-build"),
        Line,
        Do("view-fit"),
        Sub(icon::EYE, "view-look", &[Do("look-corner"), Do("look-front"), Do("look-back"), Do("look-right"), Do("look-left"), Do("look-top"), Do("look-bottom")]),
        Sub(icon::FRAME_CORNERS, "view-kind", &[Row::List(List::Views)]),
        Sub(icon::GRID_FOUR, "view-layout", &[Do("view-four"), Line, Row::List(List::Counts)]),
        Line,
        Do("view-apart"),
        Do("view-open"),
        Line,
        Do("view-grid"),
        Do("view-edges"),
        Do("view-numbers"),
        Do("view-handles"),
        Sub(icon::COINS, "view-beside", &[Row::List(List::Beside)]),
        Sub(icon::MAGNET, "grid-menu", &[Row::List(List::Grid), Line, Do("view-snap")]),
        Line,
        Sub(icon::LAYOUT, "workspace", &[Row::List(List::Arrangements), Line, Do("workspace-add"), Do("workspace-remove"), Do("dock-reset")]),
        Sub(icon::COLUMNS, "view-panels", &[Do("window-side-panel"), Line, Row::List(List::Panels)]),
        Sub(icon::TERMINAL, "panel-terminal", &[Do("terminal-open"), Do("terminal-copy"), Do("terminal-save"), Do("terminal-clear")]),
        Line,
        Do("view-area-next"),
        Do("view-area-previous"),
        Do("view-ring"),
    ]),
    ("menu-add", &[
        Sub(icon::PENCIL_LINE, "tools-draw", &[Do("tool-pen"), Do("tool-wall"), Do("tool-rect"), Do("tool-circle"), Do("tool-polygon")]),
        Sub(icon::SHAPES, "tools-solid", &[
            Do("tool-box"),
            Do("tool-cylinder"),
            Do("tool-sphere"),
            Do("tool-ellipsoid"),
            Do("tool-cone"),
            Do("tool-pyramid"),
            Do("tool-prism"),
            Line,
            Do("add-hull"),
            Do("add-rock"),
        ]),
        Do("tool-text"),
        Line,
        Do("library-open"),
        Do("library-proven"),
        Row::List(List::Library),
    ]),
    ("menu-modify", &[
        Do("mode-edit"),
        Do("modify-made"),
        Do("modify-outline"),
        Sub(icon::PATH, "modify-path", &[
            Do("path-round"), Do("path-square"), Do("path-polygon"), Do("path-star"), Do("path-wall"), Do("path-filled"), Do("path-outline-of"), Do("path-line"),
            Line,
            Do("path-slice"), Do("path-bend"), Do("path-closed"),
            Line,
            Do("path-along"), Do("path-free"),
        ]),
        Do("modify-follow"),
        Line,
        Do("bool-union"),
        Do("bool-subtract"),
        Do("bool-intersect"),
        Do("bool-separate"),
        Sub(icon::SQUARE_SPLIT_VERTICAL, "modify-pieces", &[
            Do("modify-cut-clearance"), Do("modify-cut-seat"),
            Line,
            Do("modify-cut-plane"), Do("modify-split"), Do("modify-together"),
        ]),
        Line,
        Do("modify-group"),
        Do("modify-ungroup"),
        Line,
        Sub(icon::CARDS, "props-copies", &[Do("props-copies-make"), Do("modify-circle")]),
        Sub(icon::FLIP_HORIZONTAL, "modify-mirror", &[Do("mirror-x"), Do("mirror-y"), Do("mirror-z")]),
        Sub(icon::ARROW_ARC_RIGHT, "pie-turn", &[Do("turn-x"), Do("turn-y"), Do("turn-z")]),
        Sub(icon::ARROWS_OUT_CARDINAL, "modify-nudge", &[Do("edit-nudge-left"), Do("edit-nudge-right"), Do("edit-nudge-up"), Do("edit-nudge-down")]),
        Do("tool-drop"),
        Do("modify-snap"),
        Line,
        Sub(icon::LINK, "modify-joint", &[Do("joint-add-hinge"), Do("joint-add-slider"), Do("joint-ball"), Line, Do("joint-link"), Do("joint-curve"), Do("joint-unlink"), Do("joint-attach"), Line, Do("joint-spring")]),
        Sub(icon::GEAR, "library-gears", &[Do("modify-match-gears"), Do("modify-optimize-train"), Do("modify-mount-gears")]),
        Line,
        Do("step-materials"),
        Do("print-material"),
    ]),
    ("menu-test", &[
        Do("step-test"),
        Do("clash-check"),
        Do("print-run"),
        Line,
        Do("print-fits"),
        Do("print-gap-between"),
        Do("print-stack"),
        Do("print-heat"),
        Line,
        Do("print-strength"),
        Do("modify-gear-load"),
        Line,
        Do("print-compare"),
    ]),
    ("menu-print", &[
        Do("file-print"),
        Do("tool-clear-marks"),
        Line,
        Do("print-arrange"),
        Do("tool-split"),
        Do("print-parts"),
        Line,
        Sub(icon::PRINTER, "file-open-in-slicer", &[Row::List(List::Slicers)]),
        Line,
        Do("print-sheet"),
        Do("file-drawing"),
        Do("file-record-turntable"),
        Do("file-record-video"),
    ]),
    ("menu-plugins", &[Row::List(List::Plugins), Line, Do("plugins-install"), Do("plugins-open-folder"), Do("plugins-reload")]),
    ("menu-help", &[Do("help-commands"), Do("help-lessons"), Do("help-start"), Do("help-shortcuts"), Do("help-manual"), Line, Do("help-check-updates"), Do("help-licence"), Do("help-about")]),
];

/// Commands that change how the app behaves: they are in Settings.
pub const IN_SETTINGS: [&str; 9] = ["file-autosave", "file-keep-steps", "window-accept-files", "window-guests", "window-theme", "window-language", "settings-names", "settings-start", "settings-updates"];

/// The titles on the way to a command or a submenu, from the menu down.
fn path(rows: &[Row], key: &str, trail: &mut Vec<&'static str>) -> bool {
    rows.iter().any(|row| match row {
        Do(k) => *k == key,
        Sub(_, name, inner) => {
            if *name == key {
                return true;
            }
            trail.push(name);
            let found = path(inner, key, trail);
            if !found {
                trail.pop();
            }
            found
        }
        _ => false,
    })
}

/// Where a command is, in words: "Modify › Joint".
pub fn home(lang: &str, key: &str) -> String {
    let mut trail = Vec::new();
    if IN_SETTINGS.contains(&key) {
        trail = vec!["settings-title"];
    } else if let Some(group) = crate::library::group_of(key) {
        trail = vec!["menu-add", group];
    } else {
        for (menu, rows) in &MENUS {
            trail = vec![*menu];
            if key == *menu || path(rows, key, &mut trail) {
                break;
            }
            trail.clear();
        }
    }
    trail.iter().map(|k| tr_in(lang, k).trim_end_matches('…').to_owned()).collect::<Vec<_>>().join(" › ")
}

/// One command as a menu item: grey with a reason when it cannot be used,
/// with a tick when it is a setting.
pub fn item(app: &mut App, ui: &mut Ui, key: &'static str) {
    let Some(cmd) = command::by_key(key) else { return };
    let ctx = ui.ctx().clone();
    let name = match key {
        // Named after what it changes to.
        "view-four" if app.settings.four_views => tr("view-single"),
        "mode-edit" if app.mode == crate::app::Mode::Edit => tr("mode-leave"),
        _ => tr(key),
    };
    if let Some(is_on) = cmd.on {
        let mut on = is_on(app);
        let hint = format!("{key}-hint");
        let text = tr(&hint);
        let why = why_not(app, key);
        let response = ui.add_enabled_ui(why.is_none(), |ui| crate::ui::checkbox(ui, &mut on, name)).inner;
        let response = if let Some(why) = why {
            ctx.accesskit_node_builder(response.id, |node| node.set_description(why.as_str()));
            response.on_disabled_hover_text(why)
        } else {
            response
        };
        let response = if text == hint { response } else { response.on_hover_text(text) };
        if response.clicked() {
            command::told(app, key);
            (cmd.run)(app, &ctx);
        }
        return;
    }
    let why = why_not(app, key);
    let mut button = egui::Button::new(format!("{}   {name}", cmd.icon));
    if let Some((mods, k)) = command::key_of(app, key) {
        button = button.shortcut_text(command::key_text(&ctx, mods, k));
    }
    let response = ui.add_enabled(why.is_none(), button);
    let response = if let Some(why) = why {
        // The reason is also read out after the name.
        ctx.accesskit_node_builder(response.id, |node| node.set_description(why.as_str()));
        response.on_disabled_hover_text(why)
    } else {
        response
    };
    if response.clicked() {
        ui.close();
        command::told(app, key);
        (cmd.run)(app, &ctx);
    }
}

/// A menu that is longer than the window scrolls, and follows the keys.
/// One that fits is left as it is.
fn long(ui: &mut Ui, list: &[Row], add: impl FnOnce(&mut Ui)) {
    let most = ui.ctx().content_rect().height() - 24.0;
    let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    // A list made on the spot is taken for a few rows.
    let rows: f32 = list.iter().map(|r| match r {
        Line => 0.4,
        Row::List(_) => 5.0,
        _ => 1.0,
    }).sum();
    if rows * row + 16.0 <= most {
        return add(ui);
    }
    egui::ScrollArea::vertical().max_height(most).min_scrolled_height(most).show(ui, |ui| {
        add(ui);
        crate::access::follow(ui);
    });
}

fn rows(app: &mut App, ui: &mut Ui, list: &'static [Row]) {
    for row in list {
        match row {
            Do(key) => item(app, ui, key),
            Line => {
                ui.separator();
            }
            Sub(glyph, name, inner) => {
                ui.menu_button(format!("{glyph}   {}", tr(name)), |ui| {
                    long(ui, inner, |ui| {
                        ui.set_min_width(200.0);
                        rows(app, ui, inner);
                    });
                });
            }
            Row::List(list) => listed(app, ui, *list),
        }
    }
}

/// The rows that depend on this computer, the project or the settings.
fn listed(app: &mut App, ui: &mut Ui, list: List) {
    let quiet = |ui: &mut Ui, key: &str| {
        ui.label(RichText::new(tr(key)).weak().small());
    };
    match list {
        List::Recent => {
            if app.settings.recent.is_empty() {
                quiet(ui, "file-recent-empty");
            }
            let mut open = None;
            for path in &app.settings.recent {
                let p = std::path::Path::new(path);
                let name = p.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
                let exists = p.exists();
                let text = RichText::new(name);
                let button = egui::Button::new(if exists { text } else { text.strikethrough() }).frame(false);
                if ui.add_enabled(exists, button).on_hover_text(path).on_disabled_hover_text(tr("why-file-missing")).clicked() {
                    open = Some(p.to_owned());
                    ui.close();
                }
            }
            if let Some(path) = open {
                app.load(&path);
            }
            ui.separator();
        }
        List::Slicers => {
            if app.slicers.is_empty() {
                quiet(ui, "file-slicer-none");
            }
            let mut chosen = None;
            for (index, slicer) in app.slicers.iter().enumerate() {
                if ui.button(slicer.name).on_hover_text(tr("file-slicer-hint")).clicked() {
                    chosen = Some(index);
                    ui.close();
                }
            }
            if let Some(index) = chosen {
                app.open_in_slicer(index);
            }
        }
        List::Views => {
            for kind in ViewKind::ALL {
                let active = app.active_view;
                if ui.selectable_label(app.views[active].kind == kind, tr(kind.key())).clicked() {
                    app.views[active].kind = kind;
                    ui.close();
                }
            }
        }
        List::Counts => {
            if ui.selectable_label(!app.settings.four_views, tr("view-layout-one")).clicked() {
                app.settings.four_views = false;
                ui.close();
            }
            for layout in ViewLayout::ALL {
                if ui.selectable_label(app.settings.four_views && app.settings.view_layout == layout, tr(layout.key())).clicked() {
                    app.settings.view_layout = layout;
                    app.settings.four_views = true;
                    ui.close();
                }
            }
        }
        List::Grid => {
            for step in crate::ui::GRID_STEPS {
                if ui.selectable_label(app.settings.snap && app.settings.grid_step == step, crate::measure!("{step} mm")).clicked() {
                    app.set_grid(step);
                    ui.close();
                }
            }
        }
        List::Beside => {
            for what in crate::beside::Beside::ALL {
                if ui.selectable_label(app.settings.beside == what, tr(what.key())).clicked() {
                    app.settings.beside = what;
                    ui.close();
                }
            }
        }
        List::Arrangements => {
            let mut pick = None;
            for (i, w) in app.settings.workspaces.iter().enumerate() {
                if ui.selectable_label(i == app.settings.workspace, &w.name).clicked() {
                    pick = Some(i);
                    ui.close();
                }
            }
            if let Some(i) = pick {
                app.set_workspace(i);
            }
            // The one in use can be given a name of its own.
            let current = app.settings.workspace;
            if let Some(w) = app.settings.workspaces.get_mut(current) {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr("workspace-name")).weak());
                    ui.add(egui::TextEdit::singleline(&mut w.name).desired_width(130.0));
                });
            }
        }
        List::Panels => crate::dock::window_menu(app, ui),
        List::Steps => crate::flow::listed(app, ui),
        List::Plugins => {
            let mut run = None;
            for (p, plugin) in app.plugins.iter().enumerate() {
                let heading = if plugin.version.is_empty() { plugin.name.clone() } else { format!("{}  {}", plugin.name, plugin.version) };
                ui.menu_button(format!("{}   {heading}", icon::PUZZLE_PIECE), |ui| {
                    if !plugin.description.is_empty() {
                        ui.label(RichText::new(&plugin.description).weak().small());
                    }
                    if let Some(problem) = &plugin.problem {
                        ui.label(RichText::new(format!("{}  {problem}", icon::WARNING)).color(app.skin.danger).small());
                    }
                    for (c, command) in plugin.commands.iter().enumerate() {
                        let mut button = ui.button(&command.title);
                        if !command.description.is_empty() {
                            button = button.on_hover_text(&command.description);
                        }
                        if button.clicked() {
                            run = Some((p, c));
                            ui.close();
                        }
                    }
                });
            }
            if app.plugins.is_empty() {
                quiet(ui, "plugins-none");
            }
            if let Some((p, c)) = run {
                app.run_plugin(p, c);
            }
        }
        List::Library => {
            for (glyph, group) in crate::library::GROUPS {
                if crate::library::BLOCKS.contains(&group) {
                    ui.separator();
                }
                ui.menu_button(format!("{glyph}   {}", tr(group)), |ui| {
                    ui.set_min_width(200.0);
                    for thing in crate::library::THINGS.iter().filter(|t| t.group == group) {
                        item(app, ui, thing.key);
                    }
                });
            }
        }
    }
}

pub fn bar(app: &mut App, ui: &mut Ui) {
    egui::MenuBar::new().ui(ui, |ui| {
        for (name, list) in &MENUS {
            ui.menu_button(tr(name), |ui| {
                long(ui, list, |ui| {
                    ui.set_min_width(230.0);
                    rows(app, ui, list);
                });
            });
        }
        crate::flow::bar(app, ui);
    });
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn collect(rows: &[Row], keys: &mut Vec<&'static str>) {
        for row in rows {
            match row {
                Do(k) => keys.push(k),
                Sub(_, _, inner) => collect(inner, keys),
                _ => {}
            }
        }
    }

    /// Every command that has a place, once for each place.
    pub fn placed() -> Vec<&'static str> {
        let mut keys = Vec::new();
        for (_, rows) in &MENUS {
            collect(rows, &mut keys);
        }
        keys.extend(IN_SETTINGS);
        keys.extend(crate::library::THINGS.iter().map(|t| t.key));
        keys
    }

    #[test]
    fn every_command_has_exactly_one_home() {
        let mut keys = placed();
        let count = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), count, "a command is in two places");
        let all = command::all_keys();
        let homeless: Vec<_> = all.iter().filter(|k| !keys.contains(k)).collect();
        assert!(homeless.is_empty(), "give these a place in menus.rs: {homeless:?}");
        // The lists of Settings are not single commands.
        let unknown: Vec<_> = keys.iter().filter(|k| !all.contains(k) && !["window-theme", "window-language"].contains(k)).collect();
        assert!(unknown.is_empty(), "in the menus, but not a command: {unknown:?}");
        for key in &keys {
            for lang in ["en", "ru"] {
                assert_ne!(tr_in(lang, key), **key, "no name in {lang}");
                assert!(!home(lang, key).is_empty(), "{key} has no path");
            }
        }
    }

    #[test]
    fn every_command_of_the_api_has_a_home() {
        let keys = placed();
        let mut homeless = Vec::new();
        for spec in gp_kernel::api::tools() {
            if command::HIDDEN.contains(&spec.name) {
                continue;
            }
            match command::home_of_tool(spec.name) {
                Some(key) => assert!(keys.contains(&key), "{} is said to be in {key}, which has no place", spec.name),
                None => homeless.push(spec.name),
            }
        }
        assert!(homeless.is_empty(), "these can only be found by searching: {homeless:?}");
    }

    #[test]
    fn one_icon_has_one_meaning() {
        let mut seen: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        for key in command::all_keys() {
            let cmd = command::by_key(key).unwrap();
            if cmd.on.is_some() {
                continue;
            }
            if let Some(other) = seen.insert(cmd.icon, key) {
                panic!("{other} and {key} have the same icon");
            }
        }
    }

    #[test]
    fn the_place_of_a_command_is_said_in_words() {
        assert_eq!(home("en", "joint-ball"), "Modify › Joint");
        assert_eq!(home("en", "file-autosave"), "Settings");
        assert_eq!(home("en", "add-cam"), "Add › Mechanisms");
        assert_eq!(home("en", "edit-undo"), "Edit");
        assert_eq!(home("en", "no-such"), "");
    }
}
