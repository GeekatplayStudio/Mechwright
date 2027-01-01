//! The ring that opens on right-click: at most eight commands around the
//! pointer, each always in the same direction, with its name. A place that
//! does not apply stays empty. "More…" lists everything else.

use eframe::egui::{self, Align2, Pos2, RichText, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as icon;

use crate::app::{App, Draft, Mode, tool_info};
use crate::command::{self, why_not};
use crate::i18n::tr;

const BUTTON: f32 = 40.0;
const RADIUS: f32 = 84.0;
/// Nearer to the middle than this, no direction is meant yet.
const DEAD: f32 = 24.0;
/// A press farther out than this is outside the ring.
const REACH: f32 = 190.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    /// A command, by its key.
    Do(&'static str),
    Library,
    More,
    FinishDraft,
    UndoPoint,
    CloseLoop,
    CancelDraft,
    Edit(crate::edit::Op),
    /// The shapes for a path, listed.
    Shapes,
}

#[derive(Clone)]
pub struct Item {
    pub icon: &'static str,
    pub label: String,
    pub action: Action,
    /// Why it cannot be used now.
    pub why: Option<String>,
    /// The tool in hand, or the setting that is on: drawn lit.
    pub active: bool,
}

/// Up, then clockwise.
pub type Ring = [Option<Item>; 8];

pub struct Pie {
    pub center: Pos2,
    pub ring: Ring,
    /// What "More…" lists.
    pub more: Vec<Item>,
    /// The list is shown in place of the ring.
    listing: bool,
    /// What the commands apply to, shown in the middle on hover.
    pub scope: String,
    opened_at: f64,
    /// The window it was opened in: a view may have one of its own.
    home: egui::ViewportId,
}

/// Open the ring by key, in the middle of the view that has the keys.
pub fn open_by_key(app: &mut App, ctx: &egui::Context) {
    let view = app.view_rects[app.active_view];
    let at = if view.is_positive() { view.center() } else { ctx.content_rect().center() };
    open(app, at, ctx.input(|i| i.time), ctx.viewport_id());
}

fn item(icon: &'static str, key: &str, action: Action) -> Item {
    Item { icon, label: tr(key), action, why: None, active: false }
}

/// A command as it stands now.
pub fn command(app: &App, key: &'static str) -> Item {
    let tool = crate::app::TOOLS.iter().find(|t| t.key == key);
    Item {
        icon: command::by_key(key).map_or("", |c| c.icon),
        label: tr(key),
        action: Action::Do(key),
        why: why_not(app, key),
        active: tool.is_some_and(|t| t.tool == app.tool) || key.starts_with("path-") && crate::path_edit::has(app, key) || key == "path-closed" && crate::path_edit::is_closed(app),
    }
}

fn more() -> Item {
    item(icon::DOTS_THREE_CIRCLE, "pie-more", Action::More)
}

/// Opens the list of shapes for a path.
fn shapes(app: &App) -> Item {
    Item { why: why_not(app, "path-round"), ..item(icon::PATH, "path-apply", Action::Shapes) }
}

/// The ring for the current situation, what "More…" lists, and what it is
/// all about.
fn situation(app: &App) -> (Ring, Vec<Item>, String) {
    let place = |key| Some(command(app, key));
    // Mid-drawing: only what finishes or abandons the shape.
    if app.draft != Draft::None {
        let undo = matches!(app.draft, Draft::Points { .. }).then(|| item(icon::ARROW_U_UP_LEFT, "pie-undo-point", Action::UndoPoint));
        let close = (app.tool != crate::app::Tool::Polygon && crate::pen::can_close(app)).then(|| item(icon::CIRCLE_NOTCH, "pie-close-loop", Action::CloseLoop));
        let ring = [Some(item(icon::CHECK, "pie-finish", Action::FinishDraft)), None, close, None, None, Some(item(icon::X, "pie-cancel", Action::CancelDraft)), undo, None];
        return (ring, Vec::new(), tr(tool_info(app.tool).key));
    }
    if crate::path_edit::editing(app).is_some() {
        let ring = [Some(Item { label: tr("mode-leave"), icon: icon::CUBE, ..command(app, "mode-edit") }), place("path-slice"), Some(shapes(app)), place("path-bend"), Some(more()), place("edit-delete"), place("path-closed"), place("view-fit")];
        let mut rest: Vec<Item> = crate::path_edit::SHAPES.iter().map(|k| command(app, k)).collect();
        rest.extend(["edit-select-all", "path-free"].map(|k| command(app, k)));
        return (ring, rest, tr("mode-edit"));
    }
    if app.mode == Mode::Edit {
        let (ring, more) = crate::edit::ring(app);
        return (ring, more, tr("mode-edit"));
    }
    let list = |keys: &[&'static str]| keys.iter().map(|k| command(app, k)).collect::<Vec<_>>();
    let n = app.selection.len();
    if n == 0 {
        // A tool in hand that is not one of these takes the place of Select.
        let here = tool_info(app.tool).key;
        let first = if ["tool-box", "tool-cylinder", "tool-rect", "tool-text"].contains(&here) { "tool-select" } else { here };
        let library = item(icon::BOOKS, "tools-library", Action::Library);
        let ring = [place(first), place("tool-box"), place("tool-cylinder"), place("tool-rect"), Some(more()), place("tool-text"), Some(library), place("view-fit")];
        let mut rest: Vec<Item> = crate::app::TOOLS.iter().map(|t| command(app, t.key)).collect();
        rest.extend(list(&["edit-paste", "edit-select-all", "edit-show-all"]));
        return (ring, rest, tr("pie-nothing-selected"));
    }
    let (up, right, left) = if n == 1 { ("mode-edit", "turn-z", "edit-hide") } else { ("bool-union", "bool-subtract", "bool-intersect") };
    let path = crate::path_edit::chosen(app).is_some();
    let right = if path { Some(shapes(app)) } else { place(right) };
    let ring = [place(up), place("edit-duplicate"), right, place("tool-drop"), Some(more()), place("edit-delete"), place(left), place("view-fit")];
    let mut rest = list(&["tool-select", "tool-lasso", "mode-edit", "edit-rename", "edit-hide", "edit-isolate", "edit-lock", "edit-see-through", "bool-separate"]);
    if path {
        rest.extend(list(&["path-slice", "path-closed", "path-free"]));
    }
    if n >= 2 {
        rest.extend(list(&["modify-group", "modify-snap", "modify-cut-clearance"]));
    }
    rest.extend(list(&["modify-ungroup"]));
    rest.extend(list(&["turn-x", "turn-y", "turn-z", "mirror-x", "mirror-y", "mirror-z", "props-copies-make", "modify-circle"]));
    if n == 1 {
        rest.extend(list(&["modify-cut-plane", "joint-add-hinge", "joint-add-slider"]));
    }
    rest.extend(list(&["step-materials", "print-strength"]));
    rest.extend(list(&["file-send-meshwright", "file-send-blender"]));
    let scope = if n == 1 { app.doc.part(app.selection[0]).map(|p| p.name.clone()).unwrap_or_default() } else { crate::i18n::trf("pie-parts-selected", &[&n]) };
    (ring, rest, scope)
}

pub fn open(app: &mut App, at: Pos2, time: f64, home: egui::ViewportId) {
    let (ring, more, scope) = situation(app);
    app.pie = Some(Pie { center: at, ring, more, listing: false, scope, opened_at: time, home });
}

/// The ring's commands as a list, for where there is no room to aim: a
/// row of the parts list.
pub fn open_list(app: &mut App, at: Pos2, time: f64, home: egui::ViewportId) {
    let (ring, rest, scope) = situation(app);
    let mut more: Vec<Item> = ring.into_iter().flatten().filter(|it| it.action != Action::More).collect();
    for it in rest {
        if !more.iter().any(|m| m.action == it.action) {
            more.push(it);
        }
    }
    app.pie = Some(Pie { center: at, ring: Default::default(), more, listing: true, scope, opened_at: time, home });
}

fn run(app: &mut App, action: Action, ctx: &egui::Context) {
    match action {
        Action::Do(key) => command::run(app, ctx, key),
        Action::Library => crate::library::toggle(app),
        Action::More | Action::Shapes => {}
        Action::CloseLoop => {
            let index = app.active_view;
            let cam = app.views[index];
            crate::pen::finish(app, ctx.pointer_hover_pos().unwrap_or_default(), &cam, app.view_rects[index], true);
        }
        Action::FinishDraft => match app.draft {
            Draft::Points { .. } => {
                let index = app.active_view;
                let cam = app.views[index];
                let at = ctx.pointer_hover_pos().unwrap_or_default();
                crate::pen::finish(app, at, &cam, app.view_rects[index], false);
            }
            Draft::Pull { .. } => app.commit_draft(),
            _ => {}
        },
        Action::UndoPoint => {
            if let Draft::Points { pts, .. } = &mut app.draft {
                pts.pop();
            }
        }
        Action::CancelDraft => app.draft = Draft::None,
        Action::Edit(op) => crate::edit::apply(app, op),
    }
}

/// The place in the ring a point lies towards: 0 is up, then clockwise.
fn towards(from_center: Vec2) -> Option<usize> {
    let far = from_center.length();
    if !(DEAD..=REACH).contains(&far) {
        return None;
    }
    let turn = from_center.angle() + std::f32::consts::FRAC_PI_2;
    Some((turn / (std::f32::consts::TAU / 8.0)).round().rem_euclid(8.0) as usize)
}

/// Draw the open ring and act on a click. Call once per frame, on top.
pub fn show(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let Some(pie) = app.pie.as_ref().filter(|p| p.home == ctx.viewport_id()) else { return };
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused);
    let mut chosen: Option<Action> = None;
    if pie.listing {
        list(app, &ctx, &mut chosen, &mut close);
    } else {
        ring(app, &ctx, &mut chosen, &mut close);
    }
    match chosen {
        Some(Action::More) => {
            if let Some(pie) = &mut app.pie {
                pie.listing = true;
                pie.opened_at = ctx.input(|i| i.time);
            }
        }
        Some(Action::Shapes) => {
            let list: Vec<Item> = crate::path_edit::SHAPES.iter().map(|k| command(app, k)).collect();
            if let Some(pie) = &mut app.pie {
                (pie.listing, pie.more, pie.scope) = (true, list, tr("path-apply"));
                pie.opened_at = ctx.input(|i| i.time);
            }
        }
        Some(action) => {
            app.pie = None;
            run(app, action, &ctx);
        }
        None if close => app.pie = None,
        None => {}
    }
}

fn ring(app: &App, ctx: &egui::Context, chosen: &mut Option<Action>, close: &mut bool) {
    let Some(pie) = &app.pie else { return };
    let skin = &app.skin;
    let now = ctx.input(|i| i.time);
    // Grows from half size in a moment; not at all for someone who has
    // asked the system for less movement.
    let t = if crate::access::calm() { 1.0 } else { (((now - pie.opened_at) / 0.15) as f32).clamp(0.0, 1.0) };
    let grow = 0.5 + 0.5 * (1.0 - (1.0 - t).powi(3));
    if t < 1.0 {
        ctx.request_repaint();
    }
    // Keep the whole ring and its names on screen.
    let screen = ctx.content_rect().shrink2(Vec2::new(RADIUS + 120.0, RADIUS + 46.0));
    let center = if screen.is_positive() { screen.clamp(pie.center) } else { ctx.content_rect().center() };
    let pointer = ctx.pointer_hover_pos().map(|p| p - center);
    let aimed = pointer.and_then(towards);

    egui::Area::new(egui::Id::unique("pie-menu")).order(egui::Order::Foreground).fixed_pos(Pos2::ZERO).interactable(true).show(ctx, |ui| crate::access::kept(ui, "ring", |ui| {
        // The whole circle listens, so that a direction is enough. The keys
        // stop on the commands themselves.
        let response = ui.interact(egui::Rect::from_center_size(center, Vec2::splat(REACH * 2.0)), egui::Id::unique("pie-area"), Sense::CLICK);
        let painter = ui.painter().clone();
        painter.circle_stroke(center, RADIUS * grow, Stroke::new(1.0, crate::skin::faded(skin.border, 0.6)));
        for (i, it) in pie.ring.iter().enumerate() {
            let Some(it) = it else { continue };
            let angle = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / 8.0;
            let out = Vec2::angled(angle);
            let pos = center + out * RADIUS * grow;
            let enabled = it.why.is_none();
            // Each command is a stop for Tab and the arrows, with its name
            // and, when it cannot be used, the reason.
            let stop = ui.interact(egui::Rect::from_center_size(pos, Vec2::splat(BUTTON)), egui::Id::unique(("pie-item", i)), if enabled { Sense::click() } else { Sense::focusable_noninteractive() });
            stop.widget_info(|| {
                let name = match &it.why {
                    Some(why) => format!("{}. {why}", it.label),
                    None => it.label.clone(),
                };
                egui::WidgetInfo::selected(egui::Role::MenuItem, enabled, it.active, name)
            });
            if stop.clicked() && enabled {
                *chosen = Some(it.action);
            }
            let hot = aimed == Some(i) || stop.has_focus();
            let size = if hot && enabled { BUTTON * 1.1 } else { BUTTON } * grow / 2.0;
            let (fill, ink) = if hot && enabled {
                (skin.accent, skin.on_accent)
            } else if it.active {
                (skin.tint(), skin.accent_2)
            } else if enabled {
                (skin.elevated, skin.text)
            } else {
                (skin.panel, crate::skin::faded(skin.muted, 0.5))
            };
            painter.circle_filled(pos + Vec2::new(0.0, 2.0), size + 1.0, skin.cast(crate::skin::Depth::Float).color);
            painter.circle(pos, size, fill, Stroke::new(if it.active { 2.0 } else { 1.0 }, if hot || it.active { skin.accent_2 } else { skin.border }));
            painter.text(pos, Align2::CENTER_CENTER, it.icon, skin.font(18.0), ink);
            // The name stands outside the ring; the reason joins it when aimed at.
            let text = match &it.why {
                Some(why) if hot => format!("{}\n{why}", it.label),
                _ => it.label.clone(),
            };
            let galley = painter.layout(text, skin.font(12.5), if enabled { skin.text } else { skin.muted }, 150.0);
            let gap = BUTTON / 2.0 + 10.0;
            let half = galley.size() / 2.0;
            let middle = match i {
                0 => pos - Vec2::new(0.0, gap + half.y),
                4 => pos + Vec2::new(0.0, gap + half.y),
                1..=3 => pos + Vec2::new(gap + half.x, 0.0),
                _ => pos - Vec2::new(gap + half.x, 0.0),
            };
            let bg = egui::Rect::from_center_size(middle, galley.size()).expand2(Vec2::new(6.0, 3.0));
            painter.rect_filled(bg, 4.0, skin.scrim());
            painter.galley(bg.min + Vec2::new(6.0, 3.0), galley, skin.text);
        }
        // The middle closes the ring and says what it applies to.
        let over_middle = pointer.is_some_and(|p| p.length() < DEAD);
        painter.circle(center, BUTTON / 2.0 * grow, if over_middle { skin.hover } else { skin.panel }, Stroke::new(1.0, skin.border));
        painter.circle_filled(center, 4.0, skin.muted);
        if over_middle && !pie.scope.is_empty() {
            let galley = painter.layout_no_wrap(pie.scope.clone(), skin.font(12.0), skin.text);
            let bg = egui::Rect::from_center_size(center + Vec2::new(0.0, BUTTON / 2.0 + 12.0), galley.size()).expand2(Vec2::new(6.0, 3.0));
            painter.rect_filled(bg, 4.0, skin.scrim());
            painter.galley(bg.min + Vec2::new(6.0, 3.0), galley, skin.text);
        }
        if response.clicked() {
            match aimed {
                Some(i) => {
                    if let Some(it) = pie.ring[i].as_ref().filter(|it| it.why.is_none()) {
                        *chosen = Some(it.action);
                    }
                }
                None => *close = true,
            }
        }
    }));
    // A press outside closes it.
    if t > 0.3 && ctx.input(|i| i.pointer.any_pressed()) && pointer.is_some_and(|p| p.length() > REACH) {
        *close = true;
    }
}

/// Everything else that fits the situation, by name.
fn list(app: &App, ctx: &egui::Context, chosen: &mut Option<Action>, close: &mut bool) {
    let Some(pie) = &app.pie else { return };
    let skin = &app.skin;
    let room = ctx.content_rect();
    let tall = (pie.more.len() as f32 * 36.0 + 70.0).min(room.height() - 40.0);
    let at = Pos2::new(pie.center.x.min(room.right() - 260.0), pie.center.y.min(room.bottom() - tall - 10.0)).max(room.min + Vec2::splat(10.0));
    let area = egui::Area::new(egui::Id::unique("pie-more")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
        skin.window().show(ui, |ui| crate::access::kept(ui, "ring-more", |ui| {
            ui.set_width(220.0);
            ui.label(RichText::new(&pie.scope).small().color(skin.muted));
            egui::ScrollArea::vertical().min_scrolled_height(tall - 60.0).max_height(tall - 60.0).show(ui, |ui| {
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                    for it in &pie.more {
                        let mut button = egui::Button::selectable(it.active, format!("{}   {}", it.icon, it.label)).truncate();
                        if let Some((mods, key)) = if let Action::Do(name) = it.action { command::key_of(app, name) } else { None } {
                            button = button.shortcut_text(command::key_text(ctx, mods, key));
                        }
                        let row = ui.add_enabled(it.why.is_none(), button);
                        let row = if let Some(why) = &it.why { row.on_disabled_hover_text(why) } else { row };
                        if row.clicked() {
                            *chosen = Some(it.action);
                        }
                    }
                });
                crate::access::follow(ui);
            });
        }));
    });
    let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p)));
    if outside && chosen.is_none() {
        *close = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Tool;
    use serde_json::json;

    fn names(ring: &Ring) -> Vec<Option<Action>> {
        ring.iter().map(|i| i.as_ref().map(|i| i.action)).collect()
    }

    #[test]
    fn directions_stay_where_they_are() {
        let (mut app, _) = command::tests::app("ring");
        for i in 0..2 {
            app.run_command("add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [i * 20, 0, 0]})).unwrap();
        }
        let ids: Vec<_> = app.doc.parts.iter().map(|p| p.id).collect();
        let mut rings = Vec::new();
        for count in 0..=2 {
            app.selection = ids[..count].to_vec();
            let (ring, more, scope) = situation(&app);
            assert!(!scope.is_empty());
            // More… is always down, Zoom to fit always up left.
            let here = names(&ring);
            assert!(here[4] == Some(Action::More) && here[7] == Some(Action::Do("view-fit")));
            // Each name once, and nothing without a name.
            for it in ring.iter().flatten().chain(&more) {
                assert!(!it.label.is_empty() && !it.icon.is_empty());
                if let Action::Do(key) = it.action {
                    assert!(command::by_key(key).is_some(), "{key}");
                }
            }
            rings.push(here);
        }
        // With one part or several, the same things are in the same places.
        for place in [1, 3, 5] {
            assert!(rings[1][place] == rings[2][place]);
        }
        assert!(rings[1][0] == Some(Action::Do("mode-edit")) && rings[2][0] == Some(Action::Do("bool-union")));
        // Every drawing tool can still be reached.
        app.selection.clear();
        app.tool = Tool::Cone;
        let (ring, more, _) = situation(&app);
        assert!(names(&ring)[0] == Some(Action::Do("tool-cone")) && ring[0].as_ref().unwrap().active);
        assert!(crate::app::TOOLS.iter().all(|t| more.iter().any(|m| m.action == Action::Do(t.key))));
    }

    #[test]
    fn a_direction_is_enough() {
        assert_eq!(towards(Vec2::new(0.0, -60.0)), Some(0));
        assert_eq!(towards(Vec2::new(60.0, -60.0)), Some(1));
        assert_eq!(towards(Vec2::new(60.0, 0.0)), Some(2));
        assert_eq!(towards(Vec2::new(0.0, 150.0)), Some(4));
        assert_eq!(towards(Vec2::new(-60.0, -5.0)), Some(6));
        assert_eq!(towards(Vec2::new(-50.0, -50.0)), Some(7));
        assert_eq!(towards(Vec2::new(5.0, 5.0)), None);
        assert_eq!(towards(Vec2::new(500.0, 0.0)), None);
    }
}
