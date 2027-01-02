//! The Strength card: does this part hold? Faces that are held and faces
//! that are pushed are clicked in the views; the stress and the bending are
//! worked out on a thread of their own and shown as colours on the part.
//! The quick estimate by hand formulas has its place here too.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::fea::{self, Advice, Doubt, IDLE, Load, Setup, Watch};
use gp_kernel::glam::DVec3;
use gp_kernel::materials::{self, DEFAULT_SAFETY_FACTOR as TARGET, Lasting, Material, PrintSettings, Warmth};
use gp_kernel::mesh::TriMesh;
use gp_kernel::scene::Id;
use gp_kernel::shape::build;

use crate::app::{App, ToastKind};
use crate::forms::{Body, Fonts, pick_button, row};
use crate::forms_answers::short;
use crate::i18n::{tr, trf};
use crate::model::Paint;

pub const HELD: &str = "held";
pub const PUSHED: &str = "pushed";

/// A face by a point on it and the way it looks, in the part's own axes,
/// and the box around the part when it was chosen. The triangles are found
/// anew when the part changes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Face {
    at: DVec3,
    normal: DVec3,
    size: (DVec3, DVec3),
}

impl Face {
    fn new(mesh: &TriMesh, at: DVec3, normal: DVec3) -> Face {
        Face { at, normal, size: around(mesh) }
    }

    /// The face on the part as it is now. One that looks another way is
    /// never taken for it: better none than a wrong one.
    fn find(&self, mesh: &TriMesh) -> Option<Spot> {
        let (low, high) = around(mesh);
        let (was, old) = (self.size.0, self.size.1 - self.size.0);
        // A part that has grown carries its faces along.
        let share = (self.at - was) / old.max(DVec3::splat(1e-9));
        let moved = low + share * (high - low);
        let same = |i: &usize| mesh.face_normal(mesh.tris[*i]).dot(self.normal) > 0.9;
        let nearest = |p: DVec3| (0..mesh.tris.len()).filter(same).map(|i| (fea::distance(p, mesh.tris[i].map(|v| mesh.p(v))), i)).min_by(|a, b| a.0.total_cmp(&b.0));
        let still = nearest(self.at).filter(|n| n.0 < 0.01);
        let (at, (_, first)) = match still {
            Some(n) if self.size == (low, high) => (self.at, n),
            _ => (moved, nearest(moved).filter(|n| n.0 < 0.2 * (high - low).length())?),
        };
        let t = mesh.tris[first].map(|v| mesh.p(v));
        let normal = mesh.face_normal(mesh.tris[first]);
        let flat = at - normal * (at - t[0]).dot(normal);
        let at = if fea::distance(flat, t) < 1e-6 { flat } else { (t[0] + t[1] + t[2]) / 3.0 };
        Some(Spot { at, normal, tris: fea::face_of(mesh, first) })
    }
}

/// Where a chosen face is on the part as it is now.
struct Spot {
    at: DVec3,
    normal: DVec3,
    tris: Vec<usize>,
}

/// The chosen faces on one shape of the part. Finding them looks at every
/// triangle, so it is done once and kept.
struct Found {
    shape: u64,
    held: Vec<Face>,
    pushed: Vec<Face>,
    /// `None` for a face that the part no longer has.
    on: [Vec<Option<Spot>>; 2],
    /// The way into the pushed faces, unless they look every way.
    into: Option<DVec3>,
}

impl Found {
    fn patch(&self, which: usize, mesh: &TriMesh) -> fea::Patch {
        let mut all: Vec<usize> = self.on[which].iter().flatten().flat_map(|s| s.tris.iter().copied()).collect();
        all.sort_unstable();
        all.dedup();
        all.into_iter().map(|i| mesh.tris[i].map(|v| mesh.p(v))).collect()
    }
}

fn around(mesh: &TriMesh) -> (DVec3, DVec3) {
    mesh.positions.iter().map(|p| DVec3::from_array(*p)).fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)))
}

/// The chosen faces on the part as it is now.
fn found(app: &App) -> Option<Arc<Found>> {
    let s = &app.stress;
    let built = app.scene.built(s.part?)?;
    let mut kept = s.found.borrow_mut();
    if let Some(f) = kept.as_ref().filter(|f| f.shape == built.key() && f.held == s.held && f.pushed == s.pushed) {
        return Some(f.clone());
    }
    let look = |list: &[Face]| list.iter().map(|f| f.find(&built.mesh)).collect::<Vec<_>>();
    let mut f = Found { shape: built.key(), held: s.held.clone(), pushed: s.pushed.clone(), on: [look(&s.held), look(&s.pushed)], into: None };
    f.into = fea::into(&f.patch(1, &built.mesh));
    let f = Arc::new(f);
    *kept = Some(f.clone());
    Some(f)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Push {
    Force,
    Pressure,
    Weight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Show {
    Stress,
    Bend,
    Idle,
}

/// Bricks to aim for, and what that is called.
const DETAIL: [(usize, &str); 3] = [(fea::USUAL_CELLS / 8, "stress-coarse"), (fea::USUAL_CELLS, "stress-usual"), (fea::MOST_CELLS, "stress-fine")];

const WAYS: [(DVec3, &str); 6] = [(DVec3::Z, "way-up"), (DVec3::NEG_Z, "way-down"), (DVec3::X, "way-right"), (DVec3::NEG_X, "way-left"), (DVec3::Y, "way-back"), (DVec3::NEG_Y, "way-front")];

const LASTING: [(Lasting, &str); 3] = [(Lasting::Short, "stress-short"), (Lasting::Long, "stress-long"), (Lasting::Often, "stress-often")];

/// A usual room, degrees Celsius.
const ROOM: f64 = 20.0;

/// So many other materials are listed.
const LISTED: usize = 8;

/// Everything a result depends on.
#[derive(Clone, PartialEq)]
struct Asked {
    part: Id,
    shape: u64,
    held: Vec<Face>,
    pushed: Vec<Face>,
    load: Push,
    /// Newtons and the way of the force, MPa, or the way down.
    force: DVec3,
    mpa: f64,
    material: &'static str,
    settings: PrintSettings,
    lasting: Lasting,
    cells: usize,
}

/// A corner of the coloured surface: where, how much of the limit is used,
/// and how it moves.
type Corner = (DVec3, f64, DVec3);

#[derive(Clone)]
struct Answer {
    out: Numbers,
    /// The same part in other materials, the best first.
    others: Vec<fea::Other>,
    surface: Vec<[Corner; 3]>,
}

#[derive(Clone)]
struct Numbers {
    safety: f64,
    stress: f64,
    between: f64,
    layers: bool,
    at: DVec3,
    moved: f64,
    moved_at: DVec3,
    edges: bool,
    thin: bool,
    rough: bool,
    far: bool,
    cells: usize,
    cell: f64,
    doubt: Option<Doubt>,
    opened: Option<f64>,
    loose: usize,
    advice: Vec<Advice>,
}

struct Job {
    asked: Asked,
    answer: Receiver<Result<Answer, String>>,
    stop: Arc<AtomicBool>,
    /// From 0 to 1, as the bits of an f64.
    done: Arc<AtomicU64>,
    since: Instant,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub struct State {
    /// By hand formulas instead of faces.
    quick: bool,
    part: Option<Id>,
    held: Vec<Face>,
    pushed: Vec<Face>,
    load: Push,
    newton: f64,
    mpa: f64,
    /// Which way a force acts, in the scene; none is straight into the face.
    way: Option<DVec3>,
    /// None is the part's own, or else the one in the Print panel.
    material: Option<&'static str>,
    pub settings: PrintSettings,
    /// How long the load acts.
    lasting: Lasting,
    /// How warm the part gets, degrees Celsius.
    warm: f64,
    detail: usize,
    more: bool,
    show: Show,
    job: Option<Job>,
    result: Option<(Asked, Result<Answer, String>)>,
    /// What the views show, and what it was made from.
    paint: Option<Paint>,
    painted: u64,
    number: u64,
    /// The answer has just come: bring it into sight.
    arrived: bool,
    found: RefCell<Option<Arc<Found>>>,
}

impl State {
    /// What was asked and answered, for a lesson that goes back a step.
    pub fn kept(&self) -> State {
        let (held, pushed, result) = (self.held.clone(), self.pushed.clone(), self.result.clone());
        State { quick: self.quick, part: self.part, held, pushed, load: self.load, newton: self.newton, mpa: self.mpa, way: self.way, material: self.material, settings: self.settings, lasting: self.lasting, warm: self.warm, detail: self.detail, more: self.more, show: self.show, result, number: self.number, ..State::default() }
    }

    /// How many faces are held and how many are pushed.
    pub fn faces(&self) -> (usize, usize) {
        (self.held.len(), self.pushed.len())
    }

    /// The answer is still being worked out.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn force(&self) -> f64 {
        self.newton
    }

    pub fn shows_bending(&self) -> bool {
        self.show == Show::Bend
    }
}

/// How many times the load the part takes, when that has been worked out
/// for what is asked now.
pub fn safety(app: &App) -> Option<f64> {
    fresh(app).map(|a| a.out.safety)
}

impl Default for State {
    fn default() -> Self {
        State {
            quick: false,
            part: None,
            held: Vec::new(),
            pushed: Vec::new(),
            load: Push::Force,
            newton: 50.0,
            mpa: 0.1,
            way: None,
            material: None,
            settings: PrintSettings::default(),
            lasting: Lasting::Short,
            warm: ROOM,
            detail: 1,
            more: false,
            show: Show::Stress,
            job: None,
            result: None,
            paint: None,
            painted: 0,
            number: 0,
            arrived: false,
            found: RefCell::new(None),
        }
    }
}

/// Whether the card is the one that is open.
pub fn is_open(app: &App) -> bool {
    app.form.as_ref().is_some_and(|f| matches!(f.body, Body::Strength))
}

/// The part to begin with: the one selected, or the only one there is.
pub fn begin(app: &mut App) {
    let printed: Vec<Id> = app.doc.parts.iter().filter(|p| crate::print::is_printed(p)).map(|p| p.id).collect();
    let chosen = app.selection.iter().copied().find(|id| printed.contains(id));
    let part = chosen.or(app.stress.part.filter(|id| printed.contains(id))).or(if let [one] = printed[..] { Some(one) } else { None });
    take_part(app, part);
    // Handles and sizes would lie over the colours.
    if part.is_some() {
        app.selection.clear();
    }
}

fn take_part(app: &mut App, part: Option<Id>) {
    let s = &mut app.stress;
    if s.part != part {
        // How it is printed is kept; the faces were those of another part.
        *s = State { part, settings: s.settings, material: s.material, detail: s.detail, quick: s.quick, number: s.number, ..State::default() };
    }
}

/// Forget the part, as when another project comes on screen.
pub fn forget(app: &mut App) {
    take_part(app, None);
}

/// The material that counts: chosen here, the part's own, or the one that
/// is in the printer.
pub fn material(app: &App) -> &'static Material {
    let own = app.stress.part.and_then(|id| app.doc.part(id)).and_then(|p| p.material.as_deref());
    app.stress.material.or(own).and_then(materials::find).or_else(|| materials::find(&app.settings.print.material)).unwrap_or(&materials::library()[0])
}

/// What is asked now, or what is still missing: the field and what to do.
fn asked(app: &App) -> Result<Asked, (&'static str, String)> {
    let s = &app.stress;
    let part = s.part.and_then(|id| app.doc.part(id)).ok_or_else(|| ("part", tr("stress-choose-part")))?;
    let built = app.scene.built(part.id).ok_or_else(|| ("part", tr("strength-not-built")))?;
    if let Err(e) = built.solid() {
        return Err(("part", e.clone()));
    }
    if s.held.is_empty() {
        return Err((HELD, tr("stress-need-held")));
    }
    let back = app.doc.pose(part).inverse();
    let pushed = if s.load == Push::Weight { Vec::new() } else { s.pushed.clone() };
    if pushed.is_empty() && s.load != Push::Weight {
        return Err((PUSHED, tr("stress-need-pushed")));
    }
    let found = found(app).ok_or_else(|| ("part", tr("strength-not-built")))?;
    for (i, which) in [HELD, PUSHED].into_iter().enumerate().take(if pushed.is_empty() { 1 } else { 2 }) {
        if let Some(gone) = found.on[i].iter().position(Option::is_none) {
            return Err((which, trf("stress-face-gone", &[&(gone + 1)])));
        }
    }
    if !pushed.is_empty() && found.on[1].iter().flatten().any(|p| found.on[0].iter().flatten().any(|h| p.tris.contains(&h.tris[0]))) {
        return Err((PUSHED, tr("stress-face-both")));
    }
    let force = match (s.load, s.way) {
        (Push::Force, Some(way)) => back.transform_vector3(way) * s.newton,
        (Push::Force, None) => found.into.ok_or_else(|| ("way", tr("stress-need-way")))? * s.newton,
        (Push::Weight, _) => back.transform_vector3(DVec3::NEG_Z),
        (Push::Pressure, _) => DVec3::ZERO,
    };
    if s.settings.walls_mm <= 0.0 {
        return Err(("walls", tr("stress-need-walls")));
    }
    let material = material(app).id.as_str();
    let mpa = if s.load == Push::Pressure { s.mpa } else { 0.0 };
    Ok(Asked { part: part.id, shape: built.key(), held: s.held.clone(), pushed, load: s.load, force, mpa, material, settings: s.settings, lasting: s.lasting, cells: DETAIL[s.detail].0 })
}

/// A refusal of the kernel in the user's words.
fn explain(error: &str) -> String {
    const SAID: [(&str, &str); 5] = [("held as well", "stress-face-both"), ("did not settle", "stress-err-settle"), ("too small", "stress-err-small"), ("hang together", "stress-err-apart"), ("too thin", "stress-err-thin")];
    SAID.iter().find(|s| error.contains(s.0)).map_or_else(|| trf("form-refused", &[&error]), |s| tr(s.1))
}

/// Start the calculation. The button and the Enter key both come here.
pub fn start(app: &mut App) {
    if app.stress.quick || app.stress.job.is_some() {
        return;
    }
    let Ok(asked) = asked(app) else { return };
    let (Some(part), Some(built)) = (app.doc.part(asked.part), app.scene.built(asked.part)) else { return };
    let Some(found) = found(app) else { return };
    let load = match asked.load {
        Push::Force => Load::Force { on: found.patch(1, &built.mesh), newton: asked.force },
        Push::Pressure => Load::Pressure { on: found.patch(1, &built.mesh), mpa: asked.mpa },
        Push::Weight => Load::Weight { down: asked.force },
    };
    let (held, mesh) = (found.patch(0, &built.mesh), built.mesh.clone());
    let (shape, fill, wake, want) = (part.body().0, part.body().1, app.wake.clone(), asked.clone());
    let (stop, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
    let (tell, answer) = channel();
    let (halt, how_far) = (stop.clone(), done.clone());
    std::thread::spawn(move || {
        let ring = wake.clone();
        let work = move || -> Result<Answer, String> {
            let solid = build(&shape, &fill, &Fonts).map_err(|e| e.to_string())?;
            let own = materials::require(want.material).map_err(|e| e.to_string())?;
            let material = &own.under(want.lasting);
            let progress = |p: f64| {
                how_far.store(p.to_bits(), Ordering::Relaxed);
                wake.request_repaint();
            };
            let setup = Setup { solid: &solid, material, settings: want.settings, held, loads: vec![load], cells: want.cells };
            let out = fea::study_surely(&setup, TARGET, &Watch { stop: &halt, progress: &progress }).map_err(|e| e.to_string())?;
            let surface = out.surface(&mesh).into_iter().map(|t| t.map(|(p, used, _, moved)| (p, used, moved))).collect();
            let w = &out.weakest;
            let numbers = Numbers {
                safety: w.safety, stress: w.stress, between: w.between_layers, layers: w.layers, at: w.at,
                moved: out.most_moved, moved_at: out.most_moved_at,
                edges: out.at_edges.is_some(), thin: out.across_wall < 2.0, rough: out.grid_error > 0.1, far: out.bends_far(&mesh),
                cells: out.cells, cell: out.cell.max_element(), doubt: out.doubt(TARGET), opened: out.opened, loose: out.loose, advice: out.advice(&want.settings, TARGET),
            };
            let others = out.others(own, want.load == Push::Weight, want.lasting, TARGET).into_iter().filter(|o| o.material.id != own.id).collect();
            Ok(Answer { out: numbers, others, surface })
        };
        // A calculation that fails must not leave the card waiting.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|_| Err(String::new()));
        let _ = tell.send(result);
        ring.request_repaint();
    });
    app.stress.job = Some(Job { asked, answer, stop, done, since: Instant::now() });
}

/// Take a result that is there, and keep the colours up to date. Called
/// once a frame while the card is open.
pub fn tick(app: &mut App) {
    if app.stress.part.is_some_and(|id| app.doc.part(id).is_none()) {
        take_part(app, None);
    }
    let got = app.stress.job.as_ref().and_then(|job| match job.answer.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Disconnected) => Some(Err(String::new())),
        Err(TryRecvError::Empty) => None,
    });
    if let Some((result, job)) = got.and_then(|r| Some((r, app.stress.job.take()?))) {
        let words = result.as_ref().map_or_else(|e| explain(e), |a| verdict(&a.out).1);
        app.stress.result = Some((job.asked.clone(), result));
        app.stress.number += 1;
        app.stress.arrived = true;
        crate::access::say(app, words);
    }
    paint(app);
}

/// The result, when it is about what is asked now.
fn fresh(app: &App) -> Option<&Answer> {
    let (about, result) = app.stress.result.as_ref()?;
    let answer = result.as_ref().ok()?;
    asked(app).is_ok_and(|now| now == *about).then_some(answer)
}

/// The use that has the last colour of the scale.
fn top(n: &Numbers) -> f64 {
    if n.safety.is_finite() && n.safety > 0.0 { 1.0 / n.safety } else { 1.0 }
}

/// How many times larger the bending is drawn, so that it can be seen.
fn enlarged(app: &App, a: &Answer) -> f64 {
    let size = app.stress.part.and_then(|id| app.scene.bounds(&app.doc, Some(&[id]))).map_or(1.0, |(lo, hi)| (hi - lo).length());
    let times = size * 0.08 / a.out.moved.max(1e-9);
    if times < 1.0 {
        return 1.0;
    }
    // A round number: 1, 2 or 5 and noughts.
    let tens = 10f64.powf(times.log10().floor());
    [5.0, 2.0, 1.0].into_iter().map(|m| m * tens).find(|m| *m <= times).unwrap_or(1.0)
}

fn paint(app: &mut App) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let Some(id) = app.stress.part.filter(|_| !app.stress.quick) else {
        app.stress.paint = None;
        app.stress.painted = 0;
        return;
    };
    let Some(built) = app.scene.built(id) else { return };
    let s = &app.stress;
    let answer = fresh(app);
    let mut h = DefaultHasher::new();
    (id, built.key(), s.number, s.show as u8, answer.is_some()).hash(&mut h);
    [held_color(&app.skin), app.skin.warning, app.skin.panel].hash(&mut h);
    for f in s.held.iter().chain(&s.pushed) {
        f.at.to_array().map(f64::to_bits).hash(&mut h);
    }
    (s.held.len(), s.load as u8).hash(&mut h);
    let key = h.finish();
    if key == s.painted {
        return;
    }
    let mut faces = HashMap::new();
    let pushed = if s.load == Push::Weight { &[][..] } else { &s.pushed[..] };
    let found = found(app);
    for (i, color) in [(0, held_color(&app.skin)), (1, app.skin.warning)] {
        if let Some(found) = found.as_ref().filter(|_| i == 0 || !pushed.is_empty()) {
            faces.extend(found.on[i].iter().flatten().flat_map(|s| s.tris.iter().map(|t| (*t, color))));
        }
    }
    let all = answer.map(|a| {
        let (most, times) = (top(&a.out), enlarged(app, a));
        let corner = |c: &Corner| match s.show {
            Show::Stress => (c.0, crate::skin::heat(c.1 / most)),
            Show::Bend => (c.0 + c.2 * times, crate::skin::heat(c.2.length() / a.out.moved.max(1e-12))),
            Show::Idle => (c.0, if c.1 < IDLE * most { crate::skin::heat(0.0) } else { app.skin.track_solid() }),
        };
        Arc::new(a.surface.iter().map(|t| [corner(&t[0]), corner(&t[1]), corner(&t[2])]).collect::<Vec<_>>())
    });
    app.stress.paint = Some(Paint { number: key, part: id, all, faces: Arc::new(faces) });
    app.stress.painted = key;
}

/// The colours for the views.
pub fn shown(app: &App) -> Option<Paint> {
    app.stress.paint.clone().filter(|_| is_open(app))
}

/// A click in a view while faces are chosen. The same face again lets it go.
pub fn picked(app: &mut App, at: DVec3, part: Option<Id>, normal: Option<DVec3>) {
    let Some(which) = app.form.as_ref().and_then(|f| f.pick) else { return };
    let (Some(id), Some(normal)) = (part, normal) else { return };
    if app.doc.part(id).is_none_or(|p| !crate::print::is_printed(p)) {
        app.toast(tr("stress-not-printed"), ToastKind::Info);
        return;
    }
    if app.stress.part != Some(id) {
        if !app.stress.held.is_empty() || !app.stress.pushed.is_empty() {
            app.toast(tr("stress-other-part"), ToastKind::Info);
            return;
        }
        take_part(app, Some(id));
    }
    let Some(part) = app.doc.part(id) else { return };
    let back = app.doc.pose(part).inverse();
    let Some(built) = app.scene.built(id) else { return };
    let face = Face::new(&built.mesh, back.transform_point3(at), back.transform_vector3(normal));
    toggle(app, id, which, face);
}

fn toggle(app: &mut App, id: Id, which: &str, face: Face) {
    let Some(built) = app.scene.built(id) else { return };
    let mesh = &built.mesh;
    let tris = fea::face_at(mesh, face.at, Some(face.normal));
    let known = found(app);
    let find = |i: usize| known.as_ref().and_then(|k| k.on[i].iter().position(|s| s.as_ref().is_some_and(|s| tris.contains(&s.tris[0]))));
    let (held, pushed) = (find(0), find(1));
    let s = &mut app.stress;
    let (own, other, there) = if which == HELD { (&mut s.held, &mut s.pushed, (held, pushed)) } else { (&mut s.pushed, &mut s.held, (pushed, held)) };
    if let Some(i) = there.0 {
        own.remove(i);
        return;
    }
    // One face cannot be both: the last click counts.
    if let Some(i) = there.1 {
        other.remove(i);
    }
    own.push(face);
}

/// The outermost face on one side of the part, for choosing without a click.
fn side(app: &App, id: Id, way: DVec3) -> Option<Face> {
    let (part, built) = (app.doc.part(id)?, app.scene.built(id)?);
    let way = app.doc.pose(part).inverse().transform_vector3(way);
    let m = &built.mesh;
    let middle = |t: &[u32; 3]| t.iter().map(|i| m.p(*i)).sum::<DVec3>() / 3.0;
    let t = m.tris.iter().filter(|t| m.face_normal(**t).dot(way) > 0.9).max_by(|a, b| middle(a).dot(way).total_cmp(&middle(b).dot(way)))?;
    Some(Face::new(m, middle(t), m.face_normal(*t)))
}

/// Set a value by name, for scripted checks of the window.
pub fn set(app: &mut App, name: &str, value: &str) {
    let number = value.parse::<f64>();
    let s = &mut app.stress;
    match (name, number) {
        ("force", Ok(n)) => s.newton = n,
        ("lasting", _) => s.lasting = LASTING.iter().find(|l| l.1 == value).map_or(Lasting::Short, |l| l.0),
        ("warm", Ok(n)) => s.warm = n,
        ("show", _) => s.show = match value { "bend" => Show::Bend, "idle" => Show::Idle, _ => Show::Stress },
        ("quick", _) => s.quick = value == "on",
        ("load", _) => s.load = match value { "weight" => Push::Weight, "pressure" => Push::Pressure, _ => Push::Force },
        ("way", _) => s.way = WAYS.iter().find(|w| w.1 == value).map(|w| w.0),
        (HELD | PUSHED, _) => {
            let way = WAYS.iter().find(|w| w.1 == value).map(|w| w.0);
            if let Some((id, face)) = s.part.zip(way).and_then(|(id, way)| Some((id, side(app, id, way)?))) {
                toggle(app, id, name, face);
            }
        }
        _ => {}
    }
}

/// The verdict and how it looks.
fn verdict(n: &Numbers) -> (crate::forms_answers::Tone, String) {
    use crate::forms_answers::Tone;
    if n.safety < 1.0 {
        (Tone::Warn, trf("stress-breaks", &[&short(n.safety * 100.0)]))
    } else if n.safety < TARGET {
        (Tone::Warn, trf("stress-little", &[&format!("{:.1}", n.safety)]))
    } else if n.doubt.is_some() {
        (Tone::Warn, tr("stress-doubt"))
    } else if n.safety < 100.0 {
        (Tone::Good, trf("stress-holds", &[&format!("{:.1}", n.safety)]))
    } else {
        (Tone::Good, tr("stress-holds-far"))
    }
}

/// What is held is blue, what is pushed has the colour of warnings: they
/// must not be taken for each other.
fn held_color(skin: &crate::skin::Skin) -> Color32 {
    skin.axes()[2]
}

fn wrapped(ui: &mut Ui, text: RichText) {
    ui.add(egui::Label::new(text).wrap());
}

/// The faces chosen, and the ways to choose more.
fn faces(app: &mut App, ui: &mut Ui, which: &'static str, wrong: Option<&str>) {
    let skin = app.skin.clone();
    let name = tr(if which == HELD { "stress-held" } else { "stress-pushed" });
    let hint = tr(if which == HELD { "stress-held-hint" } else { "stress-pushed-hint" });
    let mut pick = app.form.as_ref().and_then(|f| f.pick);
    let id = app.stress.part;
    let mut add = None;
    row(ui, &name, Some(&hint), |ui| {
        // One face and both buttons fit in a line beside the scroll bar.
        ui.spacing_mut().item_spacing.x = 4.0;
        let list = if which == HELD { &mut app.stress.held } else { &mut app.stress.pushed };
        let color = if which == HELD { held_color(&skin) } else { skin.warning };
        let mut n = 0;
        list.retain(|_| {
            n += 1;
            let words = trf("stress-face", &[&n]);
            let chip = ui.push_id((which, n), |ui| ui.button(RichText::new(format!("{words}  {}", icon::X)).color(color))).inner;
            !chip.on_hover_text(tr("form-leave-out")).accessible_name(format!("{}: {name}, {words}", tr("form-leave-out"))).clicked()
        });
        let hint = if which == HELD { "stress-pick-held" } else { "stress-pick-pushed" };
        pick_button(ui, &skin, which, &mut pick, &tr(hint), hint);
        // The same without a pointer.
        if let Some(id) = id {
            let menu = ui.menu_button(icon::SQUARE_HALF, |ui| {
                for (way, key) in WAYS {
                    if ui.button(tr(key)).clicked() {
                        add = Some((id, way));
                        ui.close();
                    }
                }
            });
            menu.response.on_hover_text(tr("stress-side-hint")).accessible_name(format!("{name}: {}", tr("stress-side")));
        }
    });
    if let Some((id, way)) = add {
        match side(app, id, way) {
            Some(face) => toggle(app, id, which, face),
            None => app.toast(tr("stress-no-side"), ToastKind::Info),
        }
    }
    if let Some(form) = &mut app.form {
        form.pick = pick;
    }
    if let Some(why) = wrong {
        wrapped(ui, RichText::new(format!("{}  {why}", icon::INFO)).color(skin.muted).small());
    }
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    let opening = |app: &mut App, ui: &mut Ui| {
        wrapped(ui, RichText::new(tr("print-strength-about")).weak());
        ui.add_space(4.0);
        let was = app.stress.quick;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut app.stress.quick, false, tr("strength-by-faces")).on_hover_text(tr("strength-by-faces-hint"));
            ui.selectable_value(&mut app.stress.quick, true, tr("strength-by-formula")).on_hover_text(tr("strength-by-formula-hint"));
        });
        if was != app.stress.quick {
            app.form.as_mut().map(|f| f.pick = None);
        }
        ui.add_space(4.0);
    };
    let low = crate::forms::low(ui);
    if !low {
        opening(app, ui);
    }
    let room = if low { (ui.clip_rect().height() - 112.0).max(60.0) } else { (ui.clip_rect().height() - 210.0).max(150.0) };
    egui::ScrollArea::vertical().id_salt("strength-card").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
        if low {
            opening(app, ui);
        }
        if ui.is_visible() && app.form.as_mut().is_some_and(crate::forms::Form::take_focus) && crate::access::by_key(ui.ctx()) {
            crate::access::first(ui);
        }
        part_row(app, ui);
        if app.stress.quick {
            material_row(app, ui);
            if let Some(id) = app.stress.part {
                let material = material(app);
                crate::library::quick(app, ui, id, material);
            }
        } else {
            by_faces(app, ui);
        }
        crate::access::follow(ui);
    });
    if app.stress.quick {
        return;
    }
    if app.form.as_ref().is_some_and(|f| f.pick.is_some()) {
        wrapped(ui, RichText::new(format!("{}  {}", icon::CROSSHAIR, tr("stress-click"))).color(skin.accent_2).small());
    }
    ui.add_space(6.0);
    if let Some(job) = &app.stress.job {
        let share = f64::from_bits(job.done.load(Ordering::Relaxed)) as f32;
        let mut cancel = false;
        ui.horizontal(|ui| {
            // A short calculation does not flash a bar.
            if job.since.elapsed() > Duration::from_millis(400) {
                let wide = (ui.available_width() - 90.0).max(50.0);
                ui.add(egui::ProgressBar::new(share).desired_width(wide).show_percentage()).accessible_name(tr("stress-working"));
            } else {
                ui.spinner();
            }
            cancel = ui.button(tr("action-cancel")).clicked();
        });
        if cancel {
            app.stress.job = None;
        }
        return;
    }
    let wrong = asked(app).err();
    let again = app.stress.result.is_some();
    ui.horizontal_wrapped(|ui| {
        let button = ui.add_enabled_ui(wrong.is_none(), |ui| crate::ui::primary_button(ui, &skin, &tr(if again { "stress-again" } else { "stress-run" }))).inner;
        let button = match &wrong {
            Some((_, why)) => button.on_disabled_hover_text(why),
            None => button.on_hover_text(tr("form-enter")),
        };
        if button.clicked() {
            start(app);
        }
    });
}

fn part_row(app: &mut App, ui: &mut Ui) {
    let mut now = app.stress.part;
    row(ui, &tr("answer-part"), None, |ui| {
        let shown = now.and_then(|id| app.doc.part(id)).map_or_else(|| tr("form-choose"), |p| p.name.clone());
        egui::ComboBox::from_id_salt("stress-part").width(ui.available_width() - 8.0).truncate().selected_text(shown).show_ui(ui, |ui| {
            for p in app.doc.parts.iter().filter(|p| crate::print::is_printed(p)) {
                ui.push_id(p.id, |ui| ui.selectable_value(&mut now, Some(p.id), &p.name));
            }
        });
    });
    take_part(app, now);
}

fn material_row(app: &mut App, ui: &mut Ui) {
    let usual = {
        let own = app.stress.material.take();
        let m = material(app);
        app.stress.material = own;
        m
    };
    row(ui, &tr("form-material"), Some(&tr("stress-material-hint")), |ui| {
        let now = &mut app.stress.material;
        let own = trf("stress-material-usual", &[&usual.name]);
        let shown = now.and_then(materials::find).map_or(own.as_str(), |m| m.name.as_str());
        egui::ComboBox::from_id_salt("stress-material").width(ui.available_width() - 8.0).truncate().selected_text(shown).show_ui(ui, |ui| {
            ui.selectable_value(now, None, own.as_str());
            for m in materials::library() {
                ui.selectable_value(now, Some(m.id.as_str()), m.name.as_str());
            }
        });
    });
    if app.stress.part.and_then(|id| app.doc.part(id)).is_some_and(|p| p.surfaces.iter().any(|s| s.material.is_some())) {
        ui.add(egui::Label::new(RichText::new(tr("surfaces-strength")).color(app.skin.muted).small()).wrap());
    }
}

fn by_faces(app: &mut App, ui: &mut Ui) {
    let skin = app.skin.clone();
    let wrong = asked(app).err();
    let why = |name: &str| wrong.as_ref().filter(|w| w.0 == name).map(|w| w.1.clone());
    faces(app, ui, HELD, why(HELD).as_deref());
    row(ui, &tr("strength-load"), None, |ui| {
        let s = &mut app.stress;
        let name = |p: Push| tr(match p { Push::Force => "strength-force", Push::Pressure => "stress-pressure", Push::Weight => "stress-weight" });
        egui::ComboBox::from_id_salt("stress-load").width((ui.available_width() - 90.0).max(60.0)).truncate().selected_text(name(s.load)).show_ui(ui, |ui| {
            for p in [Push::Force, Push::Pressure, Push::Weight] {
                ui.selectable_value(&mut s.load, p, name(p));
            }
        });
        match s.load {
            Push::Force => {
                crate::start::seen(ui.add(crate::number::plain(&mut s.newton).speed(1.0).range(0.01..=1.0e6).suffix(format!(" {}", tr("unit-force")))), "load-newton").on_hover_text(trf("stress-kilos", &[&short(s.newton / 9.81)]));
            }
            Push::Pressure => {
                ui.add(crate::number::plain(&mut s.mpa).speed(0.01).range(1.0e-4..=1000.0).max_decimals(4).suffix(crate::i18n::units(" MPa"))).on_hover_text(trf("stress-bars", &[&short(s.mpa * 10.0)]));
            }
            Push::Weight => {}
        }
    });
    if app.stress.load == Push::Weight {
        if app.form.as_ref().and_then(|f| f.pick) == Some(PUSHED) {
            app.form.as_mut().map(|f| f.pick = None);
        }
    } else {
        faces(app, ui, PUSHED, why(PUSHED).as_deref());
    }
    if app.stress.load == Push::Force {
        row(ui, &tr("strength-axis"), Some(&tr("stress-way-hint")), |ui| {
            let now = &mut app.stress.way;
            let shown = now.and_then(|w| WAYS.iter().find(|x| x.0 == w)).map_or("stress-into", |w| w.1);
            egui::ComboBox::from_id_salt("stress-way").width(ui.available_width() - 8.0).truncate().selected_text(tr(shown)).show_ui(ui, |ui| {
                ui.selectable_value(now, None, tr("stress-into"));
                for (way, key) in WAYS {
                    ui.selectable_value(now, Some(way), tr(key));
                }
            });
        });
        if let Some(why) = why("way") {
            wrapped(ui, RichText::new(format!("{}  {why}", icon::WARNING)).color(skin.warning).small());
        }
    }
    row(ui, &tr("stress-lasting"), Some(&tr("stress-lasting-hint")), |ui| {
        let now = &mut app.stress.lasting;
        let shown = LASTING.iter().find(|l| l.0 == *now).map_or("stress-short", |l| l.1);
        let list = egui::ComboBox::from_id_salt("stress-lasting").width(ui.available_width() - 8.0).truncate().selected_text(tr(shown)).show_ui(ui, |ui| {
            for (kind, key) in LASTING {
                ui.selectable_value(now, kind, tr(key)).on_hover_text(tr(&format!("{key}-hint")));
            }
        });
        crate::start::seen(list.response, "load-lasting");
    });
    material_row(app, ui);
    row(ui, &tr("stress-warm"), Some(&tr("stress-warm-hint")), |ui| {
        crate::start::seen(ui.add(crate::number::plain(&mut app.stress.warm).speed(1.0).range(-60.0..=400.0).max_decimals(0).suffix(" °C")), "load-warm");
    });
    let s = &mut app.stress;
    if crate::ui::fold_line(ui, s.more, &tr("form-more"), &crate::ui::names(&["strength-layers", "strength-walls", "label-infill", "stress-detail"])) {
        s.more = !s.more;
    }
    if s.more || why("walls").is_some() {
        printed(ui, &mut s.settings);
        row(ui, &tr("stress-detail"), Some(&tr("stress-detail-hint")), |ui| {
            egui::ComboBox::from_id_salt("stress-detail").width(ui.available_width() - 8.0).truncate().selected_text(tr(DETAIL[s.detail].1)).show_ui(ui, |ui| {
                for (i, (_, key)) in DETAIL.iter().enumerate() {
                    ui.selectable_value(&mut s.detail, i, tr(key));
                }
            });
        });
        if let Some(why) = why("walls") {
            wrapped(ui, RichText::new(format!("{}  {why}", icon::WARNING)).color(skin.warning).small());
        }
    }
    answer(app, ui);
}

/// How it is printed: the same for both ways of reckoning.
pub fn printed(ui: &mut Ui, s: &mut PrintSettings) {
    row(ui, &tr("strength-layers"), Some(&tr("strength-layers-hint")), |ui| {
        let mut layers = s.layer_direction.index();
        if crate::library::axis_combo(ui, "strength_layers", &mut layers) {
            s.layer_direction = crate::library::AXES[layers].0;
        }
    });
    row(ui, &tr("strength-walls"), None, |ui| drop(crate::ui::mm(ui, &mut s.walls_mm)));
    row(ui, &tr("label-infill"), None, |ui| {
        ui.add(crate::number::in_unit(&mut s.infill_percent, " %").range(0.0..=100.0).suffix(" %"));
    });
}

fn answer(app: &mut App, ui: &mut Ui) {
    use crate::forms_answers::Tone;
    let skin = app.skin.clone();
    let Some((_, result)) = &app.stress.result else { return };
    let old = fresh(app).is_none();
    ui.add_space(6.0);
    let top = ui.cursor().min;
    let a = match result {
        Err(e) => {
            // The refusal of a question that has been changed says nothing now.
            if asked(app).is_ok_and(|now| app.stress.result.as_ref().is_some_and(|r| r.0 == now)) {
                wrapped(ui, RichText::new(format!("{}  {}", icon::WARNING, explain(e))).color(skin.warning));
            }
            return;
        }
        Ok(a) => a,
    };
    let n = &a.out;
    if old {
        wrapped(ui, RichText::new(format!("{}  {}", icon::CLOCK_COUNTER_CLOCKWISE, tr("stress-old"))).color(skin.warning));
        ui.add_space(2.0);
    }
    let quiet = |text: String| if old { RichText::new(text).weak() } else { RichText::new(text) };
    let (tone, words) = verdict(n);
    let (glyph, color) = if tone == Tone::Good { (icon::CHECK_CIRCLE, skin.success) } else { (icon::WARNING, skin.warning) };
    let warm = app.stress.warm;
    let (id, lasting) = app.stress.result.as_ref().map(|r| (r.0.material, r.0.lasting)).unwrap_or_default();
    let warmth = materials::find(id).map_or(Warmth::Unknown, |m| m.warmth(warm));
    let heat = |ui: &mut Ui, key: &str| {
        if let Some((m, limit)) = materials::find(id).and_then(|m| Some((m, m.heat_deflection_c?))) {
            wrapped(ui, RichText::new(format!("{}  {}", icon::THERMOMETER_HOT, trf(key, &[&m.name, &short(limit), &short(warm)]))).color(skin.warning).strong());
        }
    };
    if warmth == Warmth::Soft {
        // A soft part holds nothing: no good news above that.
        heat(ui, "stress-soft");
        wrapped(ui, RichText::new(words).weak());
    } else {
        let head = quiet(format!("{glyph}  {words}")).strong();
        wrapped(ui, if old { head } else { head.color(color) });
    }
    if warmth == Warmth::Near {
        heat(ui, "stress-near-soft");
    }
    if lasting != Lasting::Short {
        wrapped(ui, quiet(trf("stress-counted", &[&format!("{:.0}", lasting.share() * 100.0)])).small());
    }
    wrapped(ui, quiet(trf("stress-bends", &[&small(n.moved)])));
    let weakest = if n.layers { trf("stress-weakest-layers", &[&short(n.between)]) } else { trf("stress-weakest", &[&short(n.stress)]) };
    wrapped(ui, quiet(weakest));
    let why = n.doubt.map(|d| match d {
        Doubt::Gaps(mm) => trf("stress-doubt-gaps", &[&small(mm)]),
        Doubt::ThinWall => tr("stress-doubt-thin"),
        Doubt::Coarse => tr("stress-doubt-coarse"),
    });
    if let Some(why) = why {
        wrapped(ui, quiet(why));
    }
    if let Some(gap) = n.opened {
        wrapped(ui, quiet(trf("stress-gaps-open", &[&small(gap)])));
    }
    if n.loose > 0 {
        wrapped(ui, quiet(trf("stress-loose", &[&n.loose])));
    }
    let plain = n.doubt.is_none();
    for (yes, key) in [(n.edges, "stress-warn-edges"), (n.thin && plain, "stress-warn-thin"), (n.rough && plain, "stress-warn-rough"), (n.far, "stress-warn-far")] {
        if yes {
            wrapped(ui, RichText::new(format!("{}  {}", icon::INFO, tr(key))).weak().small());
        }
    }
    let advice: Vec<String> = n.advice.iter().map(|a| match a {
        Advice::TurnLayers => tr("stress-do-turn"),
        Advice::Thicken(by) => trf("stress-do-thicken", &[&format!("{:.0}", (by * 100.0).ceil())]),
        Advice::Fill => tr("stress-do-fill"),
        Advice::Stiffen => tr("stress-do-stiffen"),
        Advice::Lighten(share) => trf("stress-do-lighten", &[&format!("{:.0}", share * 100.0)]),
    }).collect();
    if !advice.is_empty() && warmth != Warmth::Soft {
        ui.add_space(4.0);
        ui.label(quiet(tr("stress-do")).strong().small());
        for line in advice {
            wrapped(ui, quiet(format!("•  {line}")).small());
        }
    }
    let (cells, cell) = (n.cells, n.cell);
    ui.add_space(4.0);
    if !old {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("stress-colours"));
            for (show, key) in [(Show::Stress, "stress-show-stress"), (Show::Bend, "stress-show-bend"), (Show::Idle, "stress-show-idle")] {
                crate::start::seen(ui.selectable_value(&mut app.stress.show, show, tr(key)), key).on_hover_text(tr(&format!("{key}-hint")));
            }
        });
    }
    let chosen = if old { None } else { others(app, ui) };
    egui::CollapsingHeader::new(RichText::new(tr("strength-assumptions")).small()).id_salt("stress-assume").show(ui, |ui| {
        wrapped(ui, RichText::new(trf("stress-bricks", &[&cells, &short(cell)])).weak().small());
        for i in 1..=6 {
            wrapped(ui, RichText::new(format!("•  {}", tr(&format!("stress-assume-{i}")))).weak().small());
        }
    });
    wrapped(ui, RichText::new(tr("stress-disclaimer")).weak().small());
    if std::mem::take(&mut app.stress.arrived) {
        ui.scroll_to_rect(Rect::from_min_max(top, ui.min_rect().max), Some(egui::Align::TOP));
    }
    if let Some(id) = chosen {
        app.stress.material = Some(id);
        start(app);
    }
}

/// What the same part would do in other materials. The one that is clicked
/// is checked next.
fn others(app: &App, ui: &mut Ui) -> Option<&'static str> {
    let (skin, a) = (&app.skin, fresh(app)?);
    let mut chosen = None;
    // What gets soft is no choice, however strong it is.
    let fit: Vec<&fea::Other> = a.others.iter().filter(|o| o.material.warmth(app.stress.warm) != Warmth::Soft).take(LISTED).collect();
    let head = RichText::new(tr("stress-others"));
    egui::CollapsingHeader::new(head).id_salt("other-materials").show(ui, |ui| {
        if fit.is_empty() {
            wrapped(ui, RichText::new(trf("stress-others-none", &[&short(app.stress.warm)])).color(skin.warning));
            return;
        }
        wrapped(ui, RichText::new(tr("stress-others-about")).weak().small());
        egui::Grid::new("other-materials-list").num_columns(4).spacing([10.0, 4.0]).striped(true).show(ui, |ui| {
            for key in ["form-material", "stress-others-times", "stress-others-bends", "stress-others-weight"] {
                ui.label(RichText::new(tr(key)).color(skin.muted).small());
            }
            ui.end_row();
            for o in &fit {
                let (glyph, color) = if o.safety >= TARGET { (icon::CHECK_CIRCLE, skin.success) } else { (icon::WARNING, skin.warning) };
                // The note in brackets is in the full name, at the pointer.
                let name = o.material.name.split(" (").next().unwrap_or_default();
                let hint = format!("{}\n{}", o.material.name, trf("stress-others-hint", &[&format!("{:.2}", o.cost_usd)]));
                if ui.button(name).on_hover_text(hint).clicked() {
                    chosen = Some(o.material.id.as_str());
                }
                let times = if o.safety < 100.0 { format!("{:.1}", o.safety) } else { "> 100".to_owned() };
                ui.label(RichText::new(format!("{glyph} {times}")).color(color));
                ui.label(crate::measure!("{} mm", small(o.moved)));
                ui.label(crate::measure!("{} g", short(o.mass_g)));
                ui.end_row();
            }
        });
    });
    chosen
}

/// Millimetres of bending: thousandths are worth saying, less is not.
fn small(mm: f64) -> String {
    if mm < 0.001 { tr("stress-under") } else if mm < 0.1 { format!("{mm:.3}") } else { short(mm) }
}

/// In the views: pins on what is held, arrows on what is pushed, the
/// weakest place, and what the colours mean.
pub fn overlay(app: &App, painter: &egui::Painter, rect: Rect, index: usize) {
    if !is_open(app) || app.stress.quick {
        return;
    }
    let (s, skin, cam) = (&app.stress, &app.skin, &app.views[index]);
    let Some(part) = s.part.and_then(|id| app.doc.part(id)) else { return };
    let pose = app.doc.pose(part);
    let size = app.scene.bounds(&app.doc, Some(&[part.id])).map_or(10.0, |(lo, hi)| (hi - lo).length());
    let word = |at: Pos2, text: String, color: Color32| {
        let galley = painter.layout_no_wrap(text, skin.font(12.0), color);
        let r = Rect::from_center_size(at, galley.size() + Vec2::new(10.0, 4.0));
        crate::viewport::label_box(painter, skin, r, galley);
    };
    let found = found(app);
    let spots = |i: usize| found.iter().flat_map(move |f| f.on[i].iter().flatten());
    for f in spots(0) {
        if let Some(p) = cam.project(rect, pose.transform_point3(f.at)) {
            word(p, tr("stress-mark-held"), held_color(skin));
        }
    }
    let into = |f: &Spot| match s.way {
        Some(way) if s.load == Push::Force => way,
        _ => -pose.transform_vector3(f.normal),
    };
    if s.load != Push::Weight {
        for f in spots(1) {
            let at = pose.transform_point3(f.at);
            let (Some(tip), Some(tail)) = (cam.project(rect, at), cam.project(rect, at - into(f) * size * 0.2)) else { continue };
            let along = (tip - tail).normalized();
            let stroke = Stroke::new(3.0, skin.warning);
            // Seen from behind or in front there is no length to draw.
            if tip.distance(tail) > 8.0 {
                let across = Vec2::new(-along.y, along.x);
                painter.line_segment([tail, tip - along * 9.0], stroke);
                painter.add(egui::Shape::convex_polygon(vec![tip, tip - along * 12.0 + across * 5.5, tip - along * 12.0 - across * 5.5], skin.warning, Stroke::NONE));
            } else {
                painter.circle_stroke(tip, 7.0, stroke);
                painter.circle_filled(tip, 2.5, skin.warning);
            }
        }
    }
    let Some(a) = fresh(app) else { return };
    if s.show == Show::Stress {
        if let Some(p) = cam.project(rect, pose.transform_point3(a.out.at)) {
            painter.circle_stroke(p, 8.0, Stroke::new(3.0, skin.panel));
            painter.circle_stroke(p, 8.0, Stroke::new(1.5, skin.text));
            word(p + Vec2::new(0.0, -20.0), tr("stress-mark-weakest"), skin.text);
        }
    } else if s.show == Show::Bend {
        let at = a.out.moved_at;
        let moved = a.surface.iter().flatten().min_by(|x, y| (x.0 - at).length_squared().total_cmp(&(y.0 - at).length_squared())).map_or(DVec3::ZERO, |c| c.2);
        if let Some(p) = cam.project(rect, pose.transform_point3(at + moved * enlarged(app, a))) {
            word(p + Vec2::new(0.0, -14.0), crate::measure!("{} mm", small(a.out.moved)), skin.text);
        }
    }
    if crate::viewport::marks_in(app, index) {
        legend(app, painter, rect, a);
    }
}

fn legend(app: &App, painter: &egui::Painter, rect: Rect, a: &Answer) {
    let (s, skin) = (&app.stress, &app.skin);
    let line = |text: String, color| painter.layout_no_wrap(text, skin.font(12.0), color);
    let (title, rows): (String, Vec<(f64, String)>) = match s.show {
        Show::Stress => {
            let share = |t: f64| format!("{} %", short(top(&a.out) * t * 100.0));
            (tr("stress-legend-stress"), vec![(1.0, share(1.0)), (0.5, share(0.5)), (0.0, "0 %".into())])
        }
        Show::Bend => (tr("stress-legend-bend"), vec![(1.0, crate::measure!("{} mm", small(a.out.moved))), (0.5, crate::measure!("{} mm", small(a.out.moved / 2.0))), (0.0, crate::i18n::units("0 mm"))]),
        Show::Idle => (tr("stress-legend-idle"), vec![(0.0, tr("stress-legend-little")), (1.0, tr("stress-legend-works"))]),
    };
    let note = (s.show == Show::Bend).then(|| trf("stress-legend-times", &[&short(enlarged(app, a))]));
    let title = line(title, skin.text);
    let note = note.map(|n| line(n, skin.muted));
    let rows: Vec<_> = rows.into_iter().map(|(t, text)| (t, line(text, skin.text))).collect();
    let step = skin.sized(20.0);
    let (bar, gap) = (skin.sized(12.0), 8.0);
    let widest = rows.iter().map(|r| r.1.size().x + bar + gap).chain([title.size().x]).chain(note.iter().map(|n| n.size().x)).fold(0.0, f32::max);
    let high = step * (rows.len() as f32 + 1.0 + if note.is_some() { 1.0 } else { 0.0 });
    let outer = Vec2::new(widest, high) + Vec2::splat(gap * 2.0);
    // Not in a view that is too small to hold it: the card says the same.
    if outer.x > rect.width() * 0.6 || outer.y > rect.height() * 0.6 {
        return;
    }
    let plate = Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.bottom() - 80.0 - outer.y), outer);
    painter.rect_filled(plate, 4.0, skin.scrim());
    painter.rect_stroke(plate, 4.0, skin.outline(), egui::StrokeKind::Inside);
    let mut at = plate.min + Vec2::splat(gap);
    painter.galley(at, title, skin.text);
    at.y += step;
    if s.show == Show::Idle {
        for ((_, text), color) in rows.into_iter().zip([crate::skin::heat(0.0), skin.track_solid()]) {
            painter.rect_filled(Rect::from_min_size(at + Vec2::new(0.0, 2.0), Vec2::splat(bar)), 2.0, color);
            painter.galley(at + Vec2::new(bar + gap, 0.0), text, skin.text);
            at.y += step;
        }
        return;
    }
    let half = rows[0].1.size().y / 2.0;
    let (top, bottom) = (at.y + half, at.y + half + step * (rows.len() - 1) as f32);
    let mut mesh = egui::Mesh::default();
    const PIECES: usize = 24;
    for i in 0..=PIECES {
        let t = i as f32 / PIECES as f32;
        let y = bottom + (top - bottom) * t;
        let color = crate::skin::heat(f64::from(t));
        mesh.colored_vertex(Pos2::new(at.x, y), color);
        mesh.colored_vertex(Pos2::new(at.x + bar, y), color);
        if i > 0 {
            let n = 2 * i as u32;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n + 1, n);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    for (_, text) in rows {
        painter.galley(at + Vec2::new(bar + gap, 0.0), text, skin.text);
        at.y += step;
    }
    if let Some(note) = note {
        painter.galley(at, note, skin.muted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(name: &str) -> (App, egui::Context) {
        let (mut app, ctx) = crate::command::tests::app(name);
        app.run_command("add_box", json!({"width": 60, "depth": 10, "height": 6, "position": [0, 0, 0], "name": "Shelf"})).unwrap();
        app.selection = vec![app.doc.parts.last().unwrap().id];
        app.build_parts();
        crate::forms::open(&mut app, "print-strength");
        (app, ctx)
    }

    fn settle(app: &mut App) {
        // A minute: the answer takes seconds, more on a busy computer.
        for _ in 0..12000 {
            crate::forms::tick(app);
            if app.stress.job.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no answer");
    }

    #[test]
    fn faces_are_clicked_and_the_result_is_shown_and_grows_old() {
        let (mut app, _ctx) = app("stress");
        let id = app.stress.part.expect("the selected part is taken");
        assert_eq!(asked(&app).err().unwrap().0, HELD);
        app.form.as_mut().unwrap().pick = Some(HELD);
        crate::forms::picked(&mut app, DVec3::new(-30.0, 1.0, 3.0), Some(id), Some(DVec3::NEG_X));
        assert_eq!(asked(&app).err().unwrap().0, PUSHED);
        assert_eq!(app.form.as_ref().unwrap().pick, Some(HELD), "several faces can be clicked");
        app.form.as_mut().unwrap().pick = Some(PUSHED);
        crate::forms::picked(&mut app, DVec3::new(20.0, 0.0, 6.0), Some(id), Some(DVec3::Z));
        // The same face again lets it go; another part is refused.
        crate::forms::picked(&mut app, DVec3::new(-20.0, 0.0, 6.0), Some(id), Some(DVec3::Z));
        assert!(app.stress.pushed.is_empty());
        crate::forms::picked(&mut app, DVec3::new(20.0, 0.0, 6.0), Some(id), Some(DVec3::Z));
        assert!(asked(&app).unwrap().force.z < 0.0, "straight into the face");
        crate::forms::apply(&mut app);
        settle(&mut app);
        let a = fresh(&app).expect("a result");
        assert!(a.out.safety > 1.0 && a.out.moved > 0.0);
        assert!(shown(&app).unwrap().all.is_some());
        // Thicker: the numbers stay to compare with, the colours go.
        app.run_command("update_part", json!({"id": id, "shape": {"Box": {"size": [60, 10, 12]}}})).unwrap();
        app.build_parts();
        crate::forms::tick(&mut app);
        assert!(fresh(&app).is_none() && app.stress.result.is_some());
        assert!(shown(&app).unwrap().all.is_none());
        let before = app.stress.result.as_ref().unwrap().1.as_ref().ok().unwrap().out.moved;
        crate::forms::apply(&mut app);
        settle(&mut app);
        assert!(fresh(&app).unwrap().out.moved < before / 4.0, "the faces are found on the changed part");
        // Closed, nothing of it stays in the views; opened again it is there.
        crate::forms::close(&mut app);
        assert!(shown(&app).is_none());
        crate::forms::open(&mut app, "print-strength");
        assert!(fresh(&app).is_some());
    }

    /// "Check again" must give what the same faces clicked anew give.
    #[test]
    fn the_same_faces_are_found_on_a_changed_part() {
        let (mut app, _ctx) = app("stress-found");
        let id = app.stress.part.unwrap();
        set(&mut app, HELD, "way-left");
        set(&mut app, PUSHED, "way-up");
        let go = |app: &mut App| {
            start(app);
            settle(app);
            let n = &fresh(app).expect("a result").out;
            (n.safety, n.moved)
        };
        go(&mut app);
        for size in [[120, 10, 6], [80, 10, 6], [60, 10, 12], [60, 30, 6]] {
            app.run_command("update_part", json!({"id": id, "shape": {"Box": {"size": size}}})).unwrap();
            app.build_parts();
            let again = go(&mut app);
            let (held, pushed) = (std::mem::take(&mut app.stress.held), std::mem::take(&mut app.stress.pushed));
            set(&mut app, HELD, "way-left");
            set(&mut app, PUSHED, "way-up");
            let anew = go(&mut app);
            assert!((again.0 / anew.0 - 1.0).abs() < 1e-6 && (again.1 / anew.1 - 1.0).abs() < 1e-6, "{size:?}: {again:?}, clicked anew {anew:?}");
            (app.stress.held, app.stress.pushed) = (held, pushed);
        }
        // A face that is gone is said, and nothing takes its place.
        app.run_command("update_part", json!({"id": id, "shape": {"Sphere": {"radius": 20, "segments": 48}}})).unwrap();
        app.build_parts();
        // No side of anything looks like this.
        app.stress.held[0].normal = DVec3::ZERO;
        assert_eq!(asked(&app).err().unwrap().0, HELD);
    }

    #[test]
    fn another_project_starts_with_nothing_chosen() {
        let (mut app, _ctx) = app("stress-tabs");
        set(&mut app, HELD, "way-left");
        app.new_tab(gp_kernel::scene::Document::default(), None);
        assert!(app.stress.part.is_none() && app.stress.held.is_empty());
        app.stress.part = Some(1);
        app.switch_tab(0);
        assert!(app.stress.part.is_none(), "a number means another part in every project");
    }

    #[test]
    fn it_can_be_stopped_and_the_usual_material_is_the_printers() {
        let (mut app, _ctx) = app("stress-stop");
        assert_eq!(material(&app).id, "pla");
        app.settings.print.material = "petg".into();
        assert_eq!(material(&app).id, "petg");
        let id = app.stress.part.unwrap();
        app.doc.part_mut(id).unwrap().material = Some("abs".into());
        assert_eq!(material(&app).id, "abs");
        set(&mut app, HELD, "way-left");
        set(&mut app, "load", "weight");
        app.stress.detail = 2;
        start(&mut app);
        let stop = app.stress.job.as_ref().unwrap().stop.clone();
        app.stress.job = None;
        assert!(stop.load(Ordering::Relaxed), "the thread is told to stop");
        crate::forms::tick(&mut app);
        assert!(app.stress.result.is_none());
        // The part goes, and so does what was asked about it.
        app.doc.parts.retain(|p| p.id != id);
        crate::forms::tick(&mut app);
        assert!(app.stress.part.is_none() && app.stress.held.is_empty());
    }

    #[test]
    fn the_card_is_drawn_in_every_state_and_narrow() {
        let (mut app, ctx) = app("stress-drawn");
        let draw = |app: &mut App| {
            for width in [160.0, 340.0] {
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 900.0))), ..Default::default() };
                ctx.run_ui(input, |ui| crate::forms::panel(app, ui)).textures_delta.clear();
                let painter = ctx.debug_painter();
                overlay(app, &painter, Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0)), 0);
            }
        };
        draw(&mut app);
        set(&mut app, HELD, "way-left");
        set(&mut app, PUSHED, "way-right");
        set(&mut app, "way", "way-down");
        app.stress.more = true;
        for load in ["pressure", "weight", "force"] {
            set(&mut app, "load", load);
            start(&mut app);
            draw(&mut app);
            settle(&mut app);
            for show in ["stress", "bend", "idle"] {
                set(&mut app, "show", show);
                crate::forms::tick(&mut app);
                draw(&mut app);
            }
        }
        set(&mut app, "lasting", "stress-often");
        set(&mut app, "warm", "50");
        start(&mut app);
        settle(&mut app);
        draw(&mut app);
        set(&mut app, "lasting", "stress-short");
        set(&mut app, "force", "2000");
        draw(&mut app);
        start(&mut app);
        settle(&mut app);
        assert!(fresh(&app).unwrap().out.safety < 1.0);
        draw(&mut app);
        set(&mut app, "quick", "on");
        draw(&mut app);
    }

    #[test]
    fn long_and_repeated_loads_count_less_strength_and_others_are_compared() {
        let (mut app, _) = app("stress-lasted");
        set(&mut app, HELD, "way-left");
        set(&mut app, PUSHED, "way-right");
        set(&mut app, "way", "way-down");
        let mut safety = Vec::new();
        for (_, key) in LASTING {
            set(&mut app, "lasting", key);
            assert!(super::safety(&app).is_none(), "the old answer is not about {key}");
            start(&mut app);
            settle(&mut app);
            safety.push(super::safety(&app).unwrap());
        }
        assert!((safety[1] / safety[0] - 0.5).abs() < 1e-3 && (safety[2] / safety[0] - 0.1).abs() < 1e-3, "{safety:?}");
        // What the table says of another material is what its own check says.
        let other = fresh(&app).unwrap().others.iter().find(|o| o.material.id == "petg").unwrap().clone();
        app.stress.material = Some("petg");
        start(&mut app);
        settle(&mut app);
        let own = &fresh(&app).unwrap().out;
        assert!((own.safety / other.safety - 1.0).abs() < 0.01 && (own.moved / other.moved - 1.0).abs() < 1e-3, "{} {}", own.safety, other.safety);
    }

    #[test]
    fn everything_it_says_is_in_both_languages() {
        let text = include_str!("strength.rs");
        for key in text.split('"').filter(|w| w.starts_with("stress-") && !w.ends_with('-') && !w.contains(['{', ' '])) {
            // Names of the test projects.
            if ["stress-stop", "stress-found", "stress-tabs", "stress-drawn", "stress-part", "stress-material", "stress-load", "stress-way", "stress-assume", "stress-lasted"].contains(&key) {
                continue;
            }
            for lang in ["en", "ru"] {
                assert_ne!(crate::i18n::tr_in(lang, key), key, "no text for {key} ({lang})");
            }
        }
    }
}
