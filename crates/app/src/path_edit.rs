//! A path while its shape is edited: its points and handles, and the slices
//! where the shape on it changes. Everything is dragged where it is, and can
//! be typed in Properties.

use std::borrow::Cow;

use eframe::egui::{self, Pos2, Rect, Stroke, Ui, Vec2};
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::paths::{self, Knot, PathShape, Section, Slice};
use gp_kernel::scene::{Id, Part};
use gp_kernel::shape::Shape;

use crate::app::{App, Mode, ToastKind};
use crate::camera::{Camera, ray_plane};
use crate::i18n::tr;
use crate::pen::{self, Hold, NEAR};
use crate::skin::faded;
use crate::viewport::segment_distance;

/// A part that takes longer than this to build, ms, is built when it is let
/// go; until then only its line follows the hand.
const SLOW: f64 = 60.0;

/// What is under the pointer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    Hold(Hold),
    /// A slice, to be pushed along the path.
    Ring(usize),
    /// The middle of the picked slice, to put it beside the path.
    Middle,
    /// A square of the picked slice: wider, taller, or both.
    Side(bool, bool),
    /// On the line itself, between two points, and how far on the way.
    Line { span: usize, t: f64, share: f64 },
}

struct Drag {
    what: Hit,
    /// The part as it was.
    before: Part,
    path: PathShape,
    now: PathShape,
    /// Where it was taken hold of.
    from: Pos2,
    moved: bool,
}

#[derive(Default)]
pub struct State {
    of: Option<Id>,
    /// The picked points.
    pub points: Vec<usize>,
    pub slice: Option<usize>,
    /// The next click on the line puts a slice there.
    pub adding: bool,
    over: Option<Hit>,
    drag: Option<Drag>,
    /// A rectangle being drawn around points.
    area: Option<(usize, Pos2, Pos2)>,
}

/// The path of a part, if it is one.
pub fn path_of(app: &App, id: Id) -> Option<&PathShape> {
    match &app.doc.part(id)?.shape {
        Shape::Path(path) => Some(path),
        _ => None,
    }
}

/// The path whose points are being edited.
pub fn editing(app: &App) -> Option<Id> {
    app.focus.filter(|id| app.mode == Mode::Edit && path_of(app, *id).is_some())
}

/// The one path that commands are about.
pub fn chosen(app: &App) -> Option<Id> {
    match (editing(app), &app.selection[..]) {
        (Some(id), _) => Some(id),
        (None, [id]) if path_of(app, *id).is_some() => Some(*id),
        _ => None,
    }
}

/// Every selected path.
pub fn all_chosen(app: &App) -> Vec<Id> {
    app.selection.iter().copied().filter(|id| path_of(app, *id).is_some()).collect()
}

/// Once a frame: what was picked belongs to the path that is being edited,
/// and only as long as it has so many points.
pub fn sync(app: &mut App) {
    let id = editing(app);
    if app.path_edit.of != id {
        app.path_edit = State { of: id, adding: app.path_edit.adding && id.is_some(), ..State::default() };
    }
    let Some(path) = id.and_then(|id| path_of(app, id)) else { return };
    let (knots, slices) = (path.knots.len(), path.slices.len());
    let adding = path.takes_slices().is_ok();
    app.path_edit.points.retain(|i| *i < knots);
    app.path_edit.slice = app.path_edit.slice.filter(|i| *i < slices);
    app.path_edit.adding &= adding;
}

/// The path as it is on screen: in the hand, or as it is stored.
fn seen(app: &App) -> Option<(Cow<'_, PathShape>, DMat4)> {
    let id = editing(app)?;
    let pose = app.doc.pose(app.doc.part(id)?);
    let path = app.path_edit.drag.as_ref().map_or_else(|| path_of(app, id), |d| Some(&d.now))?;
    Some((Cow::Borrowed(path), pose))
}

/// Put a changed path into its part.
pub fn store(app: &mut App, id: Id, path: PathShape) -> bool {
    if let Err(e) = path.check() {
        app.fail(e);
        return false;
    }
    if let Some(part) = app.doc.part_mut(id) {
        part.shape = Shape::Path(path);
    }
    true
}

/// The same for what makes it thicker or thinner: what stood on the plate
/// stands on it again.
pub fn restand(app: &mut App, before: &Part, path: PathShape) -> bool {
    let fill = app.doc.part(before.id).map_or(before.fill, |p| p.fill);
    match paths::changed(before, path, fill, &app.fonts) {
        Ok(next) => {
            if let Some(part) = app.doc.part_mut(before.id) {
                *part = next;
            }
            true
        }
        Err(e) => {
            app.fail(e);
            false
        }
    }
}

// ---- commands ------------------------------------------------------------

/// The shapes that can be put on a path, by the command that does it.
pub const SHAPES: [&str; 8] = ["path-round", "path-square", "path-polygon", "path-star", "path-wall", "path-filled", "path-outline-of", "path-line"];

/// Give the selected paths a shape.
pub fn give(app: &mut App, key: &str) {
    let own = (key == "path-outline-of").then(|| lender(app)).flatten();
    for id in all_chosen(app) {
        let Some((before, mut path)) = app.doc.part(id).cloned().zip(path_of(app, id).cloned()) else { continue };
        let section = match key {
            "path-round" => Section::Round,
            "path-square" => Section::Rectangle,
            "path-polygon" => match path.section {
                Section::Polygon { corners } => Section::Polygon { corners },
                _ => Section::Polygon { corners: 6 },
            },
            "path-star" => match path.section {
                Section::Star { points, inner } => Section::Star { points, inner },
                _ => Section::Star { points: 5, inner: 0.5 },
            },
            "path-wall" => Section::Wall,
            "path-filled" => Section::Filled,
            "path-outline-of" => match own.and_then(|id| app.doc.part(id)).map(|p| paths::outline_of(&p.shape)) {
                Some(Ok((section, [w, h]))) => {
                    path.give(section.clone());
                    (path.width, path.height) = (w, h);
                    section
                }
                Some(Err(e)) => return app.fail(e),
                None => return,
            },
            _ => Section::Line,
        };
        let fits = section != Section::Filled || path.closed;
        path.give(section);
        if !fits {
            app.toast(tr("why-path-open"), ToastKind::Info);
        } else {
            restand(app, &before, path);
        }
    }
    // The path itself stays what is being worked on.
    if own.is_some() {
        app.selection = all_chosen(app);
    }
}

/// Whether a path has the shape of this command now.
pub fn has(app: &App, key: &str) -> bool {
    let name = match key {
        "path-square" => "rectangle",
        "path-outline-of" => "outline",
        _ => key.trim_start_matches("path-"),
    };
    chosen(app).and_then(|id| path_of(app, id)).is_some_and(|p| p.section.key() == name)
}

/// The other selected part, whose outline can go along the path.
fn lender(app: &App) -> Option<Id> {
    app.selection.iter().copied().find(|id| app.doc.part(*id).is_some_and(|p| paths::outline_of(&p.shape).is_ok()))
}

pub fn why_not(app: &App, key: &str) -> Option<String> {
    let need = |yes: bool, key: &str| (!yes).then(|| tr(key));
    if key == "path-along" {
        return need(crate::outline::candidate(app).is_some() || matches!(app.selection[..], [id] if app.doc.part(id).is_some_and(|p| paths::outline_of(&p.shape).is_ok())), "why-no-outline");
    }
    if key == "path-outline-of" {
        return need(!all_chosen(app).is_empty() && lender(app).is_some(), "why-path-and-outline");
    }
    if SHAPES.contains(&key) {
        let all = all_chosen(app);
        let open = key == "path-filled" && all.iter().any(|id| path_of(app, *id).is_some_and(|p| !p.closed));
        return need(!all.is_empty(), "why-path").or_else(|| need(!open, "why-path-open"));
    }
    let Some(path) = chosen(app).and_then(|id| path_of(app, id)) else { return Some(tr("why-path")) };
    let picked = &app.path_edit.points;
    match key {
        "path-slice" => need(!path.is_line(), "why-path-shape").or_else(|| need(path.section != Section::Filled, "why-path-filled")),
        "path-closed" => need(path.closed || path.knots.len() >= 3 || path.knots.iter().any(|k| !k.is_corner()), "why-path-short"),
        "path-bend" => need(!picked.is_empty(), "why-path-point"),
        "path-free" => need(!path.is_line(), "why-path-shape"),
        _ => None,
    }
}

/// Close the loop, or open it again.
pub fn close(app: &mut App) {
    let Some(id) = chosen(app) else { return };
    let Some((before, mut path)) = app.doc.part(id).cloned().zip(path_of(app, id).cloned()) else { return };
    path.closed = !path.closed;
    // What was filled is a wall around it once it is open.
    if !path.closed && path.section == Section::Filled {
        path.give(Section::Wall);
    }
    if path.is_line() { store(app, id, path) } else { restand(app, &before, path) };
}

pub fn is_closed(app: &App) -> bool {
    chosen(app).and_then(|id| path_of(app, id)).is_some_and(|p| p.closed)
}

/// Wait for a click on the line; from the keyboard, twice, in the middle of
/// the widest gap.
pub fn add_slice(app: &mut App) {
    let Some(id) = chosen(app) else { return };
    if editing(app).is_none() {
        app.enter_edit(id);
        sync(app);
    } else if app.path_edit.adding {
        let Some(path) = path_of(app, id) else { return };
        let mut at: Vec<f64> = path.slices.iter().map(|s| s.at).collect();
        at.insert(0, 0.0);
        at.push(1.0);
        let gap = at.windows(2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0]))).map_or(0.5, |w| (w[0] + w[1]) / 2.0);
        slice_at(app, id, gap);
        return;
    }
    app.path_edit.adding = true;
}

fn slice_at(app: &mut App, id: Id, share: f64) {
    let Some(mut path) = path_of(app, id).cloned() else { return };
    let slice = Slice { section: None, ..path.slice_at(share) };
    let i = path.add_slice(slice);
    if store(app, id, path) {
        (app.path_edit.slice, app.path_edit.adding) = (Some(i), false);
        app.path_edit.points.clear();
    }
}

/// The picked points become curves, or corners when they all are curves.
pub fn bend(app: &mut App) {
    let Some((id, mut path)) = editing(app).and_then(|id| Some((id, path_of(app, id)?.clone()))) else { return };
    let picked = app.path_edit.points.clone();
    let corners: Vec<usize> = picked.iter().copied().filter(|i| path.knots[*i].is_corner()).collect();
    for i in if corners.is_empty() { picked } else { corners } {
        path.bend_or_sharpen(i);
    }
    store(app, id, path);
}

/// What is picked is taken away: points, or the slice.
pub fn remove(app: &mut App) {
    if let Some(why) = why_keep(app) {
        app.toast(why, ToastKind::Info);
        return;
    }
    let Some((id, mut path)) = editing(app).and_then(|id| Some((id, path_of(app, id)?.clone()))) else { return };
    if let Some(i) = app.path_edit.slice.take() {
        let before = app.doc.part(id).cloned();
        path.slices.remove(i);
        if let Some(before) = before {
            restand(app, &before, path);
        }
        return;
    }
    let mut gone = std::mem::take(&mut app.path_edit.points);
    gone.sort_unstable();
    for i in gone.into_iter().rev() {
        path.knots.remove(i);
    }
    store(app, id, path);
}

pub fn why_keep(app: &App) -> Option<String> {
    let path = editing(app).and_then(|id| path_of(app, id))?;
    if app.path_edit.slice.is_some() {
        return None;
    }
    let n = app.path_edit.points.len();
    if n == 0 { Some(tr("why-path-pick")) } else { (!path.can_lose(n)).then(|| tr("why-path-two")) }
}

/// A path along the outline of a drawn part.
pub fn along(app: &mut App) {
    let Some(id) = app.selection.first().copied() else { return };
    if let Some(done) = app.run_command("path_from_outline", serde_json::json!({ "id": id })) {
        if let Some(new) = done["id"].as_u64() {
            app.enter_edit(new);
        }
    }
}

/// Points, edges and faces in place of the path.
pub fn free(app: &mut App) {
    let Some(id) = chosen(app) else { return };
    let mesh = app.scene.built(id).and_then(|b| b.solid.as_ref().ok()).ok_or(gp_kernel::KernelError::Empty).and_then(|s| gp_kernel::edit::EditMesh::open(s));
    match mesh.and_then(|m| app.doc.set_mesh(id, m)) {
        Ok(()) => app.toast(tr("path-free-done"), ToastKind::Info),
        Err(e) => app.fail(e),
    }
}

/// Everything that can be picked: all points.
pub fn pick_all(app: &mut App) {
    if let Some(n) = editing(app).and_then(|id| path_of(app, id)).map(|p| p.knots.len()) {
        app.path_edit.points = (0..n).collect();
        app.path_edit.slice = None;
    }
}

/// The arrow keys: points by a step of the grid, a slice along the path.
pub fn nudge(app: &mut App, way: DVec3, right: f64) {
    let Some((id, mut path)) = editing(app).and_then(|id| Some((id, path_of(app, id)?.clone()))) else { return };
    let Some(pose) = app.doc.part(id).map(|p| app.doc.pose(p)) else { return };
    if let Some(i) = app.path_edit.slice {
        let long = path.length().max(1e-6);
        path.slide(i, path.slices[i].at + right * way.length() / long);
    } else if app.path_edit.points.is_empty() {
        return;
    } else {
        let by = pose.inverse().transform_vector3(way);
        for i in &app.path_edit.points {
            path.knots[*i].at = clean(path.knots[*i].place() + by);
        }
    }
    store(app, id, path);
}

// ---- the pointer ---------------------------------------------------------

fn clean(v: DVec3) -> [f64; 3] {
    v.to_array().map(|c| (c * 1e6).round() / 1e6 + 0.0)
}

/// The middle of a slice, its two axes and which way the path goes there.
fn slice_frame(path: &PathShape, s: &Slice) -> Option<[DVec3; 4]> {
    let f = path.frame(s.at)?;
    let (sin, cos) = (path.turn + s.turn).to_radians().sin_cos();
    let up = s.shift[1] + if path.section == Section::Wall { s.height / 2.0 } else { 0.0 };
    Some([f.at + f.left * s.shift[0] + f.up * up, f.left * cos + f.up * sin, f.up * cos - f.left * sin, f.way])
}

/// The squares of a slice on screen: wider, taller, both.
fn squares(path: &PathShape, s: &Slice, see: &dyn Fn(DVec3) -> Option<Pos2>) -> Vec<(Hit, Pos2)> {
    let Some([middle, wide, tall, _]) = slice_frame(path, s) else { return Vec::new() };
    let Some(c) = see(middle) else { return Vec::new() };
    let (w, h) = (wide * s.width / 2.0, tall * s.height / 2.0);
    // Seen edge on, a size has no square: it would lie on the middle.
    let seen = [w, h].map(|v| see(middle + v).is_some_and(|p| p.distance(c) > 2.0));
    let out = |p: DVec3| {
        let at = see(p)?;
        // A little outside, so that a small slice has room for them.
        Some(at + (at - c).normalized() * 10.0)
    };
    [(true, false, w), (false, true, h), (true, true, w + h)].into_iter().filter(|q| (!q.0 || seen[0]) && (!q.1 || seen[1])).filter_map(|(a, b, off)| Some((Hit::Side(a, b), out(middle + off)?))).collect()
}

fn on_line(path: &PathShape, see: &dyn Fn(DVec3) -> Option<Pos2>, at: Pos2, near: f32) -> Option<Hit> {
    let line = path.line();
    let long = line.last()?.far.max(1e-9);
    let mut best: Option<(f32, Hit)> = None;
    for w in line.windows(2) {
        let (Some(a), Some(b)) = (see(w[0].at), see(w[1].at)) else { continue };
        let d = segment_distance(at, a, b);
        if d < near && best.is_none_or(|b| d < b.0) {
            let along = ((at - a).dot(b - a) / (b - a).length_sq().max(1e-6)).clamp(0.0, 1.0);
            let from = if w[0].span == w[1].span { w[0].t } else { 0.0 };
            let (far, along) = (w[0].far + (w[1].far - w[0].far) * f64::from(along), f64::from(along));
            best = Some((d, Hit::Line { span: w[1].span, t: from + (w[1].t - from) * along, share: far / long }));
        }
    }
    best.map(|b| b.1)
}

/// Whether the handles of a point are shown: of those picked and the ones
/// beside them, or of all when there are few.
fn shows(app: &App, path: &PathShape, i: usize) -> bool {
    path.knots.len() <= 12 || app.path_edit.points.iter().any(|p| p.abs_diff(i) <= 1)
}

fn hit(app: &App, index: usize, rect: Rect, at: Pos2) -> Option<Hit> {
    let (path, pose) = seen(app)?;
    let cam = &app.views[index];
    let see = |p: DVec3| cam.project(rect, pose.transform_point3(p));
    if app.path_edit.adding {
        return on_line(&path, &see, at, 30.0);
    }
    if let Some(s) = app.path_edit.slice.and_then(|i| path.slices.get(i)) {
        if let Some(found) = squares(&path, s, &see).into_iter().find(|(_, p)| p.distance(at) < NEAR) {
            return Some(found.0);
        }
        if slice_frame(&path, s).and_then(|f| see(f[0])).is_some_and(|p| p.distance(at) < NEAR) {
            return Some(Hit::Middle);
        }
    }
    let nearest = |of: Vec<(Hold, DVec3)>| of.into_iter().filter_map(|(h, p)| Some((h, see(p)?.distance(at)))).filter(|f| f.1 < NEAR).min_by(|a, b| a.1.total_cmp(&b.1)).map(|f| Hit::Hold(f.0));
    let tips = path.knots.iter().enumerate().filter(|(i, _)| shows(app, &path, *i)).flat_map(|(i, k)| [true, false].map(|a| (Hold::Tip(i, a), k.tip(a), k.place()))).filter(|t| t.1 != t.2).map(|t| (t.0, t.1)).collect();
    let points = path.knots.iter().enumerate().map(|(i, k)| (Hold::Point(i), k.place())).collect();
    nearest(tips).or_else(|| nearest(points)).or_else(|| {
        let rings = path.slices.iter().enumerate().filter(|_| path.takes_slices().is_ok());
        rings.filter_map(|(i, s)| {
            let ring: Vec<Pos2> = path.ring(s.at).into_iter().filter_map(see).collect();
            let d = (0..ring.len()).map(|k| segment_distance(at, ring[k], ring[(k + 1) % ring.len()])).fold(f32::MAX, f32::min);
            (d < 6.0).then_some((i, d))
        }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|r| Hit::Ring(r.0))
    }).or_else(|| on_line(&path, &see, at, 7.0))
}

/// Whether the pointer is on something of the path that can be dragged.
pub fn on_handle(app: &App, index: usize, rect: Rect, at: Pos2) -> bool {
    hit(app, index, rect, at).is_some()
}

pub fn dragging(app: &App) -> bool {
    app.path_edit.drag.is_some()
}

/// Where the pointer is on the plane that a point is dragged in: the plane
/// of a flat view; in the free view the one the path lies in, and with
/// Shift straight up from it.
fn carried(cam: &Camera, rect: Rect, at: Pos2, from: DVec3, up: DVec3, shift: bool) -> Option<DVec3> {
    let (o, d) = cam.ray(rect, at);
    if cam.is_flat() {
        return ray_plane(o, d, from, cam.to_eye());
    }
    if !shift {
        return ray_plane(o, d, from, up);
    }
    let eye = cam.to_eye();
    let facing = (eye - up * eye.dot(up)).try_normalize()?;
    let p = ray_plane(o, d, from, facing)?;
    Some(from + up * (p - from).dot(up))
}

pub fn pointer(app: &mut App, ui: &Ui, rect: Rect, index: usize, response: &egui::Response, at: Pos2) {
    let primary = egui::PointerButton::Primary;
    let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
    let alt = crate::viewport::alt_held(ui);
    let Some(id) = editing(app) else { return };

    if response.drag_started_by(primary) {
        let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
        match hit(app, index, rect, start) {
            Some(what) => begin(app, id, what, start, shift || ctrl),
            None => app.path_edit.area = Some((index, start, at)),
        }
    }
    if let Some((_, _, to)) = app.path_edit.area.as_mut() {
        *to = at;
        if response.drag_stopped_by(primary) {
            finish_area(app, rect, shift || ctrl);
        }
        return;
    }
    if app.path_edit.drag.is_some() {
        if response.dragged_by(primary) {
            drag(app, &app.views[index].clone(), rect, at, shift, alt, ctrl);
        }
        if response.drag_stopped_by(primary) {
            end(app);
        }
        return;
    }

    app.path_edit.over = hit(app, index, rect, at);
    match app.path_edit.over {
        Some(Hit::Line { .. }) => ui.ctx().set_cursor_icon(egui::CursorIcon::Copy),
        Some(_) => ui.ctx().set_cursor_icon(egui::CursorIcon::Move),
        None => {}
    }
    if !response.clicked_by(primary) {
        return;
    }
    match app.path_edit.over {
        Some(Hit::Hold(Hold::Point(i))) => {
            pick(app, i, shift || ctrl);
            if alt {
                app.path_edit.points = vec![i];
                bend(app);
            }
        }
        Some(Hit::Ring(i)) => {
            app.path_edit.slice = Some(i);
            app.path_edit.points.clear();
        }
        Some(Hit::Line { share, .. }) if app.path_edit.adding => slice_at(app, id, share),
        Some(Hit::Line { span, t, .. }) => {
            insert(app, id, span, t);
        }
        Some(_) => {}
        // Ctrl goes on with the line from its end.
        None if ctrl => go_on(app, id, index, rect, at),
        None => {
            app.path_edit.points.clear();
            (app.path_edit.slice, app.path_edit.adding) = (None, false);
        }
    }
}

fn pick(app: &mut App, i: usize, more: bool) {
    app.path_edit.slice = None;
    let picked = &mut app.path_edit.points;
    if !more {
        *picked = vec![i];
    } else if let Some(at) = picked.iter().position(|p| *p == i) {
        picked.remove(at);
    } else {
        picked.push(i);
    }
}

fn insert(app: &mut App, id: Id, span: usize, t: f64) -> Option<usize> {
    let mut path = path_of(app, id)?.clone();
    let i = path.insert(span, t)?;
    store(app, id, path).then(|| pick(app, i, false))?;
    Some(i)
}

/// One more point after the last one, or before the first when that is the
/// one picked.
fn go_on(app: &mut App, id: Id, index: usize, rect: Rect, at: Pos2) {
    let Some((mut path, part)) = path_of(app, id).cloned().zip(app.doc.part(id)) else { return };
    if path.closed {
        return;
    }
    let pose = app.doc.pose(part);
    let front = app.path_edit.points == [0];
    let end = if front { 0 } else { path.knots.len() - 1 };
    let from = pose.transform_point3(path.knots[end].place());
    let up = pose.transform_vector3(DVec3::Z).normalize_or(DVec3::Z);
    let Some(to) = carried(&app.views[index], rect, at, from, up, false) else { return };
    let to = snapped(app, from, to, false);
    let knot = Knot::corner(DVec3::from_array(clean(pose.inverse().transform_point3(to))));
    let i = if front { 0 } else { path.knots.len() };
    path.knots.insert(i, knot);
    if store(app, id, path) {
        pick(app, i, false);
    }
}

/// On the grid along the axes it was moved in.
fn snapped(app: &App, from: DVec3, to: DVec3, free: bool) -> DVec3 {
    let on = app.snap_point(to, free);
    DVec3::from_array(std::array::from_fn(|a| if (to[a] - from[a]).abs() < 1e-9 { from[a] } else { on[a] }))
}

fn begin(app: &mut App, id: Id, what: Hit, from: Pos2, more: bool) {
    let mut what = what;
    match what {
        // A press on the line makes the point that is dragged.
        Hit::Line { share, .. } if app.path_edit.adding => {
            slice_at(app, id, share);
            what = Hit::Ring(app.path_edit.slice.unwrap_or(0));
        }
        Hit::Line { span, t, .. } => match insert(app, id, span, t) {
            Some(i) => what = Hit::Hold(Hold::Point(i)),
            None => return,
        },
        Hit::Hold(Hold::Point(i)) if !app.path_edit.points.contains(&i) => pick(app, i, more),
        Hit::Ring(i) => {
            app.path_edit.slice = Some(i);
            app.path_edit.points.clear();
        }
        _ => {}
    }
    let Some((before, path)) = app.doc.part(id).cloned().zip(path_of(app, id).cloned()) else { return };
    app.path_edit.drag = Some(Drag { what, before, now: path.clone(), path, from, moved: false });
}

fn drag(app: &mut App, cam: &Camera, rect: Rect, at: Pos2, shift: bool, alt: bool, free: bool) {
    let Some(mut drag) = app.path_edit.drag.take() else { return };
    if let Some(now) = dragged(app, &drag, cam, rect, at, shift, alt, free).filter(|p| p.check().is_ok()) {
        drag.moved |= now != drag.path;
        drag.now = now;
        // What is built quickly follows at once.
        let id = drag.before.id;
        if app.scene.built(id).is_some_and(|b| b.took < SLOW) {
            if let Some(part) = app.doc.part_mut(id) {
                part.shape = Shape::Path(drag.now.clone());
            }
        }
    }
    app.path_edit.drag = Some(drag);
}

#[allow(clippy::too_many_arguments)]
fn dragged(app: &App, drag: &Drag, cam: &Camera, rect: Rect, at: Pos2, shift: bool, alt: bool, free: bool) -> Option<PathShape> {
    let mut path = drag.path.clone();
    let pose = app.doc.pose(&drag.before);
    let back = pose.inverse();
    let up = pose.transform_vector3(DVec3::Z).normalize_or(DVec3::Z);
    let world = |p: DVec3| pose.transform_point3(p);
    let see = |p: DVec3| cam.project(rect, world(p));
    match drag.what {
        Hit::Hold(Hold::Point(i)) => {
            let from = world(path.knots.get(i)?.place());
            let to = snapped(app, from, carried(cam, rect, at, from, up, shift)?, free);
            let by = back.transform_vector3(to - from);
            for p in &app.path_edit.points {
                let k = path.knots.get_mut(*p)?;
                k.at = clean(k.place() + by);
            }
        }
        Hit::Hold(Hold::Tip(i, ahead)) => {
            let from = world(path.knots.get(i)?.tip(ahead));
            let to = snapped(app, from, carried(cam, rect, at, from, up, shift)?, free);
            path.knots[i].pull(ahead, DVec3::from_array(clean(back.transform_point3(to))), alt);
        }
        Hit::Ring(i) => {
            let Some(Hit::Line { share, .. }) = on_line(&path, &see, at, f32::MAX) else { return None };
            let long = path.length();
            path.slide(i, if free { share } else { app.snap(share * long, false) / long.max(1e-9) });
        }
        Hit::Middle => {
            let i = app.path_edit.slice?;
            let s = path.slices.get(i)?.clone();
            let [middle, _, _, way] = slice_frame(&path, &s)?;
            let f = path.frame(s.at)?;
            let (o, d) = cam.ray(rect, at);
            let (middle, way) = (world(middle), pose.transform_vector3(way).normalize_or(DVec3::X));
            // Seen edge on, the slice itself is no plane to drag in.
            let facing = if way.dot(cam.to_eye()).abs() > 0.2 { way } else { cam.to_eye() };
            let by = back.transform_vector3(ray_plane(o, d, middle, facing)? - middle);
            path.slices[i].shift = [(s.shift[0], f.left), (s.shift[1], f.up)].map(|(was, axis)| app.snap(was + by.dot(axis), free));
        }
        Hit::Side(wide, tall) => {
            let s = path.slices.get(app.path_edit.slice?)?.clone();
            let [middle, w, h, _] = slice_frame(&path, &s)?;
            let c = see(middle)?;
            let now = path.slices.get_mut(app.path_edit.slice?)?;
            if wide && tall {
                let by = f64::from(c.distance(at) / c.distance(drag.from).max(1.0));
                now.width = app.snap(s.width * by, free).max(0.2);
                now.height = s.height * now.width / s.width;
            } else {
                let (axis, size) = if wide { (w, s.width) } else { (h, s.height) };
                // So many pixels are one millimetre on this axis.
                let one = see(middle + axis)? - c;
                let pull = f64::from((at - drag.from).dot(one) / one.length_sq().max(1e-6));
                // A wall stands on the path and grows only upwards.
                let sides = if tall && path.section == Section::Wall { 1.0 } else { 2.0 };
                let size = app.snap(size + pull * sides, free).max(0.2);
                if wide { now.width = size } else { now.height = size }
            }
        }
        Hit::Line { .. } => return None,
    }
    Some(path)
}

/// What was dragged stays as it is now.
fn end(app: &mut App) {
    let Some(drag) = app.path_edit.drag.take() else { return };
    let id = drag.before.id;
    if !drag.moved {
        return;
    }
    match drag.what {
        Hit::Hold(_) => drop(store(app, id, drag.now)),
        _ => {
            if !restand(app, &drag.before, drag.now) {
                if let Some(part) = app.doc.part_mut(id) {
                    *part = drag.before;
                }
            }
        }
    }
}

fn finish_area(app: &mut App, rect: Rect, more: bool) {
    let Some((index, a, b)) = app.path_edit.area.take() else { return };
    let Some((path, pose)) = seen(app) else { return };
    let area = Rect::from_two_pos(a, b);
    let cam = &app.views[index];
    let found: Vec<usize> = path.knots.iter().enumerate().filter(|(_, k)| cam.project(rect, pose.transform_point3(k.place())).is_some_and(|p| area.contains(p))).map(|k| k.0).collect();
    if !more {
        app.path_edit.points.clear();
    }
    for i in found {
        if !app.path_edit.points.contains(&i) {
            app.path_edit.points.push(i);
        }
    }
    app.path_edit.slice = None;
}

/// The button was let go where no view saw it.
pub fn let_go(app: &mut App) {
    end(app);
    app.path_edit.area = None;
}

/// Esc takes back one step: what is dragged, the wait for a click, what is
/// picked. False when there was nothing of it.
pub fn escape(app: &mut App) -> bool {
    if let Some(drag) = app.path_edit.drag.take() {
        if let Some(part) = app.doc.part_mut(drag.before.id) {
            *part = drag.before;
        }
        return true;
    }
    let s = &mut app.path_edit;
    s.area = None;
    if std::mem::take(&mut s.adding) {
        return true;
    }
    let some = !s.points.is_empty() || s.slice.is_some();
    s.points.clear();
    s.slice = None;
    some
}

// ---- drawn ---------------------------------------------------------------

pub fn overlays(app: &App, painter: &egui::Painter, rect: Rect, index: usize) {
    let Some((path, pose)) = seen(app) else { return };
    let cam = &app.views[index];
    let skin = &app.skin;
    let s = &app.path_edit;
    let see = |p: DVec3| cam.project(rect, pose.transform_point3(p));
    let busy = s.drag.as_ref().map(|d| d.what).or(s.over);
    let way: Vec<Pos2> = path.line().iter().filter_map(|l| see(l.at)).collect();
    painter.add(egui::Shape::line(way.clone(), Stroke::new(4.0, faded(skin.canvas, 0.5))));
    painter.add(egui::Shape::line(way, Stroke::new(2.0, if s.adding { skin.accent } else { skin.accent_2 })));

    if path.takes_slices().is_ok() {
        let ring = |share: f64, stroke: Stroke| {
            let ring: Vec<Pos2> = path.ring(share).into_iter().filter_map(see).collect();
            painter.add(egui::Shape::closed_line(ring, stroke));
        };
        for (i, slice) in path.slices.iter().enumerate() {
            let picked = s.slice == Some(i);
            let lit = busy == Some(Hit::Ring(i));
            ring(slice.at, Stroke::new(if picked || lit { 2.5 } else { 1.5 }, if picked || lit { skin.accent } else { skin.accent_2 }));
            if !picked {
                continue;
            }
            for (hit, at) in squares(&path, slice, &see) {
                let lit = busy == Some(hit);
                crate::viewport::cube(painter, skin, at, if lit { 5.5 } else { 4.0 }, if lit { skin.accent } else { skin.text });
            }
            if let Some(at) = slice_frame(&path, slice).and_then(|f| see(f[0])) {
                let lit = busy == Some(Hit::Middle);
                painter.circle(at, if lit { 6.0 } else { 4.5 }, if lit { skin.accent } else { skin.canvas }, Stroke::new(1.5, skin.accent));
            }
        }
        if let (true, Some(Hit::Line { share, .. })) = (s.adding, busy) {
            ring(share, Stroke::new(2.5, skin.accent));
        }
    }

    for (i, k) in path.knots.iter().enumerate().filter(|(i, _)| shows(app, &path, *i)) {
        let tip = |ahead: bool| (k.tip(ahead) != k.place()).then(|| see(k.tip(ahead))).flatten();
        let lit = |ahead: bool| busy == Some(Hit::Hold(Hold::Tip(i, ahead)));
        pen::handles(painter, skin, see(k.place()), [tip(true), tip(false)], [lit(true), lit(false)]);
    }
    for (i, k) in path.knots.iter().enumerate() {
        pen::point(painter, skin, see(k.place()), s.points.contains(&i), busy == Some(Hit::Hold(Hold::Point(i))));
    }
    // Where a click would put a new point.
    if let (false, Some(Hit::Line { span, t, .. }), None) = (s.adding, busy, &s.drag) {
        let mut more = path.clone().into_owned();
        if let Some(at) = more.insert(span, t).and_then(|i| see(more.knots[i].place())) {
            painter.circle(at, 6.0, skin.accent, Stroke::new(1.5, skin.canvas));
            let arm = Vec2::new(3.5, 0.0);
            painter.line_segment([at - arm, at + arm], Stroke::new(1.5, skin.on_accent));
            painter.line_segment([at - arm.rot90(), at + arm.rot90()], Stroke::new(1.5, skin.on_accent));
        }
    }
    if let Some((_, a, b)) = s.area.filter(|a| a.0 == index) {
        painter.rect(Rect::from_two_pos(a, b), 0.0, faded(skin.accent, 0.10), Stroke::new(1.2, skin.accent_2), egui::StrokeKind::Middle);
    }
}
