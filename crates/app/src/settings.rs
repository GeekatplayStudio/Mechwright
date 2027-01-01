//! The Settings window: everything that changes how the app behaves, in one
//! place. Each change applies at once.

use std::path::PathBuf;

use eframe::egui::{self, Key, RichText, Ui};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};

use crate::app::{App, ToastKind};
use crate::command;
use crate::i18n::{LANGUAGES, tr, trf};

/// Which mouse buttons turn and move the view, by the program the hand is
/// used to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Navigation {
    #[default]
    Mechwright,
    Blender,
    Fusion,
    Bambu,
}

/// What dragging with a button does to the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Turn,
    Pan,
}

impl Navigation {
    pub const ALL: [Navigation; 4] = [Navigation::Mechwright, Navigation::Blender, Navigation::Fusion, Navigation::Bambu];

    /// A name; the same in every language.
    fn name(self) -> &'static str {
        match self {
            Navigation::Mechwright => "Mechwright",
            Navigation::Blender => "Blender",
            Navigation::Fusion => "Fusion",
            Navigation::Bambu => "Bambu Studio",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Navigation::Mechwright => "nav-mechwright",
            Navigation::Blender => "nav-blender",
            Navigation::Fusion => "nav-fusion",
            Navigation::Bambu => "nav-bambu",
        }
    }

    /// What the middle button does.
    pub fn middle(self, shift: bool) -> Motion {
        match self {
            Navigation::Blender if !shift => Motion::Turn,
            Navigation::Fusion if shift => Motion::Turn,
            _ => Motion::Pan,
        }
    }

    /// What dragging with the right button does. A click opens the ring.
    pub fn right(self, shift: bool) -> Motion {
        if self == Navigation::Bambu || shift { Motion::Pan } else { Motion::Turn }
    }

    /// Dragging empty space with the left button turns the view, where
    /// otherwise it selects.
    pub fn left_turns(self) -> bool {
        self == Navigation::Bambu
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    General,
    Drawing,
    Printer,
    Keys,
    Files,
    Apps,
}

const PAGES: [(Page, &str, &str); 6] = [
    (Page::General, icon::GEAR_SIX, "settings-general"),
    (Page::Drawing, icon::PENCIL_RULER, "settings-drawing"),
    (Page::Printer, icon::PRINTER, "settings-printer"),
    (Page::Keys, icon::KEYBOARD, "settings-keys"),
    (Page::Files, icon::FOLDER, "settings-files"),
    (Page::Apps, icon::PLUGS_CONNECTED, "settings-apps"),
];

#[derive(Default)]
pub struct State {
    pub open: bool,
    page: Page,
    /// The command that waits for its new key.
    pub waiting: Option<&'static str>,
    filter: String,
}

pub fn open(app: &mut App) {
    app.settings_form.open = true;
}

/// Open at a page, by its name in the texts: for checking by eye.
pub fn open_at(app: &mut App, page: &str) {
    if let Some(found) = PAGES.iter().find(|p| p.2.ends_with(page)) {
        app.settings_form.page = found.0;
    }
    open(app);
}

/// Other commands with the same key as this one.
fn clashes(app: &App, key: &str) -> Vec<&'static str> {
    let Some(mine) = command::key_of(app, key) else { return Vec::new() };
    command::keys(app).into_iter().filter(|(name, m, k)| *name != key && (*m, *k) == mine).map(|k| k.0).collect()
}

/// While a command waits for its key, the next key pressed is taken for it.
/// True when the keyboard is spoken for.
pub fn take_key(app: &mut App, ctx: &egui::Context) -> bool {
    let Some(name) = app.settings_form.waiting else { return false };
    if !app.settings_form.open {
        app.settings_form.waiting = None;
        return false;
    }
    let pressed = ctx.input_mut(|i| {
        let found = i.events.iter().find_map(|e| match e {
            egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*modifiers, *key)),
            // These arrive under their own names.
            egui::Event::Copy => Some((egui::Modifiers::COMMAND, Key::C)),
            egui::Event::Cut => Some((egui::Modifiers::COMMAND, Key::X)),
            egui::Event::Paste(_) => Some((egui::Modifiers::COMMAND, Key::V)),
            _ => None,
        });
        i.events.retain(|e| !matches!(e, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_)));
        found
    });
    match pressed {
        Some((_, Key::Escape)) => app.settings_form.waiting = None,
        // These finish, step and turn what is being drawn; they stay as they are.
        Some((_, Key::Enter | Key::Tab)) => app.toast(tr("settings-key-fixed"), ToastKind::Info),
        Some((mods, key)) => {
            set_key(app, name, Some(command::write_key(mods, key)));
            app.settings_form.waiting = None;
        }
        None => {}
    }
    true
}

/// Give a command a key; None puts back the usual one, "" takes it away.
fn set_key(app: &mut App, name: &str, key: Option<String>) {
    let usual = command::usual_key(name).map(|(m, k)| command::write_key(m, k)).unwrap_or_default();
    match key.filter(|k| *k != usual) {
        Some(key) => {
            app.settings.keys.insert(name.to_owned(), key);
        }
        None => {
            app.settings.keys.remove(name);
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    if !app.settings_form.open {
        return;
    }
    let ctx = ui.ctx().clone();
    let skin = app.skin.clone();
    let room = ctx.content_rect();
    // At a large interface size the window is small: the page gets what
    // is left, and scrolls.
    let height = (room.height() - 160.0).clamp(200.0, 460.0);
    let wide = (room.width() - 270.0).clamp(280.0, 500.0);
    let mut open = true;
    egui::Window::new(format!("{}  {}", icon::SLIDERS_HORIZONTAL, tr("settings-title").trim_end_matches('…')))
        .id(egui::Id::unique("settings"))
        .default_pos(room.center() - egui::Vec2::new(350.0, height / 2.0 + 30.0))
        .frame(skin.window())
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(&ctx, |ui| crate::access::kept(ui, "settings", |ui| {
            ui.horizontal_top(|ui| {
                ui.set_height(height);
                ui.vertical(|ui| {
                    ui.set_width(170.0);
                    for (page, glyph, name) in PAGES {
                        let row = egui::Button::selectable(app.settings_form.page == page, format!("{glyph}   {}", tr(name))).truncate().min_size(egui::Vec2::new(166.0, 28.0));
                        if ui.add(row).clicked() {
                            app.settings_form.page = page;
                            app.settings_form.waiting = None;
                        }
                    }
                    ui.add_space(6.0);
                    crate::ui::help_button(ui, "settings", &tr("settings-title"));
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(wide);
                    let page = app.settings_form.page;
                    ui.label(crate::fonts::strong(tr(PAGES.iter().find(|p| p.0 == page).map_or("", |p| p.2)), skin.sized(15.0)));
                    ui.add_space(6.0);
                    if page == Page::Keys {
                        keys(app, ui);
                        return;
                    }
                    egui::ScrollArea::vertical().id_salt("settings-page").auto_shrink([false, false]).show(ui, |ui| {
                        match page {
                            Page::General => general(app, ui),
                            Page::Drawing => drawing(app, ui),
                            Page::Printer => {
                                crate::print::printer_fields(app, ui);
                                ui.add_space(6.0);
                                crate::print::limit_fields(app, ui);
                                ui.add_space(10.0);
                                crate::print::correction_fields(app, ui);
                                ui.add_space(10.0);
                                crate::trials::settings(app, ui);
                            }
                            Page::Files => files(app, ui),
                            Page::Apps => apps(app, ui),
                            Page::Keys => {}
                        }
                        crate::access::follow(ui);
                    });
                });
            });
        }));
    if !open {
        app.settings_form.open = false;
        app.settings_form.waiting = None;
    }
}

fn grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id).num_columns(2).spacing([16.0, 10.0]).show(ui, add);
}

/// A tick box for a command that is on or off.
fn tick(app: &mut App, ui: &mut Ui, key: &'static str) {
    crate::menus::item(app, ui, key);
}

/// The interface sizes on offer, in per cent of the designed one.
pub const SIZES: [i32; 7] = [90, 100, 110, 125, 150, 175, 200];

fn general(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    grid(ui, "settings-general", |ui| {
        let label = ui.label(tr("window-language")).id;
        let current = LANGUAGES.iter().find(|l| l.0 == app.settings.language).map_or("English", |l| l.1);
        egui::ComboBox::from_id_salt("settings-language")
            .width(200.0)
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (code, name, _) in LANGUAGES {
                    if ui.selectable_label(app.settings.language == code, name).clicked() {
                        app.set_language(code);
                    }
                }
            })
            .response
            .labelled_by(label);
        ui.end_row();
        let label = ui.label(tr("window-theme")).id;
        let themes: Vec<(String, String)> = app.themes.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
        let current = themes.iter().find(|t| t.0 == app.settings.theme).map(|t| t.1.clone()).unwrap_or_default();
        egui::ComboBox::from_id_salt("settings-theme")
            .width(200.0)
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (id, name) in &themes {
                    if ui.selectable_label(app.settings.theme == *id, name).clicked() {
                        app.set_theme(&ctx, id);
                    }
                }
            })
            .response
            .labelled_by(label);
        ui.end_row();
        let label = ui.label(tr("settings-size")).on_hover_text(tr("settings-size-hint")).id;
        let now = (ctx.zoom_factor() * 100.0).round() as i32;
        egui::ComboBox::from_id_salt("settings-size")
            .width(200.0)
            .selected_text(format!("{now} %"))
            .show_ui(ui, |ui| {
                for percent in SIZES {
                    if ui.selectable_label(now == percent, format!("{percent} %")).clicked() {
                        ctx.set_zoom_factor(percent as f32 / 100.0);
                    }
                }
            })
            .response
            .labelled_by(label);
        ui.end_row();
    });
    ui.add_space(8.0);
    tick(app, ui, "settings-names");
    tick(app, ui, "settings-updates");
    crate::start::settings(app, ui);
}

fn drawing(app: &mut App, ui: &mut Ui) {
    grid(ui, "settings-drawing", |ui| {
        let label = ui.label(tr("grid-menu")).on_hover_text(tr("grid-hint")).id;
        ui.horizontal_wrapped(|ui| {
            for step in crate::ui::GRID_STEPS {
                if ui.selectable_label(app.settings.grid_step == step, step.to_string()).clicked() {
                    app.set_grid(step);
                }
            }
            let mut step = app.settings.grid_step;
            let field = ui.add(crate::number::mm(&mut step).speed(0.05).range(0.1..=100.0).max_decimals(2).suffix(crate::i18n::units(" mm"))).labelled_by(label);
            if field.changed() {
                app.set_grid(step);
            }
        });
        ui.end_row();
        let p = &mut app.settings.params;
        let label = ui.label(tr("settings-wall")).on_hover_text(tr("hint-wall")).id;
        ui.add(crate::number::mm(&mut p.wall).speed(0.1).range(0.0..=1000.0).max_decimals(2).suffix(crate::i18n::units(" mm"))).labelled_by(label);
        ui.end_row();
        let label = ui.label(tr("settings-segments")).on_hover_text(tr("hint-segments")).id;
        ui.add(crate::number::plain(&mut p.segments).range(6..=360)).labelled_by(label);
        ui.end_row();
    });
}

/// How the mouse moves the view, and the key of every command.
fn keys(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    grid(ui, "settings-mouse", |ui| {
        let label = ui.label(tr("settings-navigation")).id;
        egui::ComboBox::from_id_salt("settings-navigation")
            .width(200.0)
            .selected_text(app.settings.navigation.name())
            .show_ui(ui, |ui| {
                for style in Navigation::ALL {
                    ui.selectable_value(&mut app.settings.navigation, style, style.name());
                }
            })
            .response
            .labelled_by(label);
        ui.end_row();
    });
    ui.add(egui::Label::new(RichText::new(tr(app.settings.navigation.about())).color(skin.muted)).wrap());
    ui.add_space(6.0);
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::TextEdit::singleline(&mut app.settings_form.filter).hint_text(tr("settings-find-command")).desired_width(240.0f32.min(ui.available_width() - 160.0))).accessible_name(tr("settings-find-command"));
        let changed = !app.settings.keys.is_empty();
        if ui.add_enabled(changed, egui::Button::new(tr("settings-keys-reset"))).on_disabled_hover_text(tr("settings-keys-usual")).clicked() {
            app.settings.keys.clear();
        }
    });
    ui.add_space(4.0);
    let words = app.settings_form.filter.to_lowercase();
    let mut change = None;
    egui::ScrollArea::vertical().id_salt("settings-keys").auto_shrink([false, false]).show(ui, |ui| {
        egui::Grid::new("settings-key-list").num_columns(3).spacing([10.0, 4.0]).striped(true).show(ui, |ui| {
            for name in command::all_keys() {
                let title = tr(name).trim_end_matches('…').to_owned();
                let home = crate::menus::home(crate::i18n::language(), name);
                let now = command::key_of(app, name);
                let text = now.map(|(m, k)| command::key_text(ui.ctx(), m, k)).unwrap_or_default();
                if !format!("{title} {home} {text}").to_lowercase().contains(&words) {
                    continue;
                }
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 200.0).clamp(120.0, 270.0));
                    ui.add(egui::Label::new(title.as_str()).truncate());
                    ui.add(egui::Label::new(RichText::new(home).small().color(skin.muted)).truncate());
                });
                let waiting = app.settings_form.waiting == Some(name);
                let shown = if waiting { tr("settings-press-key") } else if text.is_empty() { "—".to_owned() } else { text };
                let both = clashes(app, name);
                // Said with the command it belongs to: "Save, Ctrl+S".
                let spoken = format!("{title}, {}", if now.is_none() && !waiting { tr("settings-key-without") } else { shown.clone() });
                let label = RichText::new(shown).color(if both.is_empty() { skin.text } else { skin.danger });
                let button = ui.add(egui::Button::selectable(waiting, label).min_size(egui::Vec2::new(110.0, 24.0)).frame(true)).on_hover_text(tr("settings-key-hint")).accessible_name(spoken);
                let button = match both.first() {
                    Some(other) => button.on_hover_text(trf("settings-key-twice", &[&tr(other)])),
                    None => button,
                };
                if button.clicked() {
                    app.settings_form.waiting = if waiting { None } else { Some(name) };
                }
                ui.horizontal(|ui| {
                    if !both.is_empty() {
                        ui.label(RichText::new(icon::WARNING).color(skin.danger)).on_hover_text(trf("settings-key-twice", &[&both.iter().map(|k| tr(k)).collect::<Vec<_>>().join(", ")]));
                    }
                    if now.is_some() && crate::access::tip(ui.add(egui::Button::new(icon::BACKSPACE).frame(false)), format!("{}: {title}", tr("settings-key-none"))).clicked() {
                        change = Some((name, Some(String::new())));
                    }
                    if app.settings.keys.contains_key(name) && crate::access::tip(ui.add(egui::Button::new(icon::ARROW_COUNTER_CLOCKWISE).frame(false)), format!("{}: {title}", tr("settings-key-usual"))).clicked() {
                        change = Some((name, None));
                    }
                });
                ui.end_row();
            }
        });
        crate::access::follow(ui);
    });
    if let Some((name, key)) = change {
        set_key(app, name, key);
    }
}

fn files(app: &mut App, ui: &mut Ui) {
    tick(app, ui, "file-autosave");
    ui.label(RichText::new(tr("file-autosave-hint")).small().color(app.skin.muted));
    tick(app, ui, "file-keep-steps");
    ui.label(RichText::new(tr("file-keep-steps-hint")).small().color(app.skin.muted));
    ui.add_space(10.0);
    folder(ui, "settings-folder", Some("settings-folder-hint"), &crate::app::data_dir());
    folder(ui, "settings-plugin-folder", None, &crate::plugins::dir());
}

fn folder(ui: &mut Ui, name: &str, hint: Option<&str>, path: &std::path::Path) {
    let text = path.display().to_string();
    ui.horizontal(|ui| {
        let title = ui.label(tr(name));
        if let Some(hint) = hint {
            title.on_hover_text(tr(hint));
        }
        if crate::access::tip(ui.add(egui::Button::new(icon::COPY).frame(false)), format!("{}: {}", tr("settings-copy-path"), tr(name))).clicked() {
            ui.ctx().copy_text(text.clone());
        }
    });
    ui.add(egui::Label::new(RichText::new(text.as_str()).monospace().small()).wrap());
    ui.add_space(8.0);
}

fn apps(app: &mut App, ui: &mut Ui) {
    tick(app, ui, "window-accept-files");
    ui.label(RichText::new(tr("window-accept-files-hint")).small().color(app.skin.muted));
    ui.add_space(6.0);
    let listens = app.settings.accept_files;
    ui.add_enabled_ui(listens, |ui| tick(app, ui, "window-guests")).response.on_disabled_hover_text(tr("why-guests"));
    ui.label(RichText::new(tr("window-guests-hint")).small().color(app.skin.muted));
    ui.add_space(10.0);
    grid(ui, "settings-apps", |ui| {
        program(ui, "Blender", &mut app.settings.blender_exe);
        program(ui, "Meshwright", &mut app.settings.meshwright_exe);
        ui.label(tr("file-open-in-slicer"));
        let names: Vec<&str> = app.slicers.iter().map(|s| s.name).collect();
        ui.label(if names.is_empty() { tr("file-slicer-none") } else { names.join(", ") });
        ui.end_row();
        ui.label(tr("menu-plugins"));
        let names: Vec<&str> = app.plugins.iter().map(|p| p.name.as_str()).collect();
        ui.label(if names.is_empty() { tr("plugins-none") } else { names.join(", ") });
        ui.end_row();
    });
}

/// Where another program is. Left empty, it is looked for in the usual places.
fn program(ui: &mut Ui, name: &str, path: &mut String) {
    ui.label(name);
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(path).hint_text(tr("settings-found-alone")).desired_width(270.0f32.min(ui.available_width() - 110.0))).accessible_name(name);
        if ui.button(tr("cmd-browse")).accessible_name(crate::access::of(name, &tr("cmd-browse"))).clicked() {
            if let Some(found) = rfd::FileDialog::new().pick_file() {
                *path = PathBuf::from(found).display().to_string();
            }
        }
    });
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    #[test]
    fn no_two_commands_start_with_the_same_key() {
        let (app, _) = command::tests::app("keys-once");
        for name in command::all_keys() {
            assert!(clashes(&app, name).is_empty(), "{name} shares its key with {:?}", clashes(&app, name));
        }
    }

    #[test]
    fn keys_survive_being_written_down() {
        for (name, m, k) in command::keys(&command::tests::app("keys-text").0) {
            let text = command::write_key(m, k);
            assert_eq!(command::read_key(&text), Some((m, k)), "{name}: {text}");
        }
        assert_eq!(command::read_key(""), None);
    }

    #[test]
    fn a_key_can_be_changed_taken_away_and_put_back() {
        let (mut app, ctx) = command::tests::app("keys-change");
        let press = |app: &mut App, modifiers: Modifiers, key: Key| {
            let event = egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
            let input = egui::RawInput { events: vec![egui::Event::ModifiersChanged(modifiers), event], ..Default::default() };
            ctx.run_ui(input, |ui| crate::ui::shortcuts(app, ui)).textures_delta.clear();
        };
        let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
        open(&mut app);
        app.settings_form.waiting = Some("tool-cone");
        press(&mut app, Modifiers::NONE, Key::K);
        assert_eq!(command::key_of(&app, "tool-cone"), Some((Modifiers::NONE, Key::K)));
        assert!(app.tool != crate::app::Tool::Cone, "the key that is set does not run anything");
        press(&mut app, Modifiers::NONE, Key::K);
        assert!(app.tool != crate::app::Tool::Cone, "nor does it behind the open window");
        app.settings_form.open = false;
        press(&mut app, Modifiers::NONE, Key::K);
        assert!(app.tool == crate::app::Tool::Cone);
        open(&mut app);
        // The same key twice is said, and both are named.
        app.settings_form.waiting = Some("tool-prism");
        press(&mut app, Modifiers::NONE, Key::K);
        assert_eq!(clashes(&app, "tool-prism"), ["tool-cone"]);
        // Esc leaves it as it was.
        app.settings_form.waiting = Some("edit-undo");
        press(&mut app, Modifiers::NONE, Key::Escape);
        assert_eq!(command::key_of(&app, "edit-undo").map(|k| k.1), Some(Key::Z));
        set_key(&mut app, "tool-cone", Some(String::new()));
        assert_eq!(command::key_of(&app, "tool-cone"), None);
        // Setting the usual key again is not a change.
        app.settings_form.waiting = Some("edit-undo");
        press(&mut app, ctrl, Key::Z);
        assert!(!app.settings.keys.contains_key("edit-undo"));
        set_key(&mut app, "tool-prism", None);
        assert_eq!(command::key_of(&app, "tool-prism"), None);
    }

    #[test]
    fn each_style_can_turn_and_move_the_view() {
        for style in Navigation::ALL {
            let all = [style.middle(false), style.middle(true), style.right(false), style.right(true)];
            assert!(all.contains(&Motion::Pan), "{style:?}");
            assert!(all.contains(&Motion::Turn) || style.left_turns(), "{style:?}");
        }
    }
}
