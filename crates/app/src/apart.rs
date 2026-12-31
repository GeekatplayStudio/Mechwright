//! Looking inside: the parts pulled apart in the views while the project
//! stays as it is, and lids, doors and latches opened and shut.

use eframe::egui::{self, Response, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::scene::{Id, Joint};

use crate::app::{App, Draft, Mode, ToastKind, Tool};
use crate::i18n::tr;

/// Seconds it takes to open something.
const OPENING: f64 = 0.7;

#[derive(Default)]
pub struct State {
    /// How far the parts are drawn from their places, 0 to 1.
    pub far: f64,
    /// They were just pulled apart: see that they are all in the views.
    fit: bool,
    /// Said once that parts cannot be moved like this.
    told: bool,
    moving: Option<Moving>,
}

impl State {
    pub fn moving(&self) -> bool {
        self.moving.is_some()
    }
}

/// Joints on their way: which, from where, to where, and whether it waits
/// for the others.
struct Moving {
    joints: Vec<(Id, f64, f64, bool)>,
    at: f64,
}

pub fn on(app: &App) -> bool {
    app.apart.far > 0.0
}

/// Work that needs the parts where they are.
fn works(app: &App) -> bool {
    app.mode != Mode::Object || !matches!(app.tool, Tool::Select | Tool::Lasso) || app.draft != Draft::None || app.form.is_some() || crate::gear_match::is_open(app) || crate::strength::shown(app).is_some()
}

/// Pull the parts apart, or put them back.
pub fn toggle(app: &mut App) {
    if on(app) {
        app.apart.far = 0.0;
    } else {
        // What was begun is about the parts in their places.
        if app.draft == Draft::None && app.mode == Mode::Object {
            app.set_tool(Tool::Select);
        }
        (app.apart.far, app.apart.fit) = (1.0, true);
    }
}

/// Each frame, after the parts were built: work on them puts them back, and
/// what went out of the views comes into them.
pub fn seen(app: &mut App) {
    if !std::mem::take(&mut app.apart.fit) || !on(app) {
        return;
    }
    let Some((lo, hi)) = app.scene.seen(&app.doc, None) else { return };
    for (view, rect) in app.views.iter_mut().zip(app.view_rects) {
        if rect.width() < 8.0 {
            continue;
        }
        let inside = (0..8).all(|i| {
            let at = gp_kernel::glam::DVec3::from_array(std::array::from_fn(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] }));
            view.project(rect, at).is_some_and(|p| rect.contains(p))
        });
        if !inside {
            view.fit(lo, hi);
        }
    }
}

/// Dragging a part does nothing while they are apart: say why, once.
pub fn refuse(app: &mut App) {
    if !std::mem::replace(&mut app.apart.told, true) {
        app.toast(tr("toast-apart"), ToastKind::Bad);
    }
}

pub fn tick(app: &mut App, dt: f64) {
    if on(app) && works(app) {
        app.apart.far = 0.0;
    }
    let Some(moving) = app.apart.moving.as_mut() else { return };
    moving.at += dt / OPENING;
    let both = moving.joints.iter().any(|j| j.3) && moving.joints.iter().any(|j| !j.3);
    let at = moving.at;
    let now: Vec<(Id, f64)> = moving.joints.iter().map(|(id, from, to, waits)| {
        // Latches first, then the lid; back the other way.
        let t = if both { at * 2.0 - f64::from(u8::from(*waits)) } else { at }.clamp(0.0, 1.0);
        (*id, from + (to - from) * t * t * (3.0 - 2.0 * t))
    }).collect();
    if at >= 1.0 {
        app.apart.moving = None;
    }
    for (id, v) in now {
        app.doc.drive(id, v);
    }
}

/// What opens: of the selected things, or else everything.
fn lids(app: &App) -> Vec<&Joint> {
    let doc = &app.doc;
    let all: Vec<&Joint> = doc.joints.iter().filter(|j| j.open_at().is_some() && !doc.links.iter().any(|l| l.driven == j.id)).collect();
    let groups: Vec<Id> = doc.parts.iter().filter(|p| app.selection.contains(&p.id)).filter_map(|p| p.group).collect();
    let chosen: Vec<&Joint> = all.iter().copied().filter(|j| app.selection.contains(&j.part) || doc.part(j.part).and_then(|p| p.group).is_some_and(|g| groups.contains(&g))).collect();
    if chosen.is_empty() { all } else { chosen }
}

pub fn can_open(app: &App) -> bool {
    !lids(app).is_empty()
}

/// Something of it stands open.
pub fn is_open(app: &App) -> bool {
    lids(app).iter().any(|j| j.value.abs() > 1e-6)
}

/// Open what is shut, or shut what is open.
pub fn open_or_shut(app: &mut App) {
    let shut = is_open(app);
    // A latch is much smaller than the lid that it holds.
    let of = |j: &Joint| {
        let size = app.scene.built(j.part).map_or(0.0, |b| b.report.size.iter().product::<f64>());
        (app.doc.part(j.part).and_then(|p| p.group), size)
    };
    let all = lids(app);
    let joints: Vec<_> = all.iter().filter_map(|j| {
        let (group, size) = of(j);
        let latch = group.is_some() && all.iter().any(|o| of(o).0 == group && of(o).1 > size * 4.0);
        Some((j.id, j.value, if shut { 0.0 } else { j.open_at()? }, latch == shut))
    }).collect();
    if joints.is_empty() {
        return;
    }
    crate::running::stop(app);
    app.playing = false;
    app.apart.moving = Some(Moving { joints, at: 0.0 });
}

/// The buttons of a view that look inside. They stay where they are: the
/// slider comes to the right of all of them. `named` gives a button its name.
pub fn controls(app: &mut App, ui: &mut Ui, small: Vec2, mut named: impl FnMut(Response, String) -> Response) {
    let fits = |ui: &Ui, width: f32| ui.available_width() >= width;
    if fits(ui, small.x) && can_open(app) {
        let (glyph, key) = if is_open(app) { (icon::PACKAGE, "view-shut") } else { (icon::BOX_ARROW_UP, "view-open") };
        if named(ui.add(egui::Button::new(glyph).min_size(small)), tr(key)).clicked() {
            open_or_shut(app);
        }
    }
    if fits(ui, small.x) && app.doc.parts.iter().filter(|p| p.visible).count() > 1 {
        let lit = on(app);
        let button = egui::Button::selectable(lit, icon::ARROWS_OUT_CARDINAL).frame_when_inactive(true).min_size(small);
        if named(ui.add(button), tr(if lit { "view-apart-back" } else { "view-apart" })).clicked() {
            toggle(app);
        }
    }
    if on(app) && fits(ui, 120.0) {
        let skin = app.skin.clone();
        let mut share = app.apart.far * 100.0;
        let wide = (ui.available_width() - 80.0).clamp(40.0, 140.0);
        let changed = egui::Frame::new().fill(skin.panel).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
            ui.spacing_mut().slider_width = wide;
            let slider = ui.add(egui::Slider::new(&mut share, 1.0..=100.0).custom_parser(|t| crate::number::by_unit(t, "%")).suffix(" %").max_decimals(0));
            let slider = slider.on_hover_text(tr("view-apart-hint"));
            slider.widget_info(|| egui::WidgetInfo::slider(true, share, tr("view-apart")));
            slider.changed()
        }).inner;
        if changed {
            app.apart.far = (share / 100.0).clamp(0.01, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parts_are_pulled_apart_only_in_the_views() {
        let (mut app, _) = crate::command::tests::app("apart");
        app.run_command("add_box", json!({"width": 40, "depth": 40, "height": 20})).unwrap();
        app.run_command("add_box", json!({"width": 40, "depth": 40, "height": 4, "position": [0, 0, 20]})).unwrap();
        let lid = app.doc.parts[1].id;
        let was = app.doc.clone();
        toggle(&mut app);
        app.build_parts();
        let (real, _) = app.scene.bounds(&app.doc, Some(&[lid])).unwrap();
        let (drawn, _) = app.scene.seen(&app.doc, Some(&[lid])).unwrap();
        assert!((real.z - 20.0).abs() < 1e-6 && drawn.z > 21.0, "{real} {drawn}");
        assert!(app.doc == was);
        // Picked where it is seen.
        let from = gp_kernel::glam::DVec3::new(5.0, 5.0, 500.0);
        let (id, at) = app.scene.pick(&app.doc, from, -gp_kernel::glam::DVec3::Z, false).unwrap();
        assert!(id == lid && (at.z - drawn.z - 4.0).abs() < 1e-6);
        // A drawing tool needs them where they are.
        app.set_tool(Tool::Box);
        app.tick(0.02);
        assert!(!on(&app));
        toggle(&mut app);
        assert!(on(&app) && app.tool == Tool::Select);
        toggle(&mut app);
        assert!(!on(&app));
    }

    #[test]
    fn a_case_opens_its_latches_first_and_shuts_its_lid_first() {
        let (mut app, _) = crate::command::tests::app("lids");
        assert!(!can_open(&app));
        app.run_command("add_case", json!({"width": 180, "depth": 110, "height": 70, "assembled": true, "latch": "snap", "handle": true})).unwrap();
        let of = |app: &App, name: &str| app.doc.joints.iter().find(|j| app.doc.part(j.part).is_some_and(|p| p.name.starts_with(name))).unwrap().value;
        app.build_parts();
        assert!(can_open(&app) && !is_open(&app));
        open_or_shut(&mut app);
        app.tick(OPENING * 0.4);
        assert!(of(&app, "Latch") > 50.0 && of(&app, "Lid") == 0.0);
        app.tick(OPENING);
        assert!(of(&app, "Lid") == 180.0 && of(&app, "Handle") == 0.0 && is_open(&app) && !app.apart.moving());
        open_or_shut(&mut app);
        app.tick(OPENING * 0.4);
        assert!(of(&app, "Lid") < 90.0 && of(&app, "Latch") > 100.0);
        app.tick(OPENING);
        assert!(!is_open(&app));
    }
}
