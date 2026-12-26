//! Command search (Ctrl+K) and the form that runs any command of the API
//! from the window: every field of the command's description becomes an
//! input, so mechanisms, checks and exports all get a dialog.

use std::collections::HashMap;
use std::sync::OnceLock;

use eframe::egui::{self, Align, Key, Layout, RichText, Ui};
use egui_phosphor::regular as icon;
use serde_json::{Map, Value, json};

use crate::app::{App, Pending, ToastKind};
use crate::i18n::{tr, trf};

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

/// A command of the window itself.
type Action = fn(&mut App, &egui::Context);

const ACTIONS: [(&str, Action); 36] = [
    ("file-new", |a, c| a.guarded(Pending::New, c)),
    ("file-open", |a, c| a.guarded(Pending::Open, c)),
    ("file-save", |a, _| {
        a.save(false);
    }),
    ("file-save-as", |a, _| {
        a.save(true);
    }),
    ("file-import-mesh", |a, _| a.import_mesh()),
    ("file-export-3mf", |a, _| a.export(gp_kernel::export::Format::ThreeMf)),
    ("file-export-stl", |a, _| a.export(gp_kernel::export::Format::Stl)),
    ("file-export-bambu", |a, _| a.export_bambu()),
    ("file-export-colours", |a, _| a.export_by_colour()),
    ("file-record-turntable", |a, _| a.record_turntable("gif")),
    ("file-record-video", |a, _| a.record_turntable("mp4")),
    ("file-drawing", |a, _| a.drawing_sheet()),
    ("file-send-meshwright", |a, _| a.send_to_meshwright()),
    ("file-send-blender", |a, _| a.send_to_blender()),
    ("file-run-script", |a, _| a.run_script()),
    ("edit-undo", |a, _| a.undo()),
    ("edit-redo", |a, _| a.redo()),
    ("edit-copy", |a, _| a.copy_selection()),
    ("edit-paste", |a, _| a.paste()),
    ("edit-duplicate", |a, _| a.duplicate_selection()),
    ("edit-delete", |a, _| a.delete_selection()),
    ("edit-select-all", |a, _| a.select_all()),
    ("edit-hide", |a, _| a.hide_selection()),
    ("edit-show-all", |a, _| a.show_all()),
    ("edit-isolate", |a, _| a.isolate_selection()),
    ("view-fit", |a, _| a.zoom_fit()),
    ("view-four", |a, _| a.settings.four_views = !a.settings.four_views),
    ("view-handles", |a, _| a.settings.show_handles = !a.settings.show_handles),
    ("tool-drop", |a, _| a.drop_to_plate()),
    ("tool-split", |a, _| a.split_parts()),
    ("tool-check-print", |a, _| a.check_print()),
    ("tool-check-clearance", |a, _| a.check_clearance()),
    ("tool-check-walls", |a, _| a.check_walls()),
    ("tool-parts-list", |a, _| a.parts_list()),
    ("tool-clear-marks", |a, _| a.marks.clear()),
    ("help-shortcuts", |a, _| a.show_shortcuts = true),
];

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

/// A command's name and what it does, in the language of the window.
fn named(tool: &str, about: &'static str) -> (String, &'static str) {
    match russian().get(tool) {
        Some((name, text)) if crate::i18n::language() == "ru" => ((*name).to_string(), text),
        _ => (label(tool), about),
    }
}

fn title(tool: &str) -> String {
    named(tool, "").0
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
    app.command.form = Some(Form { tool: spec.name, about: named(spec.name, spec.description).1, reads: spec.read_only, inputs, result: String::new() });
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

/// The search box and the command form, drawn over everything else.
pub fn show(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let frame = app.skin.window();
    if app.command.open {
        let mut run: Option<Result<Action, &'static str>> = None;
        let mut close = false;
        egui::Window::new("command-search").title_bar(false).frame(frame).resizable(false).collapsible(false).anchor(egui::Align2::CENTER_TOP, [0.0, 90.0]).show(&ctx, |ui| {
            ui.set_width(520.0);
            let field = ui.add(egui::TextEdit::singleline(&mut app.command.query).hint_text(tr("cmd-hint")).desired_width(f32::INFINITY));
            // The keyboard stays in the search while it is open.
            field.request_focus();
            app.command.focus = false;
            if field.changed() {
                app.command.cursor = 0;
            }
            let words: Vec<String> = app.command.query.to_lowercase().split_whitespace().map(str::to_owned).collect();
            let fits = |hay: &str| words.iter().all(|w| hay.contains(w.as_str()));
            let mut rows: Vec<(String, String, Result<Action, &'static str>)> = Vec::new();
            for (key, action) in ACTIONS {
                let label = tr(key);
                if fits(&label.to_lowercase()) {
                    rows.push((label, String::new(), Ok(action)));
                }
            }
            for spec in gp_kernel::api::tools() {
                if HIDDEN.contains(&spec.name) {
                    continue;
                }
                let (name, about) = named(spec.name, spec.description);
                // The English name is found in every language.
                if fits(&format!("{} {} {} {}", name.to_lowercase(), about.to_lowercase(), spec.name.replace('_', " "), spec.description.to_lowercase())) {
                    rows.push((format!("{name}…"), about.to_string(), Err(spec.name)));
                }
            }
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
                for (i, (label, about, what)) in rows.iter().enumerate() {
                    let chosen = i == app.command.cursor;
                    let row = ui.selectable_label(chosen, label.as_str());
                    if chosen && (up || down) {
                        row.scroll_to_me(None);
                    }
                    let row = if about.is_empty() { row } else { row.on_hover_text(about.as_str()) };
                    if row.clicked() || (chosen && enter) {
                        run = Some(*what);
                    }
                }
                });
            });
        });
        if let Some(what) = run {
            app.command.open = false;
            match what {
                Ok(action) => action(app, &ctx),
                Err(tool) => open_form(app, tool, &json!({})),
            }
        } else if close {
            app.command.open = false;
        }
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
        for (key, _) in ACTIONS {
            assert_ne!(tr(key), key, "no text for {key}");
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
}
