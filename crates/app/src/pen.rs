//! Drawing a line point by point, as every drawing program does it: a click
//! sets a corner, press and drag a curve. What is there already can be taken
//! hold of again: a point moves, a handle bends the line. Over the first
//! point a small card asks whether the loop is to be closed.
//!
//! The pen leaves a path; the wall and the outline tools go on with a height.

use eframe::egui::{self, Pos2, Rect, Stroke, Ui, Vec2};
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::paths::{Knot, PathShape, Section};
use gp_kernel::profile::Profile;
use gp_kernel::shape::{Fill, Shape, Transform};

use crate::app::{App, Draft, ToastKind, Tool};
use crate::camera::Camera;
use crate::i18n::tr;
use crate::skin::{Skin, faded};
use crate::typing::Size;

/// How near a point or the end of a handle is taken hold of, in pixels.
pub const NEAR: f32 = 9.0;

/// A thing on a line that can be dragged.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hold {
    Point(usize),
    /// The end of a handle; true for the one ahead.
    Tip(usize, bool),
}

#[derive(Default)]
pub struct State {
    /// What is being dragged while drawing.
    held: Option<Hold>,
    /// The point held was set by this very press: both handles come out.
    fresh: bool,
    over: Option<Hold>,
    /// Where the question about the loop stands, in which view.
    card: Option<(usize, Rect)>,
    /// A wall or an outline with curves, whose height is being pulled: what
    /// is pulled is only seen in short pieces.
    curved: Option<PathShape>,
}

fn points(app: &App) -> &[Knot] {
    if let Draft::Points { pts, .. } = &app.draft { pts } else { &[] }
}

fn has_curve(pts: &[Knot]) -> bool {
    pts.iter().any(|k| !k.is_corner())
}

/// Whether what is drawn so far runs around something once it is closed.
pub fn can_close(app: &App) -> bool {
    let pts = points(app);
    pts.len() >= 3 || pts.len() == 2 && has_curve(pts)
}

/// Shift: to the nearest eighth of a turn around `from`.
fn to_eighth(from: DVec3, p: DVec3, step: f64) -> DVec3 {
    let d = p - from;
    let angle = (d.y.atan2(d.x) / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4;
    let way = DVec3::new(angle.cos(), angle.sin(), 0.0) * d.length();
    from + if step > 0.0 { (way / step).round() * step } else { way }
}

/// The ends of handles first, they are on top of the points.
fn under(app: &App, cam: &Camera, rect: Rect, at: Pos2) -> Option<Hold> {
    let near = |p: DVec3| cam.project(rect, app.draft_turn * p).map(|s| s.distance(at)).filter(|d| *d < NEAR);
    let pts = points(app);
    let tips = pts.iter().enumerate().flat_map(|(i, k)| [true, false].map(|ahead| (Hold::Tip(i, ahead), k.tip(ahead), k.place()))).filter(|(_, tip, at)| tip != at);
    let nearest = |of: Vec<(Hold, f32)>| of.into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).map(|f| f.0);
    nearest(tips.filter_map(|(h, tip, _)| Some((h, near(tip)?))).collect()).or_else(|| nearest(pts.iter().enumerate().filter_map(|(i, k)| Some((Hold::Point(i), near(k.place())?))).collect()))
}

/// The pointer with a tool that draws a line.
#[allow(clippy::too_many_arguments)]
pub fn draw(app: &mut App, response: &egui::Response, at: Pos2, on_plane: Option<DVec3>, shift: bool, alt: bool, free: bool, cam: &Camera, rect: Rect) {
    let primary = egui::PointerButton::Primary;
    let Some(mut p) = on_plane else { return };
    if app.draft == Draft::None {
        (app.pen.held, app.pen.over, app.pen.curved) = (None, None, None);
    }
    let step = if app.settings.snap && !free { app.settings.grid_step.max(1e-6) } else { 0.0 };
    let typed = app.typing.fixed(Size::Length).is_some() || app.typing.fixed(Size::Angle).is_some();

    if response.drag_started_by(primary) {
        let ctx = &response.ctx;
        let start = ctx.input(|i| i.pointer.press_origin()).unwrap_or(at);
        let there = under(app, cam, rect, start).filter(|_| !typed);
        app.pen.fresh = there.is_none();
        app.pen.held = there.or_else(|| {
            // A point where the button went down; the drag bends the line.
            let place = crate::viewport::on_drawing(app, cam, rect, start, free)?;
            add(app, place, shift, step, ctx);
            Some(Hold::Tip(points(app).len() - 1, true))
        });
    }
    if let Some(held) = app.pen.held {
        drag(app, held, p, shift, alt, step);
        if response.drag_stopped_by(primary) || !response.ctx.input(|i| i.pointer.primary_down()) {
            app.pen.held = None;
        }
        return;
    }

    app.pen.over = if typed { None } else { under(app, cam, rect, at) };
    let (many, closes) = (points(app).len(), can_close(app));
    if let Draft::Points { pts, cur } = &mut app.draft {
        if let Some(last) = pts.last().map(Knot::place) {
            if shift {
                p = to_eighth(last, p, step);
            }
            p = app.typing.held(last, p, step);
        }
        // The line shows where it would go: into the point it is over.
        if let Some(Hold::Point(i)) = app.pen.over {
            p = pts[i].place();
        }
        *cur = p;
    }
    if app.pen.over.is_some() {
        response.ctx.set_cursor_icon(egui::CursorIcon::Move);
    }
    if response.double_clicked_by(primary) {
        finish(app, at, cam, rect, false);
    } else if response.clicked_by(primary) {
        match app.pen.over {
            Some(Hold::Point(i)) if alt => bend(app, i),
            Some(Hold::Point(0)) if closes => finish(app, at, cam, rect, true),
            // Already there: it is for dragging.
            Some(_) if many > 0 => {}
            _ => add(app, p, false, 0.0, &response.ctx),
        }
    }
}

/// One more corner.
fn add(app: &mut App, mut p: DVec3, shift: bool, step: f64, ctx: &egui::Context) {
    match &mut app.draft {
        Draft::Points { pts, cur } => {
            if let Some(last) = pts.last().map(Knot::place) {
                p = app.typing.held(last, if shift { to_eighth(last, p, step) } else { p }, step);
                if (last - p).length() < 1e-6 {
                    return;
                }
            }
            pts.push(Knot::corner(p));
            *cur = p;
        }
        _ => {
            app.draft = Draft::Points { pts: vec![Knot::corner(p)], cur: p };
            // From here on the keys belong to the line.
            ctx.memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
        }
    }
    app.typing.next_corner();
}

fn drag(app: &mut App, held: Hold, p: DVec3, shift: bool, alt: bool, step: f64) {
    let fresh = app.pen.fresh;
    let Draft::Points { pts, cur } = &mut app.draft else { return };
    match held {
        Hold::Point(i) if i < pts.len() => {
            let beside = if i > 0 { Some(i - 1) } else { (pts.len() > 1).then_some(1) };
            let to = match beside.filter(|_| shift) {
                Some(b) => to_eighth(pts[b].place(), p, step),
                None => p,
            };
            pts[i].at = to.to_array();
        }
        Hold::Tip(i, ahead) if i < pts.len() => {
            let at = pts[i].place();
            let to = if shift { to_eighth(at, p, 0.0) } else { p };
            if fresh && !alt && !pts[i].free {
                pts[i] = Knot::smooth(at, to - at);
            } else {
                pts[i].pull(ahead, to, alt);
            }
        }
        _ => return,
    }
    *cur = p;
}

/// A corner becomes a curve and a curve a corner.
fn bend(app: &mut App, i: usize) {
    if let Draft::Points { pts, .. } = &mut app.draft {
        let mut path = PathShape::new(pts.clone(), false);
        path.bend_or_sharpen(i);
        *pts = path.knots;
    }
}

/// The line is drawn. The pen's becomes a path with its points open for
/// changing; a wall and an outline are pulled up.
pub fn finish(app: &mut App, at: Pos2, cam: &Camera, rect: Rect, close: bool) {
    let pts = points(app).to_vec();
    let closed = app.tool == Tool::Polygon || close && can_close(app);
    let enough = if closed { can_close(app) } else { pts.len() >= 2 };
    app.pen.held = None;
    if !enough {
        app.draft = Draft::None;
        return;
    }
    let path = PathShape::new(pts, closed);
    if app.tool == Tool::Pen {
        app.draft = Draft::None;
        commit(app, path);
        return;
    }
    let middle = path.middle();
    let path = path.moved(-middle);
    let wide = app.settings.params.wall.max(1.2);
    let mut flat: Vec<[f64; 2]> = path.line().iter().map(|s| [s.at.x, s.at.y]).collect();
    if closed {
        flat.pop();
    }
    let profile = if app.tool == Tool::Polygon { Profile::Polygon { points: flat } } else { Profile::Path { points: flat, width: wide, closed } };
    app.pen.curved = has_curve(&path.knots).then_some(path);
    crate::viewport::start_pull(app, profile, middle, at);
    crate::viewport::offset_anchor(app, cam, rect);
}

fn commit(app: &mut App, path: PathShape) {
    if let Err(e) = path.check() {
        app.toast(e.to_string(), ToastKind::Bad);
        return;
    }
    let middle = path.middle();
    let place = gp_kernel::scene::to_transform(&DMat4::from_rotation_translation(app.draft_turn, app.draft_turn * middle));
    let clean = |v: f64| (v * 1e6).round() / 1e6 + 0.0;
    let id = app.doc.add(Shape::Path(path.moved(-middle)), Fill::Solid, Transform { pos: place.pos.map(clean), ..place });
    app.enter_edit(id);
}

/// What was pulled up, when it has curves: they stay curves that can be
/// changed. None for one that is all corners.
pub fn pulled(app: &mut App, profile: &Profile, height: f64) -> Option<Shape> {
    let mut path = app.pen.curved.take()?;
    (path.section, path.width) = match profile {
        Profile::Path { width, .. } => (Section::Wall, *width),
        Profile::Polygon { .. } => (Section::Filled, 2.0),
        _ => return None,
    };
    path.height = height;
    path.segments = app.settings.params.segments.max(8);
    Some(Shape::Path(path))
}

/// The handles of a point: a line to each and a ring at its end.
pub fn handles(painter: &egui::Painter, skin: &Skin, at: Option<Pos2>, tips: [Option<Pos2>; 2], lit: [bool; 2]) {
    let Some(at) = at else { return };
    for (tip, lit) in tips.into_iter().zip(lit) {
        let Some(tip) = tip else { continue };
        let color = if lit { skin.accent } else { skin.accent_2 };
        painter.line_segment([at, tip], Stroke::new(1.0, faded(color, 0.8)));
        painter.circle(tip, if lit { 5.5 } else { 4.0 }, skin.canvas, Stroke::new(1.5, color));
    }
}

/// A point of a line: a small square, filled when it is picked.
pub fn point(painter: &egui::Painter, skin: &Skin, at: Option<Pos2>, picked: bool, lit: bool) {
    let Some(at) = at else { return };
    let half = if lit { 5.5 } else { 4.0 };
    let r = Rect::from_center_size(at, Vec2::splat(half * 2.0));
    painter.rect(r, 1.0, if picked { skin.accent } else { skin.canvas }, Stroke::new(1.5, if lit { skin.accent } else { skin.accent_2 }), egui::StrokeKind::Middle);
}

/// What is drawn so far.
pub fn overlay(app: &App, painter: &egui::Painter, cam: &Camera, rect: Rect) {
    let Draft::Points { pts, cur } = &app.draft else { return };
    let skin = &app.skin;
    let see = |p: DVec3| cam.project(rect, app.draft_turn * p);
    let line = |knots: Vec<Knot>, closed: bool, stroke: Stroke| {
        let way: Vec<Pos2> = PathShape { segments: 180, ..PathShape::new(knots, closed) }.line().iter().filter_map(|s| see(s.at)).collect();
        painter.add(egui::Shape::line(way, stroke));
    };
    line(pts.clone(), false, Stroke::new(1.5, skin.accent_2));
    // From the last point to the pointer.
    if let (Some(last), None) = (pts.last(), app.pen.held) {
        let to = match app.pen.over {
            Some(Hold::Point(0)) if can_close(app) => Some(pts[0]),
            Some(_) => None,
            None => Some(Knot::corner(*cur)),
        };
        if let Some(to) = to {
            line(vec![*last, to], false, Stroke::new(1.5, faded(skin.accent_2, 0.7)));
        }
    }
    let busy = app.pen.held.or(app.pen.over);
    for (i, k) in pts.iter().enumerate() {
        let tip = |ahead: bool| (k.tip(ahead) != k.place()).then(|| see(k.tip(ahead))).flatten();
        handles(painter, skin, see(k.place()), [tip(true), tip(false)], [busy == Some(Hold::Tip(i, true)), busy == Some(Hold::Tip(i, false))]);
    }
    for (i, k) in pts.iter().enumerate() {
        point(painter, skin, see(k.place()), false, busy == Some(Hold::Point(i)));
    }
    if let (Some(Hold::Point(0)), true, Some(at)) = (app.pen.over, can_close(app), pts.first().and_then(|k| see(k.place()))) {
        painter.circle_stroke(at, 10.0, Stroke::new(2.0, skin.accent));
    }
}

/// Over the first point: close the loop? The card stands beside the point
/// and goes when the pointer leaves both.
pub fn card(app: &mut App, ui: &Ui, rect: Rect, index: usize) {
    let asks = matches!(app.tool, Tool::Pen | Tool::Wall) && app.pen.held.is_none() && app.pie.is_none() && can_close(app) && app.active_view == index;
    let cam = app.views[index];
    let first = points(app).first().and_then(|k| cam.project(rect, app.draft_turn * k.place())).filter(|p| asks && rect.contains(*p));
    let (Some(first), Some(at)) = (first, ui.input(|i| i.pointer.hover_pos())) else {
        app.pen.card = app.pen.card.filter(|c| c.0 != index);
        return;
    };
    let shown = app.pen.card.filter(|c| c.0 == index).map(|c| c.1);
    let on_card = shown.is_some_and(|r| r.expand(6.0).contains(at) || Rect::from_two_pos(first, r.min).expand(6.0).contains(at));
    if !(first.distance(at) < NEAR || on_card) {
        app.pen.card = None;
        return;
    }
    let size = shown.map_or(Vec2::new(250.0, 84.0), |r| r.size());
    let mut corner = first + Vec2::splat(16.0);
    if corner.x + size.x > rect.right() {
        corner.x = first.x - 16.0 - size.x;
    }
    if corner.y + size.y > rect.bottom() {
        corner.y = first.y - 16.0 - size.y;
    }
    let mut close = None;
    let skin = app.skin.clone();
    let area = egui::Area::new(egui::Id::unique("close-the-loop")).order(egui::Order::Foreground).fixed_pos(corner).show(ui.ctx(), |ui| {
        skin.window().show(ui, |ui| {
            ui.label(egui::RichText::new(tr("pen-close")).strong());
            ui.horizontal(|ui| {
                let yes = egui::Button::new(egui::RichText::new(tr("pen-close-yes")).color(skin.on_accent)).fill(skin.accent);
                if ui.add(yes).clicked() {
                    close = Some(true);
                }
                if ui.button(tr("pen-close-no")).clicked() {
                    close = Some(false);
                }
            });
        });
    });
    app.pen.card = Some((index, area.response.rect));
    if let Some(close) = close {
        app.pen.card = None;
        finish(app, at, &cam, rect, close);
    }
}

#[cfg(test)]
#[path = "pen_tests.rs"]
mod tests;
