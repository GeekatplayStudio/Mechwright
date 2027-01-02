//! Bought components in the window: choosing one by what people call it,
//! what is known about it in Properties, and the seat it needs in the part
//! that holds it.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::components::{self as kernel, Component};
use gp_kernel::devices::Accuracy;
use gp_kernel::glam::DVec3;
use gp_kernel::scene::{Document, Id, Part};
use gp_kernel::shape::Shape;
use serde_json::{Value, json};

use crate::app::{App, ToastKind};
use crate::forms_table::{Spec, Values};
use crate::i18n::{tr, trf};

/// What this kind of part is called.
pub fn kind_name(kind: &str) -> String {
    tr(&format!("component-{}", kind.replace('_', "-")))
}

/// Ball bearing 608, or Smooth shaft Ø8 × 120.
pub fn title(c: &Component, length: f64) -> String {
    format!("{} {}", kind_name(c.kind()), c.label(length))
}

/// Its main sizes, unless its name says them already.
fn sizes(c: &Component) -> String {
    match c.kind() {
        "shaft" | "magnet" | "profile" if !c.id.ends_with("-d") => String::new(),
        _ => crate::measure!("{} mm", c.size_text()),
    }
}

/// The form that adds a component of this kind.
pub fn form_of(c: &Component) -> &'static str {
    match c.kind() {
        "bearing" => "add-bearing",
        "linear_bearing" => "add-linear-bearing",
        "stepper" => "add-stepper",
        "gear_motor" => "add-gear-motor",
        "servo" => "add-servo",
        "shaft" => "add-shaft",
        "magnet" => "add-magnet",
        "profile" => "add-profile",
        _ => "add-lead-screw",
    }
}

/// A list of components to choose from, searched by typing when it is long.
/// Whether a component is of one of these kinds.
pub fn is_one_of(id: &str, kinds: &[&str]) -> bool {
    kernel::library().iter().any(|c| c.id == id && kinds.contains(&c.kind()))
}

pub fn chooser(ui: &mut Ui, skin: &crate::skin::Skin, salt: (&str, &str), kinds: &[&str], value: &mut Value) {
    let now = value.as_str().unwrap_or("").to_owned();
    let all: Vec<&Component> = kernel::library().iter().filter(|c| kinds.contains(&c.kind())).collect();
    let shown = all.iter().find(|c| c.id == now).map_or_else(|| tr("form-choose"), |c| c.name.clone());
    let query_id = ui.scope_id().with((salt, "query"));
    let long = all.len() > 8;
    let list = egui::ComboBox::from_id_salt(salt).width(ui.available_width() - 8.0).height(280.0).truncate().selected_text(shown);
    let open = list.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
        let mut query = ui.data(|d| d.get_temp::<String>(query_id));
        let fresh = query.is_none();
        let text = query.get_or_insert_default();
        let mut enter = false;
        if long {
            let field = ui.add(egui::TextEdit::singleline(text).hint_text(tr("component-search")).desired_width(220.0)).accessible_name(tr("component-search"));
            if fresh {
                field.request_focus();
            }
            enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        }
        let found: Vec<&Component> = if text.trim().is_empty() { all.clone() } else { kernel::search(text).into_iter().filter(|c| kinds.contains(&c.kind())).collect() };
        for (i, c) in found.iter().enumerate() {
            let mark = if c.accuracy == Accuracy::OfficialDrawing { "" } else { "  ≈" };
            let mut line = egui::text::LayoutJob::default();
            let font = |ui: &Ui| egui::TextStyle::Button.resolve(ui.style());
            line.append(&c.name, 0.0, egui::TextFormat::simple(font(ui), skin.text));
            line.append(&format!("{}{mark}", sizes(c)), 12.0, egui::TextFormat::simple(font(ui), skin.muted));
            let row = ui.selectable_label(c.id == now, line).on_hover_ui(|ui| crate::previews::tip(ui, skin, crate::previews::Of::Component(&c.id), egui_phosphor::regular::CUBE, &facts_line(c)));
            if row.clicked() || enter && i == 0 {
                *value = json!(c.id);
                ui.close();
            }
        }
        if found.is_empty() {
            ui.label(RichText::new(tr("cmd-none")).weak());
        }
        ui.data_mut(|d| d.insert_temp(query_id, query.unwrap_or_default()));
    });
    if open.inner.is_none() {
        // The next time it opens with everything in it.
        ui.data_mut(|d| d.remove::<String>(query_id));
    }
}

/// The sizes of a component by name, on one line.
fn facts_line(c: &Component) -> String {
    let list = c.numbers().into_iter().map(|(name, v)| format!("{} {}", tr(&format!("size-{}", name.replace('_', "-"))).to_lowercase(), crate::forms_answers::short(v)));
    crate::measure!("{}: {} mm", c.name, list.collect::<Vec<_>>().join(", "))
}

/// What is known about a component, in Properties. False when the part is
/// not one.
pub fn facts(ui: &mut Ui, part: &mut Part) -> bool {
    let Shape::Device(key) = &part.shape else { return false };
    let Some((c, mut length)) = kernel::resolve(key) else { return false };
    ui.label(RichText::new(title(c, length)).strong());
    egui::Grid::new(("component", &c.id)).num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        if c.is_stock() {
            ui.label(tr("label-length"));
            let field = crate::number::mm(&mut length).speed(0.5).range(kernel::LENGTHS[0]..=kernel::LENGTHS[1]).max_decimals(2).suffix(crate::i18n::units(" mm"));
            if ui.add(field).changed() {
                // The range of the field is that of the stock.
                let _ = kernel::set_length(part, length);
            }
            ui.end_row();
        }
        for (name, v) in c.numbers() {
            ui.label(tr(&format!("size-{}", name.replace('_', "-"))));
            ui.label(RichText::new(crate::measure!("{} mm", crate::forms_answers::short(v))).monospace());
            ui.end_row();
        }
    });
    if let Some(load) = c.load {
        ui.add(egui::Label::new(RichText::new(trf("component-load", &[&load.dynamic_n, &load.static_n])).small()).wrap()).on_hover_text(tr("component-load-hint"));
    }
    if let Some(n) = c.holds_n {
        ui.add(egui::Label::new(RichText::new(trf("component-holds", &[&crate::forms_answers::short(n)])).small()).wrap());
    }
    ui.label(RichText::new(tr(crate::library::accuracy_key(c.accuracy))).small()).on_hover_text(&c.source);
    if !c.notes.is_empty() {
        egui::CollapsingHeader::new(RichText::new(tr("device-notes")).small()).id_salt(("component-notes", &c.id)).show(ui, |ui| ui.label(RichText::new(&c.notes).weak().small()));
    }
    true
}

/// A component cuts the seat it needs into the part that holds it.
pub fn seat_button(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    if !ids.iter().filter_map(|id| app.doc.part(*id)).any(|p| kernel::seat_kind(&p.shape).is_some()) {
        return;
    }
    let button = crate::ui::step_button(ui, &app.skin.clone(), &format!("{}  {}", icon::SQUARE_HALF_BOTTOM, tr("modify-cut-seat")), false).on_hover_text(tr("modify-cut-seat-about"));
    if button.clicked() {
        match crate::command::why_not(app, "modify-cut-seat") {
            Some(why) => app.toast(why, ToastKind::Info),
            None => crate::forms::open(app, "modify-cut-seat"),
        }
    }
}

/// Whether there is something that needs a seat, and something to cut it into.
pub fn can_seat(doc: &Document) -> bool {
    let seats = doc.parts.iter().filter(|p| kernel::seat_kind(&p.shape).is_some()).count();
    seats > 0 && doc.parts.iter().any(|p| holds(doc, p.id))
}

/// A part that is printed, so something can be cut into it.
fn holds(doc: &Document, id: Id) -> bool {
    doc.part(id).is_some_and(|p| !matches!(p.shape, Shape::Device(_)) && kernel::seat_kind(&p.shape).is_none())
}

/// Which component and which part the form of a seat starts with: those
/// selected, or the nearest that belongs to the one selected.
pub fn seat_parts(app: &App, v: &mut Values) {
    let doc = &app.doc;
    let seated = |id: &Id| doc.part(*id).is_some_and(|p| kernel::seat_kind(&p.shape).is_some());
    let all = || doc.parts.iter().map(|p| p.id);
    let reach = |a: Id, b: Id| -> f64 {
        let bounds = |id: Id| app.scene.bounds(doc, Some(&[id]));
        let Some(((a0, a1), (b0, b1))) = bounds(a).zip(bounds(b)) else { return f64::INFINITY };
        (a0 - b1).max(b0 - a1).max(DVec3::ZERO).length()
    };
    v.remove("component");
    v.remove("target");
    let nearest = |to: Option<Id>, ids: Vec<Id>| match to {
        Some(to) => ids.into_iter().min_by(|a, b| reach(to, *a).total_cmp(&reach(to, *b))),
        None => ids.last().copied(),
    };
    let target = app.selection.iter().copied().find(|id| holds(doc, *id));
    let component = app.selection.iter().copied().find(seated).or_else(|| nearest(target, all().filter(seated).collect()));
    let target = target.or_else(|| nearest(component, all().filter(|id| holds(doc, *id)).collect()));
    for (name, id) in [("component", component), ("target", target)] {
        if let Some(id) = id {
            v.insert(name.into(), json!(id));
        }
    }
    usual_fit(doc, v);
}

/// The kind of fit the chosen component usually has.
pub fn usual_fit(doc: &Document, v: &mut Values) {
    let kind = v.get("component").and_then(Value::as_u64).and_then(|id| kernel::seat_kind(&doc.part(id)?.shape));
    if let Some(kind) = kind {
        v.insert("fit".into(), json!(kernel::usual_fit(kind)));
    }
}

/// The diameter of what goes into the hole a form makes, when it is round.
pub fn around(doc: &Document, v: &Values) -> Option<f64> {
    match v.get("component") {
        Some(Value::String(id)) => kernel::around(&Shape::Device(id.clone())),
        Some(id) => kernel::around(&doc.part(id.as_u64()?)?.shape),
        None => ["bore", "bore_1"].iter().find_map(|name| v.get(*name)).and_then(Value::as_f64),
    }
}

/// Whether a form can put its part into a wall.
pub fn mounted(spec: &Spec) -> bool {
    spec.tool == "add_component"
}

/// The part is held by this one, on the face that looks this way.
pub fn hold_in(doc: &Document, v: &mut Values, part: Id, face: DVec3) {
    v.insert("mount".into(), json!("face"));
    v.insert("direction".into(), json!((-face).to_array()));
    if holds(doc, part) {
        v.insert("body".into(), json!(part));
    }
}

/// With one printed part selected, a bearing or a motor goes into the
/// middle of its top. Gives back the place.
pub fn into_selected(app: &App, spec: &Spec, v: &mut Values) -> Option<[f64; 3]> {
    let [one] = app.selection[..] else { return None };
    let into = mounted(spec) && !["add-shaft", "add-lead-screw", "add-profile"].contains(&spec.key);
    if !into || !holds(&app.doc, one) {
        return None;
    }
    let (lo, hi) = app.scene.bounds(&app.doc, Some(&[one]))?;
    hold_in(&app.doc, v, one, DVec3::Z);
    let round = |n: f64| (n * 100.0).round() / 100.0;
    Some([round((lo.x + hi.x) / 2.0), round((lo.y + hi.y) / 2.0), hi.z])
}

/// What is made for a wall waits for a click on one from the start.
pub fn first_click(app: &App, spec: &Spec) -> Option<&'static str> {
    let any = app.doc.parts.iter().any(|p| p.visible && holds(&app.doc, p.id));
    match spec.key {
        _ if !any => None,
        "add-gusset" => Some("first"),
        "add-shaft" | "add-lead-screw" | "add-profile" => None,
        _ if mounted(spec) => Some(crate::forms::WHERE),
        _ => None,
    }
}

/// The new part is named in words, not only by its number.
pub fn name_it(args: &mut Values) {
    let Some(c) = args.get("component").and_then(Value::as_str).and_then(kernel::find) else { return };
    let length = args.get("length").and_then(Value::as_f64).unwrap_or(100.0);
    args.insert("name".into(), json!(title(c, length)));
}

/// A click on one of the two faces of a corner: where it is and the way the
/// face looks. The gussets are joined to a part that has both. Gives back
/// the face to click next.
pub fn gusset_face(v: &mut Values, face: &'static str, part: Option<Id>, normal: Option<DVec3>) -> Option<&'static str> {
    if let Some(n) = normal {
        let way = if face == "first" { "first_way" } else { "second_way" };
        v.insert(way.into(), json!(n.to_array().map(|c| (c * 1e6).round() / 1e6)));
    }
    if face == "first" {
        match part {
            Some(id) => drop(v.insert("body".into(), json!(id))),
            None => drop(v.remove("body")),
        }
        return Some("second");
    }
    if v.get("body").and_then(Value::as_u64) != part {
        // Between two parts they stay a part of their own.
        v.remove("body");
    }
    None
}
