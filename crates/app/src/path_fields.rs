//! What Properties, the options bar and the ring show for a path: its
//! shape, the point that is picked, and the slices on the way.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::glam::DVec3;
use gp_kernel::paths::{PathShape, Section, Slice};
use gp_kernel::scene::Id;

use crate::app::App;
use crate::command;
use crate::i18n::{tr, trf};
use crate::panels::{self, PLACE, trimmed};
use crate::path_edit::{self as edit, SHAPES};

fn row(ui: &mut Ui, key: &str, add: impl FnOnce(&mut Ui)) {
    panels::row(ui, &tr(key), add);
}

/// The shapes side by side, the one it has lit.
pub fn shapes(app: &mut App, ui: &mut Ui) {
    let mut to = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for key in SHAPES {
            let why = edit::why_not(app, key);
            let on = edit::has(app, key);
            // An outline of one's own needs a second part: only then is it
            // one of the shapes here.
            if key == "path-outline-of" && why.is_some() && !on {
                continue;
            }
            let glyph = command::by_key(key).map_or("", |c| c.icon);
            let button = ui.add_enabled(why.is_none() || on, egui::Button::selectable(on, format!("{glyph} {}", tr(key))));
            if button.on_disabled_hover_text(why.unwrap_or_default()).clicked() && !on {
                to = Some(key);
            }
        }
    });
    if let Some(key) = to {
        command::told(app, key);
        edit::give(app, key);
    }
    if edit::has(app, "path-line") {
        ui.label(RichText::new(tr("path-line-note")).weak().small());
    }
}

/// What only some of the shapes have. True when something was changed.
pub fn own(ui: &mut Ui, path: &mut PathShape) {
    let sliced = !path.slices.is_empty();
    egui::Grid::new("props_path").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        if let Section::Star { inner, .. } = &mut path.section {
            row(ui, "path-star-depth", |ui| {
                let mut v = *inner * 100.0;
                if ui.add(crate::number::plain(&mut v).speed(1.0).range(10.0..=95.0).max_decimals(0).suffix(" %")).on_hover_text(tr("path-star-depth-hint")).changed() {
                    *inner = v / 100.0;
                }
            });
        }
        if !matches!(path.section, Section::Line | Section::Filled | Section::Round) {
            row(ui, "path-turn", |ui| {
                ui.add(crate::number::in_unit(&mut path.turn, "°").speed(1.0).range(-3600.0..=3600.0).max_decimals(1).suffix("°")).on_hover_text(tr("path-turn-hint"));
            });
        }
    });
    if sliced {
        crate::ui::checkbox(ui, &mut path.smooth, tr("path-soft")).on_hover_text(tr("path-soft-hint"));
    }
}

/// Edit mode on a path, in place of the part's own sections.
pub fn panel(app: &mut App, ui: &mut Ui) {
    let Some(id) = edit::editing(app) else { return };
    if ui.button(format!("{}  {}", icon::ARROW_LEFT, tr("edit-back"))).on_hover_text(tr("edit-back-hint")).clicked() {
        app.toggle_mode();
        return;
    }
    if let Some(name) = app.doc.part(id).map(|p| p.name.clone()) {
        ui.label(RichText::new(name).strong());
    }
    point(app, ui, id);
    ui.add_space(4.0);
    if panels::section(app, ui, "size", &tr("props-shape"), true, |_| String::new()) {
        panels::size(app, ui, &[id]);
    }
    panels::hollow_section(app, ui, &[id]);
    slices_section(app, ui, id);
}

/// The picked point by number, and what can be done with points.
fn point(app: &mut App, ui: &mut Ui, id: Id) {
    let Some((path, part)) = edit::path_of(app, id).cloned().zip(app.doc.part(id)) else { return };
    let pose = app.doc.pose(part);
    let picked = app.path_edit.points.clone();
    let facts = crate::i18n::trf("path-facts", &[&path.knots.len(), &trimmed(path.length(), 1)]);
    ui.label(RichText::new(facts).weak());
    if picked.is_empty() {
        ui.label(RichText::new(tr("path-hint")).weak().small());
    } else {
        let places: Vec<[f64; 3]> = picked.iter().filter_map(|i| path.knots.get(*i)).map(|k| pose.transform_point3(k.place()).to_array().map(|v| (v * 1e6).round() / 1e6)).collect();
        if let Some((axis, v)) = panels::xyz(ui, &places, PLACE, "mm") {
            let mut to = path.clone();
            for (i, at) in picked.iter().zip(&places) {
                let mut at = *at;
                at[axis] = v;
                to.knots[*i].at = pose.inverse().transform_point3(DVec3::from_array(at)).to_array();
            }
            edit::store(app, id, to);
        }
    }
    ui.horizontal_wrapped(|ui| {
        if !picked.is_empty() {
            let corners = picked.iter().any(|i| path.knots.get(*i).is_some_and(|k| k.is_corner()));
            let (glyph, key) = if corners { (icon::BEZIER_CURVE, "path-to-curve") } else { (icon::ANGLE, "path-to-corner") };
            if ui.button(format!("{glyph}  {}", tr(key))).on_hover_text(tr("path-bend-hint")).clicked() {
                edit::bend(app);
            }
            let why = edit::why_keep(app);
            if ui.add_enabled(why.is_none(), egui::Button::new(format!("{}  {}", icon::ERASER, tr("edit-remove")))).on_disabled_hover_text(why.unwrap_or_default()).clicked() {
                edit::remove(app);
            }
        }
        let why = edit::why_not(app, "path-closed");
        let mut closed = path.closed;
        let tick = ui.add_enabled_ui(why.is_none(), |ui| crate::ui::checkbox(ui, &mut closed, tr("label-closed"))).inner;
        if tick.on_disabled_hover_text(why.unwrap_or_default()).changed() {
            edit::close(app);
        }
    });
}

/// The slices of a path in Properties: open once there is one.
pub fn slices_section(app: &mut App, ui: &mut Ui, id: Id) {
    let Some(path) = edit::path_of(app, id).filter(|p| p.takes_slices().is_ok()) else { return };
    let n = path.slices.len();
    let waits = app.path_edit.adding;
    if panels::section(app, ui, if n > 0 { "slices-set" } else { "slices" }, &tr("path-slices"), n > 0 || waits, |_| if n > 0 { n.to_string() } else { tr("what-none") }) {
        slices(app, ui, id);
    }
}

fn slices(app: &mut App, ui: &mut Ui, id: Id) {
    let Some(path) = edit::path_of(app, id).cloned() else { return };
    let waits = app.path_edit.adding;
    let button = egui::Button::selectable(waits, format!("{}  {}", icon::PLUS, tr("path-slice")));
    if ui.add(button.frame_when_inactive(true)).on_hover_text(tr("path-slice-hint")).clicked() {
        edit::add_slice(app);
    }
    if waits {
        ui.label(RichText::new(tr("path-slice-where")).weak().small());
    }
    let mut pick = None;
    for (i, s) in path.slices.iter().enumerate() {
        let on = app.path_edit.slice == Some(i);
        let text = crate::measure!("{}    {} %    {} × {} mm", i + 1, trimmed(s.at * 100.0, 0), trimmed(s.width, 1), trimmed(s.height, 1));
        let name = trf("path-slice-row", &[&(i + 1), &trimmed(s.at * 100.0, 0)]);
        let line = ui.add(egui::Button::selectable(on, text));
        line.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
        if line.clicked() {
            pick = Some((!on).then_some(i));
        }
        if on {
            ui.indent(("slice", i), |ui| one_slice(app, ui, id, &path, i));
        }
    }
    if let Some(slice) = pick {
        if edit::editing(app).is_none() {
            app.enter_edit(id);
            edit::sync(app);
        }
        app.path_edit.slice = slice;
        app.path_edit.points.clear();
    }
}

/// A slice by number.
fn one_slice(app: &mut App, ui: &mut Ui, id: Id, path: &PathShape, i: usize) {
    let mut s = path.slices[i].clone();
    let mut at = s.at * 100.0;
    let wall = path.section == Section::Wall;
    egui::Grid::new("props_slice").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        let mm = |ui: &mut Ui, v: &mut f64, low: f64| drop(ui.add(crate::number::mm(v).speed(0.1).range(low..=10_000.0).max_decimals(2).suffix(crate::i18n::units(" mm"))));
        row(ui, "path-where", |ui| {
            ui.add(crate::number::plain(&mut at).speed(0.5).range(0.0..=100.0).max_decimals(1).suffix(" %")).on_hover_text(tr("path-where-hint"));
        });
        row(ui, if wall { "label-wall" } else { "label-width" }, |ui| mm(ui, &mut s.width, 0.1));
        row(ui, "label-height", |ui| mm(ui, &mut s.height, 0.1));
        row(ui, "path-turn", |ui| {
            ui.add(crate::number::in_unit(&mut s.turn, "°").speed(1.0).range(-3600.0..=3600.0).max_decimals(1).suffix("°"));
        });
        row(ui, "path-aside", |ui| mm(ui, &mut s.shift[0], -10_000.0));
        row(ui, "path-above", |ui| mm(ui, &mut s.shift[1], -10_000.0));
        if !wall {
            row(ui, "props-shape", |ui| slice_shape(ui, &mut s));
            if let Some(Section::Polygon { corners: n } | Section::Star { points: n, .. }) = &mut s.section {
                let most = 64.0;
                row(ui, "label-sides", |ui| {
                    let mut v = f64::from(*n);
                    if ui.add(crate::number::plain(&mut v).speed(0.1).range(3.0..=most).max_decimals(0)).changed() {
                        *n = v.round() as u32;
                    }
                });
            }
        }
    });
    if let Some(Section::Star { points, .. }) = &mut s.section {
        *points = (*points).min(32);
    }
    if ui.button(format!("{}  {}", icon::ERASER, tr("path-slice-remove"))).clicked() {
        app.path_edit.slice = Some(i);
        edit::remove(app);
        return;
    }
    let moved = (at - path.slices[i].at * 100.0).abs() > 1e-9;
    if s == path.slices[i] && !moved {
        return;
    }
    let mut to = path.clone();
    to.slices[i] = s;
    if moved {
        to.slide(i, at / 100.0);
    }
    if let Some(before) = app.doc.part(id).cloned() {
        edit::restand(app, &before, to);
    }
}

fn slice_shape(ui: &mut Ui, s: &mut Slice) {
    let key = |s: &Option<Section>| match s {
        None => "path-same",
        Some(Section::Round) => "path-round",
        Some(Section::Rectangle) => "path-square",
        Some(Section::Polygon { .. }) => "path-polygon",
        Some(Section::Star { .. }) => "path-star",
        Some(_) => "path-outline-of",
    };
    let now = key(&s.section);
    let list = egui::ComboBox::from_id_salt("slice-shape").selected_text(tr(now)).show_ui(ui, |ui| {
        for to in [None, Some(Section::Round), Some(Section::Rectangle), Some(Section::Polygon { corners: 6 }), Some(Section::Star { points: 5, inner: 0.5 })] {
            let name = key(&to);
            if ui.selectable_label(name == now, tr(name)).clicked() && name != now {
                s.section = to;
            }
        }
    });
    list.response.accessible_name(tr("props-shape"));
}

/// The options bar while a path is edited: what is done on the line.
pub fn options(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    for key in ["path-slice", "path-bend"] {
        let Some(cmd) = command::by_key(key) else { continue };
        let why = command::why_not(app, key);
        let on = key == "path-slice" && app.path_edit.adding;
        let button = ui.add_enabled(why.is_none(), egui::Button::selectable(on, format!("{}  {}", cmd.icon, tr(key))));
        if button.on_disabled_hover_text(why.unwrap_or_default()).clicked() {
            command::run(app, &ctx, key);
        }
    }
    let why = command::why_not(app, "path-closed");
    let mut closed = edit::is_closed(app);
    let tick = ui.add_enabled_ui(why.is_none(), |ui| crate::ui::checkbox(ui, &mut closed, tr("path-closed"))).inner;
    if tick.on_disabled_hover_text(why.unwrap_or_default()).changed() {
        command::run(app, &ctx, "path-closed");
    }
}
