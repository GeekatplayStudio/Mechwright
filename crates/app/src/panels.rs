//! The side panels: the parts list, the properties of the selection and the
//! motion controls. Each can sit in the side panel or float as a window.

use eframe::egui::{self, Align, Layout, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::mesh::BoolOp;
use gp_kernel::profile::Profile;
use gp_kernel::scene::{Id, JointKind};
use gp_kernel::shape::{Fill, Shape};

use crate::app::App;
use crate::i18n::{tr, trf};
use crate::ui::{gear_fields, mm, text_controls};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Panel {
    Parts,
    Properties,
    Motion,
}

impl Panel {
    fn title(self) -> String {
        tr(match self {
            Panel::Parts => "panel-parts",
            Panel::Properties => "panel-properties",
            Panel::Motion => "panel-motion",
        })
    }

    fn floating(self, app: &mut App) -> &mut bool {
        match self {
            Panel::Parts => &mut app.settings.float_parts,
            Panel::Properties => &mut app.settings.float_properties,
            Panel::Motion => &mut app.settings.float_motion,
        }
    }

    fn body(self, app: &mut App, ui: &mut Ui) {
        match self {
            Panel::Parts => parts(app, ui),
            Panel::Properties => properties(app, ui),
            Panel::Motion => motion(app, ui),
        }
    }
}

const ALL: [Panel; 3] = [Panel::Parts, Panel::Properties, Panel::Motion];

/// Section heading with the button that floats or docks the section.
fn header(app: &mut App, ui: &mut Ui, panel: Panel) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(panel.title().to_uppercase()).small().color(app.skin.muted).strong());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let floating = *panel.floating(app);
            let (glyph, tip) = if floating { (icon::PUSH_PIN, tr("panel-dock")) } else { (icon::ARROW_SQUARE_OUT, tr("panel-float")) };
            if ui.add(egui::Button::new(glyph).frame(false)).on_hover_text(tip).clicked() {
                *panel.floating(app) = !floating;
            }
        });
    });
}

/// Docked sections, stacked in the side panel.
pub fn side(app: &mut App, ui: &mut Ui) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        for panel in ALL {
            if *panel.floating(app) {
                continue;
            }
            app.skin.card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                header(app, ui, panel);
                ui.add_space(2.0);
                panel.body(app, ui);
            });
            ui.add_space(2.0);
        }
    });
}

pub fn any_docked(app: &App) -> bool {
    !(app.settings.float_parts && app.settings.float_properties && app.settings.float_motion)
}

/// Floating sections, as windows over the views.
pub fn floating(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    for panel in ALL {
        if !*panel.floating(app) {
            continue;
        }
        let mut open = true;
        egui::Window::new(panel.title())
            .id(egui::Id::unique(("float", panel as u8)))
            .frame(app.skin.window().inner_margin(egui::Margin::symmetric(14, 12)))
            .default_width(300.0)
            .open(&mut open)
            .show(&ctx, |ui| {
                egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| panel.body(app, ui));
            });
        if !open {
            // Closing a floating window puts the section back in the panel.
            *panel.floating(app) = false;
        }
    }
}

fn parts(app: &mut App, ui: &mut Ui) {
    if app.doc.parts.is_empty() {
        ui.label(RichText::new(tr("parts-empty")).weak());
        return;
    }
    let shift = ui.input(|i| i.modifiers.shift || i.modifiers.command);
    let mut toggle_visible = None;
    let mut clicked = None;
    for part in &app.doc.parts {
        ui.horizontal(|ui| {
            let eye = if part.visible { icon::EYE } else { icon::EYE_SLASH };
            if ui.add(egui::Button::new(RichText::new(eye).color(app.skin.muted)).frame(false)).clicked() {
                toggle_visible = Some(part.id);
            }
            let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 2.0, egui::Color32::from_rgb(part.color[0], part.color[1], part.color[2]));
            let selected = app.selection.contains(&part.id);
            let failed = app.scene.built(part.id).is_some_and(|b| b.solid.is_err());
            let mut text = RichText::new(&part.name);
            if failed {
                text = text.color(app.skin.danger);
            }
            let row = ui.add(egui::Button::selectable(selected, text).truncate());
            if row.clicked() {
                clicked = Some(part.id);
            }
            if failed {
                if let Some(Err(e)) = app.scene.built(part.id).map(|b| &b.solid) {
                    row.on_hover_text(e);
                }
            }
        });
    }
    if let Some(id) = toggle_visible {
        if let Some(p) = app.doc.part_mut(id) {
            p.visible = !p.visible;
        }
    }
    if let Some(id) = clicked {
        if shift {
            if let Some(i) = app.selection.iter().position(|s| *s == id) {
                app.selection.remove(i);
            } else {
                app.selection.push(id);
            }
        } else {
            app.selection = vec![id];
        }
    }
}

fn row(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(label).weak());
    ui.horizontal(add);
    ui.end_row();
}

fn vec3(ui: &mut Ui, v: &mut [f64; 3], suffix: &str, speed: f64) {
    for (i, name) in ["X", "Y", "Z"].iter().enumerate() {
        ui.add(egui::DragValue::new(&mut v[i]).speed(speed).max_decimals(3).prefix(format!("{name} ")).suffix(suffix));
    }
}

fn group_title(skin: &crate::skin::Skin, ui: &mut Ui, key: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(tr(key).to_uppercase()).small().color(skin.accent_2));
}

/// Copies in a row, by typed step, turn and number.
fn copies(app: &mut App, ui: &mut Ui) {
    group_title(&app.skin, ui, "props-copies");
    egui::Grid::new("props_copies").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        row(ui, &tr("props-copies-step"), |ui| vec3(ui, &mut app.copy_offset, "", 0.5));
        row(ui, &tr("props-copies-turn"), |ui| vec3(ui, &mut app.copy_turn, "°", 1.0));
        row(ui, &tr("props-copies-count"), |ui| drop(ui.add(egui::DragValue::new(&mut app.copy_count).range(1..=200))));
    });
    if ui.button(format!("{}  {}", icon::COPY, tr("props-copies-make"))).on_hover_text(tr("props-copies-hint")).clicked() {
        app.make_copies();
    }
}

fn properties(app: &mut App, ui: &mut Ui) {
    if app.mode == crate::app::Mode::Edit {
        group_title(&app.skin, ui, "mode-edit");
        crate::edit::panel(app, ui);
        ui.add_space(4.0);
        ui.separator();
    }
    let id = match app.selection[..] {
        [] => {
            ui.label(RichText::new(tr("props-none")).weak());
            return;
        }
        [id] => id,
        _ => {
            ui.label(trf("props-many", &[&app.selection.len()]));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("{}  {}", icon::UNITE, tr("bool-union"))).clicked() {
                    app.combine(BoolOp::Add);
                }
                if ui.button(format!("{}  {}", icon::SUBTRACT, tr("bool-subtract"))).clicked() {
                    app.combine(BoolOp::Subtract);
                }
                if ui.button(format!("{}  {}", icon::INTERSECT, tr("bool-intersect"))).clicked() {
                    app.combine(BoolOp::Intersect);
                }
            });
            ui.label(RichText::new(tr("props-subtract-note")).weak().small());
            if let Some((lo, hi)) = app.scene.bounds(&app.doc, Some(&app.selection)) {
                let s = hi - lo;
                ui.add_space(4.0);
                ui.label(RichText::new(format!("{:.2} × {:.2} × {:.2} mm", s.x, s.y, s.z)).monospace());
            }
            copies(app, ui);
            return;
        }
    };
    let fonts = &app.fonts;
    let skin = app.skin.clone();
    let Some(part) = app.doc.parts.iter_mut().find(|p| p.id == id) else { return };

    egui::Grid::new("props_top").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        row(ui, &tr("props-name"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut part.name).desired_width(150.0));
            ui.color_edit_button_srgb(&mut part.color);
        });
        row(ui, &tr("props-position"), |ui| vec3(ui, &mut part.transform.pos, "", 0.1));
        row(ui, &tr("props-rotation"), |ui| vec3(ui, &mut part.transform.rot_deg, "°", 1.0));
    });

    group_title(&skin, ui, "props-shape");
    egui::Grid::new("props_shape").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| match &mut part.shape {
        Shape::Box { size } => {
            row(ui, &tr("label-width"), |ui| drop(mm(ui, &mut size[0])));
            row(ui, &tr("label-depth"), |ui| drop(mm(ui, &mut size[1])));
            row(ui, &tr("label-height"), |ui| drop(mm(ui, &mut size[2])));
        }
        Shape::Cylinder { radius, top_radius, height, segments } => {
            let cone = (*radius - *top_radius).abs() > 1e-9;
            let mut d = *radius * 2.0;
            row(ui, &tr("label-diameter"), |ui| {
                if mm(ui, &mut d).changed() {
                    if !cone {
                        *top_radius = d / 2.0;
                    }
                    *radius = d / 2.0;
                }
            });
            let mut dt = *top_radius * 2.0;
            row(ui, &tr("label-top-diameter"), |ui| {
                if mm(ui, &mut dt).changed() {
                    *top_radius = dt / 2.0;
                }
            });
            row(ui, &tr("label-height"), |ui| drop(mm(ui, height)));
            row(ui, &tr("label-segments"), |ui| drop(ui.add(egui::DragValue::new(segments).range(3..=360))));
        }
        Shape::Pyramid { sides, radius, top_scale, height } => {
            let mut d = *radius * 2.0;
            row(ui, &tr("label-diameter"), |ui| {
                if mm(ui, &mut d).changed() {
                    *radius = d / 2.0;
                }
            });
            row(ui, &tr("label-height"), |ui| drop(mm(ui, height)));
            row(ui, &tr("label-sides"), |ui| drop(ui.add(egui::DragValue::new(sides).range(3..=64))));
            row(ui, &tr("label-taper"), |ui| drop(ui.add(egui::DragValue::new(top_scale).speed(0.01).range(0.0..=2.0).max_decimals(2))));
        }
        Shape::Sphere { radius, segments } => {
            let mut d = *radius * 2.0;
            row(ui, &tr("label-diameter"), |ui| {
                if mm(ui, &mut d).changed() {
                    *radius = d / 2.0;
                }
            });
            row(ui, &tr("label-segments"), |ui| drop(ui.add(egui::DragValue::new(segments).range(4..=360))));
        }
        Shape::Ellipsoid { radii, segments } => {
            for (i, key) in ["label-width", "label-depth", "label-height"].iter().enumerate() {
                let mut d = radii[i] * 2.0;
                row(ui, &tr(key), |ui| {
                    if mm(ui, &mut d).changed() {
                        radii[i] = d / 2.0;
                    }
                });
            }
            row(ui, &tr("label-segments"), |ui| drop(ui.add(egui::DragValue::new(segments).range(4..=360))));
        }
        Shape::Extrude { profile, height, top_scale, twist_deg, segments } => {
            match profile {
                Profile::Rect { w, h, radius } => {
                    row(ui, &tr("label-width"), |ui| drop(mm(ui, w)));
                    row(ui, &tr("label-depth"), |ui| drop(mm(ui, h)));
                    row(ui, &tr("label-corner"), |ui| drop(mm(ui, radius)));
                }
                Profile::Ellipse { rx, ry } => {
                    let (mut dx, mut dy) = (*rx * 2.0, *ry * 2.0);
                    row(ui, &tr("label-width"), |ui| {
                        if mm(ui, &mut dx).changed() {
                            *rx = dx / 2.0;
                        }
                    });
                    row(ui, &tr("label-depth"), |ui| {
                        if mm(ui, &mut dy).changed() {
                            *ry = dy / 2.0;
                        }
                    });
                }
                Profile::Ngon { sides, radius } => {
                    row(ui, &tr("label-sides"), |ui| drop(ui.add(egui::DragValue::new(sides).range(3..=64))));
                    row(ui, &tr("label-diameter"), |ui| {
                        let mut d = *radius * 2.0;
                        if mm(ui, &mut d).changed() {
                            *radius = d / 2.0;
                        }
                    });
                }
                Profile::Polygon { points } => {
                    row(ui, &tr("label-points"), |ui| drop(ui.label(points.len().to_string())));
                }
                Profile::Path { points, width, closed } => {
                    row(ui, &tr("label-wall"), |ui| drop(mm(ui, width)));
                    row(ui, &tr("label-points"), |ui| drop(ui.label(points.len().to_string())));
                    row(ui, &tr("label-closed"), |ui| drop(ui.checkbox(closed, "")));
                }
            }
            row(ui, &tr("label-height"), |ui| drop(mm(ui, height)));
            row(ui, &tr("label-taper"), |ui| drop(ui.add(egui::DragValue::new(top_scale).speed(0.01).range(0.0..=2.0).max_decimals(2))));
            row(ui, &tr("label-twist"), |ui| drop(ui.add(egui::DragValue::new(twist_deg).speed(1.0).suffix("°"))));
            row(ui, &tr("label-segments"), |ui| drop(ui.add(egui::DragValue::new(segments).range(6..=360))));
        }
        Shape::Text { text, font, size, height, style } => {
            ui.label("");
            ui.vertical(|ui| text_controls(ui, fonts, text, font, size, height, style));
            ui.end_row();
        }
        Shape::Gear(spec) => {
            ui.label("");
            ui.vertical(|ui| gear_fields(ui, spec));
            ui.end_row();
        }
        Shape::Fastener(spec) => {
            ui.label("");
            ui.vertical(|ui| crate::library::fastener_fields(ui, spec));
            ui.end_row();
        }
        Shape::Hole { spec, length } => {
            row(ui, &tr("fastener-size"), |ui| drop(ui.label(spec.size.name())));
            row(ui, &tr("label-length"), |ui| drop(mm(ui, length)));
        }
        Shape::Hull { points } => {
            row(ui, &tr("label-points"), |ui| drop(ui.label(points.len().to_string())));
        }
        Shape::Fixed(mesh) => {
            row(ui, &tr("props-mesh"), |ui| drop(ui.label(trf("props-fixed-counts", &[&mesh.tris.len()]))));
        }
        Shape::Device(id) => {
            ui.label("");
            ui.vertical(|ui| crate::library::device_facts(ui, id));
            ui.end_row();
        }
        Shape::Mesh(mesh) => {
            row(ui, &tr("props-mesh"), |ui| drop(ui.label(trf("props-mesh-counts", &[&mesh.vertices().len(), &mesh.edges().len(), &mesh.faces().len()]))));
            ui.label("");
            ui.label(RichText::new(tr("props-mesh-hint")).weak().small());
            ui.end_row();
        }
        Shape::Group { op, children } => {
            row(ui, &tr("props-combined"), |ui| {
                let key = match op {
                    BoolOp::Add => "bool-union",
                    BoolOp::Subtract => "bool-subtract",
                    BoolOp::Intersect => "bool-intersect",
                };
                ui.label(format!("{} · {}", tr(key), children.len()));
            });
        }
    });

    if part.shape.supports_shell() {
        group_title(&skin, ui, "props-fill");
        let mut hollow = matches!(part.fill, Fill::Shell { .. });
        ui.horizontal(|ui| {
            if ui.selectable_label(!hollow, tr("fill-solid")).clicked() {
                hollow = false;
                part.fill = Fill::Solid;
            }
            if ui.selectable_label(hollow, tr("fill-hollow")).clicked() && !hollow {
                part.fill = Fill::Shell { wall: 1.6, open_top: true, infill: 0.0 };
            }
        });
        if let Fill::Shell { wall, open_top, infill } = &mut part.fill {
            egui::Grid::new("props_fill").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                row(ui, &tr("label-wall"), |ui| {
                    mm(ui, wall);
                    if *wall < 0.8 {
                        ui.label(RichText::new(icon::WARNING).color(skin.warning)).on_hover_text(tr("hint-thin-wall"));
                    }
                });
                row(ui, &tr("label-open-top"), |ui| drop(ui.checkbox(open_top, "")));
                let mut pct = *infill * 100.0;
                row(ui, &tr("label-infill"), |ui| {
                    if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix(" %").max_decimals(0)).on_hover_text(tr("hint-infill")).changed() {
                        *infill = pct / 100.0;
                    }
                });
            });
        }
    }

    // Measured facts about the built solid.
    group_title(&skin, ui, "props-info");
    match app.scene.built(id) {
        Some(built) => match &built.solid {
            Ok(_) => {
                let r = &built.report;
                egui::Grid::new("props_info").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                    row(ui, &tr("info-size"), |ui| drop(ui.label(RichText::new(format!("{:.2} × {:.2} × {:.2}", r.size[0], r.size[1], r.size[2])).monospace())));
                    row(ui, &tr("info-volume"), |ui| drop(ui.label(RichText::new(format!("{:.2} cm³", r.volume / 1000.0)).monospace())));
                    row(ui, &tr("info-triangles"), |ui| drop(ui.label(RichText::new(r.triangles.to_string()).monospace())));
                });
                if r.is_printable() {
                    ui.label(RichText::new(format!("{}  {}", icon::CHECK_CIRCLE, tr("status-printable"))).color(skin.success));
                } else {
                    ui.label(RichText::new(format!("{}  {}", icon::WARNING, trf("info-not-printable", &[&r.open_edges, &r.non_manifold_edges]))).color(skin.danger));
                }
            }
            Err(e) => {
                ui.label(RichText::new(format!("{}  {e}", icon::WARNING)).color(skin.danger));
            }
        },
        None => {
            ui.label(RichText::new("…").weak());
        }
    }

    if app.mode == crate::app::Mode::Object {
        copies(app, ui);
    }
    crate::library::part_section(app, ui, id);

    group_title(&skin, ui, "props-joint");
    joint_editor(app, ui, id);
}

fn joint_editor(app: &mut App, ui: &mut Ui, part: Id) {
    ui.spacing_mut().slider_width = 150.0;
    let Some(index) = app.doc.joints.iter().position(|j| j.part == part) else {
        ui.horizontal(|ui| {
            if ui.button(format!("{}  {}", icon::ARROWS_CLOCKWISE, tr("joint-add-hinge"))).clicked() {
                app.add_joint(JointKind::Hinge);
            }
            if ui.button(format!("{}  {}", icon::ARROWS_HORIZONTAL, tr("joint-add-slider"))).clicked() {
                app.add_joint(JointKind::Slider);
            }
        });
        ui.label(RichText::new(tr("joint-none")).weak().small());
        return;
    };
    let mut remove = false;
    let mut drive = None;
    {
        let j = &mut app.doc.joints[index];
        let unit = if j.kind == JointKind::Hinge { "°" } else { " mm" };
        egui::Grid::new("props_joint").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            row(ui, &tr("joint-kind"), |ui| {
                ui.selectable_value(&mut j.kind, JointKind::Hinge, tr("joint-hinge"));
                ui.selectable_value(&mut j.kind, JointKind::Slider, tr("joint-slider"));
            });
            row(ui, &tr("joint-axis"), |ui| {
                for (name, axis) in [("X", [1.0, 0.0, 0.0]), ("Y", [0.0, 1.0, 0.0]), ("Z", [0.0, 0.0, 1.0])] {
                    if ui.selectable_label(j.axis == axis, name).clicked() {
                        j.axis = axis;
                    }
                }
            });
            row(ui, &tr("joint-origin"), |ui| vec3(ui, &mut j.origin, "", 0.1));
            row(ui, &tr("joint-limits"), |ui| {
                ui.checkbox(&mut j.limited, "");
                ui.add_enabled(j.limited, egui::DragValue::new(&mut j.min).speed(1.0).suffix(unit));
                ui.add_enabled(j.limited, egui::DragValue::new(&mut j.max).speed(1.0).suffix(unit));
            });
            let (lo, hi) = if j.limited { (j.min.min(j.max), j.max.max(j.min)) } else if j.kind == JointKind::Hinge { (-180.0, 180.0) } else { (-100.0, 100.0) };
            let mut v = j.value;
            row(ui, &tr("joint-value"), |ui| {
                if ui.add(egui::Slider::new(&mut v, lo..=hi).suffix(unit).max_decimals(1)).changed() {
                    drive = Some((j.id, v));
                }
            });
        });
        if ui.button(format!("{}  {}", icon::TRASH, tr("joint-remove"))).clicked() {
            remove = true;
        }
    }
    if let Some((id, v)) = drive {
        app.doc.drive(id, v);
    }
    if remove {
        let id = app.doc.joints[index].id;
        app.doc.joints.remove(index);
        app.doc.links.retain(|l| l.driver != id && l.driven != id);
    }
}

fn motion(app: &mut App, ui: &mut Ui) {
    ui.spacing_mut().slider_width = 170.0;
    ui.checkbox(&mut app.check_clashes, tr("clash-check"));
    if app.check_clashes {
        if app.scene.clashes.is_empty() {
            ui.label(RichText::new(format!("{}  {}", icon::CHECK_CIRCLE, tr("clash-none"))).color(app.skin.success));
        } else {
            for c in &app.scene.clashes {
                let name = |id| app.doc.part(id).map_or(String::new(), |p| p.name.clone());
                ui.label(RichText::new(format!("{}  {} ↔ {}  ({:.2} mm³)", icon::WARNING, name(c.a), name(c.b), c.volume)).color(app.skin.danger));
            }
        }
    }
    if app.doc.joints.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(tr("motion-empty")).weak());
        return;
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (glyph, key) = if app.playing { (icon::PAUSE, "motion-pause") } else { (icon::PLAY, "motion-play") };
        if crate::ui::primary_button(ui, &app.skin, &format!("{glyph}  {}", tr(key))).clicked() {
            app.playing = !app.playing;
            if app.play_joint.is_none_or(|id| !app.doc.joints.iter().any(|j| j.id == id)) {
                // Prefer a joint that drives others.
                app.play_joint = app.doc.links.first().map(|l| l.driver).or_else(|| app.doc.joints.first().map(|j| j.id));
            }
        }
        ui.add(egui::DragValue::new(&mut app.play_speed).speed(1.0).suffix(tr("motion-per-second")));
    });
    let mut drive = None;
    for j in &app.doc.joints {
        let driven = app.doc.links.iter().any(|l| l.driven == j.id);
        let unit = if j.kind == JointKind::Hinge { "°" } else { " mm" };
        let (lo, hi) = if j.limited { (j.min.min(j.max), j.max.max(j.min)) } else if j.kind == JointKind::Hinge { (0.0, 360.0) } else { (-100.0, 100.0) };
        let part = app.doc.part(j.part).map_or(String::new(), |p| p.name.clone());
        ui.horizontal(|ui| {
            if ui.radio(app.play_joint == Some(j.id), "").on_hover_text(tr("motion-drive")).clicked() {
                app.play_joint = Some(j.id);
            }
            ui.label(RichText::new(part).weak());
            if driven {
                ui.label(RichText::new(icon::LINK).color(app.skin.accent_2)).on_hover_text(tr("motion-linked"));
            }
        });
        let mut v = if j.limited { j.value } else { j.value.rem_euclid(hi - lo) + lo };
        if ui.add_enabled(!driven, egui::Slider::new(&mut v, lo..=hi).suffix(unit).max_decimals(1)).changed() {
            drive = Some((j.id, v));
        }
    }
    if let Some((id, v)) = drive {
        app.doc.drive(id, v);
    }
    links(app, ui);
}

/// The links between joints: which joint follows which, and how.
fn links(app: &mut App, ui: &mut Ui) {
    if app.doc.joints.len() < 2 {
        return;
    }
    ui.add_space(8.0);
    group_title(&app.skin, ui, "motion-links");
    let name = |app: &App, joint: Id| app.doc.joints.iter().find(|j| j.id == joint).and_then(|j| app.doc.part(j.part)).map_or_else(|| format!("#{joint}"), |p| p.name.clone());
    let mut remove = None;
    let mut changed = false;
    for i in 0..app.doc.links.len() {
        let (driver, driven) = (name(app, app.doc.links[i].driver), name(app, app.doc.links[i].driven));
        ui.label(RichText::new(format!("{driver}  {}  {driven}", icon::ARROW_RIGHT)).weak());
        let link = &mut app.doc.links[i];
        ui.horizontal(|ui| {
            changed |= ui.add(egui::DragValue::new(&mut link.ratio).speed(0.01).prefix("× ")).on_hover_text(tr("motion-link-ratio")).changed();
            changed |= ui.add(egui::DragValue::new(&mut link.offset).speed(0.5).prefix("+ ")).on_hover_text(tr("motion-link-offset")).changed();
            changed |= ui.add(egui::DragValue::new(&mut link.swing).speed(0.1).prefix("~ ")).on_hover_text(tr("motion-link-swing")).changed();
            changed |= ui.add_enabled(link.swing != 0.0, egui::DragValue::new(&mut link.cycles).speed(0.1).prefix("n ")).on_hover_text(tr("motion-link-cycles")).changed();
            if ui.small_button(icon::TRASH).on_hover_text(tr("motion-link-remove")).clicked() {
                remove = Some(i);
            }
            if !link.curve.is_empty() {
                ui.label(icon::WAVE_SINE).on_hover_text(tr("motion-link-curve"));
            }
        });
    }
    if let Some(i) = remove {
        app.doc.links.remove(i);
    }
    if changed {
        // Carry the new numbers through from a joint that leads.
        if let Some(lead) = app.doc.links.first().map(|l| l.driver) {
            if let Some(value) = app.doc.joints.iter().find(|j| j.id == lead).map(|j| j.value) {
                app.doc.drive(lead, value);
            }
        }
    }
    let joints: Vec<(Id, String)> = app.doc.joints.iter().map(|j| (j.id, name(app, j.id))).collect();
    let text = |id: Option<Id>| id.and_then(|id| joints.iter().find(|j| j.0 == id)).map_or_else(|| "…".to_string(), |j| j.1.clone());
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("link-driver").width(80.0).selected_text(text(app.new_link.0)).show_ui(ui, |ui| {
            for (id, label) in &joints {
                ui.selectable_value(&mut app.new_link.0, Some(*id), label);
            }
        }).response.on_hover_text(tr("motion-link-driver"));
        ui.label(icon::ARROW_RIGHT);
        egui::ComboBox::from_id_salt("link-driven").width(80.0).selected_text(text(app.new_link.1)).show_ui(ui, |ui| {
            for (id, label) in &joints {
                ui.selectable_value(&mut app.new_link.1, Some(*id), label);
            }
        }).response.on_hover_text(tr("motion-link-driven"));
        ui.add(egui::DragValue::new(&mut app.new_link.2).speed(0.01).prefix("× ")).on_hover_text(tr("motion-link-ratio"));
    });
    // A joint follows one other joint, and never, however indirectly, itself.
    let ready = match (app.new_link.0, app.new_link.1) {
        (Some(driver), Some(driven)) => {
            let mut leads = vec![driver];
            let mut at = driver;
            for _ in 0..64 {
                match app.doc.links.iter().find(|l| l.driven == at) {
                    Some(l) => {
                        at = l.driver;
                        leads.push(at);
                    }
                    None => break,
                }
            }
            driver != driven && !leads.contains(&driven) && !app.doc.links.iter().any(|l| l.driven == driven) && joints.iter().any(|j| j.0 == driver) && joints.iter().any(|j| j.0 == driven)
        }
        _ => false,
    };
    if ui.add_enabled(ready, egui::Button::new(format!("{}  {}", icon::LINK, tr("motion-link-add")))).on_disabled_hover_text(tr("motion-link-hint")).clicked() {
        if let (Some(driver), Some(driven)) = (app.new_link.0, app.new_link.1) {
            app.doc.links.push(gp_kernel::scene::Link::plain(driver, driven, app.new_link.2));
            if let Some(value) = app.doc.joints.iter().find(|j| j.id == driver).map(|j| j.value) {
                app.doc.drive(driver, value);
            }
            app.new_link = (None, None, 1.0);
        }
    }
}

