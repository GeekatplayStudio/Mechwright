//! The 3D views: navigation, the drawing tools, selection and the overlays
//! (dimensions, handles, labels) drawn on top of the rendered scene.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use gp_kernel::glam::{DMat3, DMat4, DQuat, DVec3};
use gp_kernel::profile::Profile;

use crate::typing::Size;
use crate::app::{App, Draft, HandleDrag, Mode, MoveDrag, SelectDrag, Tool};
use crate::camera::{Camera, ViewKind, ray_plane};
use crate::i18n::tr;
use crate::settings::Motion;
use crate::skin::faded;

mod labels;

/// Tools whose base is drawn from corner to corner; the others are drawn
/// from the centre out.
pub fn by_corners(tool: Tool) -> bool {
    matches!(tool, Tool::Rect | Tool::Box | Tool::Ellipsoid)
}

/// Whether Alt is held. Windows keeps the key press to itself when Alt was
/// tapped just before (it opens the window menu), so the key is also read
/// directly while the window has the keyboard.
pub(crate) fn alt_held(ui: &Ui) -> bool {
    let (alt, focused) = ui.input(|i| (i.modifiers.alt, i.focused));
    alt || (focused && os_alt())
}

#[cfg(windows)]
fn os_alt() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetAsyncKeyState(key: i32) -> i16;
    }
    // 0x12 is the Alt key; the top bit says it is down now.
    unsafe { GetAsyncKeyState(0x12) < 0 }
}

#[cfg(not(windows))]
fn os_alt() -> bool {
    false
}

/// Pixels within which the pointer snaps to a corner or closes an outline.
const SNAP_PX: f32 = 10.0;

pub(crate) fn fmt_mm(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    crate::measure!("{s} mm")
}

pub(crate) const AXES: [DVec3; 3] = [DVec3::X, DVec3::Y, DVec3::Z];

/// How many views are on screen, those in a window of their own too.
pub(crate) fn on_screen(settings: &crate::app::Settings) -> usize {
    let out = settings.views_out;
    let inside = if settings.four_views { settings.view_layout.views().iter().filter(|i| !out[**i]).count() } else { usize::from(out.contains(&false)) };
    inside + out.iter().filter(|o| **o).count()
}

/// Whether a view shows what would otherwise be repeated in every view:
/// sizes, handles, padlocks, the scale. With several views that is the
/// one being worked in.
pub(crate) fn marks_in(app: &App, index: usize) -> bool {
    app.active_view == index || on_screen(&app.settings) < 2
}

/// Whether a view shows its buttons beside its name. With several views:
/// the one under the pointer; the active one while the pointer is over no
/// other view, which also serves touch, pen and keyboard; one that has
/// the keyboard, or whose menu is open.
pub(crate) fn buttons_in(many: bool, active: bool, over: bool, over_other: bool, kept: bool) -> bool {
    !many || over || kept || (active && !over_other)
}

/// What a handle on the selection does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Grip {
    Move,
    Turn,
    Scale,
}

/// A small cube, seen a little from above, that is dragged to scale.
pub(crate) fn cube(painter: &egui::Painter, skin: &crate::skin::Skin, at: Pos2, half: f32, color: Color32) {
    let deep = Vec2::new(half * 0.7, -half * 0.7);
    let (lo, hi) = (at - Vec2::splat(half), at + Vec2::splat(half));
    let (left, right) = (Pos2::new(lo.x, lo.y), Pos2::new(hi.x, lo.y));
    painter.add(egui::Shape::convex_polygon(vec![left, left + deep, right + deep, right], skin.lit(color, 0.45), Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(vec![right, right + deep, hi + deep, hi], crate::skin::mix(color, skin.canvas, 0.35), Stroke::NONE));
    painter.rect_filled(Rect::from_min_max(lo, hi), 0.0, color);
}

/// Where a handle of the selection is on screen in the first view, for
/// scripted checks: `grip` is move, turn or scale.
pub fn handle_point(app: &App, grip: &str, axis: usize) -> Option<Pos2> {
    let (cam, rect) = (&app.views[0], app.view_rects[0]);
    let (pivot, len) = handle_frame(app, 0, rect)?;
    let at = match grip {
        "turn" => *ring_points(pivot, axis, len).get(5)?,
        "scale" => crate::stretch::cubes(app, pivot, len).into_iter().find(|c| c.0 == axis)?.1,
        _ => pivot + *AXES.get(axis)? * len * 0.6,
    };
    cam.project(rect, at)
}

/// Where the move and turn handles sit in a view, and how long they are
/// in mm: on the middle of what is selected, a fixed size on screen.
fn handle_frame(app: &App, index: usize, rect: Rect) -> Option<(DVec3, f64)> {
    let cam = &app.views[index];
    if !marks_in(app, index) || !app.settings.show_handles || app.mode != Mode::Object || app.tool != Tool::Select || app.draft != Draft::None || app.selection.is_empty() || crate::gear_match::is_open(app) || crate::apart::on(app) {
        return None;
    }
    let pivot = match &app.handle_drag {
        Some(drag) => drag.pivot,
        // On the piece that is chosen, or on all that is selected.
        None if let Some(piece) = crate::pieces::held(app) => piece.middle(app),
        None => {
            // A copy that Alt made this moment is not built yet: it is where
            // its original is.
            let of = |ids: &[gp_kernel::scene::Id]| app.scene.bounds(&app.doc, Some(ids));
            let (lo, hi) = of(&app.selection).or_else(|| of(app.drag_copy.as_ref()?))?;
            (lo + hi) / 2.0
        }
    };
    let len = cam.mm_per_pixel(rect) * 78.0;
    (len.is_finite() && len > 0.0).then_some((pivot, len))
}

/// The turn ring around one axis, as points in the world.
pub(crate) fn ring_points(pivot: DVec3, axis: usize, len: f64) -> Vec<DVec3> {
    let (u, v) = (AXES[(axis + 1) % 3], AXES[(axis + 2) % 3]);
    (0..=48).map(|i| {
        let a = std::f64::consts::TAU * f64::from(i) / 48.0;
        pivot + (u * a.cos() + v * a.sin()) * len * 0.72
    }).collect()
}

/// A ring seen nearly edge-on is a line across the arrows: leave it out.
pub(crate) fn ring_shown(cam: &Camera, axis: usize) -> bool {
    AXES[axis].dot(cam.to_eye().normalize_or(DVec3::Z)).abs() > 0.25
}

pub(crate) fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + ab * t)
}

/// The handle under a point of the screen, and its axis or cube.
fn handle_at(app: &App, index: usize, rect: Rect, at: Pos2) -> Option<(usize, Grip)> {
    // Handles that came with the press itself were not what was aimed at.
    if app.view_woke.is_some() {
        return None;
    }
    let cam = &app.views[index];
    let (pivot, len) = handle_frame(app, index, rect)?;
    let mut best: Option<(f32, usize, Grip)> = None;
    let mut offer = |dist: f32, axis: usize, grip: Grip| {
        if dist < 5.5 && best.is_none_or(|b| dist < b.0) {
            best = Some((dist, axis, grip));
        }
    };
    for (n, place) in crate::stretch::cubes(app, pivot, len) {
        if crate::stretch::possible(app, n) {
            if let Some(p) = crate::stretch::seen(cam, rect, pivot, n, place) {
                offer(p.distance(at) - 7.0, n, Grip::Scale);
            }
        }
    }
    for axis in 0..3 {
        if let (Some(a), Some(b)) = (cam.project(rect, pivot + AXES[axis] * len * 0.2), cam.project(rect, pivot + AXES[axis] * len)) {
            if a.distance(b) > 12.0 {
                // Arrows win over rings where they cross.
                offer(segment_distance(at, a, b) - 2.0, axis, Grip::Move);
            }
        }
        if ring_shown(cam, axis) {
            let pts: Vec<Pos2> = ring_points(pivot, axis, len).into_iter().filter_map(|p| cam.project(rect, p)).collect();
            for w in pts.windows(2) {
                offer(segment_distance(at, w[0], w[1]), axis, Grip::Turn);
            }
        }
    }
    best.map(|b| (b.1, b.2))
}

/// Where the pointer is along a handle: mm along the axis for an arrow,
/// radians around it for a ring.
pub(crate) fn handle_value(cam: &Camera, rect: Rect, at: Pos2, pivot: DVec3, axis: usize, turn: bool) -> Option<f64> {
    let a = AXES[axis];
    if turn {
        let (o, d) = cam.ray(rect, at);
        let d = d.normalize_or(DVec3::Z);
        let hit = ray_plane(o, d, pivot, a)?;
        let v = hit - pivot;
        return Some(v.dot(AXES[(axis + 2) % 3]).atan2(v.dot(AXES[(axis + 1) % 3])));
    }
    along(cam, rect, at, pivot, a)
}

/// How far along a line through `pivot` the pointer is, mm.
fn along(cam: &Camera, rect: Rect, at: Pos2, pivot: DVec3, a: DVec3) -> Option<f64> {
    let (o, d) = cam.ray(rect, at);
    let d = d.normalize_or(DVec3::Z);
    // The point of the line nearest to the ray under the pointer.
    let w = pivot - o;
    let b = a.dot(d);
    let denom = 1.0 - b * b;
    (denom > 1e-6).then(|| (b * d.dot(w) - a.dot(w)) / denom)
}

fn start_handle(app: &mut App, index: usize, rect: Rect, at: Pos2, axis: usize, grip: Grip) {
    let cam = app.views[index];
    let Some((pivot, _)) = handle_frame(app, index, rect) else {
        app.settle_copy(false);
        return;
    };
    let start = match (grip, crate::stretch::way(app, axis)) {
        (Grip::Scale, Some(way)) => along(&cam, rect, at, pivot, way),
        (Grip::Scale, None) => Some(0.0),
        _ => handle_value(&cam, rect, at, pivot, axis, grip == Grip::Turn),
    };
    let stretch = if grip == Grip::Scale { crate::stretch::start(app, axis, pivot, at) } else { None };
    let (Some(start), false) = (start, grip == Grip::Scale && stretch.is_none()) else {
        // With Alt a copy was made for this drag: it would stay as a twin.
        app.settle_copy(false);
        return;
    };
    let piece = crate::pieces::held(app);
    let ids = if piece.is_some() { Vec::new() } else { with_attached(app) };
    let above = |id| above(app, &ids, id);
    let originals = ids.iter().filter_map(|i| app.doc.part(*i).map(|p| (*i, p.transform, above(*i)))).collect();
    let joints = app.doc.joints.iter().filter(|j| ids.contains(&j.part)).map(|j| (j.id, j.origin, j.axis, above(j.part))).collect();
    app.handle_drag = Some(HandleDrag { axis, grip, pivot, start, value: 0.0, originals, joints, stretch, piece });
}

/// What is selected and what is attached to it: that moves with it.
pub(crate) fn with_attached(app: &App) -> Vec<gp_kernel::scene::Id> {
    let mut ids = app.selection.clone();
    for id in &app.selection {
        for child in app.doc.descendants(*id) {
            if !ids.contains(&child) && app.doc.part(child).is_some_and(|p| !p.locked) {
                ids.push(child);
            }
        }
    }
    ids
}

/// The motion the joints above a part give it. Parts moved together share
/// that of the topmost one, so they keep their places among themselves.
pub(crate) fn above(app: &App, ids: &[gp_kernel::scene::Id], id: gp_kernel::scene::Id) -> DMat4 {
    let mut top = id;
    for _ in 0..64 {
        match app.doc.part(top).and_then(|p| p.parent) {
            Some(up) if ids.contains(&up) => top = up,
            _ => break,
        }
    }
    app.doc.part(top).and_then(|p| p.parent).and_then(|up| app.doc.part(up)).map_or(DMat4::IDENTITY, |up| app.doc.pose(up) * up.transform.matrix().inverse())
}

/// Move parts and their joints by `delta` in the world. They are kept as
/// they rest, so the move is carried back through the joints above each:
/// under a hinge that stands at 90 degrees it would else go sideways.
pub(crate) fn shift_parts(app: &mut App, parts: &[(gp_kernel::scene::Id, [f64; 3], DMat4)], joints: &[(gp_kernel::scene::Id, [f64; 3], DMat4)], delta: DVec3) {
    let rest = |above: &DMat4, from: &[f64; 3]| (DVec3::from_array(*from) + if above.abs_diff_eq(DMat4::IDENTITY, 1e-12) { delta } else { above.inverse().transform_vector3(delta) }).to_array();
    for (id, pos, above) in parts {
        if let Some(p) = app.doc.part_mut(*id) {
            p.transform.pos = rest(above, pos);
        }
    }
    for (id, origin, above) in joints {
        if let Some(j) = app.doc.joints.iter_mut().find(|j| j.id == *id) {
            j.origin = rest(above, origin);
        }
    }
}

/// Move or turn the parts of a handle drag to where the pointer is now.
fn drag_handle(app: &mut App, cam: &Camera, rect: Rect, at: Pos2, free: bool) {
    if app.handle_drag.as_ref().is_some_and(|d| d.grip == Grip::Scale) {
        let Some(mut drag) = app.handle_drag.take() else { return };
        let mm = crate::stretch::way(app, drag.axis).map_or(Some(0.0), |way| along(cam, rect, at, drag.pivot, way));
        let step = (app.settings.snap && !free).then_some(app.settings.grid_step);
        if let (Some(mm), Some(stretch)) = (mm, &mut drag.stretch) {
            // The far cubes are pulled the other way.
            let mm = if drag.axis > crate::stretch::MIDDLE { drag.start - mm } else { mm - drag.start };
            drag.value = stretch.drag(app, mm, at, step, &drag.originals);
        }
        app.handle_drag = Some(drag);
        return;
    }
    let Some(drag) = &mut app.handle_drag else { return };
    let turns = drag.grip == Grip::Turn;
    let Some(now) = handle_value(cam, rect, at, drag.pivot, drag.axis, turns) else { return };
    let axis = AXES[drag.axis];
    let snapping = app.settings.snap && !free;
    // What the drag does in the world.
    let world = if turns {
        let mut degrees = (now - drag.start).to_degrees();
        degrees = (degrees + 180.0).rem_euclid(360.0) - 180.0;
        if snapping {
            degrees = (degrees / 5.0).round() * 5.0;
        }
        drag.value = degrees;
        DMat4::from_translation(drag.pivot) * DMat4::from_quat(DQuat::from_axis_angle(axis, degrees.to_radians())) * DMat4::from_translation(-drag.pivot)
    } else {
        let mut delta = now - drag.start;
        let step = app.settings.grid_step;
        if snapping && step > 0.0 {
            delta = (delta / step).round() * step;
        }
        drag.value = delta;
        DMat4::from_translation(axis * delta)
    };
    if let Some(piece) = drag.piece.clone() {
        let delta = axis * drag.value;
        if turns { piece.turn(app, &world) } else { piece.shift(app, delta) }
        return;
    }
    for (id, original, above) in &drag.originals {
        let Some(p) = app.doc.part_mut(*id) else { continue };
        if !turns && above.abs_diff_eq(DMat4::IDENTITY, 1e-12) {
            // A plain move keeps the typed angles exactly as they were.
            p.transform.pos = (DVec3::from_array(original.pos) + axis * drag.value).to_array();
        } else {
            // Parts and joints are kept as they rest: a drag in the world
            // is carried back through the joints above the part.
            p.transform = gp_kernel::scene::to_transform(&(above.inverse() * world * *above * original.matrix()));
        }
    }
    for (id, origin, dir, above) in &drag.joints {
        if let Some(j) = app.doc.joints.iter_mut().find(|j| j.id == *id) {
            let rest = above.inverse() * world * *above;
            j.origin = rest.transform_point3(DVec3::from_array(*origin)).to_array();
            j.axis = rest.transform_vector3(DVec3::from_array(*dir)).to_array();
        }
    }
}

/// Lay out one or four views in the central area.
pub fn show(app: &mut App, ui: &mut Ui) {
    crate::edit::sync(app);
    app.handle_hover = None;
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    crate::dock::views_are(ui.ctx(), area);
    if !app.gpu_ok {
        ui.painter().text(area.center(), Align2::CENTER_CENTER, tr("no-gpu"), app.skin.font(15.0), app.skin.danger);
        return;
    }
    // Views with a window of their own are drawn there and leave their
    // cell to the others.
    let out = app.settings.views_out;
    let layout = app.settings.view_layout;
    let mut shown: Vec<usize> = if app.settings.four_views { layout.views().iter().copied().filter(|i| !out[*i]).collect() } else { Vec::new() };
    if !app.settings.four_views {
        if out[app.active_view] {
            if let Some(next) = (0..4).find(|i| !out[*i]) {
                app.active_view = next;
            }
        }
        if !out[app.active_view] {
            shown.push(app.active_view);
        }
    }
    let gap = 2.0;
    let (w, h) = ((area.width() - gap) / 2.0, (area.height() - gap) / 2.0);
    let cell = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(area.min + Vec2::new(x, y), Vec2::new(w, h));
    let stacked = layout == crate::app::ViewLayout::TwoStacked;
    let cells: Vec<Rect> = match shown.len() {
        0 => Vec::new(),
        1 => vec![area],
        2 if stacked => vec![cell(0.0, 0.0, area.width(), h), cell(0.0, h + gap, area.width(), h)],
        2 => vec![cell(0.0, 0.0, w, area.height()), cell(w + gap, 0.0, w, area.height())],
        3 => vec![cell(0.0, 0.0, w, area.height()), cell(w + gap, 0.0, w, h), cell(w + gap, h + gap, w, h)],
        _ => vec![cell(0.0, 0.0, w, h), cell(w + gap, 0.0, w, h), cell(0.0, h + gap, w, h), cell(w + gap, h + gap, w, h)],
    };
    if shown.is_empty() {
        ui.painter().text(area.center(), Align2::CENTER_CENTER, tr("view-all-out"), app.skin.font(14.0), app.skin.muted);
    }
    let over = shown.iter().zip(&cells).find(|(_, rect)| ui.rect_contains_pointer(**rect)).map(|(index, _)| *index);
    for (index, rect) in shown.into_iter().zip(cells) {
        view(app, ui, rect, index, over.is_some_and(|o| o != index));
    }
    let ctx = ui.ctx().clone();
    for index in 0..4 {
        if !out[index] {
            continue;
        }
        let title = format!("{} · Mechwright Studio", tr(app.views[index].kind.key()));
        let builder = egui::ViewportBuilder::default().with_title(title).with_inner_size([720.0, 520.0]).with_min_inner_size([240.0, 180.0]);
        let fill = app.skin.background;
        let closed = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(("view-window", index)), builder, |ui, _| {
            let rect = ui.max_rect();
            ui.painter().rect_filled(rect, 0.0, fill);
            ui.allocate_rect(rect, Sense::hover());
            // Keys pressed in this window do not pass the main one.
            if app.draft != Draft::None {
                let ctx = ui.ctx().clone();
                // Tab goes to the next size here and not to a button.
                ctx.memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
                if !crate::typing::busy(app, &ctx) {
                    let mut events = ctx.input_mut(|i| std::mem::take(&mut i.events));
                    crate::typing::keys(app, &mut events);
                    ctx.input_mut(|i| i.events = events);
                }
            }
            crate::ui::pass_keys(app, ui.ctx());
            view(app, ui, rect, index, false);
            crate::pie::show(app, ui);
            ui.ctx().input(|i| i.viewport().close_requested())
        });
        if closed {
            app.settings.views_out[index] = false;
        }
    }
}

/// The plane new things are drawn on, for a given camera.
fn work_plane(cam: &Camera) -> (DVec3, DVec3) {
    match cam.kind {
        ViewKind::Perspective | ViewKind::Top | ViewKind::Bottom => (DVec3::ZERO, DVec3::Z),
        _ => (DVec3::ZERO, cam.to_eye()),
    }
}

/// How a drawing begun in this view is turned: its X to the right and its
/// Y up in the view. On the plate it lies as the plate does.
fn drawing_turn(cam: &Camera) -> DQuat {
    match cam.kind {
        ViewKind::Perspective | ViewKind::Top | ViewKind::Bottom => DQuat::IDENTITY,
        _ => {
            let (right, up) = cam.axes();
            DQuat::from_mat3(&DMat3::from_cols(right, up, cam.to_eye()))
        }
    }
}

/// One view. `over_other` says that the pointer is over another view of
/// the same window.
fn view(app: &mut App, ui: &mut Ui, rect: Rect, index: usize, over_other: bool) {
    app.view_rects[index] = rect;
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    let id = ui.scope_id().with(("view", index));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    crate::access::view(app, index, &response);
    // Only the view that is worked in: one in a window of its own has its own
    // pointer, which is not down while a drag goes on in this one.
    let let_go = app.active_view == index && !ui.input(|i| i.pointer.primary_down());
    if let_go {
        // A drag that ended outside the view ends here.
        app.orbiting = false;
        if let Some(drag) = app.handle_drag.take() {
            app.settle_copy(drag.value.abs() > 1e-9);
        }
    }
    // Only the view itself knows: one in a window of its own has its own pointer.
    if app.view_woke == Some(index) && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
        app.view_woke = None;
    }
    // Reached with the keyboard, a view becomes the one that is worked in.
    if response.gained_focus() {
        app.active_view = index;
    }
    let cam = app.views[index];
    let aspect = f64::from(rect.width() / rect.height());
    let vp = cam.view_proj(aspect).as_mat4().to_cols_array_2d();
    let eye = cam.to_eye().as_vec3().to_array();
    crate::render::paint(ui, rect, index as u32, vp, eye, app.scene.geometry.clone(), app.skin.background);

    if response.hovered() || response.dragged() {
        if ui.input(|i| i.pointer.any_pressed()) {
            app.view_woke = (app.active_view != index && !marks_in(app, index)).then_some(index);
            app.active_view = index;
        }
        navigate(app, ui, rect, index, &response);
        tools(app, ui, rect, index, &response);
    }
    // Let go over a panel or outside the window, the view was not told:
    // what is still held then would never be recorded, saved or undone.
    if let_go {
        if let Some(drag) = app.drag.take() {
            app.settle_copy(drag.moved);
        }
        if let Some(drag) = app.select_drag.take().filter(|d| d.view == index) {
            finish_select_drag(app, &drag, rect);
        }
        crate::edit::let_go(app);
    }

    let pads = if marks_in(app, index) { padlocks(app, ui, rect, index) } else { Vec::new() };
    let painter = ui.painter_at(rect);
    overlays(app, &painter, rect, index, &pads);
    chrome(app, ui, rect, index, over_other, response.has_focus());
    // The view that is worked in has a frame, and its name is lit.
    if on_screen(&app.settings) > 1 && app.active_view == index {
        painter.rect_stroke(rect, 0.0, Stroke::new(2.0, app.skin.accent), egui::StrokeKind::Inside);
    }
}

fn navigate(app: &mut App, ui: &Ui, rect: Rect, index: usize, response: &egui::Response) {
    let cam = &mut app.views[index];
    let delta = response.drag_delta();
    let (shift, scroll, hover) = ui.input(|i| (i.modifiers.shift, i.smooth_scroll_delta.y, i.pointer.hover_pos()));
    let style = app.settings.navigation;
    let motion = if response.dragged_by(egui::PointerButton::Middle) {
        Some(style.middle(shift))
    } else if response.dragged_by(egui::PointerButton::Secondary) {
        Some(style.right(shift))
    } else {
        None
    };
    if let Some(motion) = motion {
        // A flat view has nothing to turn.
        if motion == Motion::Pan || cam.is_flat() {
            cam.pan(delta.x, delta.y, rect);
        } else {
            cam.orbit(delta.x, delta.y);
        }
    } else if app.orbiting && response.dragged_by(egui::PointerButton::Primary) {
        // Alt with the left button, for mice and pads without a right one.
        if shift || cam.is_flat() {
            cam.pan(delta.x, delta.y, rect);
        } else {
            cam.orbit(delta.x, delta.y);
        }
    }
    // With Shift over something new, the wheel scales that.
    let scales = shift && app.form.as_ref().is_some_and(|f| f.over.is_some());
    if scroll != 0.0 && response.hovered() && !scales {
        let anchor = hover.and_then(|p| {
            let (o, d) = cam.ray(rect, p);
            let (point, normal) = if cam.is_flat() { (cam.target, cam.to_eye()) } else { (DVec3::ZERO, DVec3::Z) };
            ray_plane(o, d, point, normal).filter(|hit| (*hit - cam.target).length() < cam.distance * 4.0)
        });
        cam.zoom((-f64::from(scroll) * 0.0015).exp(), anchor);
    }
}

/// The pointer's position in the world: on a part's corner if one is close,
/// on a part's surface if one is under it, otherwise on the work plane.
fn locate(app: &App, rect: Rect, index: usize, at: Pos2, on_parts: bool) -> Option<(DVec3, Option<u64>)> {
    locate_on(app, rect, index, at, on_parts, true)
}

/// The same; without `locked`, the pointer goes through locked parts.
fn locate_on(app: &App, rect: Rect, index: usize, at: Pos2, on_parts: bool, locked: bool) -> Option<(DVec3, Option<u64>)> {
    let cam = &app.views[index];
    let (o, d) = cam.ray(rect, at);
    if on_parts {
        if let Some((id, hit)) = app.scene.pick(&app.doc, o, d, locked) {
            let part = app.doc.part(id)?;
            // Only a corner that is seen: not one behind the part.
            let seen = |v: DVec3, s: Pos2| {
                let (o, d) = cam.ray(rect, s);
                app.scene.pick(&app.doc, o, d, locked).is_none_or(|(_, hit)| (v - hit).dot(d) < 0.1)
            };
            let mut corners: Vec<_> = app
                .scene
                .vertices(&app.doc, part)
                .filter_map(|v| cam.project(rect, v).map(|s| (v, s, s.distance(at))))
                .filter(|(_, _, dist)| *dist < SNAP_PX)
                .collect();
            corners.sort_by(|a, b| a.2.total_cmp(&b.2));
            corners.dedup_by(|a, b| a.0 == b.0);
            let corner = corners.into_iter().find(|(v, s, _)| seen(*v, *s));
            return Some((corner.map_or(hit, |c| c.0), Some(id)));
        }
    }
    let (point, normal) = work_plane(cam);
    ray_plane(o, d, point, normal).map(|p| (p, None))
}

/// Even-odd test: is `p` inside the closed outline `poly`?
fn inside(poly: &[Pos2], p: Pos2) -> bool {
    let mut hit = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            hit = !hit;
        }
        j = i;
    }
    hit
}

/// The outline of a selection drag: the freehand loop, or the rectangle's corners.
pub fn drag_outline(drag: &SelectDrag) -> Vec<Pos2> {
    match (drag.lasso, drag.points.first(), drag.points.last()) {
        (false, Some(a), Some(b)) => vec![*a, Pos2::new(b.x, a.y), *b, Pos2::new(a.x, b.y)],
        _ => drag.points.clone(),
    }
}

/// Select the parts a finished rectangle or loop covers.
fn finish_select_drag(app: &mut App, drag: &SelectDrag, rect: Rect) {
    let outline = drag_outline(drag);
    if outline.len() < 3 {
        return;
    }
    let cam = app.views[drag.view];
    // A rectangle dragged to the right takes only what is wholly inside it;
    // dragged to the left, everything it touches. A loop takes what is
    // mostly inside.
    let leftward = !drag.lasso && drag.points.last().is_some_and(|b| b.x < drag.points[0].x);
    let mut found = Vec::new();
    for part in app.doc.parts.iter().filter(|p| p.visible && !p.locked) {
        let (mut total, mut within) = (0usize, 0usize);
        for v in app.scene.vertices(&app.doc, part) {
            total += 1;
            if cam.project(rect, v).is_some_and(|s| inside(&outline, s)) {
                within += 1;
            }
        }
        let take = total > 0
            && if drag.lasso {
                within * 2 >= total
            } else if leftward {
                within > 0
            } else {
                within == total
            };
        if take {
            found.push(part.id);
        }
    }
    if drag.add {
        for id in found {
            if !app.selection.contains(&id) {
                app.selection.push(id);
            }
        }
    } else {
        app.selection = found;
    }
}

/// Whether there is neither a part nor a handle at a place of a view.
fn empty_at(app: &App, index: usize, rect: Rect, at: Pos2) -> bool {
    let part = locate_on(app, rect, index, at, true, false).and_then(|p| p.1);
    part.is_none() && handle_at(app, index, rect, at).is_none() && !crate::edit::on_handle(app, index, rect, at)
}

/// The select and lasso tools in object mode: click, Ctrl-click to add or
/// remove, drag a part to move it, drag empty space (or Shift-drag anywhere)
/// for a rectangle, and the lasso tool for a freehand loop.
fn select(app: &mut App, ui: &Ui, rect: Rect, index: usize, response: &egui::Response, at: Pos2) {
    let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
    let alt = alt_held(ui);
    let primary = egui::PointerButton::Primary;
    let cam = app.views[index];
    let picked = locate_on(app, rect, index, at, true, false);
    app.hover = picked.and_then(|p| p.1);

    // Alt-drag that starts on empty space turns the view. What counts is
    // where the button went down: a quick hand is elsewhere by now.
    let turns = alt || (app.settings.navigation.left_turns() && !shift && app.tool == Tool::Select);
    if turns && response.drag_started_by(primary) {
        let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
        app.orbiting = empty_at(app, index, rect, start);
    }
    if app.orbiting {
        return;
    }
    if app.handle_drag.is_some() {
        app.hover = None;
        if response.dragged_by(primary) {
            drag_handle(app, &cam, rect, at, ctrl);
        }
        return;
    }
    app.handle_hover = if response.dragged() { None } else { handle_at(app, index, rect, at) };
    if app.handle_hover.is_some() {
        app.hover = None;
    }

    if app.mode == Mode::Edit {
        // Holding Alt lets a click pick a different part to edit.
        if alt && response.clicked_by(primary) {
            if let Some(id) = picked.and_then(|p| p.1).filter(|id| app.focus != Some(*id)) {
                app.enter_edit(id);
                return;
            }
        }
        app.hover = None;
        crate::edit::pointer(app, ui, rect, index, response, at);
        return;
    }

    if response.drag_started_by(primary) {
        let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
        if let Some((axis, grip)) = handle_at(app, index, rect, start) {
            // With Alt the handle moves a copy and the part stays.
            if alt {
                match crate::pieces::held(app) {
                    Some(piece) => if !crate::pieces::copy_for_drag(app, &piece) { return },
                    None => app.copy_for_drag(),
                }
            }
            start_handle(app, index, rect, start, axis, grip);
            return;
        }
        match locate_on(app, rect, index, start, true, false) {
            // Only drawn there: moving it would move it from another place.
            Some((_, Some(_))) if app.tool == Tool::Select && !shift && crate::apart::on(app) => crate::apart::refuse(app),
            Some((hit, Some(id))) if app.tool == Tool::Select && !shift => {
                if !app.selection.contains(&id) {
                    if ctrl {
                        app.selection.push(id);
                    } else {
                        app.selection = vec![id];
                    }
                }
                // With Alt a copy is dragged away and the part stays.
                if alt {
                    app.copy_for_drag();
                }
                let ids = with_attached(app);
                app.drag = Some(MoveDrag {
                    start: hit,
                    originals: ids.iter().filter_map(|i| app.doc.part(*i).map(|p| (*i, p.transform.pos, above(app, &ids, *i)))).collect(),
                    joint_origins: app.doc.joints.iter().filter(|j| ids.contains(&j.part)).map(|j| (j.id, j.origin, above(app, &ids, j.part))).collect(),
                    moved: false,
                });
            }
            _ => app.select_drag = Some(SelectDrag { view: index, points: vec![start], lasso: app.tool == Tool::Lasso, add: ctrl }),
        }
    }
    if response.dragged_by(primary) {
        if let Some(drag) = &mut app.select_drag {
            if drag.lasso {
                if drag.points.last().is_none_or(|l| l.distance(at) > 3.0) {
                    drag.points.push(at);
                }
            } else {
                drag.points.truncate(1);
                drag.points.push(at);
            }
        } else if let Some(mut drag) = app.drag.take() {
            let (o, d) = cam.ray(rect, at);
            // Flat views move in their own plane. The free view moves along
            // the plate, or straight up and down with Shift.
            let delta = if cam.is_flat() {
                ray_plane(o, d, drag.start, cam.to_eye()).map(|p| p - drag.start)
            } else if shift {
                let facing = DVec3::new(cam.to_eye().x, cam.to_eye().y, 0.0).normalize_or(DVec3::Y);
                ray_plane(o, d, drag.start, facing).map(|p| DVec3::new(0.0, 0.0, (p - drag.start).z))
            } else {
                ray_plane(o, d, drag.start, DVec3::Z).map(|p| p - drag.start)
            };
            if let Some(delta) = delta {
                let step = app.settings.grid_step;
                let snap = |v: f64| if app.settings.snap && step > 0.0 { (v / step).round() * step } else { v };
                let delta = DVec3::new(snap(delta.x), snap(delta.y), snap(delta.z));
                drag.moved |= delta.length() > 1e-9;
                shift_parts(app, &drag.originals, &drag.joint_origins, delta);
            }
            app.drag = Some(drag);
        }
    }
    if response.drag_stopped_by(primary) {
        let moved = app.drag.take().is_none_or(|d| d.moved);
        app.settle_copy(moved);
        if let Some(drag) = app.select_drag.take() {
            finish_select_drag(app, &drag, rect);
        }
    }
    if response.clicked_by(primary) && app.handle_hover.is_none() {
        match picked.and_then(|p| p.1) {
            Some(id) if ctrl || shift => {
                if let Some(i) = app.selection.iter().position(|s| *s == id) {
                    app.selection.remove(i);
                } else {
                    app.selection.push(id);
                }
            }
            Some(id) => app.selection = vec![id],
            None if ctrl || shift => {}
            None => app.selection.clear(),
        }
    }
}

fn tools(app: &mut App, ui: &Ui, rect: Rect, index: usize, response: &egui::Response) {
    let Some(at) = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p)) else { return };
    // Right-click (without dragging, which turns the view) opens the round
    // menu for whatever is under the pointer.
    if response.secondary_clicked() {
        if app.mode == Mode::Object && app.draft == Draft::None {
            let shift = ui.input(|i| i.modifiers.shift);
            match locate_on(app, rect, index, at, true, false).and_then(|p| p.1) {
                Some(id) if !app.selection.contains(&id) => {
                    if shift {
                        app.selection.push(id);
                    } else {
                        app.selection = vec![id];
                    }
                }
                Some(_) => {}
                None => app.selection.clear(),
            }
        }
        let now = ui.input(|i| i.time);
        crate::pie::open(app, at, now, ui.ctx().viewport_id());
        return;
    }
    if app.pie.is_some() {
        return;
    }
    let (shift, free) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
    let alt = alt_held(ui);
    let primary = egui::PointerButton::Primary;
    let cam = app.views[index];
    let on_plane = locate(app, rect, index, at, false).map(|p| app.snap_point(p.0, free));
    app.cursor = on_plane;
    app.typing.at = Some((index, at));

    // The open form waits for a place or a part.
    if app.form.as_ref().is_some_and(|f| f.pick.is_some()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        if response.clicked_by(primary) {
            let (o, d) = cam.ray(rect, at);
            let face = app.scene.pick_face(&app.doc, o, d, true);
            match face.zip(locate(app, rect, index, at, true)) {
                Some(((id, hit, normal), (corner, _))) => {
                    let p = if crate::forms::wants_face(app) { hit } else if crate::forms::wants_wall(app) { app.snap_on_wall(hit, normal, free) } else { corner };
                    crate::forms::picked(app, p, Some(id), Some(normal));
                }
                None => {
                    if let Some(p) = on_plane {
                        crate::forms::picked(app, p, None, None);
                    }
                }
            }
        }
        return;
    }

    // What the open form is about to make is moved and scaled right there.
    if handle_at(app, index, rect, at).is_none() && crate::placing::tools(app, ui, rect, index, response, at) {
        app.hover = None;
        app.handle_hover = None;
        return;
    }

    let drawn = on_drawing(app, &cam, rect, at, free);
    match app.tool {
        Tool::Select | Tool::Lasso => select(app, ui, rect, index, response, at),
        Tool::Measure => {
            if response.clicked_by(primary) {
                if let Some((p, _)) = locate(app, rect, index, at, true) {
                    if app.measure.len() >= 2 {
                        app.measure.clear();
                    }
                    app.measure.push(p);
                }
            }
        }
        // Shapes are drawn the same way: drag out the base, move up for the
        // height. A plain click still places one of the usual size.
        Tool::Rect | Tool::Circle | Tool::Box | Tool::Cylinder | Tool::Cone | Tool::Sphere | Tool::Ellipsoid | Tool::Pyramid | Tool::Prism => draw_footprint(app, response, at, drawn, shift, alt, free, &cam, rect),
        Tool::Polygon | Tool::Wall => draw_points(app, response, at, drawn, shift, alt, free, &cam, rect),
        tool => {
            if response.clicked_by(primary) {
                if let Some(p) = on_plane {
                    app.place(tool, p);
                }
            }
        }
    }
}

/// The pointer on the plane that is drawn on, along the axes of the
/// drawing. A new drawing takes the plane of the view it begins in.
fn on_drawing(app: &mut App, cam: &Camera, rect: Rect, at: Pos2, free: bool) -> Option<DVec3> {
    if app.draft == Draft::None {
        app.draft_turn = drawing_turn(cam);
    }
    let (o, d) = cam.ray(rect, at);
    let p = ray_plane(o, d, DVec3::ZERO, app.draft_turn * DVec3::Z)?;
    let on = app.draft_turn.inverse() * app.snap_point(p, free);
    // Turning leaves dust behind the point.
    let clean = |v: f64| (v * 1e9).round() / 1e9;
    Some(DVec3::new(clean(on.x), clean(on.y), 0.0))
}

/// While pulling: the pointer's height above the anchor sets the height, and
/// with Alt held its sideways distance sets the wall thickness.
fn pull(app: &mut App, response: &egui::Response, at: Pos2, alt: bool, free: bool, cam: &Camera, rect: Rect) {
    let k = cam.mm_per_pixel(rect);
    let step = app.settings.grid_step.max(0.1);
    let snap = app.settings.snap && !free;
    let clicked = response.clicked_by(egui::PointerButton::Primary);
    if let Draft::Pull { height, wall, anchor, height_locked, profile, .. } = &mut app.draft {
        let round = |v: f64, s: f64| if snap { (v / s).round() * s } else { v };
        if alt {
            if app.typing.fixed(Size::Wall).is_some() {
                if clicked {
                    app.commit_draft();
                }
                return;
            }
            app.typing.light_wall();
            let w = round(f64::from((at.x - anchor.x).abs()) * k, 0.2).max(0.0);
            if let Profile::Path { width, .. } = profile {
                *width = w.max(0.4);
            } else {
                *wall = w;
            }
        } else if !*height_locked {
            *height = round(f64::from(anchor.y - at.y) * k, step).max(step);
        }
    }
    if clicked {
        app.commit_draft();
    }
}

fn start_pull(app: &mut App, profile: Profile, origin: DVec3, at: Pos2) {
    let p = &app.settings.params;
    // Start from the last height so repeating a shape is one click.
    app.draft = Draft::Pull {
        profile,
        origin,
        height: p.height.max(app.settings.grid_step),
        wall: p.wall,
        // Put the anchor below the pointer so the current height is where the
        // pointer already is: no jump when the pull begins.
        anchor: at,
        height_locked: false,
        kind: app.tool,
    };
    // A ball is as tall as it is wide: only its wall is left to set.
    if let (Tool::Sphere, Draft::Pull { profile: Profile::Ellipse { rx, .. }, height, height_locked, .. }) = (app.tool, &mut app.draft) {
        *height = *rx * 2.0;
        *height_locked = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_footprint(app: &mut App, response: &egui::Response, at: Pos2, on_plane: Option<DVec3>, shift: bool, alt: bool, free: bool, cam: &Camera, rect: Rect) {
    let primary = egui::PointerButton::Primary;
    if matches!(app.draft, Draft::Pull { .. }) {
        pull(app, response, at, alt, free, cam, rect);
        return;
    }
    let Some(p) = on_plane else { return };
    if response.clicked_by(primary) && app.draft == Draft::None && app.shape_for(app.tool).is_some() {
        app.place(app.tool, app.draft_turn * p);
        return;
    }
    if response.drag_started_by(primary) {
        app.draft = Draft::Footprint { start: p, cur: p };
        app.typing.next_corner();
        // From here on the keys belong to the shape.
        response.ctx.memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
    }
    if let Draft::Footprint { start, cur } = &mut app.draft {
        let mut d = p - *start;
        if shift && by_corners(app.tool) {
            // Shift keeps it square.
            let s = d.x.abs().max(d.y.abs());
            d = DVec3::new(s.copysign(d.x), s.copysign(d.y), 0.0);
        }
        *cur = *start + d;
        crate::typing::hold(app);
        // Also when the button was let go outside the view.
        if response.drag_stopped_by(primary) || !response.ctx.input(|i| i.pointer.primary_down()) {
            finish_footprint(app, at, cam, rect);
        }
    }
}

/// The base is drawn: go on with the height.
pub fn finish_footprint(app: &mut App, at: Pos2, cam: &Camera, rect: Rect) {
    let Draft::Footprint { start, cur } = app.draft else { return };
    let d = cur - start;
    let made = if app.tool == Tool::Ellipsoid {
        (d.x.abs() > 1e-6 && d.y.abs() > 1e-6).then(|| (Profile::Ellipse { rx: d.x.abs() / 2.0, ry: d.y.abs() / 2.0 }, (start + cur) / 2.0))
    } else if by_corners(app.tool) {
        (d.x.abs() > 1e-6 && d.y.abs() > 1e-6)
            .then(|| (Profile::rect(d.x.abs(), d.y.abs()), (start + cur) / 2.0))
    } else {
        (d.length() > 1e-6).then(|| (Profile::circle(d.length()), start))
    };
    match made {
        Some((profile, origin)) => {
            app.typing.base_done(start, cur);
            start_pull(app, profile, origin, at);
            offset_anchor(app, cam, rect);
        }
        None => app.draft = Draft::None,
    }
}

/// Move the pull anchor down so the starting height matches the pointer.
fn offset_anchor(app: &mut App, cam: &Camera, rect: Rect) {
    let k = cam.mm_per_pixel(rect);
    if let Draft::Pull { anchor, height, .. } = &mut app.draft {
        anchor.y += (*height / k) as f32;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_points(app: &mut App, response: &egui::Response, at: Pos2, on_plane: Option<DVec3>, shift: bool, alt: bool, free: bool, cam: &Camera, rect: Rect) {
    let primary = egui::PointerButton::Primary;
    if matches!(app.draft, Draft::Pull { .. }) {
        pull(app, response, at, alt, free, cam, rect);
        return;
    }
    let Some(mut p) = on_plane else { return };
    let closing = app.tool == Tool::Polygon;
    if let Draft::Points { pts, cur } = &mut app.draft {
        if let (true, Some(last)) = (shift, pts.last()) {
            // Shift locks the segment to the nearest 45°.
            let d = p - *last;
            let angle = (d.y.atan2(d.x) / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4;
            let len = d.length();
            p = *last + DVec3::new(angle.cos() * len, angle.sin() * len, 0.0);
            if app.settings.snap && !free {
                let s = app.settings.grid_step.max(1e-6);
                p = *last + DVec3::new((angle.cos() * len / s).round() * s, (angle.sin() * len / s).round() * s, 0.0);
            }
        }
        if let Some(last) = pts.last() {
            p = app.typing.held(*last, p, if app.settings.snap && !free { app.settings.grid_step } else { 0.0 });
        }
        *cur = p;
    }
    let typed = app.typing.fixed(Size::Length).is_some() || app.typing.fixed(Size::Angle).is_some();
    let near_first = match &app.draft {
        Draft::Points { pts, .. } if closing && !typed && pts.len() >= 3 => {
            cam.project(rect, app.draft_turn * pts[0]).is_some_and(|s| s.distance(at) < SNAP_PX)
        }
        _ => false,
    };
    if response.double_clicked_by(primary) || (response.clicked_by(primary) && near_first) {
        finish_points(app, at, cam, rect);
    } else if response.clicked_by(primary) {
        match &mut app.draft {
            Draft::Points { pts, .. } => {
                if pts.last().is_none_or(|l| (*l - p).length() > 1e-6) {
                    pts.push(p);
                    app.typing.next_corner();
                }
            }
            _ => {
                app.draft = Draft::Points { pts: vec![p], cur: p };
                app.typing.next_corner();
                response.ctx.memory_mut(|m| m.focused().map(|id| m.surrender_focus(id)));
            }
        }
    }
}

/// Turn the clicked points into an outline and start pulling it up.
pub fn finish_points(app: &mut App, at: Pos2, cam: &Camera, rect: Rect) {
    let Draft::Points { pts, .. } = &app.draft else { return };
    let closing = app.tool == Tool::Polygon;
    if pts.len() < if closing { 3 } else { 2 } {
        app.draft = Draft::None;
        return;
    }
    let (mut lo, mut hi) = (DVec3::MAX, DVec3::MIN);
    for p in pts {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let origin = DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, 0.0);
    let points: Vec<[f64; 2]> = pts.iter().map(|p| [p.x - origin.x, p.y - origin.y]).collect();
    let profile = if closing {
        Profile::Polygon { points }
    } else {
        Profile::Path { points, width: app.settings.params.wall.max(1.2), closed: false }
    };
    start_pull(app, profile, origin, at);
    offset_anchor(app, cam, rect);
}

/// The box around the selection on screen: for each axis its four edges,
/// and the outline of the whole. `None` when it is out of sight or a corner
/// is behind the camera.
fn box_on_screen(cam: &Camera, rect: Rect, lo: DVec3, hi: DVec3) -> Option<([[[Pos2; 2]; 4]; 3], Vec<Pos2>)> {
    // Bit 0, 1, 2 of a corner's number: the high side in X, Y, Z.
    let mut c = [Pos2::ZERO; 8];
    for (i, p) in c.iter_mut().enumerate() {
        let side = |axis: usize| if i >> axis & 1 == 1 { hi[axis] } else { lo[axis] };
        *p = cam.project(rect, DVec3::new(side(0), side(1), side(2)))?;
    }
    if !Rect::from_points(&c).intersects(rect) {
        return None;
    }
    let edges = [0, 1, 2].map(|axis| {
        let (u, v) = (1 << ((axis + 1) % 3), 1 << ((axis + 2) % 3));
        [0, u, v, u | v].map(|from| [c[from], c[from | 1 << axis]])
    });
    Some((edges, labels::hull(&c)))
}

/// The room move and turn handles take on screen, in small pieces.
/// `squares` is where along the arrows the stretch squares sit, if any.
/// Handles left out at this angle count too, so that labels do not jump
/// when one appears.
pub(crate) fn handle_rects(cam: &Camera, rect: Rect, pivot: DVec3, len: f64, squares: Option<f64>) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut line = |pts: &[DVec3], half: f32| {
        let pts: Vec<Pos2> = pts.iter().filter_map(|p| cam.project(rect, *p)).collect();
        out.extend(pts.windows(2).map(|w| Rect::from_two_pos(w[0], w[1]).expand(half)));
    };
    for (axis, dir) in AXES.iter().enumerate() {
        let arrow: Vec<DVec3> = (0..=6).map(|i| pivot + *dir * len * (0.2 + 0.8 * f64::from(i) / 6.0)).collect();
        line(&arrow, 5.0);
        line(&ring_points(pivot, axis, len), 2.0);
        if let Some(at) = squares {
            line(&[pivot + *dir * len * at; 2], 5.0);
        }
    }
    if squares.is_some() {
        line(&[pivot; 2], 6.0);
    }
    out
}

/// The room the handles on whole parts take, with their cubes.
fn object_rects(app: &App, cam: &Camera, rect: Rect, pivot: DVec3, len: f64) -> Vec<Rect> {
    let mut out = handle_rects(cam, rect, pivot, len, None);
    out.extend(crate::stretch::cubes(app, pivot, len).into_iter().filter(|c| crate::stretch::possible(app, c.0)).filter_map(|c| cam.project(rect, c.1)).map(|p| Rect::from_center_size(p, Vec2::splat(14.0))));
    out
}

/// The part of a view labels may use, and what is already drawn in it: the
/// axis triad and the scale bar. The buttons take the strip at the top.
fn label_area(rect: Rect) -> (Rect, [Rect; 2]) {
    let area = Rect::from_min_max(rect.min + Vec2::new(4.0, 38.0), rect.max - Vec2::splat(4.0));
    let corner = rect.left_bottom();
    let triad = Rect::from_min_max(corner + Vec2::new(0.0, -70.0), corner + Vec2::new(70.0, 0.0));
    let scale = Rect::from_min_max(corner + Vec2::new(80.0, -38.0), corner + Vec2::new(210.0, 0.0));
    (area, [triad, scale])
}

/// The width, depth and height of the selection beside its box.
fn size_labels(app: &App, painter: &egui::Painter, rect: Rect, index: usize, lo: DVec3, hi: DVec3, pads: &[Rect]) {
    let cam = &app.views[index];
    let skin = &app.skin;
    let Some((edges, outline)) = box_on_screen(cam, rect, lo, hi) else { return };
    let handles = match handle_frame(app, index, rect) {
        Some((pivot, len)) => object_rects(app, cam, rect, pivot, len),
        None if app.mode == Mode::Edit => crate::edit::handle_rects(app, cam, rect),
        None => Vec::new(),
    };
    let (area, taken) = label_area(rect);
    let taken: Vec<Rect> = taken.into_iter().chain(pads.iter().copied()).collect();

    // The places of the last frame, as long as it showed the same thing.
    let id = egui::Id::unique(("size-labels", index));
    let shows = (app.selection.clone(), cam.kind);
    let mut places = [None; 3];
    if let Some((before, was)) = painter.ctx().data(|d| d.get_temp::<((Vec<gp_kernel::scene::Id>, ViewKind), [Option<labels::Place>; 3])>(id)) {
        if before == shows {
            places = was;
        }
    }

    // A size seen end-on cannot be read off the picture: in the view from
    // the top a height would pass for a second depth.
    let axes: Vec<usize> = (0..3).filter(|a| hi[*a] - lo[*a] > 1e-6 && AXES[*a].dot(cam.to_eye()).abs() < 0.97).collect();
    let texts: Vec<_> = axes.iter().map(|a| painter.layout_no_wrap(fmt_mm(hi[*a] - lo[*a]), skin.digits(), skin.text)).collect();
    let wanted: Vec<labels::Label> = axes.iter().zip(&texts).map(|(a, t)| labels::Label { size: t.size() + Vec2::new(10.0, 4.0), edges: edges[*a], was: places[*a] }).collect();
    let placed = labels::place(area, &outline, &handles, &taken, &wanted);

    let dim = Stroke::new(1.0, faded(skin.accent_2, 0.75));
    for (axis, got) in axes.iter().zip(&placed) {
        places[*axis] = got.map(|g| g.1);
        let [a, b] = edges[*axis][got.map_or(0, |g| g.1.edge)];
        painter.line_segment([a, b], dim);
        if let Some((r, _)) = got {
            // A label that had to move away keeps a thin line to its edge.
            let middle = a + (b - a) / 2.0;
            if r.distance_to_pos(middle) > 16.0 {
                painter.line_segment([middle, r.clamp(middle)], Stroke::new(1.0, faded(skin.accent_2, 0.35)));
            }
        }
    }
    for (text, got) in texts.into_iter().zip(&placed) {
        if let Some((r, _)) = got {
            label_box(painter, skin, *r, text);
        }
    }
    painter.ctx().data_mut(|d| d.insert_temp(id, (shows, places)));
}

/// The padlocks in a view: a closed one on every locked part, an open one
/// beside the selection. A click turns one into the other.
fn padlocks(app: &mut App, ui: &Ui, rect: Rect, index: usize) -> Vec<Rect> {
    let busy = app.handle_drag.is_some() || app.drag.is_some() || app.select_drag.is_some() || app.orbiting;
    if app.mode == Mode::Edit || !matches!(app.tool, Tool::Select | Tool::Lasso) || busy || crate::apart::on(app) {
        return Vec::new();
    }
    let cam = &app.views[index];
    let size = Vec2::splat(24.0);
    let area = Rect::from_min_max(rect.min + Vec2::new(4.0, 38.0), rect.max - Vec2::splat(4.0));
    let mut pads: Vec<(Rect, Vec<gp_kernel::scene::Id>, bool)> = Vec::new();
    for part in app.doc.parts.iter().filter(|p| p.visible && p.locked) {
        let Some(at) = app.scene.built(part.id).and_then(|b| cam.project(rect, app.doc.pose(part).transform_point3(b.centre))) else { continue };
        let mut pad = Rect::from_center_size(at, size);
        // Parts one behind the other: their padlocks side by side.
        while pads.iter().any(|p| p.0.intersects(pad)) {
            pad = pad.translate(Vec2::new(size.x + 2.0, 0.0));
        }
        if area.contains_rect(pad) {
            pads.push((pad, vec![part.id], true));
        }
    }
    if let Some((_, outline)) = app.scene.bounds(&app.doc, Some(&app.selection)).filter(|_| !app.selection.is_empty()).and_then(|(lo, hi)| box_on_screen(cam, rect, lo, hi)) {
        // Off the top right corner, clear of the handles.
        let mut around = Rect::from_points(&outline);
        if let Some((pivot, len)) = handle_frame(app, index, rect) {
            for r in object_rects(app, cam, rect, pivot, len) {
                around = around.union(r);
            }
        }
        let half = size / 2.0;
        let at = around.right_top() + Vec2::new(half.x + 2.0, -half.y - 2.0);
        let room = area.shrink2(half);
        if room.is_positive() {
            let mut pad = Rect::from_center_size(at.clamp(room.min, room.max), size);
            while pads.iter().any(|p| p.0.intersects(pad)) {
                pad = pad.translate(Vec2::new(0.0, size.y + 2.0));
            }
            pads.push((pad, app.selection.clone(), false));
        }
    }
    let mut turn = None;
    for (n, (pad, ids, locked)) in pads.iter().enumerate() {
        let response = ui.interact(*pad, ui.scope_id().with(("padlock", index, n)), Sense::click());
        let painter = ui.painter_at(rect);
        let skin = &app.skin;
        painter.rect_filled(*pad, 5.0, faded(if response.hovered() { skin.hover } else { skin.panel }, 0.92));
        painter.rect_stroke(*pad, 5.0, Stroke::new(1.0, skin.border), egui::StrokeKind::Inside);
        let glyph = if *locked { egui_phosphor::regular::LOCK_KEY } else { egui_phosphor::regular::LOCK_KEY_OPEN };
        let ink = if *locked { skin.accent_2 } else { skin.muted };
        painter.text(pad.center(), Align2::CENTER_CENTER, glyph, skin.font(15.0), ink);
        let tip = tr(if *locked { "part-unlock" } else { "part-lock" });
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *locked, &tip));
        if response.on_hover_text(tip).clicked() {
            turn = Some((ids.clone(), !*locked));
        }
    }
    let rects = pads.iter().map(|p| p.0).collect();
    if let Some((ids, on)) = turn {
        app.set_flag(crate::app::Flag::Locked, Some(&ids), on);
    }
    rects
}

/// A label's text on its plate.
pub(crate) fn label_box(painter: &egui::Painter, skin: &crate::skin::Skin, r: Rect, text: std::sync::Arc<egui::Galley>) {
    painter.rect_filled(r, 4.0, faded(skin.panel, 0.92));
    painter.rect_stroke(r, 4.0, Stroke::new(1.0, skin.border), egui::StrokeKind::Inside);
    painter.galley(r.min + Vec2::new(5.0, 2.0), text, skin.text);
}

fn overlays(app: &App, painter: &egui::Painter, rect: Rect, index: usize, pads: &[Rect]) {
    let cam = &app.views[index];
    let skin = &app.skin;
    // Scale bar: a round number of millimetres as long as it is on screen
    // (in a perspective view, at the point being looked at).
    let mm_px = cam.mm_per_pixel(rect);
    let marks = marks_in(app, index);
    if marks && mm_px.is_finite() && mm_px > 0.0 && rect.width() > 160.0 {
        let want = mm_px * 120.0;
        let pow = 10f64.powf(want.log10().floor());
        let len = [5.0, 2.0, 1.0].iter().map(|m| m * pow).find(|l| *l <= want).unwrap_or(pow);
        let a = egui::pos2(rect.left() + 84.0, rect.bottom() - 14.0);
        let b = egui::pos2(a.x + (len / mm_px) as f32, a.y);
        let stroke = Stroke::new(1.5, skin.accent_2);
        painter.line_segment([a, b], stroke);
        for p in [a, b] {
            painter.line_segment([egui::pos2(p.x, p.y - 5.0), p], stroke);
        }
        painter.text(egui::pos2(a.x, a.y - 7.0), Align2::LEFT_BOTTOM, fmt_mm(len), skin.font(12.0), skin.accent_2);
    }
    if let Some(drag) = app.select_drag.as_ref().filter(|d| d.view == index) {
        let outline = drag_outline(drag);
        if outline.len() >= 2 {
            let mut closed = outline.clone();
            closed.push(outline[0]);
            if !drag.lasso {
                painter.rect_filled(Rect::from_two_pos(outline[0], outline[2]), 0.0, faded(skin.accent, 0.10));
            }
            painter.add(egui::Shape::line(closed, Stroke::new(1.2, skin.accent_2)));
        }
    }
    if app.mode == Mode::Edit {
        crate::edit::overlays(app, painter, rect, index);
    }
    let line = Stroke::new(1.5, skin.accent_2);
    let seg = |a: DVec3, b: DVec3, stroke: Stroke| {
        if let (Some(a), Some(b)) = (cam.project(rect, a), cam.project(rect, b)) {
            painter.line_segment([a, b], stroke);
        }
    };
    let label = |at: DVec3, text: String| {
        if let Some(p) = cam.project(rect, at) {
            let font = skin.digits();
            let galley = painter.layout_no_wrap(text, font, skin.text);
            let r = Rect::from_center_size(p + Vec2::new(0.0, -14.0), galley.size() + Vec2::new(10.0, 4.0));
            label_box(painter, skin, r, galley);
        }
    };
    let dot = |at: DVec3, color: Color32| {
        if let Some(p) = cam.project(rect, at) {
            painter.circle_filled(p, 3.5, color);
            painter.circle_stroke(p, 3.5, Stroke::new(1.0, skin.background));
        }
    };

    // Overlapping material between parts, tinted so it cannot be missed.
    // While gears are being matched, their overlap is what goes away.
    let clashes: &[_] = if crate::gear_match::is_open(app) || crate::apart::on(app) { &[] } else { &app.scene.clashes };
    for clash in clashes {
        let mut mesh = egui::Mesh::default();
        let color = faded(skin.danger, 0.55);
        for t in clash.region.tris.iter().take(4000) {
            let pts: Vec<Pos2> = t.iter().filter_map(|i| cam.project(rect, clash.region.p(*i))).collect();
            if pts.len() == 3 {
                let base = mesh.vertices.len() as u32;
                for p in pts {
                    mesh.colored_vertex(p, color);
                }
                mesh.add_triangle(base, base + 1, base + 2);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    // Places the last check pointed at.
    for mark in app.marks.iter().filter(|_| !crate::apart::on(app)) {
        if let Some(p) = cam.project(rect, *mark) {
            painter.circle_stroke(p, 8.0, Stroke::new(2.0, skin.danger));
            painter.circle_filled(p, 2.5, skin.danger);
        }
    }

    crate::numbers::plates(app, painter, cam, rect);
    crate::numbers::draw(app, painter, cam, rect);
    if marks {
        crate::beside::label(app, painter, cam, rect);
    }
    crate::strength::overlay(app, painter, rect, index);
    crate::placing::overlay(app, painter, rect, index);

    // Move and turn handles on what is selected.
    if let Some((pivot, len)) = handle_frame(app, index, rect) {
        let active = app.handle_drag.as_ref().map(|d| (d.axis, d.grip)).or(app.handle_hover);
        for axis in 0..3 {
            let look = |grip: Grip| {
                let lit = active == Some((axis, grip));
                let shown = app.handle_drag.is_none() || lit;
                (shown, Stroke::new(if lit { 3.5 } else { 2.0 }, if lit { skin.lit(skin.axes()[axis], 0.35) } else { skin.axes()[axis] }))
            };
            let (shown, stroke) = look(Grip::Move);
            if let (true, Some(a), Some(b)) = (shown, cam.project(rect, pivot + AXES[axis] * len * 0.2), cam.project(rect, pivot + AXES[axis] * len)) {
                if a.distance(b) > 12.0 {
                    let along = (b - a).normalized();
                    let across = Vec2::new(-along.y, along.x);
                    painter.line_segment([a, b - along * 9.0], stroke);
                    painter.add(egui::Shape::convex_polygon(vec![b, b - along * 11.0 + across * 4.5, b - along * 11.0 - across * 4.5], stroke.color, Stroke::NONE));
                }
            }
            let (shown, stroke) = look(Grip::Turn);
            if shown && ring_shown(cam, axis) {
                let pts: Vec<Pos2> = ring_points(pivot, axis, len).into_iter().filter_map(|p| cam.project(rect, p)).collect();
                painter.add(egui::Shape::line(pts, Stroke::new(stroke.width * 0.75, faded(stroke.color, 0.85))));
            }
        }
        for (n, place) in crate::stretch::cubes(app, pivot, len) {
            let lit = active == Some((n, Grip::Scale));
            if app.handle_drag.is_some() && !lit {
                continue;
            }
            let can = crate::stretch::possible(app, n);
            // The cube in the middle never goes away without a word.
            if !can && n != crate::stretch::MIDDLE {
                continue;
            }
            if let Some(p) = crate::stretch::seen(cam, rect, pivot, n, place) {
                if !can {
                    cube(painter, skin, p, 4.0, crate::skin::mix(skin.canvas, skin.text, 0.35));
                    if app.typing.at.is_some_and(|(view, at)| view == index && at.distance(p) < 10.0) {
                        label(place, tr("stretch-exact"));
                    }
                    continue;
                }
                let base = if n == crate::stretch::MIDDLE { skin.text } else { skin.axes()[n % 4] };
                cube(painter, skin, p, if n == crate::stretch::MIDDLE { 5.0 } else { 4.0 } + if lit { 1.5 } else { 0.0 }, if lit { skin.lit(base, 0.35) } else { base });
            }
        }
        if let Some(drag) = &app.handle_drag {
            let text = if let Some(s) = &drag.stretch { s.says.clone() } else if drag.grip == Grip::Turn { format!("{:+.1}°", drag.value) } else { format!("{}{}", if drag.value >= 0.0 { "+" } else { "" }, fmt_mm(drag.value)) };
            label(pivot, text);
        }
    }

    // Joint axes of the selection.
    for joint in app.doc.joints.iter().filter(|j| app.selection.contains(&j.part)) {
        let o = DVec3::from_array(joint.origin);
        let axis = DVec3::from_array(joint.axis).normalize_or(DVec3::Z);
        let reach = cam.mm_per_pixel(rect) * 60.0;
        let stroke = Stroke::new(1.5, skin.lit(skin.accent, 0.2));
        seg(o - axis * reach, o + axis * reach, stroke);
        dot(o, skin.accent);
    }

    // A drawing has axes of its own.
    let turn = app.draft_turn;
    let seg_here = seg;
    let seg = |a: DVec3, b: DVec3, stroke: Stroke| seg_here(turn * a, turn * b, stroke);
    let dot_here = dot;
    let dot = |at: DVec3, color: Color32| dot_here(turn * at, color);
    match &app.draft {
        Draft::None => {}
        Draft::Footprint { start, cur } => {
            let d = *cur - *start;
            if by_corners(app.tool) {
                let c = [*start, *start + DVec3::X * d.x, *cur, *start + DVec3::Y * d.y];
                for i in 0..4 {
                    seg(c[i], c[(i + 1) % 4], line);
                }
            } else {
                let r = d.length();
                let n = 48;
                for i in 0..n {
                    let a = |k: usize| std::f64::consts::TAU * k as f64 / n as f64;
                    seg(*start + DVec3::new(a(i).cos(), a(i).sin(), 0.0) * r, *start + DVec3::new(a(i + 1).cos(), a(i + 1).sin(), 0.0) * r, line);
                }
                seg(*start, *cur, Stroke::new(1.0, skin.muted));
            }
        }
        Draft::Points { pts, cur } => {
            for w in pts.windows(2) {
                seg(w[0], w[1], line);
            }
            if let Some(last) = pts.last() {
                seg(*last, *cur, Stroke::new(1.5, faded(skin.accent_2, 0.7)));
            }
            for p in pts {
                dot(*p, skin.accent_2);
            }
        }
        Draft::Pull { profile, origin, height, wall, .. } => {
            let up = DVec3::Z * *height;
            let mut loops = profile.outline(app.settings.params.segments);
            if *wall > 0.0 && !matches!(profile, Profile::Path { .. }) {
                // Show the inside face of the wall too.
                let inner = Profile::Path { points: loops.first().cloned().unwrap_or_default(), width: *wall * 2.0, closed: true };
                loops.extend(inner.outline(app.settings.params.segments).into_iter().skip(1));
            }
            for l in &loops {
                let n = l.len();
                // Upright edges only where the outline turns a real corner.
                let post_every = if n > 16 { n / 8 } else { 1 };
                for i in 0..n {
                    let a = *origin + DVec3::new(l[i][0], l[i][1], 0.0);
                    let b = *origin + DVec3::new(l[(i + 1) % n][0], l[(i + 1) % n][1], 0.0);
                    seg(a, b, Stroke::new(1.0, faded(skin.accent_2, 0.6)));
                    seg(a + up, b + up, line);
                    if i % post_every == 0 {
                        seg(a, a + up, Stroke::new(1.0, faded(skin.accent_2, 0.6)));
                    }
                }
            }
        }
    }

    let (seg, dot) = (seg_here, dot_here);
    if app.tool == Tool::Measure {
        for p in &app.measure {
            dot(*p, skin.accent_2);
        }
        if let [a, b] = app.measure[..] {
            seg(a, b, Stroke::new(2.0, skin.accent_2));
            let d = b - a;
            // The numbers once; the line in every view.
            if marks {
                label((a + b) / 2.0, format!("{}   ΔX {:.2}  ΔY {:.2}  ΔZ {:.2}", fmt_mm(d.length()), d.x.abs(), d.y.abs(), d.z.abs()));
            }
        }
    }

    // Size of what is selected, along the edges of its bounding box.
    let still = app.handle_drag.is_none() && !(app.mode == Mode::Edit && crate::edit::dragging(app));
    if marks && app.tool == Tool::Select && app.draft == Draft::None && !app.selection.is_empty() && still && !crate::apart::on(app) {
        if let Some((lo, hi)) = app.scene.bounds(&app.doc, Some(&app.selection)) {
            if !crate::gear_match::is_open(app) {
                size_labels(app, painter, rect, index, lo, hi, pads);
            }
        }
    }

    // Axis triad, bottom-left.
    let (right, up) = cam.axes();
    let centre = rect.left_bottom() + Vec2::new(34.0, -34.0);
    let axes = [(DVec3::X, skin.axes()[0], "X"), (DVec3::Y, skin.axes()[1], "Y"), (DVec3::Z, skin.axes()[2], "Z")];
    for (axis, color, name) in axes {
        let v = Vec2::new(axis.dot(right) as f32, -(axis.dot(up) as f32)) * 22.0;
        if v.length() > 2.0 {
            painter.line_segment([centre, centre + v], Stroke::new(2.0, color));
            painter.text(centre + v * 1.3, Align2::CENTER_CENTER, name, skin.font(11.0), color);
        }
    }
    crate::gear_match::marks(app, painter, cam, rect);
    crate::typing::card(app, painter, rect, index);
}

/// What a view's buttons were like a frame ago.
#[derive(Clone, Copy, Default)]
struct Chrome {
    shown: bool,
    /// One of them had the keyboard.
    focus: bool,
}

/// The view's name, which is a menu to change it, and beside it the
/// buttons for the number of views and a window of its own. The name is
/// always there; with several views the buttons come when the view is
/// pointed at or worked in (see `buttons_in`).
fn chrome(app: &mut App, ui: &mut Ui, rect: Rect, index: usize, over_other: bool, view_focus: bool) {
    use egui_phosphor::regular as icon;
    let skin = app.skin.clone();
    let ctx = ui.ctx().clone();
    let id = egui::Id::unique(("view-chrome", index, ctx.viewport_id()));
    let was: Chrome = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let many = on_screen(&app.settings) > 1;
    let active = app.active_view == index;
    // An open menu keeps its buttons, and nothing changes under a drag.
    let kept = view_focus || was.focus || (was.shown && (egui::Popup::is_any_open(&ctx) || ctx.input(|i| i.pointer.any_down())));
    let waits = !was.shown && ctx.input(|i| i.pointer.any_down());
    let buttons = buttons_in(many, active, ui.rect_contains_pointer(rect), over_other, kept) && !(many && waits);

    let bar = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::new(rect.width() - 16.0, 28.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().button_padding = Vec2::new(8.0, 3.0);
    let small = Vec2::splat(28.0);
    let mut focus = false;
    // An icon button with its name for the pointer and for a screen reader.
    let named = |response: egui::Response, name: String, focus: &mut bool| {
        *focus |= response.has_focus();
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        response.on_hover_text(name)
    };

    let name = tr(app.views[index].kind.key());
    let ink = if !many {
        skin.text
    } else if active {
        skin.accent_2
    } else {
        skin.muted
    };
    let text = if buttons { format!("{name}  {}", icon::CARET_DOWN) } else { name.clone() };
    let mut button = egui::Button::new(egui::RichText::new(text).color(ink)).min_size(Vec2::new(0.0, small.y));
    if !buttons {
        // Quiet: the name on a plate that lets the work show through.
        button = button.fill(faded(skin.panel, 0.7)).stroke(Stroke::NONE);
    }
    let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
        for kind in ViewKind::ALL {
            if ui.selectable_label(app.views[index].kind == kind, tr(kind.key())).clicked() {
                app.views[index].kind = kind;
                ui.close();
            }
        }
    });
    focus |= response.has_focus();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {name}", tr("view-kind"))));
    // In a narrow view a button that would be cut off is left out; the View
    // menu has the same commands.
    let fits = |ui: &Ui| ui.available_width() >= small.x;
    if buttons && fits(ui) {
        let (glyph, tip) = if app.settings.four_views { (icon::CORNERS_OUT, tr("view-single")) } else { (icon::SQUARES_FOUR, tr("view-four")) };
        if named(ui.add(egui::Button::new(glyph).min_size(small)), tip, &mut focus).clicked() {
            app.settings.four_views = !app.settings.four_views;
            app.active_view = index;
        }
    }
    if buttons && fits(ui) {
        // How many views, and how they share the space.
        let (response, _) = egui::containers::menu::MenuButton::from_button(egui::Button::new(icon::LAYOUT).min_size(small)).ui(ui, |ui| {
            if ui.selectable_label(!app.settings.four_views, tr("view-layout-one")).clicked() {
                app.settings.four_views = false;
                app.active_view = index;
                ui.close();
            }
            for layout in crate::app::ViewLayout::ALL {
                if ui.selectable_label(app.settings.four_views && app.settings.view_layout == layout, tr(layout.key())).clicked() {
                    app.settings.view_layout = layout;
                    app.settings.four_views = true;
                    ui.close();
                }
            }
        });
        named(response, tr("view-layout"), &mut focus);
    }
    if buttons && fits(ui) {
        let out = app.settings.views_out[index];
        let (glyph, tip) = if out { (icon::ARROW_SQUARE_IN, tr("view-window-back")) } else { (icon::ARROW_SQUARE_OUT, tr("view-window-out")) };
        if named(ui.add(egui::Button::new(glyph).min_size(small)), tip, &mut focus).clicked() {
            app.settings.views_out[index] = !out;
        }
    }
    if buttons {
        crate::apart::controls(app, ui, small, |response, name| named(response, name, &mut focus));
    }
    ctx.data_mut(|d| d.insert_temp(id, Chrome { shown: buttons, focus }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::ViewLayout;

    #[test]
    fn with_several_views_only_the_active_one_shows_the_marks() {
        let (mut app, _) = crate::command::tests::app("quiet-views");
        // One view: everything is there, as always.
        assert_eq!(on_screen(&app.settings), 1);
        assert!(marks_in(&app, app.active_view));
        // Four views: sizes, handles, padlocks and the scale once.
        app.settings.four_views = true;
        app.settings.view_layout = ViewLayout::Four;
        app.active_view = 2;
        assert_eq!(on_screen(&app.settings), 4);
        assert_eq!((0..4).filter(|i| marks_in(&app, *i)).collect::<Vec<_>>(), [2]);
        // A view in a window of its own counts as well.
        app.settings.four_views = false;
        app.settings.views_out = [false, false, false, true];
        assert_eq!(on_screen(&app.settings), 2);
        assert!(marks_in(&app, 2) && !marks_in(&app, 3));
        app.settings.views_out = [true; 4];
        assert_eq!(on_screen(&app.settings), 4);
        app.settings.views_out = [false; 4];
        app.settings.four_views = true;
        app.settings.view_layout = ViewLayout::Three;
        assert_eq!(on_screen(&app.settings), 3);
    }

    #[test]
    fn handles_are_only_in_the_view_that_is_worked_in() {
        let (mut app, _) = crate::command::tests::app("quiet-handles");
        app.run_command("add_box", serde_json::json!({"width": 20, "depth": 20, "height": 20})).unwrap();
        app.build_parts();
        app.selection = vec![app.doc.parts[0].id];
        app.set_tool(Tool::Select);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(400.0));
        app.settings.four_views = true;
        app.active_view = 1;
        assert!(handle_frame(&app, 1, rect).is_some());
        assert!(handle_frame(&app, 0, rect).is_none());
        // The press that makes a view active does not grab a handle that
        // only then appears under the pointer.
        let (pivot, len) = handle_frame(&app, 1, rect).unwrap();
        let on_arrow = app.views[1].project(rect, pivot + AXES[0] * len * 0.6).unwrap();
        assert!(handle_at(&app, 1, rect, on_arrow).is_some());
        app.view_woke = Some(1);
        assert!(handle_at(&app, 1, rect, on_arrow).is_none());
        // In one view they are there as before.
        app.view_woke = None;
        app.settings.four_views = false;
        assert!(handle_frame(&app, 0, rect).is_some());
    }

    /// Drag a cube of the handles from where it is by some points of the
    /// screen, in the first view.
    fn pull_cube(app: &mut App, cube: usize, by: Vec2, free: bool) {
        app.build_parts();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(600.0));
        app.view_rects[0] = rect;
        let from = handle_point(app, "scale", cube).unwrap();
        assert_eq!(handle_at(app, 0, rect, from), Some((cube, Grip::Scale)));
        start_handle(app, 0, rect, from, cube, Grip::Scale);
        let cam = app.views[0];
        drag_handle(app, &cam, rect, from + by * 0.5, free);
        drag_handle(app, &cam, rect, from + by, free);
        app.handle_drag = None;
        app.build_parts();
    }

    fn reach(app: &App) -> (DVec3, DVec3) {
        app.scene.bounds(&app.doc, Some(&app.selection)).unwrap()
    }

    #[test]
    fn a_cube_pulls_its_side_and_the_other_side_stays() {
        let (mut app, _) = crate::command::tests::app("cubes");
        app.settings.four_views = false;
        app.settings.grid_step = 1.0;
        app.run_command("add_box", serde_json::json!({"width": 20, "depth": 20, "height": 20, "wall": 2})).unwrap();
        app.selection = vec![app.doc.parts[0].id];
        app.set_tool(Tool::Select);
        app.build_parts();
        let sizes = |app: &App| match app.doc.parts[0].shape { gp_kernel::shape::Shape::Box { size } => size, _ => panic!("the box is no box any more") };
        for cube in [0, 1, 2, 4, 5, 6] {
            let (lo, hi) = reach(&app);
            let before = sizes(&app);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(600.0));
            app.view_rects[0] = rect;
            // Away from the middle, along the way the cube goes on screen.
            let out = handle_point(&app, "scale", cube).unwrap() - handle_point(&app, "scale", 3).unwrap();
            pull_cube(&mut app, cube, out.normalized() * 40.0, false);
            let ((a, b), after) = (reach(&app), sizes(&app));
            let i = cube % 4;
            assert!(after[i] > before[i] + 0.9 && (after[i] - after[i].round()).abs() < 1e-9, "cube {cube}: {before:?} {after:?}");
            let still = if cube < 3 { (a - lo).abs().max_element() } else { (b - hi).abs().max_element() };
            assert!(still < 1e-6, "cube {cube} moved the other side by {still}");
            assert!((0..3).all(|k| k == i || after[k] == before[k]));
        }
        assert!(app.doc.parts[0].form.is_plain());
        assert!(matches!(app.doc.parts[0].fill, gp_kernel::shape::Fill::Shell { wall: 2.0, .. }), "walls keep their thickness");
    }

    #[test]
    fn the_middle_cube_scales_everything_where_it_stands() {
        let (mut app, _) = crate::command::tests::app("cube-middle");
        app.settings.four_views = false;
        app.run_command("add_box", serde_json::json!({"width": 20, "depth": 10, "height": 30, "rotation": [0, 0, 30]})).unwrap();
        app.run_command("add_cylinder", serde_json::json!({"diameter": 10, "height": 12, "position": [40, 0, 0]})).unwrap();
        app.selection = app.doc.parts.iter().map(|p| p.id).collect();
        app.build_parts();
        let (lo, hi) = reach(&app);
        pull_cube(&mut app, 3, Vec2::new(60.0, 0.0), true);
        let (a, b) = reach(&app);
        let by = (b - a) / (hi - lo);
        assert!(by.x > 1.4 && (by - DVec3::splat(by.x)).abs().max_element() < 1e-3, "{by}");
        assert!((a.z - lo.z).abs() < 1e-6 && ((a + b) / 2.0 - (lo + hi) / 2.0).truncate().length() < 1e-3);
        // A turned box alone grows along its own side and stays a box.
        app.selection.truncate(1);
        pull_cube(&mut app, 0, Vec2::new(30.0, 0.0), true);
        assert!(app.doc.parts[0].form.is_plain() && app.doc.parts[0].transform.rot_deg == [0.0, 0.0, 30.0]);
        // A gear has no cubes.
        app.run_command("add_gear", serde_json::json!({"module": 2, "teeth": 20, "thickness": 6})).unwrap();
        app.selection = vec![app.doc.parts.last().unwrap().id];
        let gear = app.doc.parts.last().unwrap().id;
        assert!(crate::stretch::possible(&app, 3) && crate::stretch::possible(&app, 2) && !crate::stretch::possible(&app, 0));
        app.doc.part_mut(gear).unwrap().transform.pos = [100.0, 0.0, 0.0];
        let spec = |app: &App| match &app.doc.part(gear).unwrap().shape {
            gp_kernel::shape::Shape::Gear(s) => s.clone(),
            _ => unreachable!(),
        };
        let was = spec(&app);
        app.settings.snap = true;
        pull_cube(&mut app, 3, Vec2::new(27.0, 0.0), false);
        let now = spec(&app);
        assert!((now.module - 2.5).abs() < 1e-9 && now.teeth == 20 && now.bore == was.bore && app.doc.part(gear).unwrap().transform.pos == [100.0, 0.0, 0.0], "{now:?}");
        // As small as the hole for the shaft allows, and no smaller.
        pull_cube(&mut app, 3, Vec2::new(-400.0, 0.0), false);
        assert!(spec(&app).check_hole().is_ok() && spec(&app).module < 1.0);
        // Along the shaft it only gets wider.
        let was = spec(&app);
        pull_cube(&mut app, 2, Vec2::new(0.0, -40.0), true);
        assert!(spec(&app).module == was.module && spec(&app).thickness > was.thickness);
        // A bolt goes to another size that is sold, and stays in its hole.
        app.run_command("add_fastener", serde_json::json!({"kind": "bolt", "size": "M4", "length": 16, "position": [0, 80, 16]})).unwrap();
        app.selection = vec![app.doc.parts.last().unwrap().id];
        pull_cube(&mut app, 3, Vec2::new(27.0, 0.0), false);
        let bolt = app.doc.parts.last().unwrap();
        assert!(matches!(&bolt.shape, gp_kernel::shape::Shape::Fastener(s) if s.size.name() == "M5" && matches!(s.kind, gp_kernel::fasteners::FastenerKind::Bolt { length: 20.0, .. })), "{:?}", bolt.shape);
        assert!(bolt.transform.pos == [0.0, 80.0, 16.0]);
    }

    #[test]
    fn the_handles_move_the_piece_that_is_chosen() {
        let (mut app, ctx) = crate::command::tests::app("piece-handles");
        app.settings.four_views = false;
        app.settings.grid_step = 1.0;
        app.settings.snap = true;
        for (w, name) in [(40, "plate"), (10, "window")] {
            app.run_command("add_extrusion", serde_json::json!({"rect": [w, w], "height": 5, "name": name, "position": [7, 0, 0]})).unwrap();
        }
        let id = app.run_command("combine", serde_json::json!({"ids": [1, 2], "operation": "cut"})).unwrap()["id"].as_u64().unwrap();
        // The part stands turned, so its X is the Y of the world.
        app.doc.part_mut(id).unwrap().transform.rot_deg = [0.0, 0.0, 90.0];
        app.selection = vec![id];
        app.set_tool(Tool::Select);
        let whole = app.doc.part(id).unwrap().transform;
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(600.0));
        app.view_rects[0] = rect;
        let at = |app: &App, path: &[usize]| gp_kernel::pieces::get(&app.doc.part(id).unwrap().shape, path).unwrap().transform;
        let frame = |app: &mut App| {
            app.build_parts();
            crate::pieces::tick(app);
            app.end_frame(&ctx);
        };
        // From one place of a handle towards another, as a hand does it.
        let drag = |app: &mut App, grip: Grip, axis: usize, by: f32| {
            let name = if grip == Grip::Turn { "turn" } else { "move" };
            let from = handle_point(app, name, axis).unwrap();
            assert_eq!(handle_at(app, 0, rect, from), Some((axis, grip)));
            start_handle(app, 0, rect, from, axis, grip);
            let cam = app.views[0];
            let middle = cam.project(rect, app.handle_drag.as_ref().unwrap().pivot).unwrap();
            let way = if grip == Grip::Turn { (from - middle).rot90() } else { from - middle };
            drag_handle(app, &cam, rect, from + way.normalized() * by, false);
            app.handle_drag.take().unwrap().value
        };
        frame(&mut app);
        assert!(!crate::stretch::cubes(&app, DVec3::ZERO, 10.0).is_empty());
        app.pieces.choose(id, vec![1]);
        frame(&mut app);
        assert!((handle_frame(&app, 0, rect).unwrap().0 - DVec3::new(7.0, 0.0, 2.5)).length() < 1e-6);

        let before = at(&app, &[1]);
        let steps = app.undo_steps();
        let gone = drag(&mut app, Grip::Move, 1, 40.0);
        assert!(gone > 0.5 && gone.fract() == 0.0);
        frame(&mut app);
        let now = at(&app, &[1]);
        assert_eq!((now.pos, now.rot_deg), ([before.pos[0] + gone, before.pos[1], before.pos[2]], before.rot_deg));
        assert_eq!((app.doc.part(id).unwrap().transform, app.undo_steps()), (whole, steps + 1));
        assert!((handle_frame(&app, 0, rect).unwrap().0 - DVec3::new(7.0, gone, 2.5)).length() < 1e-6, "the handles went along");

        // Turned about its middle, which stays.
        let turned = drag(&mut app, Grip::Turn, 2, 40.0);
        assert!(turned != 0.0 && turned % 5.0 == 0.0);
        frame(&mut app);
        assert!((at(&app, &[1]).rot_deg[2] - turned).abs() < 1e-6, "{turned} {:?}", at(&app, &[1]));
        assert!((handle_frame(&app, 0, rect).unwrap().0 - DVec3::new(7.0, gone, 2.5)).length() < 1e-4);

        // With Alt a copy goes, and one that did not go is taken away.
        let first = at(&app, &[1]);
        let count = |app: &App| gp_kernel::pieces::list(&app.doc.part(id).unwrap().shape).len();
        let held = crate::pieces::held(&app).unwrap();
        assert!(crate::pieces::copy_for_drag(&mut app, &held));
        assert_eq!(count(&app), 3);
        app.settle_copy(false);
        assert_eq!((count(&app), crate::pieces::chosen(&app)), (2, Some((id, vec![1]))));
        assert!(crate::pieces::copy_for_drag(&mut app, &held));
        let gone = drag(&mut app, Grip::Move, 1, -60.0);
        app.settle_copy(gone != 0.0);
        frame(&mut app);
        assert_eq!((count(&app), crate::pieces::chosen(&app)), (3, Some((id, vec![2]))));
        assert_eq!(at(&app, &[1]), first);
        assert!((at(&app, &[2]).pos[0] - first.pos[0] - gone).abs() < 1e-6 && gone < 0.0);
        assert_eq!(app.doc.parts.len(), 1);

        // A cube on a side pulls that side, the one in the middle all of it.
        let pull = |app: &mut App, cube: usize, to: Vec2| {
            let from = handle_point(app, "scale", cube).unwrap();
            assert_eq!(handle_at(app, 0, rect, from), Some((cube, Grip::Scale)));
            start_handle(app, 0, rect, from, cube, Grip::Scale);
            let cam = app.views[0];
            drag_handle(app, &cam, rect, from + to, false);
            app.handle_drag.take().unwrap();
        };
        let now = |app: &App| {
            let whole = app.doc.part(id).unwrap();
            let child = gp_kernel::pieces::get(&whole.shape, &[1]).unwrap().clone();
            let gp_kernel::shape::Shape::Extrude { profile: gp_kernel::profile::Profile::Rect { w, h, .. }, height, .. } = child.shape else { panic!() };
            (DVec3::from_array(child.transform.pos), DVec3::new(w, h, height))
        };
        app.pieces.choose(id, vec![1]);
        app.doc.part_mut(id).and_then(|p| gp_kernel::pieces::get_mut(&mut p.shape, &[1])).unwrap().transform.rot_deg = [0.0; 3];
        frame(&mut app);
        let ((was, size), steps) = (now(&app), app.undo_steps());
        let out = {
            let (pivot, len) = handle_frame(&app, 0, rect).unwrap();
            let cam = app.views[0];
            (cam.project(rect, pivot + DVec3::X * len).unwrap() - cam.project(rect, pivot).unwrap()).normalized()
        };
        pull(&mut app, 0, out * 40.0);
        frame(&mut app);
        let (at_x, wide) = now(&app);
        let more = wide.x - size.x;
        assert!(more > 0.5 && (more - more.round()).abs() < 1e-6 && (wide - size - DVec3::X * more).length() < 1e-6, "{size} {wide}");
        assert!((at_x - was - DVec3::X * more / 2.0).length() < 1e-5, "the other side stays: {was} {at_x}");
        assert_eq!(app.undo_steps(), steps + 1);
        pull(&mut app, crate::stretch::MIDDLE, Vec2::new(40.0, -40.0));
        frame(&mut app);
        let (_, large) = now(&app);
        assert!(large.x > wide.x * 1.3 && (large / wide - DVec3::splat(large.x / wide.x)).length() < 1e-6, "{wide} {large}");
        assert!((app.doc.part(id).unwrap().transform, app.doc.parts.len()) == (whole, 1));

        // The body moves as well, but is not copied: a copy would be cut out.
        app.pieces.choose(id, vec![0]);
        frame(&mut app);
        let held = crate::pieces::held(&app).unwrap();
        assert!(!crate::pieces::copy_for_drag(&mut app, &held) && count(&app) == 3);
        // A locked part keeps its pieces where they are.
        app.doc.part_mut(id).unwrap().locked = true;
        assert!(crate::pieces::held(&app).is_none());
    }

    /// Draw the names and buttons of two views side by side and say which
    /// of them shows its buttons with the pointer at this place.
    fn shown(app: &mut App, ctx: &egui::Context, width: f32, at: Pos2) -> [bool; 2] {
        let cells = [0.0, width].map(|x| Rect::from_min_size(Pos2::new(x, 0.0), Vec2::new(width, 300.0)));
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width * 2.0, 400.0))), events: vec![egui::Event::PointerMoved(at)], ..Default::default() };
            ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let over = cells.map(|c| ui.rect_contains_pointer(c));
                    for (index, cell) in cells.into_iter().enumerate() {
                        chrome(app, ui, cell, index, over[1 - index], false);
                    }
                });
            })
            .textures_delta
            .clear();
        }
        [0, 1].map(|index| ctx.data(|d| d.get_temp::<Chrome>(egui::Id::unique(("view-chrome", index, ctx.viewport_id())))).is_some_and(|c| c.shown))
    }

    #[test]
    fn a_view_is_quiet_until_it_is_pointed_at() {
        let (mut app, ctx) = crate::command::tests::app("quiet-chrome");
        app.settings.four_views = true;
        app.active_view = 0;
        assert_eq!(shown(&mut app, &ctx, 400.0, Pos2::new(100.0, 150.0)), [true, false]);
        assert_eq!(shown(&mut app, &ctx, 400.0, Pos2::new(600.0, 150.0)), [false, true]);
        // The pointer on a panel, or a finger lifted: the view worked in.
        assert_eq!(shown(&mut app, &ctx, 400.0, Pos2::new(100.0, 350.0)), [true, false]);
        app.active_view = 1;
        assert_eq!(shown(&mut app, &ctx, 400.0, Pos2::new(100.0, 350.0)), [false, true]);
        // A view too narrow for them is drawn all the same.
        assert_eq!(shown(&mut app, &ctx, 40.0, Pos2::new(60.0, 150.0)), [false, true]);
        // Alone, a view always has them.
        app.settings.four_views = false;
        assert_eq!(shown(&mut app, &ctx, 400.0, Pos2::new(100.0, 350.0)), [true, true]);
    }

    #[test]
    fn the_buttons_of_a_view_come_when_it_is_pointed_at_or_worked_in() {
        // One view: always.
        assert!(buttons_in(false, true, false, false, false));
        // Several: the one under the pointer, not the active one beside it.
        assert!(buttons_in(true, false, true, false, false));
        assert!(!buttons_in(true, true, false, true, false));
        // The pointer over no view (panels, touch, keyboard): the active one.
        assert!(buttons_in(true, true, false, false, false));
        assert!(!buttons_in(true, false, false, false, false));
        // One that has the keyboard, or whose menu is open, keeps them.
        assert!(buttons_in(true, false, false, true, true));
    }
}
