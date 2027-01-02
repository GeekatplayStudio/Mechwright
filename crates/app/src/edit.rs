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
    /// Lines all around the part, across the selected edge.
    CutAround,
    /// The outline of the selected face once more, inside it.
    Inner,
    /// Take the selection away and close the part.
    Remove,
    /// Bring the selection together in one point.
    Merge,
    /// Walls between the two selected faces.
    Bridge,
    /// Round the whole part off; selected edges stay sharp.
    Smooth,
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

use crate::viewport::Grip;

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

/// The word that a part has just become free-form.
struct FreeForm {
    part: Id,
    /// What to say, by its key.
    text: &'static str,
    /// Where it stands, once the pointer has been let go.
    at: Option<Pos2>,
    /// How many changes there had been when it happened.
    changes: u64,
    until: f64,
}

/// How long the word about a free-form part stays when it is left alone.
const NOTE_SECONDS: f64 = 12.0;
/// How much room it takes at most.
const NOTE_SIZE: egui::Vec2 = egui::Vec2::new(324.0, 96.0);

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
    /// How many lines are cut around at once.
    pub lines: u32,
    /// How often smoothing divides the faces.
    pub steps: u32,
    /// The axis across which the other half of the part does the same.
    pub mirror: Option<usize>,
    /// Typed change for the selection: mm, degrees and factors along X, Y, Z.
    pub typed_move: [f64; 3],
    pub typed_turn: [f64; 3],
    pub typed_scale: [f64; 3],
    note: Option<FreeForm>,
}

impl State {
    /// What is picked and typed, without what is only so while the mouse is
    /// at work: for going back to it.
    pub fn kept(&self) -> State {
        State { kind: self.kind, selected: self.selected.clone(), size: self.size, segments: self.segments, distance: self.distance, inset: self.inset, lines: self.lines, steps: self.steps, mirror: self.mirror, typed_move: self.typed_move, typed_turn: self.typed_turn, typed_scale: self.typed_scale, ..State::default() }
    }
}

impl Default for State {
    fn default() -> Self {
        State { kind: ElementKind::Edge, selected: Vec::new(), hover: None, mesh: None, drag: None, gizmo: None, gizmo_hover: None, area: None, size: 1.0, segments: 6, distance: 2.0, inset: 0.0, lines: 1, steps: 2, mirror: None, typed_move: [0.0; 3], typed_turn: [0.0; 3], typed_scale: [1.0; 3], note: None }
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
    crate::path_edit::sync(app);
    // A path opens its own points, not those of the mesh around it.
    let path = crate::path_edit::editing(app).is_some();
    let Some(id) = app.focus.filter(|_| app.mode == crate::app::Mode::Edit && !path) else {
        if app.edit.mesh.is_some() {
            app.edit = State { kind: app.edit.kind, size: app.edit.size, segments: app.edit.segments, distance: app.edit.distance, inset: app.edit.inset, lines: app.edit.lines, steps: app.edit.steps, typed_move: app.edit.typed_move, typed_turn: app.edit.typed_turn, typed_scale: app.edit.typed_scale, ..State::default() };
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
        Some(Shape::Mesh(mesh)) => Some(EditMesh::clone(mesh)),
        Some(_) => built.solid().ok().and_then(|s| EditMesh::open(s).ok()),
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
    let lost = app.doc.part(id).and_then(|p| loss(&p.shape));
    if app.doc.set_mesh(id, mesh.clone()).is_ok() {
        app.edit.mesh = Some((id, key, mesh));
        // The first change is the one that costs the part its sizes.
        if let Some(text) = lost {
            app.edit.note = Some(FreeForm { part: id, text, at: None, changes: app.changes(), until: 0.0 });
        }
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
    let mesh = if distance.abs() < 1e-9 { base.clone() } else { on_both(base, app.edit.mirror, &[Element::Face(face)], &|m, e| pushed(m, e, 0.0, distance)).ok()? };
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

/// Move the points of `elements`, and those of the other half with them
/// when Mirror is on.
fn reshaped(mesh: &EditMesh, elements: &[Element], mirror: Option<usize>, map: &dyn Fn(DVec3) -> DVec3) -> gp_kernel::Result<EditMesh> {
    match mirror {
        Some(axis) => mesh.reshape_both(elements, axis, map),
        None => mesh.reshape(elements, map),
    }
}

fn pushed(mesh: &EditMesh, face: &[Element], margin: f64, distance: f64) -> gp_kernel::Result<EditMesh> {
    match face {
        [Element::Face(f)] => mesh.pushed(*f, margin, distance),
        _ => Ok(mesh.clone()),
    }
}

/// Do a step, and with Mirror on do it again for the other half, unless
/// that is the same place.
fn on_both(mesh: &EditMesh, mirror: Option<usize>, elements: &[Element], step: &dyn Fn(&EditMesh, &[Element]) -> gp_kernel::Result<EditMesh>) -> gp_kernel::Result<EditMesh> {
    let first = step(mesh, elements)?;
    let Some(axis) = mirror else { return Ok(first) };
    let twins: Option<Vec<Element>> = elements.iter().map(|e| mesh.twin(*e, axis)).collect();
    let Some(twins) = twins else { return Err(gp_kernel::KernelError::InvalidDimension(tr("edit-halves-differ"))) };
    if twins.iter().any(|t| elements.contains(t)) {
        return Ok(first);
    }
    // A line that went around the part has been on the other side as well.
    let there: Option<Vec<Element>> = twins.iter().map(|t| mesh.same_in(*t, &first)).collect();
    there.map_or(Ok(first.clone()), |t| step(&first, &t))
}

/// The selection, and with Mirror on what is its like on the other half.
fn with_twins(mesh: &EditMesh, mirror: Option<usize>, elements: &[Element]) -> Vec<Element> {
    let mut all = elements.to_vec();
    for e in elements.iter().filter_map(|e| mesh.twin(*e, mirror?)) {
        if !all.contains(&e) {
            all.push(e);
        }
    }
    all
}

/// Whether the other half can follow the selection; says so when not.
fn halves_match(app: &mut App) -> bool {
    let (Some(axis), Some((_, _, mesh))) = (app.edit.mirror, app.edit.mesh.as_ref()) else { return true };
    let points = mesh.element_vertices(&app.edit.selected).unwrap_or_default();
    let same = points.iter().all(|v| mesh.twin(Element::Vertex(*v), axis).is_some());
    if !same {
        app.toast(tr("edit-halves-differ"), crate::app::ToastKind::Info);
    }
    same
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
    match reshaped(mesh, &app.edit.selected, app.edit.mirror, &|p| local.transform_point3(p)) {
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
        rest.push(item(icon::SPLIT_VERTICAL, "edit-around", Op::CutAround, need(edges == 1, "why-one-edge")));
    }
    if s.kind == ElementKind::Face {
        rest.push(item(icon::FRAME_CORNERS, "edit-inner", Op::Inner, why_inner(app)));
        rest.push(item(icon::BRIDGE, "edit-bridge", Op::Bridge, why_bridge(app)));
    }
    rest.push(item(icon::ARROWS_IN, "edit-merge", Op::Merge, why_merge(app)));
    rest.push(item(icon::ERASER, "edit-remove", Op::Remove, why_remove(app)));
    rest.push(item(icon::ARROWS_OUT_CARDINAL, "edit-apply-typed", Op::Typed, need(!s.selected.is_empty(), "why-pick-element")));
    rest.push(item(icon::SELECTION_ALL, "edit-select-all", Op::SelectAll, None));
    (ring, rest)
}

/// Why a command cannot be used with what is selected, if it cannot.
fn why_inner(app: &App) -> Option<String> {
    if lone_face(app).is_none() { Some(tr("why-edit-one-face")) } else { (app.edit.inset <= 0.0).then(|| tr("why-margin")) }
}

fn why_bridge(app: &App) -> Option<String> {
    let fits = match (&app.edit.selected[..], app.edit.mesh.as_ref()) {
        ([Element::Face(a), Element::Face(b)], Some((_, _, m))) => m.apart(*a, *b),
        _ => false,
    };
    (!fits).then(|| tr("why-two-faces"))
}

fn why_merge(app: &App) -> Option<String> {
    let enough = match app.edit.kind {
        ElementKind::Vertex => app.edit.selected.len() > 1,
        _ => !app.edit.selected.is_empty(),
    };
    (!enough).then(|| tr("why-merge"))
}

pub fn why_remove(app: &App) -> Option<String> {
    if crate::path_edit::editing(app).is_some() {
        return crate::path_edit::why_keep(app);
    }
    let Some((_, _, mesh)) = app.edit.mesh.as_ref() else { return Some(tr("why-edit-any")) };
    if app.edit.selected.is_empty() {
        return Some(tr("why-edit-any"));
    }
    let bends = app.edit.selected.iter().any(|e| matches!(e, Element::Edge(i) if !mesh.is_line(*i)));
    bends.then(|| tr("why-only-lines"))
}

/// A step that gives a new mesh, with what is selected in it afterwards.
fn drawn(app: &mut App, op: Op) -> gp_kernel::Result<(EditMesh, Vec<Element>)> {
    let Some((_, _, mesh)) = app.edit.mesh.as_ref() else { return Err(gp_kernel::KernelError::Empty) };
    let (s, mirror) = (&app.edit, app.edit.mirror);
    let one = s.selected.first().copied();
    Ok(match op {
        Op::CutAround => {
            let count = s.lines;
            let cut = on_both(mesh, mirror, &s.selected, &|m, e| match e {
                [Element::Edge(e)] => m.cut_around(*e, count, 0.5).map(|r| r.0),
                _ => Ok(m.clone()),
            })?;
            // All the new lines: those that were not there before.
            let new = (0..cut.edges().len() as u32).filter(|i| cut.is_line(*i)).map(Element::Edge).filter(|e| !cut.same_in(*e, mesh).is_some_and(|o| matches!(o, Element::Edge(o) if mesh.is_line(o)))).collect();
            (cut, new)
        }
        Op::Inner => {
            let margin = s.inset;
            let inner = on_both(mesh, mirror, &s.selected, &|m, e| match e {
                [Element::Face(f)] => m.inner_outline(*f, margin).map(|r| r.0),
                _ => Ok(m.clone()),
            })?;
            let new = match one {
                // The middle has the place of the face, and less area.
                Some(Element::Face(f)) => {
                    let (alone, middle) = mesh.inner_outline(f, margin)?;
                    middle.into_iter().filter_map(|f| alone.same_in(Element::Face(f), &inner)).collect()
                }
                _ => Vec::new(),
            };
            (inner, new)
        }
        Op::Remove => (mesh.remove(&with_twins(mesh, mirror, &s.selected))?, Vec::new()),
        Op::Merge => {
            let merged = on_both(mesh, mirror, &s.selected, &|m, e| m.merge(e).map(|r| r.0))?;
            (merged, Vec::new())
        }
        Op::Bridge => match s.selected[..] {
            [Element::Face(a), Element::Face(b)] => (mesh.bridge(a, b)?, Vec::new()),
            _ => return Err(gp_kernel::KernelError::InvalidDimension(tr("why-two-faces"))),
        },
        _ => {
            let sharp: Vec<u32> = with_twins(mesh, mirror, &s.selected).iter().filter_map(|e| if let Element::Edge(i) = e { Some(*i) } else { None }).collect();
            (mesh.smoothed(s.steps, &sharp)?, Vec::new())
        }
    })
}

pub fn apply(app: &mut App, op: Op) {
    if crate::path_edit::editing(app).is_some() {
        match op {
            Op::Remove => crate::path_edit::remove(app),
            Op::SelectAll => crate::path_edit::pick_all(app),
            _ => {}
        }
        return;
    }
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
        Op::CutAround | Op::Inner | Op::Remove | Op::Merge | Op::Bridge | Op::Smooth => {
            let why = match op {
                Op::CutAround => (edges.len() != 1).then(|| tr("why-edit-one-edge")),
                Op::Inner => why_inner(app),
                Op::Remove => why_remove(app),
                Op::Merge => why_merge(app),
                Op::Bridge => why_bridge(app),
                _ => None,
            };
            if let Some(why) = why {
                app.toast(why, crate::app::ToastKind::Info);
                return;
            }
            match drawn(app, op) {
                Ok((mesh, selected)) => {
                    store(app, mesh);
                    app.edit.selected = selected;
                    app.edit.hover = None;
                }
                Err(e) => app.fail(e),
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
        Op::Chamfer | Op::Fillet => {
            let all: Vec<u32> = with_twins(mesh, app.edit.mirror, &app.edit.selected).iter().filter_map(|e| if let Element::Edge(i) = e { Some(*i) } else { None }).collect();
            mesh.beveled(&all, app.edit.size, (op == Op::Fillet).then_some(app.edit.segments))
        }
        Op::PushPull(out) => {
            let Some(face) = face else {
                app.toast(tr("edit-need-face"), crate::app::ToastKind::Info);
                return;
            };
            let d = if out { app.edit.distance.abs() } else { -app.edit.distance.abs() };
            let margin = app.edit.inset.max(0.0);
            on_both(mesh, app.edit.mirror, &[Element::Face(face)], &|m, e| pushed(m, e, margin, d))
        }
    };
    match rebuilt {
        Ok(mesh) => {
            store(app, mesh);
            app.edit.selected.clear();
            app.edit.hover = None;
        }
        Err(e) => app.fail(e),
    }
}

fn sharp(mesh: &EditMesh, edge: u32) -> bool {
    mesh.is_line(edge) || mesh.edges().get(edge as usize).is_some_and(|e| (e.dihedral_deg - 180.0).abs() >= SOFT_DEG)
}

/// What edit mode shows in the options bar: the three kinds of thing to
/// pick. Everything that is done to them is in Properties.
pub fn options(app: &mut App, ui: &mut Ui) {
    if crate::path_edit::editing(app).is_some() {
        return crate::path_fields::options(app, ui);
    }
    let skin = app.skin.clone();
    for (kind, key, glyph, n) in [(ElementKind::Vertex, "edit-points", icon::DOT_OUTLINE, 1), (ElementKind::Edge, "edit-edges", icon::LINE_SEGMENT, 2), (ElementKind::Face, "edit-faces", icon::SQUARE, 3)] {
        let active = app.edit.kind == kind;
        let text = RichText::new(format!("{glyph}  {}", tr(key))).color(if active { skin.accent_2 } else { skin.muted });
        let response = ui.add(egui::Button::new(text).frame(false)).on_hover_text(format!("({n})"));
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, tr(key)));
        if active {
            ui.painter().hline(response.rect.x_range(), response.rect.bottom() + 2.0, Stroke::new(2.0, skin.accent));
        }
        if response.clicked() {
            apply(app, Op::Kind(kind));
        }
    }
}

/// What is picked, in a few words: how to pick when nothing is, the
/// length of an edge, the area of a face.
fn picked(app: &App) -> String {
    let count = app.edit.selected.len();
    let Some((_, _, mesh)) = app.edit.mesh.as_ref() else { return String::new() };
    match (count, app.edit.selected.first().and_then(|e| mesh.element_info(*e))) {
        (0, _) => tr("edit-hint"),
        (1, Some(ElementInfo::Edge { length, dihedral_deg, .. })) => trf("edit-info-edge", &[&format!("{length:.2}"), &format!("{dihedral_deg:.0}")]),
        (1, Some(ElementInfo::Face { area, .. })) => trf("edit-info-face", &[&format!("{area:.2}")]),
        (1, Some(ElementInfo::Vertex { position })) => format!("{:.2}, {:.2}, {:.2}", position.x, position.y, position.z),
        _ => trf("edit-info-count", &[&count]),
    }
}

/// A button of the panel that is grey, with the reason, until `ready`.
fn op_button(app: &mut App, ui: &mut Ui, ready: bool, glyph: &str, key: &str, hint: &str, why: &str, op: Op) {
    let mut button = ui.add_enabled(ready, egui::Button::new(format!("{glyph}  {}", tr(key)))).on_disabled_hover_text(tr(why));
    if !hint.is_empty() {
        button = button.on_hover_text(tr(hint));
    }
    if button.clicked() {
        apply(app, op);
    }
}

/// Edit mode in the Properties panel, in place of the part's own numbers:
/// the way back to the whole part, what is picked, and all that can be
/// done to it.
pub fn panel(app: &mut App, ui: &mut Ui) {
    if crate::path_edit::editing(app).is_some() {
        return crate::path_fields::panel(app, ui);
    }
    let skin = app.skin.clone();
    if ui.button(format!("{}  {}", icon::ARROW_LEFT, tr("edit-back"))).on_hover_text(tr("edit-back-hint")).clicked() {
        app.toggle_mode();
        return;
    }
    if let Some(name) = app.focus.and_then(|id| app.doc.part(id)).map(|p| p.name.clone()) {
        ui.label(RichText::new(name).strong());
    }
    ui.label(RichText::new(picked(app)).color(skin.muted));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("edit-mirror")).weak()).on_hover_text(tr("edit-mirror-hint"));
        for (to, name) in [(None, tr("edit-mirror-off")), (Some(0), "X".into()), (Some(1), "Y".into()), (Some(2), "Z".into())] {
            let on = app.edit.mirror == to;
            if ui.selectable_label(on, name).on_hover_text(tr("edit-mirror-hint")).clicked() {
                app.edit.mirror = to;
            }
        }
    });
    ui.add_space(4.0);
    let count = app.edit.selected.len();
    match app.edit.kind {
        ElementKind::Edge => {
            egui::Grid::new("edit_edges").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new(tr("edit-size")).weak());
                mm(ui, &mut app.edit.size);
                ui.end_row();
                ui.label(RichText::new(tr("label-segments")).weak());
                ui.add(crate::number::plain(&mut app.edit.segments).range(1..=32)).on_hover_text(tr("edit-segments-hint"));
                ui.end_row();
                ui.label(RichText::new(tr("edit-lines")).weak());
                ui.add(crate::number::plain(&mut app.edit.lines).range(1..=50)).on_hover_text(tr("edit-around-hint"));
                ui.end_row();
            });
            ui.horizontal_wrapped(|ui| {
                op_button(app, ui, count > 0, icon::POLYGON, "edit-chamfer", "edit-chamfer-hint", "why-edit-edges", Op::Chamfer);
                op_button(app, ui, count > 0, icon::CIRCLE_NOTCH, "edit-fillet", "edit-fillet-hint", "why-edit-edges", Op::Fillet);
            });
            ui.horizontal_wrapped(|ui| {
                op_button(app, ui, count == 1, icon::SPLIT_HORIZONTAL, "edit-split", "edit-split-hint", "why-edit-one-edge", Op::SplitEdge);
                op_button(app, ui, count > 0, icon::LINE_SEGMENTS, "edit-run", "", "why-edit-edges", Op::SelectRun);
            });
            ui.horizontal_wrapped(|ui| {
                op_button(app, ui, count == 1, icon::SPLIT_VERTICAL, "edit-around", "edit-around-hint", "why-edit-one-edge", Op::CutAround);
                merge_and_remove(app, ui);
            });
        }
        ElementKind::Face => {
            egui::Grid::new("edit_faces").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new(tr("edit-distance")).weak());
                mm(ui, &mut app.edit.distance);
                ui.end_row();
                ui.label(RichText::new(tr("edit-inset")).weak()).on_hover_text(tr("edit-inset-hint"));
                mm(ui, &mut app.edit.inset).on_hover_text(tr("edit-inset-hint"));
                ui.end_row();
            });
            ui.horizontal_wrapped(|ui| {
                op_button(app, ui, count == 1, icon::ARROW_FAT_LINES_UP, "edit-pull", "", "why-edit-one-face", Op::PushPull(true));
                op_button(app, ui, count == 1, icon::ARROW_FAT_LINES_DOWN, "edit-push", "", "why-edit-one-face", Op::PushPull(false));
            });
            ui.horizontal_wrapped(|ui| {
                let (inner, bridge) = (why_inner(app), why_bridge(app));
                step_button(app, ui, inner, icon::FRAME_CORNERS, "edit-inner", "edit-inner-hint", Op::Inner);
                step_button(app, ui, bridge, icon::BRIDGE, "edit-bridge", "edit-bridge-hint", Op::Bridge);
            });
            ui.horizontal_wrapped(|ui| merge_and_remove(app, ui));
        }
        ElementKind::Vertex => drop(ui.horizontal_wrapped(|ui| merge_and_remove(app, ui))),
    }
    ui.add_space(8.0);
    // The gizmo's moves as typed numbers: three in a row when they fit.
    let gap = ui.spacing().item_spacing.x;
    let each = ((ui.available_width() - gap * 3.0) / 3.0).min(110.0);
    let field = |ui: &mut Ui, v: &mut [f64; 3], suffix: &str, speed: f64, low: f64| {
        let mut three = |ui: &mut Ui, width: f32| {
            for (i, name) in ["X", "Y", "Z"].iter().enumerate() {
                ui.add_sized([width, crate::skin::CONTROL], crate::number::in_unit(&mut v[i], suffix).speed(speed).range(low..=100_000.0).max_decimals(3).prefix(format!("{name} ")).suffix(crate::i18n::units(suffix)));
            }
        };
        if each >= 58.0 { drop(ui.horizontal(|ui| three(ui, each))) } else { three(ui, ui.available_width().min(160.0)) }
    };
    ui.label(RichText::new(tr("edit-typed-move")).weak().small());
    field(ui, &mut app.edit.typed_move, "", 0.1, -100_000.0);
    ui.label(RichText::new(tr("edit-typed-turn")).weak().small());
    field(ui, &mut app.edit.typed_turn, "°", 1.0, -360.0);
    ui.label(RichText::new(tr("edit-typed-scale")).weak().small());
    field(ui, &mut app.edit.typed_scale, "×", 0.01, 0.01);
    ui.horizontal_wrapped(|ui| {
        op_button(app, ui, count > 0, icon::ARROWS_OUT_CARDINAL, "edit-apply-typed", "edit-apply-typed-hint", "why-edit-any", Op::Typed);
        if ui.button(tr("edit-typed-reset")).clicked() {
            app.edit.typed_move = [0.0; 3];
            app.edit.typed_turn = [0.0; 3];
            app.edit.typed_scale = [1.0; 3];
        }
    });
    ui.label(RichText::new(tr("edit-copy-hint")).weak().small());
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("edit-smooth-steps")).weak()).on_hover_text(tr("edit-smooth-hint"));
        ui.add(crate::number::plain(&mut app.edit.steps).range(1..=5)).on_hover_text(tr("edit-smooth-hint"));
        step_button(app, ui, None, icon::DROP_HALF, "edit-smooth", "edit-smooth-hint", Op::Smooth);
    });
}

/// A button of the panel that is grey while there is a reason.
fn step_button(app: &mut App, ui: &mut Ui, why: Option<String>, glyph: &str, key: &str, hint: &str, op: Op) {
    let button = ui.add_enabled(why.is_none(), egui::Button::new(format!("{glyph}  {}", tr(key)))).on_hover_text(tr(hint));
    if button.on_disabled_hover_text(why.unwrap_or_default()).clicked() {
        apply(app, op);
    }
}

fn merge_and_remove(app: &mut App, ui: &mut Ui) {
    let (merge, remove) = (why_merge(app), why_remove(app));
    step_button(app, ui, merge, icon::ARROWS_IN, "edit-merge", "edit-merge-hint", Op::Merge);
    step_button(app, ui, remove, icon::ERASER, "edit-remove", "edit-remove-hint", Op::Remove);
}

/// What the part loses when it becomes free-form, as the text to say it
/// with. None when it had no sizes of its own to lose.
fn loss(shape: &Shape) -> Option<&'static str> {
    match shape {
        Shape::Mesh(_) | Shape::Fixed(_) => None,
        Shape::Group { .. } => Some("edit-free-combined"),
        s if crate::panels::has_box_sizes(s) => Some("edit-free"),
        _ => Some("edit-free-sizes"),
    }
}

/// Say, once and where the pointer is, that an edit has turned a sized
/// part into a free-form one, with the way back in the message. It goes
/// when it is undone, at the next change, or after a while.
fn free_form_note(app: &mut App, ctx: &egui::Context) {
    let Some(mut note) = app.edit.note.take() else { return };
    let free = app.doc.part(note.part).is_some_and(|p| matches!(p.shape, Shape::Mesh(_)));
    if app.focus != Some(note.part) || !free || app.changes() > note.changes + 1 {
        return;
    }
    let now = ctx.input(|i| i.time);
    let Some(at) = note.at else {
        // Not in the way of the hand: it comes when the button is let go.
        if !ctx.input(|i| i.pointer.any_down()) {
            // Beside the panel when a button of it was pressed: over it, it
            // would cover the very buttons that come next.
            let view = app.view_rects[app.active_view.min(3)];
            let most = view.max - egui::vec2(NOTE_SIZE.x + 28.0, NOTE_SIZE.y + 28.0);
            let at = ctx.pointer_latest_pos().unwrap_or(view.center());
            note.at = Some(Pos2::new(at.x.min(most.x).max(view.left()), at.y.min(most.y).max(view.top())));
            note.until = now + NOTE_SECONDS;
            ctx.request_repaint();
        }
        app.edit.note = Some(note);
        return;
    };
    let skin = app.skin.clone();
    let (mut undo, mut close) = (false, false);
    let area = egui::Area::new(egui::Id::unique("edit-free-form")).order(egui::Order::Foreground).fixed_pos(at + egui::vec2(14.0, 14.0)).constrain(true).show(ctx, |ui| {
        egui::Frame::new().fill(skin.elevated).stroke(Stroke::new(1.0, skin.accent_2)).corner_radius(skin.panel_radius).inner_margin(egui::Margin::symmetric(12, 10)).shadow(skin.cast(crate::skin::Depth::Float)).show(ui, |ui| {
            ui.set_max_width(NOTE_SIZE.x - 24.0);
            ui.label(tr(note.text));
            ui.horizontal(|ui| {
                undo = ui.button(format!("{}  {}", icon::ARROW_COUNTER_CLOCKWISE, tr("edit-undo"))).clicked();
                close = ui.button(tr("edit-free-keep")).clicked();
            });
        });
    });
    // It stays while it is being read.
    if area.response.contains_pointer() {
        note.until = note.until.max(now + 3.0);
    }
    if undo {
        app.undo();
    } else if !close && now < note.until {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        app.edit.note = Some(note);
    }
}

/// Once a frame in edit mode: the number keys switch between points, edges
/// and faces, and the word about a part that became free-form is shown.
pub fn keys(app: &mut App, ui: &Ui) {
    free_form_note(app, ui.ctx());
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
    crate::path_edit::dragging(app) || app.edit.gizmo.is_some()
}

/// The room the gizmo takes in a view, for labels to keep clear of.
pub fn handle_rects(app: &App, cam: &Camera, rect: Rect) -> Vec<Rect> {
    gizmo_frame(app, cam, rect).map_or_else(Vec::new, |(pivot, len, many)| crate::viewport::handle_rects(cam, rect, pivot, len, many.then_some(SCALE_AT)))
}

/// Whether a handle of what is picked can be taken hold of here.
pub fn on_handle(app: &App, index: usize, rect: Rect, at: Pos2) -> bool {
    crate::path_edit::on_handle(app, index, rect, at) || app.mode == crate::app::Mode::Edit && crate::viewport::marks_in(app, index) && app.view_woke.is_none() && gizmo_at(app, &app.views[index], rect, at).is_some()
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
        if response.drag_started_by(primary) && gizmo_at(app, cam, rect, ui.input(|i| i.pointer.press_origin()).unwrap_or(at)).is_some() && halves_match(app) {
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
        let mirror = app.edit.mirror;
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
                    result = Some(reshaped(&drag.base, &selected, mirror, &|p| local.transform_point3(p)));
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
    if crate::path_edit::editing(app).is_some() {
        return crate::path_edit::pointer(app, ui, rect, index, response, at);
    }
    let Some(world) = pose(app) else { return };
    let cam = app.views[index];
    // Its handles are only in the view being worked in, and the press that
    // comes to another view takes none that was not seen yet.
    let shown = crate::viewport::marks_in(app, index) && app.view_woke.is_none();
    if !shown && !dragging(app) {
        app.edit.gizmo_hover = None;
    } else if gizmo(app, ui, rect, &cam, response, at, world) {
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
                if halves_match(app) {
                    app.edit.drag = Some(MoveDrag { start: world.transform_point3(centre), base, along, copy, grown: 0.0 });
                }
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
                    let moved = if delta.length() < 1e-9 { Ok(drag.base.clone()) } else { reshaped(&drag.base, &app.edit.selected, app.edit.mirror, &|p| p + local.transform_vector3(delta)) };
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
        end_drag(app);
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
    crate::path_edit::overlays(app, painter, rect, index);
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

    // The plane between the halves that do the same.
    if let Some(axis) = s.mirror {
        let (lo, hi) = mesh.vertices().iter().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let (out, middle) = ((hi - lo).length() * 0.06, mesh.middle(axis));
        let ring: Vec<Pos2> = [(lo[u] - out, lo[v] - out), (hi[u] + out, lo[v] - out), (hi[u] + out, hi[v] + out), (lo[u] - out, hi[v] + out)]
            .into_iter()
            .filter_map(|(a, b)| {
                let mut p = DVec3::ZERO;
                (p[axis], p[u], p[v]) = (middle, a, b);
                at(p)
            })
            .collect();
        if ring.len() == 4 {
            painter.add(egui::Shape::convex_polygon(ring, faded(skin.axes()[axis], 0.07), Stroke::new(1.0, faded(skin.axes()[axis], 0.6))));
        }
    }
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
    if let Some((pivot, len, many)) = gizmo_frame(app, cam, rect).filter(|_| crate::viewport::marks_in(app, index)) {
        let active = s.gizmo.as_ref().map(|d| (d.grip, d.axis)).or(s.gizmo_hover);
        let look = |grip: Grip, axis: usize| {
            let lit = active == Some((grip, axis));
            let base = if axis < 3 { skin.axes()[axis] } else { skin.text };
            let color = if lit { skin.lit(base, 0.35) } else { base };
            (s.gizmo.is_none() || lit, Stroke::new(if lit { 3.5 } else { 2.0 }, color))
        };
        let square = |p: Pos2, half: f32, stroke: Stroke| {
            crate::viewport::cube(&painter, skin, p, half, stroke.color);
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
                Grip::Move => crate::measure!("{:+.2} mm", drag.value),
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
    if crate::path_edit::editing(app).is_some() {
        return crate::path_edit::escape(app);
    }
    app.edit.drag = None;
    app.edit.area = None;
    if app.edit.selected.is_empty() {
        return false;
    }
    app.edit.selected.clear();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::tests::app;
    use serde_json::json;

    /// Build the parts and read the one in focus as a mesh, as a frame does.
    fn settle(app: &mut App, ctx: &egui::Context) {
        let options = crate::model::DrawOptions { preview: None, paint: None, selection: Vec::new(), hover: None, lit: Vec::new(), focus: app.focus, show_grid: false, show_edges: false, grid_step: 1.0, plate: [256.0; 2], plates: (1, 0.0), check_clashes: false, held: false, apart: 0.0, beside: Default::default(), colors: crate::mix_grid(&app.skin) };
        app.scene.refresh(&app.doc, &app.fonts, &options);
        sync(app);
        ctx.run_ui(egui::RawInput::default(), |ui| keys(app, ui)).textures_delta.clear();
        app.end_frame(ctx);
    }

    fn lift_a_face(app: &mut App) {
        app.edit.kind = ElementKind::Face;
        app.edit.selected = vec![Element::Face(0)];
        app.edit.typed_move = [0.0, 0.0, 1.0];
        apply(app, Op::Typed);
    }

    #[test]
    fn the_first_edit_says_once_that_the_part_is_free_form() {
        let (mut app, ctx) = app("freeform");
        app.run_command("add_box", json!({"width": 20, "depth": 20, "height": 10})).unwrap();
        let id = app.doc.parts[0].id;
        app.end_frame(&ctx);
        app.enter_edit(id);
        settle(&mut app, &ctx);
        assert!(app.edit.note.is_none(), "looking is not changing");
        lift_a_face(&mut app);
        assert!(matches!(app.doc.part(id).unwrap().shape, Shape::Mesh(_)));
        assert_eq!(app.edit.note.as_ref().map(|n| n.text), Some("edit-free"), "a box loses width, depth and height");
        settle(&mut app, &ctx);
        assert!(app.edit.note.as_ref().is_some_and(|n| n.at.is_some()), "it is shown once the hand is off the mouse");
        // The next change is not a conversion: nothing new is said, and the old word goes.
        lift_a_face(&mut app);
        settle(&mut app, &ctx);
        settle(&mut app, &ctx);
        assert!(app.edit.note.is_none());
        // Undo, from the message or by key, gives the sizes back.
        app.undo();
        app.undo();
        assert!(matches!(app.doc.part(id).unwrap().shape, Shape::Box { .. }));
        settle(&mut app, &ctx);
        lift_a_face(&mut app);
        settle(&mut app, &ctx);
        assert!(app.edit.note.is_some(), "a new conversion is said again");
        app.undo();
        settle(&mut app, &ctx);
        assert!(app.edit.note.is_none(), "undone, there is nothing to say");
        // Other shapes are told about what they lose.
        assert_eq!(loss(&Shape::Sphere { radius: 5.0, segments: 16 }), Some("edit-free-sizes"));
        assert_eq!(loss(&app.doc.part(id).unwrap().shape), Some("edit-free"));
        // Leaving Edit mode takes the word away.
        lift_a_face(&mut app);
        app.toggle_mode();
        settle(&mut app, &ctx);
        assert!(app.edit.note.is_none());
    }

    fn volume(app: &App) -> f64 {
        app.edit.mesh.as_ref().unwrap().2.to_solid().unwrap().volume()
    }

    fn facing(app: &App, n: DVec3) -> Element {
        let mesh = &app.edit.mesh.as_ref().unwrap().2;
        let best = (0..mesh.faces().len() as u32).filter(|f| mesh.faces()[*f as usize].normal.dot(n) > 0.99).max_by(|a, b| mesh.faces()[*a as usize].centroid.dot(n).total_cmp(&mesh.faces()[*b as usize].centroid.dot(n)));
        Element::Face(best.unwrap())
    }

    /// Lines, outlines, bridges, points and smoothing by the buttons of the
    /// panel, with the other half doing the same, and each one step of Undo.
    #[test]
    fn a_part_is_reshaped_with_lines_and_on_both_halves() {
        let (mut app, ctx) = app("editlines");
        app.run_command("add_box", json!({"width": 40, "depth": 20, "height": 20})).unwrap();
        let id = app.doc.parts[0].id;
        app.end_frame(&ctx);
        app.enter_edit(id);
        settle(&mut app, &ctx);
        let steps = app.undo_steps();
        // One line around, which is selected then, and made narrower.
        let upright = {
            let mesh = &app.edit.mesh.as_ref().unwrap().2;
            (0..12).find(|e| mesh.edge_points(*e).is_some_and(|[a, b]| (a.z - b.z).abs() > 1.0)).unwrap()
        };
        app.edit.kind = ElementKind::Edge;
        app.edit.selected = vec![Element::Edge(upright)];
        assert!(why_remove(&app).is_some(), "the part needs this edge");
        apply(&mut app, Op::CutAround);
        assert_eq!(app.edit.selected.len(), 4);
        settle(&mut app, &ctx);
        assert_eq!((app.edit.selected.len(), app.undo_steps()), (4, steps + 1), "the lines stay selected");
        app.edit.typed_scale = [0.5, 0.5, 1.0];
        apply(&mut app, Op::Typed);
        assert!((volume(&app) - 20.0 / 3.0 * (800.0 + 200.0 + 400.0)).abs() < 1e-6);
        settle(&mut app, &ctx);
        app.undo();
        settle(&mut app, &ctx);
        // Delete takes lines away in Edit mode, and never the part.
        app.edit.selected.clear();
        app.delete_selection();
        assert_eq!(app.doc.parts.len(), 1);
        apply(&mut app, Op::SelectAll);
        app.edit.selected.retain(|e| matches!(e, Element::Edge(i) if app.edit.mesh.as_ref().unwrap().2.is_line(*i)));
        assert!(app.edit.selected.len() == 4 && crate::command::why_not(&app, "edit-delete").is_none());
        app.delete_selection();
        assert!(!app.edit.mesh.as_ref().unwrap().2.has_lines());

        // Both ends grow when one is pulled, and again by the handle's way.
        app.edit.kind = ElementKind::Face;
        app.edit.mirror = Some(0);
        app.edit.selected = vec![facing(&app, DVec3::X)];
        (app.edit.distance, app.edit.inset) = (5.0, 0.0);
        apply(&mut app, Op::PushPull(true));
        assert!((volume(&app) - 50.0 * 400.0).abs() < 1e-6);
        app.edit.selected = vec![facing(&app, DVec3::X)];
        (app.edit.typed_move, app.edit.typed_scale) = ([-5.0, 0.0, 0.0], [1.0; 3]);
        apply(&mut app, Op::Typed);
        assert!((volume(&app) - 40.0 * 400.0).abs() < 1e-6);
        // An outline in both ends, bridged: a tunnel from end to end.
        app.edit.selected = vec![facing(&app, DVec3::X)];
        assert!(why_inner(&app).is_some() && why_bridge(&app).is_some());
        app.edit.inset = 5.0;
        apply(&mut app, Op::Inner);
        assert_eq!(app.edit.selected.len(), 1);
        let inner = app.edit.selected[0];
        let other = app.edit.mesh.as_ref().unwrap().2.twin(inner, 0).expect("the other end has one too");
        app.edit.selected = vec![inner, other];
        assert!(why_bridge(&app).is_none());
        apply(&mut app, Op::Bridge);
        assert!((volume(&app) - 40.0 * 300.0).abs() < 1e-6);
        // Halves that differ do not move, and it is said.
        app.edit.mirror = None;
        app.edit.kind = ElementKind::Vertex;
        app.edit.selected = vec![Element::Vertex(0)];
        app.edit.typed_move = [1.0, 0.5, 0.5];
        apply(&mut app, Op::Typed);
        let before = volume(&app);
        app.edit.mirror = Some(0);
        app.edit.selected = (0..app.edit.mesh.as_ref().unwrap().2.vertices().len() as u32).map(Element::Vertex).collect();
        assert!(!halves_match(&mut app));
        apply(&mut app, Op::Typed);
        assert!((volume(&app) - before).abs() < 1e-9);
        app.edit.mirror = None;
        app.edit.selected.clear();
        apply(&mut app, Op::Smooth);
        assert!(volume(&app) < before && app.edit.mesh.as_ref().unwrap().2.triangles().len() > 200);
    }

    #[test]
    fn edit_mode_is_drawn_in_properties_and_only_kinds_in_the_bar() {
        let (mut app, ctx) = app("editpanel");
        app.run_command("add_box", json!({"width": 20, "depth": 20, "height": 10})).unwrap();
        let id = app.doc.parts[0].id;
        app.enter_edit(id);
        settle(&mut app, &ctx);
        for language in ["en", "ru"] {
            app.set_language(language);
            for kind in [ElementKind::Vertex, ElementKind::Edge, ElementKind::Face] {
                apply(&mut app, Op::Kind(kind));
                for width in [150.0, 340.0] {
                    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 1200.0))), ..Default::default() };
                    ctx.run_ui(input, |ui| {
                        ui.horizontal(|ui| options(&mut app, ui));
                        panel(&mut app, ui);
                    })
                    .textures_delta
                    .clear();
                }
            }
        }
        assert_eq!(app.mode, crate::app::Mode::Edit);
    }
}

/// The move of points, edges or faces is over.
fn end_drag(app: &mut App) {
    if let Some(drag) = app.edit.drag.take() {
        // Faces that merged or split may have new numbers.
        if drag.copy.is_none() && app.edit.mesh.as_ref().is_some_and(|m| m.2.renumbered()) {
            app.edit.selected.clear();
        }
    }
}

/// The button was let go where no view saw it: nothing is held any more.
pub fn let_go(app: &mut App) {
    crate::path_edit::let_go(app);
    end_drag(app);
    app.edit.area = None;
}
