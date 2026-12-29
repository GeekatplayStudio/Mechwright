//! Edit mode: working on the points, edges and faces of one part.
//!
//! The part is read as an editable mesh. It stays what it was (a box, a
//! gear, …) until the first change; from then on it is a mesh part.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::glam::{DMat4, DQuat, DVec3};
use gp_kernel::edit::{EditMesh, Element, ElementInfo, ElementKind};
use gp_kernel::scene::Id;
use gp_kernel::shape::Shape;

use crate::app::{App, Tool};
use crate::camera::{Camera, ray_plane};
use crate::viewport::{AXES, handle_value, ring_points, ring_shown, segment_distance};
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
    /// Move, turn and stretch the selection by the typed values.
    Typed,
}

struct MoveDrag {
    /// Where the drag began, in world space.
    start: DVec3,
    /// The mesh as it was, so every frame moves from the same start.
    base: EditMesh,
    /// Move only along this world direction (a single face moves along its normal).
    along: Option<DVec3>,
    /// Alt was held on one face: a new section grows out of it.
    copy: Option<u32>,
    /// How far the new section has grown.
    grown: f64,
}

/// What a handle of the gizmo does.
#[derive(Clone, Copy, PartialEq)]
enum Grip {
    Move,
    Turn,
    Scale,
}

/// A drag on the gizmo of the selected elements.
struct GizmoDrag {
    grip: Grip,
    /// 0, 1, 2 for X, Y, Z; 3 scales every way at once.
    axis: usize,
    pivot: DVec3,
    /// Where the drag began: mm along the axis, radians around it, or
    /// the pointer's place on screen for scaling every way.
    start: f64,
    from: Pos2,
    /// Millimetres, degrees or a factor so far, for the label.
    value: f64,
    base: EditMesh,
    /// Alt was held on one face: the arrow grows a new section out of it.
    copy: Option<u32>,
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
    gizmo: Option<GizmoDrag>,
    gizmo_hover: Option<(Grip, usize)>,
    area: Option<AreaDrag>,
    /// Chamfer distance or fillet radius.
    pub size: f64,
    pub segments: u32,
    /// Push/pull distance and the margin kept around it.
    pub distance: f64,
    pub inset: f64,
    /// Typed change for the selection: mm, degrees and factors along X, Y, Z.
    pub typed_move: [f64; 3],
    pub typed_turn: [f64; 3],
    pub typed_scale: [f64; 3],
}

impl Default for State {
    fn default() -> Self {
        State { kind: ElementKind::Edge, selected: Vec::new(), hover: None, mesh: None, drag: None, gizmo: None, gizmo_hover: None, area: None, size: 1.0, segments: 6, distance: 2.0, inset: 0.0, typed_move: [0.0; 3], typed_turn: [0.0; 3], typed_scale: [1.0; 3] }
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
            app.edit = State { kind: app.edit.kind, size: app.edit.size, segments: app.edit.segments, distance: app.edit.distance, inset: app.edit.inset, typed_move: app.edit.typed_move, typed_turn: app.edit.typed_turn, typed_scale: app.edit.typed_scale, ..State::default() };
        }
        return;
    };
    if app.edit.drag.is_some() || app.edit.gizmo.is_some() {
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

/// The one selected face, if that is all that is selected.
fn lone_face(app: &App) -> Option<u32> {
    match app.edit.selected[..] {
        [Element::Face(f)] => Some(f),
        _ => None,
    }
}

/// Grow a new section out of `face` of `base` and keep the result. Returns
/// the face that now ends the section, so it can stay selected.
fn grow(app: &mut App, base: &EditMesh, face: u32, distance: f64) -> Option<u32> {
    let f = base.faces().get(face as usize)?;
    let (normal, target) = (f.normal, f.centroid + f.normal * distance);
    let mesh = if distance.abs() < 1e-9 { base.clone() } else { base.push_pull(face, distance).and_then(|s| EditMesh::from_solid(&s)).ok()? };
    let cap = mesh
        .faces()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.normal.dot(normal) > 0.999 && (c.centroid - target).dot(normal).abs() < 1e-6)
        .min_by(|a, b| a.1.centroid.distance(target).total_cmp(&b.1.centroid.distance(target)))
        .map(|(i, _)| i as u32);
    store(app, mesh);
    cap
}

/// Move, turn and stretch the selection by the typed values, about its
/// middle, along the axes of the scene.
fn typed(app: &mut App) {
    let Some(world) = pose(app) else { return };
    let Some((_, _, mesh)) = app.edit.mesh.as_ref() else { return };
    let Ok(ids) = mesh.element_vertices(&app.edit.selected) else { return };
    let points: Vec<DVec3> = ids.iter().filter_map(|i| mesh.vertices().get(*i as usize).copied()).collect();
    if points.is_empty() {
        app.toast(tr("edit-need-selection"), crate::app::ToastKind::Info);
        return;
    }
    let (lo, hi) = points.iter().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let pivot = world.transform_point3((lo + hi) / 2.0);
    let (by, turn, scale) = (DVec3::from_array(app.edit.typed_move), app.edit.typed_turn, DVec3::from_array(app.edit.typed_scale));
    if scale.min_element() < 0.01 {
        app.toast(tr("edit-scale-small"), crate::app::ToastKind::Info);
        return;
    }
    let spin = DQuat::from_axis_angle(DVec3::Z, turn[2].to_radians()) * DQuat::from_axis_angle(DVec3::Y, turn[1].to_radians()) * DQuat::from_axis_angle(DVec3::X, turn[0].to_radians());
    let change = DMat4::from_translation(by + pivot) * DMat4::from_quat(spin) * DMat4::from_scale(scale) * DMat4::from_translation(-pivot);
    let local = world.inverse() * change * world;
    match mesh.reshape(&app.edit.selected, &|p| local.transform_point3(p)) {
        Ok(mesh) => {
            let renumbered = mesh.renumbered();
            store(app, mesh);
            if renumbered {
                app.edit.selected.clear();
            }
        }
        Err(e) => app.fail(e),
    }
}

/// The ring in Edit mode, and the rest of what can be done.
pub fn ring(app: &App) -> (crate::pie::Ring, Vec<Item>) {
    let need = |yes: bool, key: &str| (!yes).then(|| tr(key));
    let item = |glyph: &'static str, key: &str, op: Op, why: Option<String>| Item { icon: glyph, label: tr(key), action: Action::Edit(op), why, active: false };
    let kind = |glyph: &'static str, key: &str, k: ElementKind| Some(Item { active: app.edit.kind == k, ..item(glyph, key, Op::Kind(k), None) });
    let s = &app.edit;
    let edges = s.selected.iter().filter(|e| matches!(e, Element::Edge(_))).count();
    let faces = s.selected.iter().filter(|e| matches!(e, Element::Face(_))).count();
    // The two places at the left change with what is being edited.
    let (low, left) = match s.kind {
        ElementKind::Edge => (Some(item(icon::POLYGON, "edit-chamfer", Op::Chamfer, need(edges > 0, "why-edges"))), Some(item(icon::CIRCLE_NOTCH, "edit-fillet", Op::Fillet, need(edges > 0, "why-edges")))),
        ElementKind::Face => (Some(item(icon::ARROW_FAT_LINES_DOWN, "edit-push", Op::PushPull(false), need(faces == 1, "why-one-face"))), Some(item(icon::ARROW_FAT_LINES_UP, "edit-pull", Op::PushPull(true), need(faces == 1, "why-one-face")))),
        ElementKind::Vertex => (None, None),
    };
    let leave = Item { label: tr("mode-leave"), icon: icon::CUBE, ..crate::pie::command(app, "mode-edit") };
    let more = Item { icon: icon::DOTS_THREE_CIRCLE, label: tr("pie-more"), action: Action::More, why: None, active: false };
    let ring = [
        Some(leave),
        kind(icon::DOT_OUTLINE, "edit-points", ElementKind::Vertex),
        kind(icon::LINE_SEGMENT, "edit-edges", ElementKind::Edge),
        kind(icon::SQUARE, "edit-faces", ElementKind::Face),
        Some(more),
        low,
        left,
        Some(crate::pie::command(app, "view-fit")),
    ];
    let mut rest = vec![crate::pie::command(app, "tool-select"), crate::pie::command(app, "tool-lasso")];
    if s.kind == ElementKind::Edge {
        rest.push(item(icon::SPLIT_HORIZONTAL, "edit-split", Op::SplitEdge, need(edges == 1, "why-one-edge")));
        rest.push(item(icon::LINE_SEGMENTS, "edit-run", Op::SelectRun, need(edges > 0, "why-edges")));
    }
    rest.push(item(icon::ARROWS_OUT_CARDINAL, "edit-apply-typed", Op::Typed, need(!s.selected.is_empty(), "why-pick-element")));
    rest.push(item(icon::SELECTION_ALL, "edit-select-all", Op::SelectAll, None));
    (ring, rest)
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
        Op::Typed => {
            typed(app);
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
            if ui.add_enabled(count > 0, egui::Button::new(format!("{}  {}", icon::POLYGON, tr("edit-chamfer")))).on_hover_text(tr("edit-chamfer-hint")).on_disabled_hover_text(tr("why-edit-edges")).clicked() {
                apply(app, Op::Chamfer);
            }
            if ui.add_enabled(count > 0, egui::Button::new(format!("{}  {}", icon::CIRCLE_NOTCH, tr("edit-fillet")))).on_hover_text(tr("edit-fillet-hint")).on_disabled_hover_text(tr("why-edit-edges")).clicked() {
                apply(app, Op::Fillet);
            }
            ui.add(egui::DragValue::new(&mut app.edit.segments).range(1..=32).prefix("× ")).on_hover_text(tr("edit-segments-hint"));
            if ui.add_enabled(count == 1, egui::Button::new(format!("{}  {}", icon::SPLIT_HORIZONTAL, tr("edit-split")))).on_hover_text(tr("edit-split-hint")).on_disabled_hover_text(tr("why-edit-one-edge")).clicked() {
                apply(app, Op::SplitEdge);
            }
        }
        ElementKind::Face => {
            ui.label(tr("edit-distance"));
            mm(ui, &mut app.edit.distance);
            ui.label(tr("edit-inset")).on_hover_text(tr("edit-inset-hint"));
            mm(ui, &mut app.edit.inset);
            if ui.add_enabled(count == 1, egui::Button::new(format!("{}  {}", icon::ARROW_FAT_LINES_UP, tr("edit-pull")))).on_disabled_hover_text(tr("why-edit-one-face")).clicked() {
                apply(app, Op::PushPull(true));
            }
            if ui.add_enabled(count == 1, egui::Button::new(format!("{}  {}", icon::ARROW_FAT_LINES_DOWN, tr("edit-push")))).on_disabled_hover_text(tr("why-edit-one-face")).clicked() {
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

/// Edit mode in the Properties panel: the same commands as the bar, and
/// the gizmo's moves as typed numbers.
pub fn panel(app: &mut App, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| options(app, ui));
    ui.add_space(6.0);
    let field = |ui: &mut Ui, v: &mut [f64; 3], suffix: &str, speed: f64, low: f64| {
        for (i, name) in ["X", "Y", "Z"].iter().enumerate() {
            ui.add(egui::DragValue::new(&mut v[i]).speed(speed).range(low..=100_000.0).max_decimals(3).prefix(format!("{name} ")).suffix(suffix));
        }
    };
    egui::Grid::new("edit_typed").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(RichText::new(tr("edit-typed-move")).weak());
        ui.horizontal(|ui| field(ui, &mut app.edit.typed_move, "", 0.1, -100_000.0));
        ui.end_row();
        ui.label(RichText::new(tr("edit-typed-turn")).weak());
        ui.horizontal(|ui| field(ui, &mut app.edit.typed_turn, "°", 1.0, -360.0));
        ui.end_row();
        ui.label(RichText::new(tr("edit-typed-scale")).weak());
        ui.horizontal(|ui| field(ui, &mut app.edit.typed_scale, "×", 0.01, 0.01));
        ui.end_row();
    });
    ui.horizontal(|ui| {
        if ui.add_enabled(!app.edit.selected.is_empty(), egui::Button::new(format!("{}  {}", icon::ARROWS_OUT_CARDINAL, tr("edit-apply-typed")))).on_hover_text(tr("edit-apply-typed-hint")).on_disabled_hover_text(tr("why-edit-any")).clicked() {
            apply(app, Op::Typed);
        }
        if ui.button(tr("edit-typed-reset")).clicked() {
            app.edit.typed_move = [0.0; 3];
            app.edit.typed_turn = [0.0; 3];
            app.edit.typed_scale = [1.0; 3];
        }
    });
    ui.label(RichText::new(tr("edit-copy-hint")).weak().small());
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
/// Where the gizmo of the selected elements sits in a view and how long its
/// arrows are in mm; the last value says whether there is more than one
/// point to turn or stretch.
fn gizmo_frame(app: &App, cam: &Camera, rect: Rect) -> Option<(DVec3, f64, bool)> {
    if !app.settings.show_handles || app.tool != Tool::Select || app.edit.selected.is_empty() {
        return None;
    }
    if let Some(drag) = &app.edit.gizmo {
        return Some((drag.pivot, cam.mm_per_pixel(rect) * 78.0, true));
    }
    let mesh = &app.edit.mesh.as_ref()?.2;
    let world = pose(app)?;
    let ids = mesh.element_vertices(&app.edit.selected).ok()?;
    let points: Vec<DVec3> = ids.iter().filter_map(|i| mesh.vertices().get(*i as usize).copied()).collect();
    if points.is_empty() {
        return None;
    }
    let (lo, hi) = points.iter().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let len = cam.mm_per_pixel(rect) * 78.0;
    (len.is_finite() && len > 0.0).then(|| (world.transform_point3((lo + hi) / 2.0), len, points.len() > 1))
}

/// Where the square that stretches along an axis sits.
const SCALE_AT: f64 = 1.22;

/// Whether a handle of the gizmo is being dragged.
pub fn dragging(app: &App) -> bool {
    app.edit.gizmo.is_some()
}

/// The room the gizmo takes in a view, for labels to keep clear of.
pub fn handle_rects(app: &App, cam: &Camera, rect: Rect) -> Vec<Rect> {
    gizmo_frame(app, cam, rect).map_or_else(Vec::new, |(pivot, len, many)| crate::viewport::handle_rects(cam, rect, pivot, len, many.then_some(SCALE_AT)))
}

fn gizmo_at(app: &App, cam: &Camera, rect: Rect, at: Pos2) -> Option<(Grip, usize)> {
    let (pivot, len, many) = gizmo_frame(app, cam, rect)?;
    let mut best: Option<(f32, Grip, usize)> = None;
    let mut offer = |dist: f32, grip: Grip, axis: usize| {
        if dist < 5.5 && best.is_none_or(|b| dist < b.0) {
            best = Some((dist, grip, axis));
        }
    };
    if many {
        if let Some(c) = cam.project(rect, pivot) {
            offer(c.distance(at) - 7.0, Grip::Scale, 3);
        }
    }
    for axis in 0..3 {
        let tip = cam.project(rect, pivot + AXES[axis] * len);
        if let (Some(a), Some(b)) = (cam.project(rect, pivot + AXES[axis] * len * 0.2), tip) {
            if a.distance(b) > 12.0 {
                offer(segment_distance(at, a, b) - 2.0, Grip::Move, axis);
                if let (true, Some(s)) = (many, cam.project(rect, pivot + AXES[axis] * len * SCALE_AT)) {
                    offer(s.distance(at) - 6.0, Grip::Scale, axis);
                }
            }
        }
        if many && ring_shown(cam, axis) {
            let pts: Vec<Pos2> = ring_points(pivot, axis, len).into_iter().filter_map(|p| cam.project(rect, p)).collect();
            for w in pts.windows(2) {
                offer(segment_distance(at, w[0], w[1]), Grip::Turn, axis);
            }
        }
    }
    best.map(|b| (b.1, b.2))
}

/// Where a handle of the gizmo is on screen in the first view, for
/// scripted checks: `grip` is move, turn or scale; axis 3 is the middle.
pub fn gizmo_point(app: &App, grip: &str, axis: usize) -> Option<Pos2> {
    let (cam, rect) = (&app.views[0], app.view_rects[0]);
    let (pivot, len, _) = gizmo_frame(app, cam, rect)?;
    let at = match (grip, axis) {
        (_, 3) => pivot,
        ("turn", _) => *ring_points(pivot, axis, len).get(5)?,
        ("scale", _) => pivot + AXES[axis] * len * SCALE_AT,
        _ => pivot + AXES[axis] * len * 0.6,
    };
    cam.project(rect, at)
}

/// The gizmo drag in words, for scripted checks.
pub fn gizmo_state(app: &App) -> String {
    let name = |g: Grip| match g {
        Grip::Move => "move",
        Grip::Turn => "turn",
        Grip::Scale => "scale",
    };
    let face = lone_face(app).and_then(|f| app.edit.mesh.as_ref()?.2.faces().get(f as usize).map(|f| format!(" face normal {:.0} at {:.1}", f.normal, f.centroid))).unwrap_or_default();
    let state = match (&app.edit.gizmo, app.edit.gizmo_hover) {
        (Some(d), _) => format!("dragging {} {} value {:.3}{}", name(d.grip), d.axis, d.value, if d.copy.is_some() { " copying" } else { "" }),
        (None, Some((g, axis))) => format!("over {} {axis}", name(g)),
        _ => "idle".into(),
    };
    state + &face
}

/// The gizmo's share of the pointer: true when it took it, so nothing
/// underneath is picked or dragged.
fn gizmo(app: &mut App, ui: &Ui, rect: Rect, cam: &Camera, response: &egui::Response, at: Pos2, world: DMat4) -> bool {
    let primary = egui::PointerButton::Primary;
    let free = ui.input(|i| i.modifiers.command);
    if app.edit.gizmo.is_none() {
        app.edit.gizmo_hover = if response.dragged() { None } else { gizmo_at(app, cam, rect, at) };
        if response.drag_started_by(primary) {
            let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(at);
            if let (Some((grip, axis)), Some((pivot, _, _)), Some((_, _, mesh))) = (gizmo_at(app, cam, rect, from), gizmo_frame(app, cam, rect), app.edit.mesh.as_ref()) {
                let start = if axis < 3 { handle_value(cam, rect, from, pivot, axis, grip == Grip::Turn) } else { Some(0.0) };
                if let Some(start) = start.filter(|s| grip != Grip::Scale || axis == 3 || s.abs() > 1e-6) {
                    // Alt on an arrow with one face picked grows a copy of the face out of the part.
                    let alt = crate::viewport::alt_held(ui);
                    let copy = lone_face(app).filter(|_| alt && grip == Grip::Move);
                    let base = mesh.clone();
                    if alt && copy.is_none() {
                        app.toast(tr("edit-copy-needs-face"), crate::app::ToastKind::Info);
                    }
                    app.edit.gizmo = Some(GizmoDrag { grip, axis, pivot, start, from, value: if grip == Grip::Scale { 1.0 } else { 0.0 }, base, copy });
                }
            }
        }
        if app.edit.gizmo.is_none() {
            if app.edit.gizmo_hover.is_some() {
                app.edit.hover = None;
                // A click on a handle is not a click on what lies behind it.
                return true;
            }
            return false;
        }
    }
    if response.dragged_by(primary) {
        let snapping = app.settings.snap && !free;
        let step = app.settings.grid_step;
        let selected = app.edit.selected.clone();
        let mut result = None;
        let mut growing = None;
        if let Some(drag) = &mut app.edit.gizmo {
            let now = if drag.axis < 3 { handle_value(cam, rect, at, drag.pivot, drag.axis, drag.grip == Grip::Turn) } else { Some(0.0) };
            if let Some(now) = now {
                let about = |m: DMat4| DMat4::from_translation(drag.pivot) * m * DMat4::from_translation(-drag.pivot);
                // What the drag does in the world.
                let change = match drag.grip {
                    Grip::Move => {
                        let mut by = now - drag.start;
                        if snapping && step > 0.0 {
                            by = (by / step).round() * step;
                        }
                        drag.value = by;
                        if let Some(face) = drag.copy {
                            // Out of the face is forwards, whichever way the arrow points.
                            let out = drag.base.faces().get(face as usize).map_or(0.0, |f| world.transform_vector3(f.normal).normalize_or_zero().dot(AXES[drag.axis]));
                            growing = Some((drag.base.clone(), face, if out < -0.3 { -by } else { by }));
                        }
                        DMat4::from_translation(AXES[drag.axis] * by)
                    }
                    Grip::Turn => {
                        let mut degrees = ((now - drag.start).to_degrees() + 180.0).rem_euclid(360.0) - 180.0;
                        if snapping {
                            degrees = (degrees / 5.0).round() * 5.0;
                        }
                        drag.value = degrees;
                        about(DMat4::from_quat(DQuat::from_axis_angle(AXES[drag.axis], degrees.to_radians())))
                    }
                    Grip::Scale => {
                        let mut factor = if drag.axis < 3 { now / drag.start } else { f64::from(((at.x - drag.from.x) - (at.y - drag.from.y)) / 120.0).exp() };
                        if snapping {
                            factor = (factor / 0.05).round() * 0.05;
                        }
                        let factor = factor.clamp(0.05, 50.0);
                        drag.value = factor;
                        let each = if drag.axis < 3 { DVec3::ONE + AXES[drag.axis] * (factor - 1.0) } else { DVec3::splat(factor) };
                        about(DMat4::from_scale(each))
                    }
                };
                let local = world.inverse() * change * world;
                if growing.is_none() {
                    result = Some(drag.base.reshape(&selected, &|p| local.transform_point3(p)));
                }
            }
        }
        if let Some((base, face, distance)) = growing {
            if let Some(cap) = grow(app, &base, face, distance) {
                app.edit.selected = vec![Element::Face(cap)];
            }
        }
        // A change that would break the solid is skipped: the part stays
        // at the last shape that worked.
        if let Some(Ok(mesh)) = result {
            store(app, mesh);
        }
    }
    if response.drag_stopped_by(primary) || !ui.input(|i| i.pointer.primary_down()) {
        let copied = app.edit.gizmo.take().is_some_and(|d| d.copy.is_some());
        if !copied && app.edit.mesh.as_ref().is_some_and(|m| m.2.renumbered()) {
            app.edit.selected.clear();
        }
    }
    true
}

pub fn pointer(app: &mut App, ui: &Ui, rect: Rect, index: usize, response: &egui::Response, at: Pos2) {
    let Some(world) = pose(app) else { return };
    let cam = app.views[index];
    if gizmo(app, ui, rect, &cam, response, at, world) {
        return;
    }
    let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
    let alt = crate::viewport::alt_held(ui);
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
                let copy = lone_face(app).filter(|_| alt);
                let base = mesh.clone();
                if alt && copy.is_none() {
                    app.toast(tr("edit-copy-needs-face"), crate::app::ToastKind::Info);
                }
                app.edit.drag = Some(MoveDrag { start: world.transform_point3(centre), base, along, copy, grown: 0.0 });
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
            } else if shift {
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
                if let (Some(face), Some(n)) = (drag.copy, drag.along) {
                    let (base, distance) = (drag.base.clone(), delta.dot(n));
                    if (distance - drag.grown).abs() > 1e-9 {
                        if let Some(cap) = grow(app, &base, face, distance) {
                            app.edit.selected = vec![Element::Face(cap)];
                            if let Some(drag) = &mut app.edit.drag {
                                drag.grown = distance;
                            }
                        }
                    }
                } else {
                    let moved = if delta.length() < 1e-9 { Ok(drag.base.clone()) } else { drag.base.translate(&app.edit.selected, local.transform_vector3(delta)) };
                    // A move that would break the solid is skipped: the part
                    // stays at the last position that worked.
                    if let Ok(moved) = moved {
                        store(app, moved);
                    }
                }
            }
        }
    }

    if response.drag_stopped_by(primary) {
        if let Some(drag) = app.edit.drag.take() {
            // Faces that merged or split may have new numbers.
            if drag.copy.is_none() && app.edit.mesh.as_ref().is_some_and(|m| m.2.renumbered()) {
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
    // The gizmo of what is selected: arrows move, rings turn, squares stretch.
    if let Some((pivot, len, many)) = gizmo_frame(app, cam, rect) {
        let active = s.gizmo.as_ref().map(|d| (d.grip, d.axis)).or(s.gizmo_hover);
        let look = |grip: Grip, axis: usize| {
            let lit = active == Some((grip, axis));
            let base = if axis < 3 { skin.axes()[axis] } else { skin.text };
            let color = if lit { skin.lit(base, 0.35) } else { base };
            (s.gizmo.is_none() || lit, Stroke::new(if lit { 3.5 } else { 2.0 }, color))
        };
        let square = |p: Pos2, half: f32, stroke: Stroke| {
            painter.rect_filled(Rect::from_center_size(p, egui::Vec2::splat(half * 2.0)), 1.0, stroke.color);
        };
        for axis in 0..3 {
            let (shown, stroke) = look(Grip::Move, axis);
            let ends = (cam.project(rect, pivot + AXES[axis] * len * 0.2), cam.project(rect, pivot + AXES[axis] * len));
            let long = matches!(ends, (Some(a), Some(b)) if a.distance(b) > 12.0);
            if let (true, true, (Some(a), Some(b))) = (shown, long, ends) {
                let along = (b - a).normalized();
                let across = egui::Vec2::new(-along.y, along.x);
                painter.line_segment([a, b - along * 9.0], stroke);
                painter.add(egui::Shape::convex_polygon(vec![b, b - along * 11.0 + across * 4.5, b - along * 11.0 - across * 4.5], stroke.color, Stroke::NONE));
            }
            let (shown, stroke) = look(Grip::Scale, axis);
            if let (true, true, true, Some(p)) = (many, shown, long, cam.project(rect, pivot + AXES[axis] * len * SCALE_AT)) {
                square(p, 4.5, stroke);
            }
            let (shown, stroke) = look(Grip::Turn, axis);
            if many && shown && ring_shown(cam, axis) {
                let pts: Vec<Pos2> = ring_points(pivot, axis, len).into_iter().filter_map(|p| cam.project(rect, p)).collect();
                painter.add(egui::Shape::line(pts, Stroke::new(stroke.width * 0.75, faded(stroke.color, 0.85))));
            }
        }
        let (shown, stroke) = look(Grip::Scale, 3);
        if let (true, true, Some(p)) = (many, shown, cam.project(rect, pivot)) {
            square(p, 5.5, stroke);
        }
        if let (Some(drag), Some(p)) = (&s.gizmo, cam.project(rect, pivot)) {
            let text = match drag.grip {
                Grip::Move => format!("{:+.2} mm", drag.value),
                Grip::Turn => format!("{:+.1}°", drag.value),
                Grip::Scale => format!("× {:.2}", drag.value),
            };
            let at = p + egui::Vec2::new(14.0, -18.0);
            let galley = painter.layout_no_wrap(text, skin.digits(), skin.text);
            painter.rect_filled(Rect::from_min_size(at, galley.size()).expand(4.0), 4.0, faded(skin.canvas, 0.9));
            painter.galley(at, galley, skin.text);
        }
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
