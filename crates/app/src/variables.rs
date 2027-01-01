//! Named numbers: the window that lists them, and the number fields of
//! Properties, which can follow one.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui::{self, Align, Layout, Response, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::formula;
use gp_kernel::scene::{Document, Id};
use gp_kernel::sizes::Field;
use gp_kernel::variables::{Use, Why};

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};
use crate::number;

/// A name or a value that is being typed.
struct Edit {
    id: Id,
    name: bool,
    text: String,
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    edit: Option<Edit>,
    new_name: String,
    new_value: String,
    /// Why the last thing that was typed is not so.
    wrong: Option<String>,
    /// The name that was not known, and when that was said.
    told: Option<(String, f64)>,
    /// What a variant is to be called.
    variant: String,
    /// The files of all variants, while they are written.
    writing: Option<Receiver<Result<usize, String>>>,
}

/// Why something is refused, in the user's language.
pub fn why(w: &Why) -> String {
    let n = crate::changes::number;
    match w {
        Why::Name(name) => trf("var-no-name", &[name]),
        Why::Taken(name) => trf("var-no-taken", &[name]),
        Why::Text(text) => trf("var-no-text", &[text]),
        Why::Unknown(name) => trf("var-unknown", &[name]),
        Why::Circle(name) => trf("var-no-circle", &[name]),
        Why::Limits { part, field, value, low, high } => trf("var-no-limits", &[part, &called(*field), &n(*value), low, high]),
        Why::Unbuilt { part, why } => trf("var-no-build", &[part, why]),
        Why::NoField => tr("var-no-field"),
        Why::Many => tr("var-no-more"),
        Why::VariantName(_) => tr("variant-no-name"),
        Why::TakenVariant(name) => trf("variant-no-taken", &[name]),
        Why::NoVariant(name) => trf("variant-unknown", &[name]),
        Why::NoVariables => tr("variant-no-variables"),
    }
}

/// The name of a field as Properties shows it.
pub fn called(field: Field) -> String {
    let axis = |a: usize| ["X", "Y", "Z"][a];
    match field {
        Field::Size(s) => tr(crate::panels::name_of(s)),
        Field::Wall => tr("label-wall"),
        Field::Place(a) => axis(a).to_owned(),
        Field::Turn(a) => format!("{} {}", tr("props-rotation"), axis(a)),
        Field::Form(i) => crate::panels::form_name(i),
        Field::Rule(i) => trf("var-rule", &[&(i + 1)]),
        Field::Hole(i) => trf("var-hole", &[&(i + 1)]),
        Field::Round(i) => trf("var-round", &[&(i + 1)]),
    }
}

/// What the fields of one section of Properties follow, and what was typed
/// into them in this frame.
///
/// An empty one, as in a form, takes a name for the value it has now.
#[derive(Default)]
pub struct Book {
    keeps: bool,
    follows: Vec<(Field, String)>,
    typed: Vec<(Field, Option<String>)>,
}

impl Book {
    /// For parts that are shown together, or for one piece of a part: a
    /// formula counts when it is the same in all.
    pub fn of(doc: &Document, ids: &[Id], path: &[usize]) -> Book {
        let parts: Vec<_> = ids.iter().filter_map(|id| doc.part(*id)).collect();
        let text = |p, f| gp_kernel::variables::formula(p, path, f);
        let follows = Field::all().filter_map(|f| {
            let first = text(*parts.first()?, f)?;
            parts.iter().all(|p| text(p, f) == Some(first)).then(|| (f, first.to_owned()))
        });
        Book { keeps: true, follows: follows.collect(), typed: Vec::new() }
    }

    /// For one number that is kept elsewhere than in a part.
    pub fn of_one(field: Field, formula: Option<&str>) -> Book {
        Book { keeps: true, follows: formula.map(|f| (field, f.to_owned())).into_iter().collect(), typed: Vec::new() }
    }

    /// What was typed into it: a formula, or a plain number in its place.
    pub fn taken(mut self) -> Option<Option<String>> {
        self.typed.pop().map(|t| t.1)
    }

    pub fn formula(&self, field: Field) -> Option<&str> {
        self.follows.iter().find(|f| f.0 == field).map(|f| f.1.as_str())
    }

    /// Show a number field that can follow a formula. `add` is given the
    /// formula, and whether it is being typed just now. True when a formula
    /// was typed: then the number that came out is not the one to take.
    pub fn show(&mut self, ui: &mut Ui, field: Field, add: impl FnOnce(&mut Ui, Option<&str>, bool) -> Response) -> (Response, bool) {
        let key = ui.scope_id().with(("follows", field.name()));
        let editing = ui.data(|d| d.get_temp::<egui::Id>(key)).is_some_and(|id| ui.memory(|m| m.has_focus(id)));
        if !self.keeps {
            return (add(ui, None, editing), false);
        }
        number::typed();
        let own = self.formula(field).map(str::to_owned);
        let plain = ui.visuals().override_text_color;
        if own.is_some() {
            ui.visuals_mut().override_text_color = Some(ui.visuals().hyperlink_color);
        }
        let response = add(ui, own.as_deref(), editing);
        ui.visuals_mut().override_text_color = plain;
        ui.data_mut(|d| d.insert_temp(key, response.id));
        // A click selects all of the formula, not as many letters as the
        // number had digits.
        if let Some(text) = own.as_ref().filter(|_| response.clicked() || response.gained_focus()) && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id) {
            use egui::text::{CCursor, CCursorRange};
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::default(), CCursor::new(text.chars().count()))));
            state.store(ui.ctx(), response.id);
        }
        let response = match &own {
            Some(text) => response.on_hover_text(trf("var-follows", &[text])),
            None => response,
        };
        let mut named = false;
        match number::typed() {
            Some(t) if t.named => {
                named = true;
                if own.as_ref() != Some(&t.text) {
                    self.typed.push((field, Some(t.text)));
                }
            }
            Some(_) if own.is_some() => self.typed.push((field, None)),
            _ => {}
        }
        (response, named)
    }

    /// A length that can follow a formula, in a form.
    pub fn mm(&mut self, ui: &mut Ui, field: Field, value: &mut f64) -> Response {
        self.number(ui, field, value, (" mm", 0.1, 3), 0.0..=100_000.0)
    }

    /// Any number that can follow a formula: its unit, how fast it is
    /// dragged and how many decimals it shows.
    pub fn number(&mut self, ui: &mut Ui, field: Field, value: &mut f64, (unit, speed, decimals): (&str, f64, usize), range: std::ops::RangeInclusive<f64>) -> Response {
        let before = *value;
        let (response, named) = self.show(ui, field, |ui, formula, editing| {
            let speed = if formula.is_some() { 0.0 } else { speed };
            let mut drag = if field.is_length() && unit != "°" { number::mm(value) } else { number::plain(value) }.speed(speed).range(range).max_decimals(decimals).suffix(crate::i18n::units(unit)).update_while_editing(false);
            if let Some(text) = formula {
                let text = text.to_owned();
                drag = drag.prefix("= ").custom_formatter(move |v, _| if editing { text.clone() } else { crate::panels::trimmed(v, decimals) });
            }
            ui.add(drag)
        });
        if named {
            *value = before;
        }
        response
    }

    /// What was typed takes effect, in every one of the parts or in none.
    pub fn write(self, app: &mut App, ids: &[Id], path: &[usize]) {
        for (field, text) in self.typed {
            let before = app.doc.clone();
            for id in ids {
                let done = match &text {
                    Some(text) => app.doc.follow_formula(*id, path, field, text, &app.fonts),
                    None => {
                        app.doc.stop_following(*id, path, field);
                        Ok(())
                    }
                };
                if let Err(w) = done {
                    app.doc = before;
                    app.toast(why(&w), ToastKind::Info);
                    break;
                }
            }
        }
    }
}

/// The formulas that numbers of a form follow, by the name of the number.
pub type Sums = std::collections::BTreeMap<String, String>;

/// A number in a form. A name typed into it is kept, so that the number
/// follows it. True when the number is another one now.
pub fn in_form(ui: &mut Ui, name: &str, sums: &mut Sums, value: &mut f64, (unit, speed, decimals): (&str, f64, usize), range: std::ops::RangeInclusive<f64>) -> bool {
    // Any field will do: the book has only this one.
    let mut book = Book::of_one(Field::Wall, sums.get(name).map(String::as_str));
    let changed = ui.push_id(name, |ui| {
        book.show(ui, Field::Wall, |ui, formula, editing| {
            let mut drag = number::in_unit(value, if decimals == 0 { "#" } else { unit }).speed(if formula.is_some() { 0.0 } else { speed }).range(range).max_decimals(decimals).suffix(crate::i18n::units(unit));
            if let Some(text) = formula {
                let text = text.to_owned();
                drag = drag.prefix("= ").custom_formatter(move |v, _| if editing { text.clone() } else { crate::panels::trimmed(v, decimals) });
            }
            ui.add(drag)
        }).0.changed()
    }).inner;
    match book.taken() {
        Some(Some(text)) => drop(sums.insert(name.to_owned(), text)),
        Some(None) => drop(sums.remove(name)),
        None => {}
    }
    changed
}

/// The numbers of a form that follow variables, as those are now.
pub fn work_out(doc: &Document, sums: &mut Sums, v: &mut crate::forms_table::Values) {
    if sums.is_empty() {
        return;
    }
    let values = doc.values();
    sums.retain(|name, text| match values.value(text, true).or_else(|_| values.value(text, false)) {
        Ok(n) => {
            if v.get(name).and_then(serde_json::Value::as_f64) != Some(n) {
                v.insert(name.clone(), if n.fract() == 0.0 { serde_json::json!(n as i64) } else { serde_json::json!(n) });
            }
            true
        }
        // The variable is gone: the number stays.
        Err(_) => false,
    });
}

/// Once a frame: every number field knows the variables, and a name that was
/// typed and is none is told.
pub fn tick(app: &mut App) {
    let values = app.doc.values();
    number::know(app.doc.variables.iter().filter_map(|v| Some((v.name.clone(), values.get(&v.name)?))).collect());
    // A field reads its text twice when it is left.
    let now = app.wake.input(|i| i.time);
    if let Some(name) = number::unknown() && !app.variables.told.take().is_some_and(|(n, at)| n == name && now - at < 1.0) {
        app.variables.told = Some((name.clone(), now));
        app.toast(trf("var-unknown", &[&name]), ToastKind::Info);
    }
}

/// An edit is finished: what follows a variable has its value, and what was
/// changed by hand is let go of, which is said.
pub fn settle(app: &mut App) {
    let gone = app.doc.settle();
    // A copy stands where it was put, and nobody expects anything else.
    let told: Vec<&Use> = gone.iter().filter(|u| app.committed().part(u.part).is_some()).collect();
    if let Some(u) = told.first() {
        let name = app.doc.part(u.part).map_or_else(String::new, |p| p.name.clone());
        let mut text = trf("var-let-go", &[&name, &called(u.field), &u.text]);
        if told.len() > 1 {
            text = format!("{text} {}", trf("var-let-go-more", &[&(told.len() - 1)]));
        }
        app.toast(text, ToastKind::Info);
    }
}

fn uses(text: &str, name: &str) -> bool {
    formula::names(text).iter().any(|n| formula::same(n, name))
}

/// What the window asks for, done after it is drawn.
enum Ask {
    Value(String, String),
    Name(String, String),
    Delete(String),
    Select(Vec<Id>),
    Add,
    Keep,
    Use(String),
    Forget(String),
    Export,
}

/// Every variant as a file of its own, in the format that was exported last.
fn export(app: &mut App, state: &mut State) {
    let Some(folder) = rfd::FileDialog::new().set_title(tr("variant-export")).pick_folder() else { return };
    write_all(app, state, folder);
}

fn write_all(app: &App, state: &mut State, folder: std::path::PathBuf) {
    let (tell, answer) = channel();
    let (doc, title, format, wake) = (app.doc.clone(), app.stem(), format(app), app.wake.clone());
    std::thread::spawn(move || {
        let mut session = gp_kernel::api::Session::new(Box::new(crate::forms::Fonts), Vec::new());
        session.doc = doc;
        let made = session.call("export_variants", &serde_json::json!({"folder": folder, "title": title, "format": format}));
        let _ = tell.send(made.map(|m| m["files"].as_array().map_or(0, Vec::len)).map_err(|e| e.to_string()));
        wake.request_repaint();
    });
    state.writing = Some(answer);
}

#[cfg(test)]
pub fn write_to(app: &mut App, folder: std::path::PathBuf) {
    let mut state = std::mem::take(&mut app.variables);
    write_all(app, &mut state, folder);
    app.variables = state;
}

/// The format of the files of the variants.
fn format(app: &App) -> &'static str {
    gp_kernel::export::Format::from_extension(&app.settings.export.format).map_or("3mf", |f| f.extension())
}

/// Say when the files of the variants are written.
fn written(app: &mut App) {
    let Some(answer) = &app.variables.writing else { return };
    let done = match answer.try_recv() {
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => Err(tr("variant-stopped")),
        Ok(done) => done,
    };
    app.variables.writing = None;
    match done {
        Ok(files) => app.toast(trf("variant-exported", &[&files]), ToastKind::Good),
        Err(e) => app.fail(trf("toast-save-failed", &[&e])),
    }
}

/// The part of the window for one design in several sizes.
fn variants(app: &App, ui: &mut Ui, state: &mut State, ask: &mut Option<Ask>) {
    let skin = &app.skin;
    let all = &app.doc.variants;
    let now = app.doc.variant_in_use();
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("variants")).strong());
        ui.label(RichText::new(tr("variants-how")).color(skin.muted).small());
    });
    ui.horizontal(|ui| {
        let shown = now.map_or_else(|| tr(if all.is_empty() { "variants-none" } else { "variant-own" }), |v| v.name.clone());
        ui.add_enabled_ui(!all.is_empty(), |ui| {
            let list = egui::ComboBox::from_id_salt("variant").selected_text(shown).width(170.0).show_ui(ui, |ui| {
                for v in all {
                    let values: Vec<String> = v.values.iter().map(|(name, text)| format!("{name} = {text}")).collect();
                    if ui.selectable_label(now.is_some_and(|n| n.id == v.id), &v.name).on_hover_text(values.join("\n")).clicked() {
                        *ask = Some(Ask::Use(v.name.clone()));
                    }
                }
            });
            list.response.accessible_name(tr("variant-use"));
        });
        let bin = ui.add_enabled(now.is_some(), egui::Button::new(icon::TRASH).frame(false)).on_disabled_hover_text(tr("variant-delete-needs"));
        if crate::access::tip(bin, now.map_or_else(|| tr("variant-delete"), |v| crate::access::of(&v.name, &tr("variant-delete")))).clicked() && let Some(v) = now {
            *ask = Some(Ask::Forget(v.name.clone()));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let busy = state.writing.is_some();
            let why = tr(if busy { "variant-writing" } else { "variant-export-needs" });
            let hint = trf("variant-export-hint", &[&format(app).to_uppercase()]);
            if ui.add_enabled(!busy && !all.is_empty(), egui::Button::new(format!("{}  {}", icon::EXPORT, tr("variant-export")))).on_hover_text(hint).on_disabled_hover_text(why).clicked() {
                *ask = Some(Ask::Export);
            }
        });
    });
    ui.horizontal(|ui| {
        let field = ui.add(egui::TextEdit::singleline(&mut state.variant).hint_text(tr("variant-example")).desired_width(170.0)).accessible_name(tr("variant-name"));
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let name = state.variant.trim();
        let again = app.doc.variant(name).is_some();
        let why = if app.doc.variables.is_empty() { Some("variant-no-variables") } else if name.is_empty() { Some("variant-no-name") } else { None };
        let button = ui.add_enabled(why.is_none(), egui::Button::new(tr(if again { "variant-again" } else { "variant-keep" })));
        let button = button.on_hover_text(tr("variant-keep-hint")).on_disabled_hover_text(tr(why.unwrap_or("variant-keep-hint")));
        if why.is_none() && (button.clicked() || enter) {
            *ask = Some(Ask::Keep);
        }
    });
}

pub fn show(app: &mut App, ui: &mut Ui) {
    written(app);
    if !app.variables.open {
        return;
    }
    let skin = app.skin.clone();
    let (values, followers) = (app.doc.values(), app.doc.followers());
    let made = crate::remake::followers(&app.doc);
    let list = app.doc.variables.clone();
    let names: Vec<(Id, String)> = app.doc.parts.iter().map(|p| (p.id, p.name.clone())).collect();
    let mut state = std::mem::take(&mut app.variables);
    let mut ask = None;
    let mut open = true;
    let title = format!("{}  {}", icon::FUNCTION, tr("edit-variables").trim_end_matches('…'));
    let window = egui::Window::new(title).id(egui::Id::unique("variables-window"));
    window.default_pos(app.dialog_pos()).frame(skin.window()).collapsible(false).resizable(false).open(&mut open).show(ui.ctx(), |ui| crate::access::kept(ui, "variables", |ui| {
        let room = ui.ctx().content_rect();
        let wide = 500.0f32.min(room.width() - 60.0);
        ui.set_width(wide);
        ui.horizontal_top(|ui| {
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                crate::ui::help_button(ui, "variables", &tr("edit-variables"));
                ui.with_layout(Layout::top_down(Align::Min), |ui| ui.add(egui::Label::new(RichText::new(tr("var-how")).color(skin.muted).small()).wrap()));
            });
        });
        ui.add_space(4.0);
        let gap = ui.spacing().item_spacing.x;
        let bin = ui.spacing().interact_size.y + gap;
        // Name, what was typed, what it comes to, who uses it.
        let free = wide - bin - 4.0 * gap - ui.spacing().scroll.bar_width - 6.0;
        let wides = [free * 0.27, free * 0.33, free * 0.19, free * 0.21];
        let cell = |ui: &mut Ui, i: usize, add: &mut dyn FnMut(&mut Ui)| {
            ui.allocate_ui_with_layout(egui::vec2(wides[i], ui.spacing().interact_size.y), Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(wides[i]);
                add(ui);
            });
        };
        ui.horizontal(|ui| {
            for (i, key) in ["var-name", "var-value", "var-comes-to", "var-used"].into_iter().enumerate() {
                cell(ui, i, &mut |ui| drop(ui.label(RichText::new(tr(key)).weak().small())));
            }
        });
        // Always the same height, however many there are.
        let high = 190.0f32.min(room.height() - 350.0).max(90.0);
        egui::ScrollArea::vertical().id_salt("variables-list").max_height(high).min_scrolled_height(high).auto_shrink([false, false]).show(ui, |ui| {
            if list.is_empty() {
                ui.label(RichText::new(tr("var-none")).color(skin.muted));
            }
            for v in &list {
                ui.push_id(v.id, |ui| ui.horizontal(|ui| {
                    for name in [true, false] {
                        let now = if name { &v.name } else { &v.text };
                        cell(ui, usize::from(!name), &mut |ui| {
                            let mut text = match &state.edit {
                                Some(e) if e.id == v.id && e.name == name => e.text.clone(),
                                _ => now.clone(),
                            };
                            let about = crate::access::of(&v.name, &tr(if name { "var-name" } else { "var-value" }));
                            let field = ui.add(egui::TextEdit::singleline(&mut text).desired_width(ui.available_width())).accessible_name(about);
                            if field.has_focus() || field.changed() {
                                state.edit = Some(Edit { id: v.id, name, text });
                            }
                            // It counts when the field is left, so it is one
                            // step to undo.
                            if field.lost_focus() && let Some(e) = state.edit.take_if(|e| e.id == v.id && e.name == name) {
                                let typed = e.text.trim().to_owned();
                                if !ui.input(|i| i.key_pressed(egui::Key::Escape)) && !typed.is_empty() && typed != *now {
                                    ask = Some(if name { Ask::Name(v.name.clone(), typed) } else { Ask::Value(v.name.clone(), typed) });
                                } else {
                                    state.wrong = None;
                                }
                            }
                        });
                    }
                    cell(ui, 2, &mut |ui| {
                        let value = values.get(&v.name).map_or_else(|| "?".to_owned(), |v| crate::panels::trimmed(v, 3));
                        // A plain number has been said already.
                        if value != v.text {
                            ui.add(egui::Label::new(RichText::new(format!("= {value}")).color(skin.muted)).truncate());
                        }
                    });
                    cell(ui, 3, &mut |ui| {
                        let own = followers.iter().filter(|u| uses(&u.text, &v.name)).map(|u| (u.part, called(u.field), u.text.as_str()));
                        let mine: Vec<(Id, String, &str)> = own.chain(made.iter().filter(|m| uses(&m.2, &v.name)).map(|m| (m.0, m.1.clone(), m.2.as_str()))).collect();
                        let mut told: Vec<String> = mine.iter().take(12).map(|(id, field, text)| {
                            let part = names.iter().find(|n| n.0 == *id).map_or("", |n| n.1.as_str());
                            format!("{part}: {field} = {text}")
                        }).collect();
                        if mine.len() > 12 {
                            told.push("…".into());
                        }
                        told.extend(list.iter().filter(|o| uses(&o.text, &v.name)).map(|o| format!("{} = {}", o.name, o.text)));
                        if told.is_empty() {
                            ui.label(RichText::new(tr("var-unused")).color(skin.muted).small());
                        } else if ui.add_enabled(!mine.is_empty(), egui::Button::new(trf("var-uses", &[&told.len().max(mine.len())])).truncate()).on_hover_text(format!("{}\n{}", told.join("\n"), tr("var-select"))).on_disabled_hover_text(told.join("\n")).clicked() {
                            ask = Some(Ask::Select(mine.iter().map(|m| m.0).collect()));
                        }
                    });
                    let button = ui.add(egui::Button::new(icon::TRASH).frame(false));
                    if crate::access::tip(button, crate::access::of(&v.name, &tr("var-delete"))).clicked() {
                        ask = Some(Ask::Delete(v.name.clone()));
                    }
                }));
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            let mut enter = false;
            for (i, (text, hint, key)) in [(&mut state.new_name, tr("var-example"), "var-name"), (&mut state.new_value, "2".to_owned(), "var-value")].into_iter().enumerate() {
                cell(ui, i, &mut |ui| {
                    let field = ui.add(egui::TextEdit::singleline(&mut *text).hint_text(hint.as_str()).desired_width(ui.available_width())).accessible_name(crate::access::of(&tr("var-new"), &tr(key)));
                    enter |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                });
                if i == 0 {
                    crate::access::start(ui);
                }
            }
            let ready = !state.new_name.trim().is_empty() && !state.new_value.trim().is_empty();
            let button = ui.add_enabled(ready, egui::Button::new(format!("{}  {}", icon::PLUS, tr("var-add")))).on_disabled_hover_text(tr("var-add-needs"));
            if ready && (button.clicked() || enter) {
                ask = Some(Ask::Add);
            }
        });
        ui.separator();
        variants(app, ui, &mut state, &mut ask);
        // Room for a reason is always there, so nothing moves when one comes.
        let line = ui.text_style_height(&egui::TextStyle::Small);
        ui.allocate_ui_with_layout(egui::vec2(wide, 2.0 * line + 4.0), Layout::top_down(Align::Min), |ui| {
            ui.set_min_height(2.0 * line + 4.0);
            if let Some(text) = &state.wrong {
                ui.add(egui::Label::new(RichText::new(format!("{}  {text}", icon::WARNING)).color(skin.warning).small()).wrap());
            }
        });
    }));
    state.open = open;
    let done = match ask {
        None => None,
        Some(Ask::Select(ids)) => {
            app.selection = ids;
            app.selection.sort_unstable();
            app.selection.dedup();
            None
        }
        Some(Ask::Value(name, text)) => {
            let before = app.doc.clone();
            let done = app.doc.set_variable(&name, &text, &app.fonts).map(drop);
            crate::remake::tell_left(app, &before);
            Some(done)
        }
        Some(Ask::Use(name)) => {
            let before = app.doc.clone();
            let done = app.doc.use_variant(&name, &app.fonts).map(drop);
            crate::remake::tell_left(app, &before);
            if done.is_ok() {
                // A change of it is kept under the same name.
                state.variant = name;
            }
            Some(done)
        }
        Some(Ask::Keep) => {
            let done = app.doc.save_variant(&state.variant, &[], &app.fonts).map(drop);
            if done.is_ok() {
                app.toast(trf("variant-kept", &[&state.variant.trim()]), ToastKind::Good);
            }
            Some(done)
        }
        Some(Ask::Forget(name)) => Some(app.doc.remove_variant(&name)),
        Some(Ask::Export) => {
            export(app, &mut state);
            None
        }
        Some(Ask::Name(name, to)) => Some(app.doc.rename_variable(&name, &to)),
        Some(Ask::Delete(name)) => Some(app.doc.remove_variable(&name).map(drop)),
        Some(Ask::Add) => Some(match app.doc.variable(&state.new_name) {
            Some(v) => Err(Why::Taken(v.name.clone())),
            None => app.doc.set_variable(&state.new_name, &state.new_value, &app.fonts).map(|_| {
                state.new_name.clear();
                state.new_value.clear();
            }),
        }),
    };
    if let Some(done) = done {
        state.wrong = done.err().map(|w| why(&w));
        if let Some(text) = &state.wrong {
            crate::access::say(app, text.clone());
        }
    }
    app.variables = state;
}
