//! Edit mode: working on the points, edges and faces of one part.
//!
//! The part is read as an editable mesh. It stays what it was (a box, a
//! gear, …) until the first change; from then on it is a mesh part.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::edit::{EditMesh, Element, ElementInfo, ElementKind};
use gp_kernel::scene::Id;
use gp_kernel::shape::Shape;

use crate::app::{App, Tool};
use crate::camera::ray_plane;
use crate::i18n::{tr, trf};
use crate::pie::{Action, Item};
use crate::ui::mm;

/// Pointer distance, in pixels, within which a point or edge is picked.
const PICK_PX: f64 = 9.0;
/// Edges that bend less than this are facets of a round surface, not edges
/// a person thinks of; they are drawn faintly.
const SOFT_DEG: f64 = 20.0;

/// An operation on the selected elements.
#[derive(Clone, Copy, PartialEq)]
pub enum Op {
    Kind(ElementKind),
    Chamfer,
    Fillet,
    /// Push or pull the selected face by the set distance; `true` pulls out.
    PushPull(bool),
    SplitEdge,
    SelectAll,
    SelectRun,
}

struct MoveDrag {
    /// Where the drag began, in world space.
    start: DVec3,
    /// The mesh as it was, so every frame moves from the same start.
    base: EditMesh,
    /// Move only along this world direction (a single face moves along its normal).
    along: Option<DVec3>,
}

struct AreaDrag {
    view: usize,
    points: Vec<Pos2>,
    lasso: bool,
    add: bool,
}

pub struct State {
    pub kind: ElementKind,
    pub selected: Vec<Element>,
    hover: Option<Element>,
    /// The focused part as a mesh, with the key of the build it came from.
    mesh: Option<(Id, u64, EditMesh)>,
    drag: Option<MoveDrag>,
    area: Option<AreaDrag>,
    /// Chamfer distance or fillet radius.
    pub size: f64,
    pub segments: u32,
    /// Push/pull distance and the margin kept around it.
    pub distance: f64,
    pub inset: f64,
}

impl Default for State {
    fn default() -> Self {
        State { kind: ElementKind::Edge, selected: Vec::new(), hover: None, mesh: None, drag: None, area: None, size: 1.0, segments: 6, distance: 2.0, inset: 0.0 }
    }
}

fn kind_of(e: Element) -> ElementKind {
    match e {
        Element::Vertex(_) => ElementKind::Vertex,
        Element::Edge(_) => ElementKind::Edge,
        Element::Face(_) => ElementKind::Face,
    }
}

fn faded(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha * 255.0) as u8)
}

/// Keep the mesh in step with the part being edited. Call once a frame.
pub fn sync(app: &mut App) {
    let Some(id) = app.focus.filter(|_| app.mode == crate::app::Mode::Edit) else {
        if app.edit.mesh.is_some() {
            app.edit = State { kind: app.edit.kind, size: app.edit.size, segments: app.edit.segments, distance: app.edit.distance, inset: app.edit.inset, ..State::default() };
        }
        return;
    };
    if app.edit.drag.is_some() {
        return;
    }
    let Some(built) = app.scene.built(id) else { return };
    let key = built.key();
    if app.edit.mesh.as_ref().is_some_and(|m| m.0 == id && m.1 == key) {
        return;
    }
    let same_part = app.edit.mesh.as_ref().is_some_and(|m| m.0 == id);
    let mesh = match app.doc.part(id).map(|p| &p.shape) {
        Some(Shape::Mesh(mesh)) => Some(mesh.clone()),
        Some(_) => built.solid.as_ref().ok().and_then(|s| EditMesh::from_solid(s).ok()),
        None => None,
    };
    // A rebuilt part may number its elements differently, unless it is the
    // same mesh we just stored ourselves.
    let unchanged = same_part && mesh.as_ref().zip(app.edit.mesh.as_ref()).is_some_and(|(a, b)| *a == b.2);
    if !unchanged {
        app.edit.selected.clear();
        app.edit.hover = None;
    }
    app.edit.mesh = mesh.map(|m| (id, key, m));
}

fn pose(app: &App) -> Option<DMat4> {
    let id = app.edit.mesh.as_ref()?.0;
    Some(app.doc.pose(app.doc.part(id)?))
}

fn element_points(mesh: &EditMesh, e: Element) -> Vec<DVec3> {
    mesh.element_vertices(&[e]).map(|ids| ids.iter().filter_map(|i| mesh.vertices().get(*i as usize).copied()).collect()).unwrap_or_default()
}

/// Store an edited mesh in the document and keep it as the working copy.
fn store(app: &mut App, mesh: EditMesh) {
    let Some((id, key, _)) = app.edit.mesh.take() else { return };
    if app.doc.set_mesh(id, mesh.clone()).is_ok() {
        app.edit.mesh = Some((id, key, mesh));
    }
}

pub fn pie_items(app: &App) -> Vec<Item> {
    let item = |glyph: &'static str, key: &str, op: Op, enabled: bool| Item { icon: glyph, label: tr(key), action: Action::Edit(op), enabled };
    let s = &app.edit;
    let edges = s.selected.iter().filter(|e| matches!(e, Element::Edge(_))).count();
    let faces = s.selected.iter().filter(|e| matches!(e, Element::Face(_))).count();
    let mut list = vec![
        item(icon::DOT_OUTLINE, "edit-points", Op::Kind(ElementKind::Vertex), s.kind != ElementKind::Vertex),
        item(icon::LINE_SEGMENT, "edit-edges", Op::Kind(ElementKind::Edge), s.kind != ElementKind::Edge),
        item(icon::SQUARE, "edit-faces", Op::Kind(ElementKind::Face), s.kind != ElementKind::Face),
    ];
    match s.kind {
        ElementKind::Edge => {
            list.push(item(icon::POLYGON, "edit-chamfer", Op::Chamfer, edges > 0));
            list.push(item(icon::CIRCLE_NOTCH, "edit-fillet", Op::Fillet, edges > 0));
            list.push(item(icon::SPLIT_HORIZONTAL, "edit-split", Op::SplitEdge, edges == 1));
            list.push(item(icon::LINE_SEGMENTS, "edit-run", Op::SelectRun, edges > 0));
        }
        ElementKind::Face => {
            list.push(item(icon::ARROW_FAT_LINES_UP, "edit-pull", Op::PushPull(true), faces == 1));
            list.push(item(icon::ARROW_FAT_LINES_DOWN, "edit-push", Op::PushPull(false), faces == 1));
        }
        ElementKind::Vertex => {}
    }
    list.push(item(icon::SELECTION_ALL, "edit-select-all", Op::SelectAll, true));
    list
}

pub fn apply(app: &mut App, op: Op) {
    let Some((_, _, mesh)) = app.edit.mesh.as_ref() else { return };
    let edges: Vec<u32> = app.edit.selected.iter().filter_map(|e| if let Element::Edge(i) = e { Some(*i) } else { None }).collect();
    let face = app.edit.selected.iter().find_map(|e| if let Element::Face(i) = e { Some(*i) } else { None });
    // Operations that rebuild the part: every element id changes.
    let rebuilt = match op {
        Op::Kind(kind) => {
            if app.edit.kind != kind {
                app.edit.kind = kind;
                app.edit.selected.clear();
                app.edit.hover = None;
            }
            return;
        }
        Op::SelectAll => {
            app.edit.selected = match app.edit.kind {
                ElementKind::Vertex => (0..mesh.vertices().len() as u32).map(Element::Vertex).collect(),
                ElementKind::Edge => (0..mesh.edges().len() as u32).filter(|i| sharp(mesh, *i)).map(Element::Edge).collect(),
                ElementKind::Face => (0..mesh.faces().len() as u32).map(Element::Face).collect(),
            };
            return;
        }
        Op::SelectRun => {
            let mut all: Vec<Element> = app.edit.selected.clone();
            for e in &edges {
                for run in mesh.edge_chain(*e, 50.0) {
                    if !all.contains(&Element::Edge(run)) {
                        all.push(Element::Edge(run));
                    }
                }
            }
            app.edit.selected = all;
            return;
        }
        Op::SplitEdge => {
            let [edge] = edges[..] else {
                app.toast(tr("edit-need-one-edge"), crate::app::ToastKind::Info);
                return;
            };
            match mesh.split_edge(edge, 0.5) {
                Ok(split) => {
                    let new = split.vertices().len() as u32 - 1;
                    store(app, split);
                    app.edit.kind = ElementKind::Vertex;
                    app.edit.selected = vec![Element::Vertex(new)];
                    app.toast(tr("edit-split-done"), crate::app::ToastKind::Info);
                }
                Err(e) => app.fail(e),
            }
            return;
        }
        Op::Chamfer | Op::Fillet if edges.is_empty() => {
            app.toast(tr("edit-need-edges"), crate::app::ToastKind::Info);
            return;
        }
        Op::Chamfer => mesh.chamfer(&edges, app.edit.size),
        Op::Fillet => mesh.fillet(&edges, app.edit.size, app.edit.segments),
        Op::PushPull(out) => {
            let Some(face) = face else {
                app.toast(tr("edit-need-face"), crate::app::ToastKind::Info);
                return;
            };
            let d = if out { app.edit.distance.abs() } else { -app.edit.distance.abs() };
            if app.edit.inset > 0.0 { mesh.inset_push_pull(face, app.edit.inset, d) } else { mesh.push_pull(face, d) }
        }
    };
    match rebuilt.and_then(|solid| EditMesh::from_solid(&solid)) {
        Ok(mesh) => {
            store(app, mesh);
            app.edit.selected.clear();
            app.edit.hover = None;
        }
        Err(e) => app.fail(e),
    }
}

fn sharp(mesh: &EditMesh, edge: u32) -> bool {
    mesh.edges().get(edge as usize).is_some_and(|e| (e.dihedral_deg - 180.0).abs() >= SOFT_DEG)
}

/// The settings of edit mode, shown in the options bar.
pub fn options(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    for (kind, key, glyph, n) in [(ElementKind::Vertex, "edit-points", icon::DOT_OUTLINE, 1), (ElementKind::Edge, "edit-edges", icon::LINE_SEGMENT, 2), (ElementKind::Face, "edit-faces", icon::SQUARE, 3)] {
        let active = app.edit.kind == kind;
        let text = RichText::new(format!("{glyph}  {}", tr(key))).color(if active { skin.accent_2 } else { skin.muted });
        let response = ui.add(egui::Button::new(text).frame(false)).on_hover_text(format!("({n})"));
        if active {
            ui.painter().hline(response.rect.x_range(), response.rect.bottom() + 2.0, Stroke::new(2.0, skin.accent));
        }
        if response.clicked() {
            apply(app, Op::Kind(kind));
        }
    }
    ui.separator();
    let count = app.edit.selected.len();
    match app.edit.kind {
        ElementKind::Edge => {
            ui.label(tr("edit-size"));
            mm(ui, &mut app.edit.size);
            if ui.add_enabled(count > 0, egui::Button::new(format!("{}  {}", icon::POLYGON, tr("edit-chamfer")))).on_hover_text(tr("edit-chamfer-hint")).clicked() {
                apply(app, Op::Chamfer);
            }
            if ui.add_enabled(count > 0, egui::Button::new(format!("{}  {}", icon::CIRCLE_NOTCH, tr("edit-fillet")))).on_hover_text(tr("edit-fillet-hint")).clicked() {
                apply(app, Op::Fillet);
            }
            ui.add(egui::DragValue::new(&mut app.edit.segments).range(1..=32).prefix("× ")).on_hover_text(tr("edit-segments-hint"));
            if ui.add_enabled(count == 1, egui::Button::new(format!("{}  {}", icon::SPLIT_HORIZONTAL, tr("edit-split")))).on_hover_text(tr("edit-split-hint")).clicked() {
                apply(app, Op::SplitEdge);
            }
        }
        ElementKind::Face => {
            ui.label(tr("edit-distance"));
            mm(ui, &mut app.edit.distance);
            ui.label(tr("edit-inset")).on_hover_text(tr("edit-inset-hint"));
            mm(ui, &mut app.edit.inset);
            if ui.add_enabled(count == 1, egui::Button::new(format!("{}  {}", icon::ARROW_FAT_LINES_UP, tr("edit-pull")))).clicked() {
                apply(app, Op::PushPull(true));
            }
            if ui.add_enabled(count == 1, egui::Button::new(format!("{}  {}", icon::ARROW_FAT_LINES_DOWN, tr("edit-push")))).clicked() {
                apply(app, Op::PushPull(false));
            }
        }
        ElementKind::Vertex => {}
    }
    ui.separator();
    let Some((_, _, mesh)) = app.edit.mesh.as_ref() else { return };
    let note = match (count, app.edit.selected.first().and_then(|e| mesh.element_info(*e))) {
        (0, _) => tr("edit-hint"),
        (1, Some(ElementInfo::Edge { length, dihedral_deg, .. })) => trf("edit-info-edge", &[&format!("{length:.2}"), &format!("{dihedral_deg:.0}")]),
        (1, Some(ElementInfo::Face { area, .. })) => trf("edit-info-face", &[&format!("{area:.2}")]),
        (1, Some(ElementInfo::Vertex { position })) => format!("{:.2}, {:.2}, {:.2}", position.x, position.y, position.z),
        _ => trf("edit-info-count", &[&count]),
    };
    ui.label(RichText::new(note).color(skin.muted));
}

/// The number keys switch between points, edges and faces.
pub fn keys(app: &mut App, ui: &Ui) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    for (key, kind) in [(egui::Key::Num1, ElementKind::Vertex), (egui::Key::Num2, ElementKind::Edge), (egui::Key::Num3, ElementKind::Face)] {
        if ui.input(|i| i.key_pressed(key) && i.modifiers.is_none()) {
            apply(app, Op::Kind(kind));
        }
    }
}

fn inside(poly: &[Pos2], p: Pos2) -> bool {
    let mut odd = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
        j = i;
    }
    odd
}

fn outline(area: &AreaDrag) -> Vec<Pos2> {
    if area.lasso || area.points.len() < 2 {
        return area.points.clone();
    }
    let (a, b) = (area.points[0], area.points[1]);
    vec![a, Pos2::new(b.x, a.y), b, Pos2::new(a.x, b.y)]
}

/// Pointer handling in edit mode.
pub fn pointer(app: &mut App, ui: &Ui, rect: Rect, index: usize, response: &egui::Response, at: Pos2) {
    let Some(world) = pose(app) else { return };
    let cam = app.views[index];
    let (shift, alt, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt, i.modifiers.command));
    let primary = egui::PointerButton::Primary;
    let local = world.inverse();
    let (o, d) = cam.ray(rect, at);
    let (lo, ld) = (local.transform_point3(o), local.transform_vector3(d).normalize_or_zero());
    let tolerance = cam.mm_per_pixel(rect) * PICK_PX;
    let kind = app.edit.kind;
    let Some((_, _, mesh)) = app.edit.mesh.as_ref() else { return };
    let under = mesh.pick(lo, ld, kind, tolerance);
    if app.edit.drag.is_none() && app.edit.area.is_none() {
        app.edit.hover = under;
    }

    if response.drag_started_by(primary) {
        let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
        let (so, sd) = cam.ray(rect, start);
        let from = mesh.pick(local.transform_point3(so), local.transform_vector3(sd).normalize_or_zero(), kind, tolerance);
        match from {
            Some(e) if !shift && app.tool == Tool::Select => {
                if !app.edit.selected.contains(&e) {
                    if ctrl {
                        app.edit.selected.push(e);
                    } else {
                        app.edit.selected = vec![e];
                    }
                }
                // The drag starts at the middle of what was grabbed.
                let points = element_points(mesh, e);
                let centre = points.iter().copied().sum::<DVec3>() / points.len().max(1) as f64;
                // One face on its own moves straight in or out.
                let along = match app.edit.selected[..] {
                    [Element::Face(f)] => mesh.faces().get(f as usize).map(|face| world.transform_vector3(face.normal).normalize_or_zero()),
                    _ => None,
                };
                app.edit.drag = Some(MoveDrag { start: world.transform_point3(centre), base: mesh.clone(), along });
            }
            _ => app.edit.area = Some(AreaDrag { view: index, points: vec![start], lasso: app.tool == Tool::Lasso, add: ctrl }),
        }
    }

    if response.dragged_by(primary) {
        if let Some(area) = &mut app.edit.area {
            if area.lasso {
                if area.points.last().is_none_or(|l| l.distance(at) > 3.0) {
                    area.points.push(at);
                }
            } else {
                area.points.truncate(1);
                area.points.push(at);
            }
        } else if let Some(drag) = &app.edit.drag {
            let eye = cam.to_eye();
            let delta = if let Some(n) = drag.along {
                // The point on the normal line nearest to the pointer's ray.
                let side = n.cross(d).cross(d);
                let denom = n.dot(side);
                (denom.abs() > 1e-9).then(|| n * ((o - drag.start).dot(side) / denom))
            } else if cam.is_flat() {
                ray_plane(o, d, drag.start, eye).map(|p| p - drag.start)
            } else if alt {
                let facing = DVec3::new(eye.x, eye.y, 0.0).normalize_or(DVec3::Y);
                ray_plane(o, d, drag.start, facing).map(|p| DVec3::new(0.0, 0.0, (p - drag.start).z))
            } else {
                ray_plane(o, d, drag.start, DVec3::Z).map(|p| p - drag.start)
            };
            if let Some(delta) = delta {
                let step = app.settings.grid_step;
                let snap = |v: f64| if app.settings.snap && step > 0.0 { (v / step).round() * step } else { v };
                let delta = match drag.along {
                    Some(n) => n * snap(delta.dot(n)),
                    None => DVec3::new(snap(delta.x), snap(delta.y), snap(delta.z)),
                };
                let moved = if delta.length() < 1e-9 { Ok(drag.base.clone()) } else { drag.base.translate(&app.edit.selected, local.transform_vector3(delta)) };
                // A move that would break the solid is skipped: the part
                // stays at the last position that worked.
                if let Ok(moved) = moved {
                    store(app, moved);
                }
            }
        }
    }

    if response.drag_stopped_by(primary) {
        if app.edit.drag.take().is_some() {
            // Faces that merged or split may have new numbers.
            if app.edit.mesh.as_ref().is_some_and(|m| m.2.renumbered()) {
                app.edit.selected.clear();
            }
        }
        if let Some(area) = app.edit.area.take() {
            let poly = outline(&area);
            if poly.len() >= 3 {
                if let Some((_, _, mesh)) = app.edit.mesh.as_ref() {
                    let all: Vec<Element> = match kind {
                        ElementKind::Vertex => (0..mesh.vertices().len() as u32).map(Element::Vertex).collect(),
                        ElementKind::Edge => (0..mesh.edges().len() as u32).filter(|i| sharp(mesh, *i)).map(Element::Edge).collect(),
                        ElementKind::Face => (0..mesh.faces().len() as u32).map(Element::Face).collect(),
                    };
                    let hit: Vec<Element> = all
                        .into_iter()
                        .filter(|e| {
                            let points = element_points(mesh, *e);
                            !points.is_empty() && points.iter().all(|p| cam.project(rect, world.transform_point3(*p)).is_some_and(|s| inside(&poly, s)))
                        })
                        .collect();
                    if area.add {
                        for e in hit {
                            if !app.edit.selected.contains(&e) {
                                app.edit.selected.push(e);
                            }
                        }
                    } else {
                        app.edit.selected = hit;
                    }
                }
            }
        }
    }

    if response.clicked_by(primary) {
        match under {
            Some(e) if ctrl || shift => {
                if let Some(i) = app.edit.selected.iter().position(|s| *s == e) {
                    app.edit.selected.remove(i);
                } else {
                    app.edit.selected.push(e);
                }
            }
            Some(e) => app.edit.selected = vec![e],
            None if ctrl || shift => {}
            None => app.edit.selected.clear(),
        }
    }
    app.edit.selected.retain(|e| kind_of(*e) == kind);
}

/// What edit mode draws over the view.
pub fn overlays(app: &App, painter: &egui::Painter, rect: Rect, index: usize) {
    let Some((_, _, mesh)) = app.edit.mesh.as_ref() else { return };
    let Some(world) = pose(app) else { return };
    let cam = &app.views[index];
    let skin = &app.skin;
    let s = &app.edit;
    let at = |p: DVec3| cam.project(rect, world.transform_point3(p));
    let painter = painter.with_clip_rect(rect);

    let fill_face = |face: u32, color: Color32| {
        for tri in mesh.face_triangles(face) {
            if let (Some(a), Some(b), Some(c)) = (at(tri[0]), at(tri[1]), at(tri[2])) {
                painter.add(egui::Shape::convex_polygon(vec![a, b, c], color, Stroke::NONE));
            }
        }
    };
    let draw_edge = |edge: u32, stroke: Stroke| {
        if let Some([a, b]) = mesh.edge_points(edge) {
            if let (Some(a), Some(b)) = (at(a), at(b)) {
                painter.line_segment([a, b], stroke);
            }
        }
    };

    // The wireframe: real edges clearly, facets of round surfaces faintly.
    for i in 0..mesh.edges().len() as u32 {
        let stroke = if sharp(mesh, i) { Stroke::new(1.0, faded(skin.text, 0.55)) } else { Stroke::new(0.5, faded(skin.text, 0.14)) };
        draw_edge(i, stroke);
    }
    if s.kind == ElementKind::Vertex {
        for p in mesh.vertices() {
            if let Some(p) = at(*p) {
                painter.circle_filled(p, 2.5, faded(skin.text, 0.7));
            }
        }
    }
    let mark = |e: Element, color: Color32, strong: bool| match e {
        Element::Face(f) => {
            fill_face(f, faded(color, if strong { 0.38 } else { 0.18 }));
            for l in mesh.face_loops(f) {
                let mut points: Vec<Pos2> = l.iter().filter_map(|p| at(*p)).collect();
                if let Some(first) = points.first().copied() {
                    points.push(first);
                    painter.add(egui::Shape::line(points, Stroke::new(if strong { 2.0 } else { 1.2 }, color)));
                }
            }
        }
        Element::Edge(i) => draw_edge(i, Stroke::new(if strong { 3.0 } else { 2.0 }, color)),
        Element::Vertex(v) => {
            if let Some(p) = mesh.vertices().get(v as usize).and_then(|p| at(*p)) {
                painter.circle_filled(p, if strong { 5.0 } else { 4.0 }, color);
                painter.circle_stroke(p, if strong { 5.0 } else { 4.0 }, Stroke::new(1.0, skin.canvas));
            }
        }
    };
    for e in &s.selected {
        mark(*e, skin.accent, true);
    }
    if let Some(h) = s.hover.filter(|h| !s.selected.contains(h)) {
        mark(h, skin.accent_2, false);
    }
    if let Some(area) = s.area.as_ref().filter(|a| a.view == index) {
        let mut line = outline(area);
        if line.len() >= 2 {
            if !area.lasso {
                painter.rect_filled(Rect::from_two_pos(line[0], line[2]), 0.0, faded(skin.accent, 0.10));
            }
            line.push(line[0]);
            painter.add(egui::Shape::line(line, Stroke::new(1.2, skin.accent_2)));
        }
    }
}

/// Escape in edit mode: clear the element selection first. Returns false
/// when there was nothing to clear, so the caller leaves edit mode.
pub fn escape(app: &mut App) -> bool {
    app.edit.drag = None;
    app.edit.area = None;
    if app.edit.selected.is_empty() {
        return false;
    }
    app.edit.selected.clear();
    true
}
