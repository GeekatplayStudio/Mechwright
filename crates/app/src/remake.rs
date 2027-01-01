//! Parts that a form made, opened in that form again: their numbers are
//! changed and the parts are made again in their place.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::recipe::Recipe;
use gp_kernel::scene::{Document, Id, Part};
use serde_json::{Map, Value, json};

use crate::app::App;
use crate::forms::{Body, Form, Job};
use crate::forms_table::{Ctl, Does, Field, SPECS, Spec, Values};
use crate::i18n::{tr, trf};
use crate::skin::Skin;
use crate::variables::Sums;

/// The command that does it.
pub const TOOL: &str = "change_made";

/// Which parts a form changes.
pub struct Remake {
    part: Id,
    recipe: Id,
    /// They do not stand where they were made, so places in them cannot be
    /// said by points of the world.
    moved: bool,
    /// The names of those that were changed since, which would be lost.
    by_hand: Vec<String>,
    /// Do it even so.
    anyway: bool,
    /// The parts of the set when that was looked at.
    seen: Vec<Part>,
    /// Numbers that nobody gave: the form shows its usual ones.
    open: Vec<&'static str>,
}

fn parts(doc: &Document, recipe: Id) -> Vec<Part> {
    let Some(r) = doc.recipes.iter().find(|r| r.id == recipe) else { return Vec::new() };
    doc.made_by(r).into_iter().filter_map(|id| doc.part(id)).cloned().collect()
}

/// The form that a recipe came from. One that a script made has the form
/// that suits it best: several share one tool.
fn spec_of(recipe: &Recipe) -> Option<&'static Spec> {
    let (tool, args) = (recipe.tool.as_str(), &recipe.args);
    if let Some(own) = recipe.form.as_deref().and_then(crate::forms_table::find).filter(|s| s.tool == tool) {
        return Some(own);
    }
    let fixed = |s: &Spec| {
        let usual = crate::forms_table::usual(s.key);
        let mut n = 0;
        for f in s.fields.iter().filter(|f| matches!(f.ctl, Ctl::Fixed | Ctl::Choice(_))) {
            let same = usual.get(f.name) == args.get(f.name);
            if !same && f.ctl == Ctl::Fixed {
                return None;
            }
            n += usize::from(same);
        }
        Some(n)
    };
    let kind = |s: &Spec| s.fields.iter().find_map(|f| if let (Ctl::Component(kinds), Some(id)) = (f.ctl, args.get(f.name).and_then(Value::as_str)) { Some(crate::components::is_one_of(id, kinds)) } else { None }).unwrap_or(true);
    let can: Vec<&Spec> = SPECS.iter().filter(|s| s.tool == tool && s.does == Does::Adds && kind(s)).collect();
    can.iter().filter_map(|s| Some((fixed(s)?, *s))).max_by_key(|(n, s)| (*n, std::cmp::Reverse(SPECS.iter().position(|x| x.key == s.key)))).map(|x| x.1)
}

/// The recipe of the chosen parts, when they have one in common that a form
/// can show.
fn chosen(app: &App) -> Option<(Id, &'static Spec)> {
    let first = app.doc.recipe_of(*app.selection.first()?)?;
    let all = app.selection.iter().all(|id| app.doc.recipe_of(*id).is_some_and(|r| r.id == first.id));
    let spec = spec_of(first).filter(|_| all)?;
    // A form that asks for nothing but a colour has nothing to change.
    spec.fields.iter().any(|f| !matches!(f.ctl, Ctl::Color | Ctl::Fixed)).then_some((first.id, spec))
}

/// Why it cannot be done with what is chosen.
pub fn why_not(app: &App) -> Option<String> {
    chosen(app).is_none().then(|| tr(if app.selection.is_empty() { "why-select-any" } else { "why-not-made" }))
}

/// Open the form the chosen parts were made with.
pub fn open(app: &mut App) {
    let Some((id, spec)) = chosen(app) else { return };
    let Some(recipe) = app.doc.recipes.iter().find(|r| r.id == id).cloned() else { return };
    let Some(part) = app.selection.first().copied() else { return };
    crate::forms::open(app, spec.key);
    let Some(form) = app.form.as_mut() else { return };
    let Body::Fields(_, v) = &mut form.body else { return };
    let mut values = crate::forms_table::usual(spec.key).as_object().cloned().unwrap_or_default();
    let args = recipe.args.as_object().cloned().unwrap_or_default();
    // A number that was typed for a gap is no kind of fit.
    if spec.fields.iter().any(|f| f.ctl.gap().is_some() && args.contains_key(f.name)) {
        values.remove("fit");
    }
    values.extend(args.iter().filter(|(k, _)| k.as_str() != crate::forms::WHERE).map(|(k, v)| (k.clone(), v.clone())));
    *v = values;
    form.sums = recipe.formulas.iter().map(|f| (f.field.clone(), f.text.clone())).collect();
    form.pick = None;
    let mut remake = Remake { part, recipe: id, moved: recipe.pieces.iter().any(|p| !p.path.is_empty() || app.doc.part(p.part).is_some_and(|q| q.transform != p.at)), by_hand: Vec::new(), anyway: false, seen: Vec::new(), open: Vec::new() };
    remake.open = spec.fields.iter().filter(|f| !f.auto && !remake.leaves_out(spec, f) && f.ctl != Ctl::Fixed && spec.shows(f, v) && !args.contains_key(f.name) && v.get(f.name).is_some_and(|x| !x.is_null() && x.as_str() != Some(""))).map(|f| f.label).collect();
    form.remake = Some(remake);
}

/// The answer as the tool itself gives it, for the lines under the form.
pub fn said(answer: Value) -> Value {
    answer.get("answer").cloned().unwrap_or(answer)
}

/// Look whether the parts are there still, and were not changed by hand.
/// False when there is nothing left to change: the form is closed.
pub fn tick(app: &App, form: &mut Form) -> bool {
    let Some(r) = &mut form.remake else { return true };
    let now = parts(&app.doc, r.recipe);
    if now.is_empty() {
        return false;
    }
    if r.seen != now {
        let hand = app.doc.recipes.iter().find(|x| x.id == r.recipe).map(|x| app.doc.changed_since(x)).unwrap_or_default();
        r.by_hand = now.iter().filter(|p| hand.contains(&p.id)).map(|p| p.name.clone()).collect();
        if !now.iter().any(|p| p.id == r.part) && app.doc.recipe_of(r.part).is_none() {
            r.part = now[0].id;
        }
        r.seen = now;
    }
    true
}

fn same(a: &Value, b: &Value) -> bool {
    a == b || a.as_f64().zip(b.as_f64()).is_some_and(|(a, b)| (a - b).abs() < 1e-9)
}

impl Remake {
    /// What the form does not ask for here: a colour and what has to do with
    /// other parts.
    pub fn leaves_out(&self, spec: &Spec, f: &Field) -> bool {
        match f.ctl {
            Ctl::Color | Ctl::Part | Ctl::Parts | Ctl::TurningPart | Ctl::Gear | Ctl::SpringPart | Ctl::DrawnPart | Ctl::Joint | Ctl::LinkedJoint => true,
            Ctl::Point | Ctl::Points(_) | Ctl::Way => self.moved,
            _ => spec.tool == "add_component" && f.name == "mount",
        }
    }

    pub fn wrong(&self) -> Option<(&'static str, String)> {
        (!self.by_hand.is_empty() && !self.anyway).then(|| ("", tr("remake-tick-first")))
    }

    /// What is to be known before the numbers.
    pub fn show(&mut self, ui: &mut Ui, skin: &Skin) {
        if !self.by_hand.is_empty() {
            ui.add(egui::Label::new(RichText::new(format!("{}  {}", icon::WARNING, trf("remake-by-hand", &[&self.by_hand.join(", ")]))).color(skin.warning)).wrap());
            crate::ui::checkbox(ui, &mut self.anyway, tr("remake-anyway"));
            ui.add_space(4.0);
        }
        if !self.open.is_empty() {
            ui.add(egui::Label::new(RichText::new(trf("remake-usual", &[&crate::ui::names(&self.open)])).color(skin.muted).small()).wrap());
            ui.add_space(4.0);
        }
    }
}

/// What is told to the program: the numbers that are others now.
pub fn job(app: &App, r: &Remake, spec: &'static Spec, v: &Values, sums: &Sums) -> Option<Job> {
    let recipe = app.doc.recipes.iter().find(|x| x.id == r.recipe)?;
    let was = |name: &str| recipe.args.get(name);
    let mut args = Map::new();
    let mut tell = |name: &str, now: Option<&Value>, always: bool| {
        let now = now.filter(|x| !x.is_null() && x.as_str() != Some(""));
        match (now, was(name)) {
            (Some(n), Some(w)) if same(n, w) && !always => {}
            (Some(n), _) => drop(args.insert(name.to_owned(), n.clone())),
            (None, Some(_)) => drop(args.insert(name.to_owned(), Value::Null)),
            (None, None) => {}
        }
    };
    // What is drawn on the photo is known by all that was asked.
    let all = spec.key == crate::forms_photo::KEY;
    // Two fields can stand for one number, each at its time.
    let shows = |name: &str| spec.fields.iter().any(|f| f.name == name && spec.shows(f, v));
    for f in spec.fields.iter().filter(|f| !r.leaves_out(spec, f) && !sums.contains_key(f.name)) {
        let shown = spec.shows(f, v);
        if !shown && shows(f.name) {
            continue;
        }
        let now = v.get(f.name).filter(|_| shown);
        if f.ctl.gap().is_some() {
            // The kind of fit goes along with its number.
            let fit = v.get("fit").filter(|x| shown && x.is_string());
            let other = |a: Option<&Value>, b: Option<&Value>| match (a, b) {
                (Some(a), Some(b)) => !same(a, b),
                (None, None) => false,
                _ => true,
            };
            let new = other(now, was(f.name)) || other(fit, was("fit"));
            tell(f.name, now, new);
            tell("fit", fit, new);
        } else {
            tell(f.name, now, all);
        }
    }
    if crate::forms_table::wants_nozzle(spec.tool) {
        tell("nozzle", v.get("nozzle"), false);
    }
    let mut formulas = Map::new();
    for f in &recipe.formulas {
        if !sums.contains_key(&f.field) {
            formulas.insert(f.field.clone(), json!(""));
        }
    }
    for (k, text) in sums {
        if shows(k) && !recipe.formulas.iter().any(|f| f.field == *k && f.text == *text) {
            formulas.insert(k.clone(), json!(text));
        }
    }
    let mut told = json!({"id": r.part, "args": args});
    if !formulas.is_empty() {
        told["formulas"] = Value::Object(formulas);
    }
    if r.anyway {
        told["anyway"] = json!(true);
    }
    Some(Job::Tool(TOOL, told, app.settings.print.conditions(), Sums::new()))
}

/// The name of a number in the form the parts were made with.
pub fn called(r: &Recipe, field: &str) -> String {
    spec_of(r).and_then(|s| s.fields.iter().find(|f| f.name == field)).map_or_else(|| field.to_owned(), |f| tr(f.label))
}

/// Numbers of forms that follow variables: a part that was made with it,
/// the name of the number, and what it follows.
pub fn followers(doc: &Document) -> Vec<(Id, String, String)> {
    let first = |r: &Recipe| doc.made_by(r).first().copied();
    doc.recipes.iter().filter_map(|r| Some((first(r)?, r))).flat_map(|(id, r)| r.formulas.iter().map(move |f| (id, called(r, &f.field), f.text.clone()))).collect()
}

/// A variable was changed: what was changed by hand did not go along, and
/// follows it no more.
pub fn tell_left(app: &mut App, before: &Document) {
    for r in before.recipes.iter().filter(|r| !r.formulas.is_empty()) {
        if app.doc.recipes.iter().any(|n| n.id == r.id && n.formulas.is_empty()) {
            let name = app.doc.made_by(r).first().and_then(|id| app.doc.part(*id)).map_or_else(String::new, |p| p.name.clone());
            app.toast(trf("remake-let-go", &[&name]), crate::app::ToastKind::Info);
        }
    }
}

/// In Properties: the way back into the form.
pub fn button(app: &mut App, ui: &mut Ui) {
    let Some((_, spec)) = chosen(app) else { return };
    let name = tr(spec.key).trim_end_matches('…').to_owned();
    if ui.button(format!("{}  {}", icon::NOTE_PENCIL, tr("modify-made"))).on_hover_text(trf("modify-made-hint", &[&name])).clicked() {
        open(app);
    }
}
