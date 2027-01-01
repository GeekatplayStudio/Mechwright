//! The cubes of the handles on whole parts: a cube on a side pulls that side
//! and the opposite one stays; the cube in the middle makes all of it larger
//! or smaller, and what it stands on stays.

use eframe::egui::{Pos2, Rect};
use gp_kernel::fasteners::FastenerKind;
use gp_kernel::form::{Form, can_be_formed, can_be_scaled};
use gp_kernel::gears::GearSpec;
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::scene::{Document, Id};
use gp_kernel::shaft_bore::Web;
use gp_kernel::shape::{Shape, Transform};

use crate::app::App;
use crate::camera::Camera;
use crate::i18n::trf;
use crate::pieces::Held;
use crate::viewport::AXES;

/// The cube in the middle, where the sides are 0, 1, 2 for X, Y, Z.
pub const MIDDLE: usize = 3;
/// Sides from here on are the far ones: -X, -Y, -Z.
const FAR: usize = 4;
/// Where the cubes sit along their axis, beyond the arrow and beyond the
/// ring on the other side.
const NEAR_AT: f64 = 1.22;
const FAR_AT: f64 = 0.98;

/// What a drag on a cube began with.
pub struct Stretch {
    /// What stays where it is.
    anchor: DVec3,
    /// The direction that is pulled; none for the middle.
    way: Option<DVec3>,
    /// Size of all that is selected along it, mm.
    size: f64,
    from: Pos2,
    parts: Vec<(Id, Shape, Form)>,
    /// The piece that is pulled, with the shape it had, in place of parts.
    piece: Option<(Held, Shape, usize)>,
    /// The amount, as it is said beside the handles.
    pub says: String,
}

/// The axes the cubes stand on: those of the part when there is one, so
/// that a turned box still grows along its own sides.
fn ways(app: &App) -> [DVec3; 3] {
    if let Some(held) = crate::pieces::held(app) {
        let pose = held.base * held.original.matrix();
        return AXES.map(|a| pose.transform_vector3(a).normalize_or(a));
    }
    match app.selection[..] {
        [id] => app.doc.part(id).map_or(AXES, |p| {
            let pose = app.doc.pose(p);
            AXES.map(|a| pose.transform_vector3(a).normalize_or(a))
        }),
        _ => AXES,
    }
}

/// Every cube and where it is in the world.
pub fn cubes(app: &App, pivot: DVec3, len: f64) -> Vec<(usize, DVec3)> {
    let ways = ways(app);
    let mut out = vec![(MIDDLE, pivot)];
    for (i, way) in ways.into_iter().enumerate() {
        out.push((i, pivot + way * len * NEAR_AT));
        out.push((FAR + i, pivot - way * len * FAR_AT));
    }
    out
}

/// Whether a cube can be aimed at: one that points at the eye would hide
/// the middle.
pub fn seen(cam: &Camera, rect: Rect, pivot: DVec3, cube: usize, at: DVec3) -> Option<Pos2> {
    let (a, b) = (cam.project(rect, pivot)?, cam.project(rect, at)?);
    (cube == MIDDLE || a.distance(b) > 24.0).then_some(b)
}

/// A piece of a combined part, so many times as large at this cube. What is
/// round stays round: its whole width is pulled.
fn resized(shape: &Shape, cube: usize, by: f64) -> Option<Shape> {
    let one = |i: usize| std::array::from_fn(|k| if k == i { by } else { 1.0 });
    match cube % FAR {
        MIDDLE => shape.resized([by; 3]),
        2 => shape.resized(one(2)),
        i => shape.resized(one(i)).or_else(|| shape.resized([by, by, 1.0])),
    }
}

/// Whether everything selected can be scaled by a cube. A gear is made
/// larger by its teeth, or wider along its shaft; a screw goes from one size
/// that is sold to the next.
pub fn possible(app: &App, cube: usize) -> bool {
    if let Some(held) = crate::pieces::held(app) {
        return held.child(app).is_some_and(|c| resized(&c.shape, cube, 1.5).is_some());
    }
    let alone = app.selection.len() == 1;
    app.selection.iter().filter_map(|id| app.doc.part(*id)).all(|p| match &p.shape {
        shape if can_be_formed(shape) => true,
        Shape::Gear(spec) => cube == MIDDLE || alone && cube % FAR == 2 && spec.widened(1.0).is_some(),
        shape => cube == MIDDLE && alone && can_be_scaled(shape),
    })
}

/// Whether a gear that was made smaller still holds its shaft hole, hub and
/// spokes.
pub fn small_enough(spec: &GearSpec) -> bool {
    let plain = spec.hub.is_none() && spec.web == Web::Solid && spec.shaft.is_plain();
    // The play stays as the teeth shrink: it must not outgrow them.
    spec.backlash <= spec.module && spec.check_hole().is_ok() && spec.crown_limit().is_none() && (plain || spec.build().is_ok())
}

/// What is said of the new size besides the amount.
fn size_of(shape: &Shape, middle: bool) -> Option<String> {
    match shape {
        Shape::Gear(spec) if middle => Some(trf("stretch-module", &[&(((spec.module * 1000.0).round()) / 1000.0)])),
        Shape::Fastener(spec) => Some(match spec.kind {
            FastenerKind::Bolt { length, .. } => format!("{} × {length}", spec.size.name()),
            _ => spec.size.name().to_owned(),
        }),
        _ => None,
    }
}

/// Where a piece reaches along a direction.
fn piece_reach(app: &App, held: &Held, way: DVec3) -> Option<(f64, f64)> {
    let child = held.child(app)?;
    let mut doc = Document::default();
    let id = doc.add(child.shape.clone(), child.fill, Transform::default());
    let mesh = doc.part(id)?.solid(&app.fonts).ok()?.mesh();
    let pose = held.base * held.original.matrix();
    let all = mesh.positions.iter().map(|p| pose.transform_point3(DVec3::from_array(*p)).dot(way));
    let (lo, hi) = all.fold((f64::MAX, f64::MIN), |(lo, hi), at| (lo.min(at), hi.max(at)));
    (hi - lo > 1e-6).then_some((lo, hi))
}

/// Where all of it reaches along a direction.
fn reach(app: &App, way: DVec3) -> Option<(f64, f64)> {
    // A copy that was made this moment is where its original is.
    let ids = app.drag_copy.as_ref().unwrap_or(&app.selection);
    let mut found: Option<(f64, f64)> = None;
    for id in ids {
        let (part, built) = (app.doc.part(*id)?, app.scene.built(*id)?);
        let pose = app.doc.pose(part);
        for p in &built.mesh.positions {
            let at = pose.transform_point3(DVec3::from_array(*p)).dot(way);
            found = Some(found.map_or((at, at), |(lo, hi)| (lo.min(at), hi.max(at))));
        }
    }
    found.filter(|(lo, hi)| hi - lo > 1e-6)
}

pub fn start(app: &App, cube: usize, pivot: DVec3, from: Pos2) -> Option<Stretch> {
    if let Some(held) = crate::pieces::held(app) {
        // A hole made larger from its middle stays where it is.
        let (way, anchor, size) = match way(app, cube) {
            None => (None, pivot, 1.0),
            Some(axis) => {
                let way = if cube >= FAR { -axis } else { axis };
                let (lo, hi) = piece_reach(app, &held, way)?;
                (Some(way), pivot + way * (lo - pivot.dot(way)), hi - lo)
            }
        };
        let shape = held.child(app)?.shape.clone();
        return Some(Stretch { anchor, way, size, from, parts: Vec::new(), piece: Some((held, shape, cube)), says: String::new() });
    }
    let parts = app.selection.iter().filter_map(|id| app.doc.part(*id)).map(|p| (p.id, p.shape.clone(), p.form)).collect();
    // A gear stays on its shaft and a screw in its hole.
    let own = match app.selection[..] {
        [id] => app.doc.part(id).filter(|p| !can_be_formed(&p.shape)).map(|p| (matches!(p.shape, Shape::Fastener(_)), app.doc.pose(p).transform_point3(DVec3::ZERO))),
        _ => None,
    };
    let (way, anchor, size) = if cube == MIDDLE {
        let bottom = reach(app, DVec3::Z)?.0;
        match own {
            // Its own middle at its foot, wherever its shaft points.
            Some((_, at)) => (None, at, 1.0),
            None => (None, DVec3::new(pivot.x, pivot.y, bottom), 1.0),
        }
    } else {
        let axis = ways(app)[cube % FAR];
        let way = if cube >= FAR { -axis } else { axis };
        let (lo, hi) = reach(app, way)?;
        (Some(way), pivot + way * (lo - pivot.dot(way)), hi - lo)
    };
    Some(Stretch { anchor, way, size, from, parts, piece: None, says: String::new() })
}

/// The direction a cube is dragged along.
pub fn way(app: &App, cube: usize) -> Option<DVec3> {
    (cube != MIDDLE).then(|| ways(app)[cube % FAR])
}

impl Stretch {
    /// Pull by `mm` along the axis, or to a place of the pointer for the
    /// middle. `step` is what sizes snap to. Gives how far it went.
    pub fn drag(&mut self, app: &mut App, mm: f64, at: Pos2, step: Option<f64>, rest: &[(Id, Transform, DMat4)]) -> f64 {
        let factor = match self.way {
            Some(_) => {
                let mut size = self.size + mm;
                if let Some(step) = step.filter(|s| *s > 0.0) {
                    size = (size / step).round() * step;
                }
                // A side never passes the opposite one.
                size = size.clamp(self.size / 100.0, self.size * 100.0).max(0.1);
                self.says = crate::measure!("{:.2} mm", size).replace(".00 mm", " mm");
                size / self.size
            }
            None => {
                let mut factor = f64::from(((at.x - self.from.x) - (at.y - self.from.y)) / 120.0).exp();
                if step.is_some() {
                    factor = (factor / 0.05).round() * 0.05;
                }
                let mut factor = factor.clamp(0.05, 50.0);
                // A gear gets no smaller than its shaft hole allows.
                let shapes = || self.parts.iter().map(|p| &p.1).chain(self.piece.iter().map(|p| &p.1));
                let fits = |factor: f64| shapes().all(|shape| match shape {
                    Shape::Gear(spec) => factor >= 1.0 || small_enough(&spec.scaled(factor)),
                    _ => true,
                });
                while !fits(factor) {
                    factor = (((factor + 0.05) / 0.05).round() * 0.05).min(1.0);
                }
                self.says = format!("× {factor:.2}");
                factor
            }
        };
        let world = |p: DVec3| {
            let off = p - self.anchor;
            self.anchor + match self.way {
                Some(way) => off + way * off.dot(way) * (factor - 1.0),
                None => off * factor,
            }
        };
        if let Some((held, shape, cube)) = &self.piece {
            let Some(to) = resized(shape, *cube, factor) else { return 0.0 };
            if let Some(say) = size_of(&to, self.way.is_none()) {
                self.says = format!("{} · {say}", self.says);
            }
            let at = held.base.transform_point3(held.original.pos.into());
            held.resize(app, to, world(at));
            return factor - 1.0;
        }
        for (id, shape, form) in &self.parts {
            let Some((_, original, above)) = rest.iter().find(|r| r.0 == *id) else { continue };
            let Some(part) = app.doc.part_mut(*id) else { continue };
            // Among several parts one can stand at an angle: it grows along
            // its own side that is nearest to the direction.
            let by = match self.way {
                Some(way) => {
                    let own = (*above * original.matrix()).inverse().transform_vector3(way).abs();
                    let i = if own.x >= own.y && own.x >= own.z { 0 } else if own.y >= own.z { 1 } else { 2 };
                    let mut by = [1.0; 3];
                    by[i] = factor;
                    by
                }
                None => [factor; 3],
            };
            part.shape = shape.clone();
            let left = part.shape.stretch(by);
            if let ([_], Some(say)) = (&self.parts[..], size_of(&part.shape, self.way.is_none())) {
                self.says = format!("{} · {say}", self.says);
            }
            part.form = Form { scale: std::array::from_fn(|i| form.scale[i] * left[i]), ..*form };
            let moved = world(above.transform_point3(DVec3::from_array(original.pos)));
            part.transform = Transform { pos: above.inverse().transform_point3(moved).to_array(), rot_deg: original.rot_deg };
        }
        factor - 1.0
    }
}
