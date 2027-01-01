//! The form of a gear: its kind chosen by a picture, the few numbers it
//! needs, and the shaft, hub and web under More.

use std::f32::consts::TAU;

use eframe::egui::{self, Align2, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2};
use gp_kernel::fits::Conditions;
use gp_kernel::gears::{CrownLimit, GearKind, GearSpec};
use gp_kernel::shaft_bore::{BoreShape, Hub, Shaft, Web};
use gp_kernel::sizes::{Field, Size};

use crate::app::{App, GearDialog};
use crate::i18n::{tr, trf};
use crate::skin::Skin;
use crate::fonts::strong;
use crate::ui::{checkbox, mm};
use crate::variables::Book;

/// Every kind with the numbers it starts with.
const KINDS: [(&str, GearKind); 9] = [
    ("gear-spur", GearKind::Spur),
    ("gear-helical", GearKind::Helical { helix_deg: 20.0 }),
    ("gear-herringbone", GearKind::Herringbone { helix_deg: 25.0 }),
    ("gear-ring", GearKind::Ring { rim: 4.0, smallest_mate: 12 }),
    ("gear-rack", GearKind::Rack),
    ("gear-bevel", GearKind::Bevel { mate_teeth: 20 }),
    ("gear-worm", GearKind::Worm { diameter_factor: 10.0, length: 30.0 }),
    ("gear-worm-wheel", GearKind::WormWheel { starts: 1, diameter_factor: 10.0 }),
    ("gear-crown", GearKind::Crown { mate_teeth: 12 }),
];

const SHAFTS: [(BoreShape, &str); 7] = [
    (BoreShape::Round, "shaft-round"),
    (BoreShape::D, "shaft-d"),
    (BoreShape::DoubleD, "shaft-double-d"),
    (BoreShape::Hex, "shaft-hex"),
    (BoreShape::Square, "shaft-square"),
    (BoreShape::Keyway, "shaft-keyway"),
    (BoreShape::Spline, "shaft-spline"),
];

fn same(a: &GearKind, b: &GearKind) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// The locale key of a kind's name.
pub fn kind_key(kind: &GearKind) -> &'static str {
    KINDS.iter().find(|k| same(&k.1, kind)).map_or("gear-spur", |k| k.0)
}

/// Another kind of gear, with numbers that suit it.
fn become_kind(spec: &mut GearSpec, kind: GearKind) {
    if same(&spec.kind, &kind) {
        return;
    }
    let was_worm = matches!(spec.kind, GearKind::Worm { .. });
    spec.kind = kind;
    match &mut spec.kind {
        GearKind::Worm { .. } => spec.teeth = 1,
        GearKind::Ring { smallest_mate, .. } => {
            spec.teeth = spec.teeth.max(24);
            *smallest_mate = 12.min(spec.teeth.saturating_sub(12)).max(6);
            if spec.teeth < 40 && was_worm {
                spec.teeth = 48;
            }
        }
        GearKind::Bevel { mate_teeth } => {
            spec.teeth = if was_worm { 20 } else { spec.teeth };
            *mate_teeth = spec.teeth;
        }
        GearKind::Crown { .. } => spec.teeth = spec.teeth.max(40),
        _ if was_worm => spec.teeth = 20,
        _ => {}
    }
    // A shift belongs to the gears it was worked out for.
    spec.shift = None;
    spec.slant_deg = 0.0;
    spec.spiral_deg = 0.0;
    suit_crown(spec);
}

/// Give a crown gear the thickness and the teeth it cannot do without.
pub fn suit_crown(spec: &mut GearSpec) {
    for _ in 0..2 {
        match spec.crown_limit() {
            Some(CrownLimit::Thickness(t)) => spec.thickness = t.ceil(),
            Some(CrownLimit::Teeth(z)) => spec.teeth = z,
            _ => return,
        }
    }
}

/// What a crown gear is short of: the field, and what is said beside it.
pub fn crown_wrong(spec: &GearSpec) -> Option<(&'static str, String)> {
    Some(match spec.crown_limit()? {
        CrownLimit::Pinion => ("mate_teeth", tr("err-crown-pinion")),
        CrownLimit::Thickness(t) => ("thickness", trf("form-at-least", &[&t])),
        CrownLimit::Teeth(z) => ("teeth", trf("err-crown-teeth", &[&z])),
        CrownLimit::Never => ("mate_teeth", tr("err-crown-never")),
    })
}

fn picture(painter: &egui::Painter, rect: Rect, kind: &GearKind, pen: Stroke, fill: egui::Color32) {
    let at = |x: f32, y: f32| rect.min + Vec2::new(x * rect.width(), y * rect.height()) / 100.0;
    let k = rect.width() / 100.0;
    let ring = |c: (f32, f32), root: f32, tip: f32, teeth: usize| -> Vec<Pos2> {
        (0..teeth * 4)
            .map(|i| {
                let a = TAU * (i as f32 + 0.5) / (teeth * 4) as f32;
                let r = if i % 4 < 2 { tip } else { root };
                at(c.0 + r * a.cos(), c.1 + r * a.sin())
            })
            .collect()
    };
    let wheel = |c: (f32, f32), root: f32, tip: f32, teeth: usize| {
        painter.circle_filled(at(c.0, c.1), root * k, fill);
        painter.add(Shape::closed_line(ring(c, root, tip, teeth), pen));
        painter.circle_stroke(at(c.0, c.1), root * 0.28 * k, pen);
    };
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([at(a.0, a.1), at(b.0, b.1)], pen);
    };
    let block = |x0: f32, y0: f32, x1: f32, y1: f32| {
        painter.rect(Rect::from_min_max(at(x0, y0), at(x1, y1)), 0.0, fill, pen, egui::StrokeKind::Middle);
    };
    match kind {
        GearKind::Spur => wheel((50.0, 50.0), 33.0, 43.0, 12),
        // Leaning teeth are seen from the side.
        GearKind::Helical { .. } => {
            block(10.0, 26.0, 90.0, 74.0);
            for i in 0..5 {
                let x = 14.0 + 15.0 * i as f32;
                line((x, 74.0), (x + 12.0, 26.0));
            }
        }
        GearKind::Herringbone { .. } => {
            block(10.0, 26.0, 90.0, 74.0);
            for i in 0..5 {
                let x = 14.0 + 15.0 * i as f32;
                line((x, 74.0), (x + 10.0, 50.0));
                line((x + 10.0, 50.0), (x, 26.0));
            }
        }
        GearKind::Ring { .. } => {
            painter.circle(at(50.0, 50.0), 45.0 * k, fill, pen);
            let inner = ring((50.0, 50.0), 34.0, 25.0, 14);
            painter.circle_filled(at(50.0, 50.0), 29.0 * k, painter.ctx().global_style().visuals.extreme_bg_color);
            painter.add(Shape::closed_line(inner, pen));
        }
        GearKind::Rack => {
            painter.rect_filled(Rect::from_min_max(at(4.0, 56.0), at(96.0, 74.0)), 0.0, fill);
            let mut top = vec![at(4.0, 74.0), at(4.0, 56.0)];
            for i in 0..4 {
                let x = 8.0 + 23.0 * i as f32;
                top.extend([at(x, 56.0), at(x + 4.0, 34.0), at(x + 11.0, 34.0), at(x + 15.0, 56.0)]);
            }
            top.extend([at(96.0, 56.0), at(96.0, 74.0)]);
            painter.add(Shape::closed_line(top, pen));
        }
        GearKind::Bevel { .. } => {
            let body = vec![at(8.0, 72.0), at(92.0, 72.0), at(68.0, 32.0), at(32.0, 32.0)];
            painter.add(Shape::convex_polygon(body, fill, pen));
            for i in 1..6 {
                let t = i as f32 / 6.0;
                line((8.0 + 84.0 * t, 72.0), (32.0 + 36.0 * t, 32.0));
            }
        }
        // A disc with teeth on its face, and the pinion lying across it.
        GearKind::Crown { .. } => {
            block(6.0, 72.0, 94.0, 90.0);
            for i in 0..6 {
                let x = 6.0 + 15.4 * i as f32;
                painter.add(Shape::convex_polygon(vec![at(x, 72.0), at(x + 11.0, 72.0), at(x + 8.0, 58.0), at(x + 3.0, 58.0)], fill, pen));
            }
            wheel((50.0, 34.0), 19.0, 27.0, 9);
        }
        GearKind::Worm { .. } => {
            block(4.0, 38.0, 96.0, 62.0);
            for i in 0..5 {
                let x = 12.0 + 16.0 * i as f32;
                let thread = vec![at(x - 3.0, 68.0), at(x + 5.0, 68.0), at(x + 13.0, 32.0), at(x + 5.0, 32.0)];
                painter.add(Shape::convex_polygon(thread, fill, pen));
            }
        }
        GearKind::WormWheel { .. } => {
            wheel((50.0, 62.0), 25.0, 33.0, 11);
            block(12.0, 6.0, 88.0, 22.0);
            for i in 0..6 {
                let x = 16.0 + 12.0 * i as f32;
                line((x, 26.0), (x + 6.0, 3.0));
            }
        }
    }
}

/// The kinds as pictures to choose from, and what the chosen one is for.
fn kinds(ui: &mut Ui, skin: &Skin, spec: &mut GearSpec) {
    let gap = 4.0;
    let wide = ((ui.available_width() - 3.0 * gap) / 4.0).clamp(48.0, 92.0);
    let high = (wide * 0.62).max(40.0) + skin.sized(10.5) + 8.0;
    for row in KINDS.chunks(4) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (key, kind) in row {
                let on = same(kind, &spec.kind);
                let (rect, response) = ui.allocate_exact_size(Vec2::new(wide, high), Sense::click());
                let name = tr(key);
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, &name));
                let paint = ui.painter_at(rect);
                let ground = if on { skin.tint() } else if response.hovered() { skin.hover } else { skin.elevated };
                let edge = if on { Stroke::new(1.5, skin.accent) } else { Stroke::new(1.0, skin.border) };
                paint.rect(rect, skin.small_radius(), ground, edge, egui::StrokeKind::Inside);
                let text = skin.sized(10.5) + 4.0;
                let side = (rect.height() - text - 6.0).min(rect.width() - 6.0);
                let sheet = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 3.0 + side / 2.0), Vec2::splat(side));
                picture(&paint, sheet, kind, Stroke::new(1.2, skin.text), crate::skin::mix(skin.elevated, skin.muted, 0.35));
                // A long name is cut, and told whole under the pointer.
                let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), skin.font(10.5), skin.text);
                job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 4.0);
                let galley = paint.layout_job(job);
                let spot = Align2::CENTER_BOTTOM.anchor_size(Pos2::new(rect.center().x, rect.bottom() - 2.0), galley.size());
                paint.galley(spot.min, galley, skin.text);
                if response.has_focus() {
                    paint.rect_stroke(rect.shrink(2.0), skin.small_radius(), skin.focus_ring(), egui::StrokeKind::Inside);
                }
                if response.on_hover_text(name).clicked() {
                    become_kind(spec, *kind);
                }
            }
        });
        ui.add_space(gap - ui.spacing().item_spacing.y.min(gap));
    }
    ui.add(egui::Label::new(RichText::new(tr(&format!("{}-for", kind_key(&spec.kind)))).weak()).wrap());
    ui.add_space(4.0);
}

/// The form of a new gear, or of a pair.
pub fn show(app: &App, ui: &mut Ui, d: &mut GearDialog) {
    let skin = app.skin.clone();
    kinds(ui, &skin, &mut d.spec);
    if main_fields(ui, &mut Book::default(), &mut d.spec, &app.settings.print.conditions()) {
        d.shaft_fit = (!d.spec.shaft.is_plain()).then_some(gp_kernel::fits::Fit::Snug);
    }
    let meshable = d.can_pair();
    if meshable {
        ui.add_space(6.0);
        checkbox(ui, &mut d.pair, tr("gear-pair"));
    }
    if d.pairs() {
        egui::Grid::new("gear_pair").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            // One that is cut for its mate has asked for its teeth already.
            let beside = d.spec.is_cylindrical();
            if beside {
                ui.label(tr("gear-mate-teeth"));
                ui.add(crate::number::plain(&mut d.mate_teeth).range(4..=400));
                ui.end_row();
            }
            let mate = d.mate();
            ui.label(tr("gear-ratio"));
            ui.label(strong(format!("1 : {:.3}", f64::from(mate.teeth) / f64::from(d.spec.teeth.max(1))), skin.sized(13.0)));
            ui.end_row();
            if beside {
                ui.label(tr("gear-distance"));
                let distance = gp_kernel::gears::mesh_pair(&d.spec, &mate).map(|m| m.center_distance).unwrap_or(0.0);
                ui.label(strong(crate::measure!("{distance:.3} mm"), skin.sized(13.0)));
                ui.end_row();
            }
        });
    }
    if d.spec.teeth < d.spec.min_teeth_without_undercut() && d.spec.is_cylindrical() {
        ui.add(egui::Label::new(RichText::new(tr("gear-shift-note")).weak().small()).wrap());
    }
    crate::fit_fields::teeth(app, ui, d);
    if has_shaft(&d.spec) && d.spec.bore > 0.0 {
        crate::fit_fields::shaft(app, ui, &mut d.spec, &mut d.shaft_fit);
    }
    let play = d.spec.backlash;
    more(ui, &mut d.spec);
    // A typed number is no fit's.
    if d.spec.backlash != play {
        d.teeth_fit = None;
    }
}

/// The numbers of a gear in the Properties panel. True when another shaft
/// was chosen.
pub fn fields(ui: &mut Ui, book: &mut Book, spec: &mut GearSpec, printer: &Conditions) -> bool {
    egui::Grid::new("gear-kind").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label(tr("gear-kind"));
        egui::ComboBox::from_id_salt("gear_kind").selected_text(tr(kind_key(&spec.kind))).show_ui(ui, |ui| {
            for (key, kind) in KINDS {
                if ui.selectable_label(same(&kind, &spec.kind), tr(key)).on_hover_text(tr(&format!("{key}-for"))).clicked() {
                    become_kind(spec, kind);
                }
            }
        });
        ui.end_row();
    });
    let shaft = main_fields(ui, book, spec, printer);
    if spec.check_hole().is_err() {
        ui.add(egui::Label::new(RichText::new(trf("gear-hole-small", &[&format!("{:.1}", spec.widest_hole())])).weak().small()).wrap());
    }
    if let Some((_, why)) = crown_wrong(spec) {
        ui.add(egui::Label::new(RichText::new(why).weak().small()).wrap());
    }
    more(ui, spec);
    shaft
}

pub fn has_shaft(spec: &GearSpec) -> bool {
    !matches!(spec.kind, GearKind::Rack | GearKind::Ring { .. })
}

/// What a gear cannot do without. True when another shaft was chosen.
fn main_fields(ui: &mut Ui, book: &mut Book, spec: &mut GearSpec, printer: &Conditions) -> bool {
    let mut shaft = false;
    egui::Grid::new("gear").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label(tr("gear-module")).on_hover_text(tr("gear-module-hint"));
        book.number(ui, Field::Size(Size::Module), &mut spec.module, (" mm", 0.05, 2), 0.3..=50.0);
        ui.end_row();
        let (name, range) = match spec.kind {
            GearKind::Worm { .. } => ("gear-starts", 1..=8),
            GearKind::Ring { .. } => ("gear-teeth", 24..=600),
            GearKind::WormWheel { .. } => ("gear-teeth", 8..=400),
            _ => ("gear-teeth", 4..=400u32),
        };
        ui.label(tr(name));
        if matches!(spec.kind, GearKind::Worm { .. }) {
            ui.add(crate::number::plain(&mut spec.teeth).range(range));
        } else {
            let mut teeth = f64::from(spec.teeth);
            if book.number(ui, Field::Size(Size::Teeth), &mut teeth, ("", 1.0, 0), f64::from(*range.start())..=f64::from(*range.end())).changed() {
                spec.teeth = teeth.round() as u32;
                if let GearKind::Ring { smallest_mate, .. } = &mut spec.kind {
                    // The smallest gear must still leave room to turn in it.
                    *smallest_mate = (*smallest_mate).min(spec.teeth.saturating_sub(12)).max(6);
                }
            }
        }
        ui.end_row();
        match &mut spec.kind {
            GearKind::Helical { helix_deg } | GearKind::Herringbone { helix_deg } => {
                ui.label(tr("gear-helix"));
                ui.add(crate::number::plain(helix_deg).speed(0.5).range(-45.0..=45.0).suffix("°"));
                ui.end_row();
            }
            GearKind::Worm { length, .. } => {
                ui.label(tr("label-length"));
                mm(ui, length);
                ui.end_row();
            }
            GearKind::Bevel { mate_teeth } => {
                ui.label(tr("gear-mate-teeth"));
                ui.add(crate::number::plain(mate_teeth).range(4..=400));
                ui.end_row();
                ui.label(tr("gear-axes-angle")).on_hover_text(tr("gear-axes-angle-hint"));
                ui.add(crate::number::plain(&mut spec.axes_deg).speed(0.5).range(2.0..=170.0).suffix("°"));
                ui.end_row();
            }
            GearKind::Crown { mate_teeth } => {
                ui.label(tr("gear-mate-teeth"));
                ui.add(crate::number::plain(mate_teeth).range(8..=200));
                ui.end_row();
            }
            GearKind::Ring { rim, .. } => {
                ui.label(tr("gear-rim")).on_hover_text(tr("gear-rim-hint"));
                mm(ui, rim);
                ui.end_row();
            }
            GearKind::WormWheel { starts, .. } => {
                ui.label(tr("gear-wheel-starts"));
                ui.add(crate::number::plain(starts).range(1..=8));
                ui.end_row();
            }
            _ => {}
        }
        if !matches!(spec.kind, GearKind::Worm { .. }) {
            ui.label(tr("gear-thickness"));
            book.mm(ui, Field::Size(Size::Thickness), &mut spec.thickness);
            ui.end_row();
        }
        if has_shaft(spec) {
            ui.label(tr("gear-bore")).on_hover_text(tr("gear-bore-hint"));
            ui.horizontal_wrapped(|ui| {
                book.mm(ui, Field::Size(Size::Bore), &mut spec.bore);
                let now = SHAFTS.iter().find(|s| s.0 == spec.shaft.shape).map_or("shaft-round", |s| s.1);
                let list = egui::ComboBox::from_id_salt("gear_shaft").width(96.0).selected_text(tr(now)).show_ui(ui, |ui| {
                    for (shape, key) in SHAFTS {
                        if ui.selectable_label(shape == spec.shaft.shape, tr(key)).clicked() {
                            // A shaft that is not round must go in exactly:
                            // it gets the room it needs at once. A round
                            // hole is as wide as the number says.
                            let clearance = if shape == BoreShape::Round { 0.0 } else { crate::fit_fields::usual_shaft_gap(spec.bore, printer) };
                            spec.shaft = Shaft { shape, flat: None, clearance };
                            shaft = true;
                        }
                    }
                });
                list.response.accessible_name(tr("gear-shaft-shape"));
            });
            ui.end_row();
        }
    });
    shaft
}

/// The finer points, folded away.
fn more(ui: &mut Ui, spec: &mut GearSpec) {
    let mut inside = Vec::new();
    if has_shaft(spec) && !matches!(spec.kind, GearKind::Worm { .. }) {
        inside.extend(["gear-hub", "gear-web"]);
    }
    match spec.kind {
        GearKind::Worm { .. } | GearKind::WormWheel { .. } => inside.extend(["gear-worm-q", "gear-left"]),
        GearKind::Ring { .. } => inside.push("gear-smallest"),
        GearKind::Bevel { .. } => inside.push("gear-spiral"),
        _ => {}
    }
    inside.extend(["gear-pressure", "gear-backlash", "gear-flank"]);
    if !crate::ui::folded(ui, "gear-more", &tr("form-more"), &crate::ui::names(&inside)) {
        return;
    }
    ui.indent("gear-more", |ui| {
        egui::Grid::new("gear-fine").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            if has_shaft(spec) && spec.bore > 0.0 {
                if let BoreShape::D | BoreShape::DoubleD = spec.shaft.shape {
                    let double = spec.shaft.shape == BoreShape::DoubleD;
                    ui.label(tr(if double { "gear-flats" } else { "gear-flat" })).on_hover_text(tr("gear-flat-hint"));
                    let mut flat = spec.shaft.flat_for(spec.bore);
                    let least = spec.bore * if double { 0.21 } else { 0.51 };
                    if ui.add(crate::number::mm(&mut flat).speed(0.02).range(least..=spec.bore * 0.99).max_decimals(2).suffix(crate::i18n::units(" mm"))).changed() {
                        spec.shaft.flat = Some(flat);
                    }
                    ui.end_row();
                }
            }
            if has_shaft(spec) && !matches!(spec.kind, GearKind::Worm { .. }) {
                hub_and_web(ui, spec);
            }
            match &mut spec.kind {
                GearKind::Worm { diameter_factor, .. } | GearKind::WormWheel { diameter_factor, .. } => {
                    ui.label(tr("gear-worm-q")).on_hover_text(tr("gear-worm-q-hint"));
                    ui.add(crate::number::plain(diameter_factor).speed(0.1).range(5.0..=20.0));
                    ui.end_row();
                    ui.label(tr("gear-left"));
                    checkbox(ui, &mut spec.left_hand, "");
                    ui.end_row();
                }
                GearKind::Ring { smallest_mate, .. } => {
                    ui.label(tr("gear-smallest")).on_hover_text(tr("gear-smallest-hint"));
                    ui.add(crate::number::plain(smallest_mate).range(6..=spec.teeth.saturating_sub(8).max(6)));
                    ui.end_row();
                }
                GearKind::Bevel { .. } => {
                    ui.label(tr("gear-spiral")).on_hover_text(tr("gear-spiral-hint"));
                    ui.add(crate::number::plain(&mut spec.spiral_deg).speed(0.5).range(-45.0..=45.0).suffix("°"));
                    ui.end_row();
                }
                _ => {}
            }
            ui.label(tr("gear-pressure"));
            ui.add(crate::number::plain(&mut spec.pressure_angle_deg).speed(0.5).range(14.5..=30.0).suffix("°"));
            ui.end_row();
            ui.label(tr("gear-backlash")).on_hover_text(tr("gear-backlash-hint"));
            ui.add(crate::number::mm(&mut spec.backlash).speed(0.01).range(0.0..=1.0).max_decimals(2).suffix(crate::i18n::units(" mm")));
            ui.end_row();
            ui.label(tr("gear-flank")).on_hover_text(tr("gear-flank-hint"));
            ui.add(crate::number::plain(&mut spec.flank_points).range(2..=16));
            ui.end_row();
        })
    });
}

fn hub_and_web(ui: &mut Ui, spec: &mut GearSpec) {
    ui.label(tr("gear-hub")).on_hover_text(tr("gear-hub-hint"));
    let mut on = spec.hub.is_some();
    if checkbox(ui, &mut on, "").changed() {
        let wide = (spec.shaft.reach(spec.bore) * 2.0 + 7.0).max(8.0).ceil();
        spec.hub = on.then_some(Hub { diameter: wide, height: 8.0, screw: 0.0 });
    }
    ui.end_row();
    let least = 2.0 * (spec.shaft.reach(spec.bore) + 1.2);
    if let Some(hub) = &mut spec.hub {
        ui.label(tr("gear-hub-diameter"));
        ui.add(crate::number::mm(&mut hub.diameter).speed(0.1).range(least..=500.0).max_decimals(2).suffix(crate::i18n::units(" mm")));
        ui.end_row();
        ui.label(tr("gear-hub-height"));
        ui.add(crate::number::mm(&mut hub.height).speed(0.1).range(1.0..=200.0).max_decimals(2).suffix(crate::i18n::units(" mm")));
        ui.end_row();
        ui.label(tr("gear-hub-screw")).on_hover_text(tr("gear-hub-screw-hint"));
        let name = |s: f64| if s > 0.0 { format!("M{s}") } else { tr("gear-hub-no-screw") };
        egui::ComboBox::from_id_salt("gear_screw").selected_text(name(hub.screw)).show_ui(ui, |ui| {
            for size in [0.0, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0] {
                if ui.selectable_value(&mut hub.screw, size, name(size)).clicked() {
                    // The collar must be high enough for the screw.
                    hub.height = hub.height.max((size + 2.0).ceil());
                }
            }
        });
        ui.end_row();
    }
    ui.label(tr("gear-web")).on_hover_text(tr("gear-web-hint"));
    ui.horizontal_wrapped(|ui| {
        let count = match spec.web {
            Web::Solid => 6,
            Web::Holes(n) | Web::Spokes(n) => n,
        };
        let now = match spec.web {
            Web::Solid => "web-solid",
            Web::Holes(_) => "web-holes",
            Web::Spokes(_) => "web-spokes",
        };
        egui::ComboBox::from_id_salt("gear_web").width(96.0).selected_text(tr(now)).show_ui(ui, |ui| {
            for (key, web) in [("web-solid", Web::Solid), ("web-holes", Web::Holes(count)), ("web-spokes", Web::Spokes(count.min(12)))] {
                ui.selectable_value(&mut spec.web, web, tr(key));
            }
        });
        if let Web::Holes(n) | Web::Spokes(n) = &mut spec.web {
            ui.add(crate::number::plain(n).range(3..=12)).on_hover_text(tr("gear-web-count"));
        }
    });
    ui.end_row();
}

/// A gear in a few words: "Spur, 20 teeth, module 2".
pub fn words(kind: &str, teeth: u64, module: f64) -> String {
    let kind = kind.replace('_', "-");
    let module = crate::forms_answers::short(module);
    let name = tr(&format!("gear-{kind}"));
    if kind == "worm" { trf("gear-words-worm", &[&name, &teeth, &module]) } else { trf("gear-words", &[&name, &teeth, &module]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_can_become_every_other_and_is_built() {
        for (from, a) in KINDS {
            for (to, b) in KINDS {
                let mut spec = GearSpec { kind: a, teeth: if from == "gear-worm" { 1 } else { 24 }, ..Default::default() };
                become_kind(&mut spec, b);
                assert!(spec.build().is_ok(), "{from} to {to}: {:?}", spec.build().err());
                assert_eq!(kind_key(&spec.kind), to);
            }
            for lang in ["en", "ru"] {
                assert_ne!(crate::i18n::tr_in(lang, &format!("{from}-for")), format!("{from}-for"));
            }
        }
    }

    #[test]
    fn every_name_of_the_kernel_has_words() {
        for lang in ["en", "ru"] {
            for kind in ["spur", "helical", "herringbone", "rack", "worm", "bevel", "ring", "worm-wheel", "crown"] {
                assert_ne!(crate::i18n::tr_in(lang, &format!("gear-{kind}")), format!("gear-{kind}"));
            }
        }
    }
}
