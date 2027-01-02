//! Built solids for the document's parts, kept until a part changes, and the
//! geometry the viewport draws from them.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, OnceLock};

use eframe::egui::Color32;
use gp_kernel::apart::{Piece, shifts};
use gp_kernel::fasteners::FastenerKind;
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::shape::Shape;
use gp_kernel::clash::{Finder, Part as Body, Shell};
use gp_kernel::scene::{Clash, Document, Id, Part};
use gp_kernel::shared::key_of;
use gp_kernel::text::FontProvider;
use gp_kernel::{MeshReport, Solid, TriMesh};

use crate::beside::Beside;
use crate::render::{Drawn, Geometry, LineVertex, Look, Own, Vertex};

/// Lines are drawn where two faces meet at more than this, in degrees.
const SHARP: f64 = 28.0;
/// Triangles of shapes that are kept although nothing on screen has them: the
/// other projects that are open, and what an undo may bring back.
const ASIDE: usize = 1_500_000;
/// Looking for overlaps in every frame is felt when it takes longer than this.
const SLOW_CLASH: std::time::Duration = std::time::Duration::from_millis(4);
/// A shape that was there for fewer frames than this was a step of a movement,
/// and nobody comes back to it.
const STOOD: u32 = 5;

/// A shape and all that is worked out from it. Parts of the same shape have
/// it together, in this project or in another one.
pub struct Made {
    key: u64,
    /// Milliseconds it took to build.
    pub took: f64,
    /// The solid and what the collision check and the mouse need, made when
    /// first asked for; or why there is none.
    shell: Result<Arc<Shell>, String>,
    pub mesh: Arc<TriMesh>,
    edges: Vec<[[f64; 3]; 2]>,
    pub report: MeshReport,
    /// The middle of its box, in the part's own axes.
    pub centre: DVec3,
    bounds: (DVec3, DVec3),
    /// How it is drawn in one colour.
    look: OnceLock<Arc<Look>>,
}

impl Made {
    fn of(part: &Part, key: u64, fonts: &dyn FontProvider) -> Made {
        let began = std::time::Instant::now();
        let made = match part.looks() {
            Some(looks) => looks.map(|l| {
                let mesh = Arc::new(l.mesh);
                (Shell::new(mesh.clone()), mesh, l.edges)
            }),
            None => part.solid(fonts).map(|solid| {
                let mesh = Arc::new(solid.mesh());
                let edges = mesh.feature_edges(SHARP);
                (Shell::of(Arc::new(solid), mesh.clone()), mesh, edges)
            }),
        };
        let (shell, mesh, edges) = match made {
            Ok((shell, mesh, edges)) => (Ok(Arc::new(shell)), mesh, edges),
            Err(e) => (Err(e.to_string()), Arc::default(), Vec::new()),
        };
        let report = mesh.report();
        let bounds = mesh.positions.iter().map(|p| DVec3::from_array(*p)).fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let centre = if mesh.positions.is_empty() { DVec3::ZERO } else { (bounds.0 + bounds.1) / 2.0 };
        Made { key, took: began.elapsed().as_secs_f64() * 1000.0, shell, mesh, edges, report, centre, bounds, look: OnceLock::new() }
    }

    /// Changes whenever the part's shape or fill does.
    pub fn key(&self) -> u64 {
        self.key
    }

    /// The solid, or why there is none.
    pub fn solid(&self) -> Result<&Arc<Solid>, String> {
        let shell = self.shell.as_ref().map_err(String::clone)?;
        shell.solid().ok_or_else(|| gp_kernel::KernelError::Empty.to_string())
    }

    /// Why there is no solid. Asking does not make it.
    pub fn error(&self) -> Option<&String> {
        self.shell.as_ref().err()
    }

    /// The size of its surface, mm².
    pub fn area(&self) -> f64 {
        self.mesh.tris.iter().map(|t| t.map(|i| self.mesh.p(i))).map(|[a, b, c]| (b - a).cross(c - a).length() / 2.0).sum()
    }

    /// Whether there is a solid, without making it.
    pub fn is_whole(&self) -> bool {
        self.shell.is_ok()
    }

    fn look(&self) -> &Arc<Look> {
        self.look.get_or_init(|| Arc::new(Look::new(faces(&self.mesh, |_| Own::None), lines(&self.edges, Own::None))))
    }
}

/// The triangles of a mesh as they are drawn, each with the colour of its own
/// that `own` gives it.
fn faces(mesh: &TriMesh, own: impl Fn(usize) -> Own) -> Vec<Vertex> {
    let mut out = Vec::with_capacity(mesh.tris.len() * 3);
    for (i, t) in mesh.tris.iter().enumerate() {
        let p = t.map(|i| mesh.p(i));
        let (normal, color) = (flat(p), own(i).code());
        out.extend(p.map(|v| Vertex { pos: f3(v), normal, color }));
    }
    out
}

fn lines(edges: &[[[f64; 3]; 2]], own: Own) -> Vec<LineVertex> {
    edges.iter().flatten().map(|v| LineVertex { pos: v.map(|c| c as f32), color: own.code() }).collect()
}

/// The way a triangle faces.
fn flat(p: [DVec3; 3]) -> [f32; 3] {
    f3((p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero())
}

/// The shape of a part of this project, and what is special about the part.
pub struct Built {
    made: Arc<Made>,
    /// The triangles of each surface with a filament of its own, and for
    /// which surfaces they were looked up.
    painted: (u64, Vec<Option<Vec<usize>>>),
    /// How it is drawn when not in one colour, and what that was made for.
    look: Option<(u64, Arc<Look>)>,
    /// For how many frames it was there.
    frames: u32,
}

impl std::ops::Deref for Built {
    type Target = Made;
    fn deref(&self) -> &Made {
        &self.made
    }
}

impl Built {
    /// The triangles of each painted surface; none for one that is gone.
    pub fn painted(&self) -> &[Option<Vec<usize>>] {
        &self.painted.1
    }

    /// What is drawn for it, with its painted surfaces and with what is
    /// painted on it for now.
    fn drawn(&mut self, part: &Part, paint: Option<&Paint>) -> Arc<Look> {
        if part.surfaces.is_empty() && paint.is_none() {
            self.look = None;
            return self.made.look().clone();
        }
        let key = key_of(&(self.made.key, self.painted.0, paint.map(|p| p.number)));
        if let Some((_, look)) = self.look.as_ref().filter(|l| l.0 == key) {
            return look.clone();
        }
        let tris = if let Some(all) = paint.and_then(|p| p.all.as_ref()) {
            all.iter().flat_map(|t| {
                let normal = flat(t.map(|c| c.0));
                t.map(|(at, color)| Vertex { pos: f3(at), normal, color: Own::Plain(color).code() })
            }).collect()
        } else {
            let painted = paints(part, &self.painted.1);
            faces(&self.made.mesh, |i| match (paint.and_then(|p| p.faces.get(&i)), painted.get(&i)) {
                (Some(c), _) => Own::Plain(*c),
                (None, Some(c)) => Own::Shaded(*c),
                (None, None) => Own::None,
            })
        };
        let look = Arc::new(Look::new(tris, lines(&self.made.edges, Own::None)));
        self.look = Some((key, look.clone()));
        look
    }
}

/// The colour of each painted triangle.
fn paints(part: &Part, painted: &[Option<Vec<usize>>]) -> HashMap<usize, Color32> {
    let on = |(s, tris): (&gp_kernel::surfaces::Surface, &Option<Vec<usize>>)| {
        let [r, g, b] = s.color;
        tris.iter().flatten().map(move |t| (*t, Color32::from_rgb(r, g, b))).collect::<Vec<_>>()
    };
    part.surfaces.iter().zip(painted).flat_map(on).collect()
}

/// Colours the viewport needs from the theme.
#[derive(Clone, Copy, PartialEq)]
pub struct ViewColors {
    pub grid: Color32,
    pub grid_major: Color32,
    pub edge: Color32,
    pub beside: Color32,
    pub selected: Color32,
    pub hover: Color32,
    pub clash: Color32,
    pub axis_x: Color32,
    pub axis_y: Color32,
}

/// Parts as they will be, worked out before they are made: drawn over the
/// project, in place of the parts they change.
#[derive(Clone)]
pub struct Preview {
    /// Changes with every new one.
    number: u64,
    replaced: Arc<Vec<Id>>,
    look: Arc<Look>,
    bounds: Option<(DVec3, DVec3)>,
}

impl PartialEq for Preview {
    fn eq(&self, other: &Self) -> bool {
        self.number == other.number
    }
}

impl Preview {
    /// What is new or different in `after`. Fails when a part of it cannot
    /// be built.
    pub fn between(before: &Document, after: &Document, fonts: &dyn FontProvider) -> Result<Preview, String> {
        static NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let same = |p: &Part| before.part(p.id).is_some_and(|old| old.shape == p.shape && old.fill == p.fill && old.form == p.form && old.color == p.color && old.surfaces == p.surfaces && before.pose(old) == after.pose(p));
        let (mut tris, mut edges) = (Vec::new(), Vec::new());
        let (mut lo, mut hi) = (DVec3::MAX, DVec3::MIN);
        for part in after.parts.iter().filter(|p| p.visible && !same(p)) {
            let mesh = part.solid(fonts).map_err(|e| e.to_string())?.mesh();
            let pose = after.pose(part);
            let color = Color32::from_rgb(part.color[0], part.color[1], part.color[2]);
            let painted = paints(part, &gp_kernel::surfaces::found(part, &mesh));
            for (i, t) in mesh.tris.iter().enumerate() {
                let color = Own::Plain(painted.get(&i).copied().unwrap_or(color)).code();
                let p = t.map(|i| pose.transform_point3(mesh.p(i)));
                let normal = flat(p);
                for v in p {
                    lo = lo.min(v);
                    hi = hi.max(v);
                    tris.push(Vertex { pos: f3(v), normal, color });
                }
            }
            edges.extend(mesh.feature_edges(SHARP).into_iter().flatten().map(|v| LineVertex { pos: f3(pose.transform_point3(DVec3::from_array(v))), color: Own::None.code() }));
        }
        let replaced = before.parts.iter().filter(|p| after.part(p.id).is_none_or(|now| !same(now))).map(|p| p.id).collect();
        Ok(Preview {
            number: NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            replaced: Arc::new(replaced),
            bounds: (!tris.is_empty()).then_some((lo, hi)),
            look: Arc::new(Look::new(tris, edges)),
        })
    }

    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        self.bounds
    }
}

/// A part drawn with colours of its own: a result on its whole surface, or
/// some of its faces picked out.
#[derive(Clone)]
pub struct Paint {
    /// Changes with what is painted.
    pub number: u64,
    pub part: Id,
    /// Instead of the part's triangles, in its own axes.
    pub all: Option<Arc<Vec<[(DVec3, Color32); 3]>>>,
    /// Triangles of its mesh in another colour.
    pub faces: Arc<HashMap<usize, Color32>>,
}

impl PartialEq for Paint {
    fn eq(&self, other: &Self) -> bool {
        self.number == other.number
    }
}

#[derive(Clone, PartialEq)]
pub struct DrawOptions {
    pub paint: Option<Paint>,
    /// What the open form is about to make.
    pub preview: Option<Preview>,
    pub selection: Vec<Id>,
    pub hover: Option<Id>,
    /// Parts pointed at in the parts list, lit up so they can be found.
    pub lit: Vec<Id>,
    /// In edit mode, the one part in focus; the others are drawn faint.
    pub focus: Option<Id>,
    pub show_grid: bool,
    pub show_edges: bool,
    pub grid_step: f64,
    /// Width and depth of the printer's plate, mm.
    pub plate: [f64; 2],
    /// How many of them are in use, and how far apart.
    pub plates: (usize, f64),
    pub check_clashes: bool,
    /// Something is dragged, and the picture must keep up with the hand.
    pub held: bool,
    /// How far the parts are pulled apart to be looked at, 0 to 1.
    pub apart: f64,
    /// What stands beside the parts to show how large they are.
    pub beside: Beside,
    pub colors: ViewColors,
}

/// A box in the world, for the shape and the place it was worked out for.
struct Boxed {
    key: u64,
    pose: DMat4,
    lo: DVec3,
    hi: DVec3,
}

#[derive(Default)]
pub struct Scene {
    built: HashMap<Id, Built>,
    /// Shapes no part has now, and when each was last there.
    aside: HashMap<u64, (Arc<Made>, u64)>,
    /// The number of the project the shapes were last built for.
    built_for: Option<u64>,
    /// Boxes that were asked for, and where the part stood.
    boxes: RefCell<HashMap<Id, Boxed>>,
    pub geometry: Arc<Geometry>,
    pub clashes: Vec<Clash>,
    /// Parts built since this was last emptied, with the milliseconds each
    /// took; nothing for one whose shape was there already.
    pub news: Vec<(Id, f64)>,
    finder: Finder,
    /// Which of the open projects is shown, and what is known about overlaps
    /// in the others.
    project: u64,
    finders: HashMap<u64, Finder>,
    /// For what the overlaps were looked up last.
    clash_key: Option<(u64, bool)>,
    /// When that was done, and how long it took.
    clash_took: Option<(std::time::Instant, std::time::Duration)>,
    /// The plate with its lines, and what stands beside the parts.
    grid: Option<(u64, Arc<Look>)>,
    standing: Option<(Beside, Arc<Look>)>,
    /// How far each part is drawn from its place, when they are pulled apart.
    apart: HashMap<Id, DVec3>,
    /// The box of what stands beside the parts.
    beside: Option<(DVec3, DVec3)>,
    last_key: u64,
    doc_key: u64,
    version: u64,
}

fn f3(v: DVec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

impl Scene {
    /// Another number for every document that was drawn.
    pub fn doc_key(&self) -> u64 {
        self.doc_key
    }

    pub fn built(&self, id: Id) -> Option<&Built> {
        self.built.get(&id)
    }

    /// Another of the open projects is shown from now on.
    pub fn show_project(&mut self, project: u64) {
        if project != self.project {
            let now = self.finders.remove(&project).unwrap_or_default();
            let before = std::mem::replace(&mut self.finder, now);
            if !before.is_empty() {
                self.finders.insert(self.project, before);
            }
            self.project = project;
            self.clash_key = None;
        }
    }

    /// A project was closed.
    pub fn forget_project(&mut self, project: u64) {
        self.finders.remove(&project);
        if project == self.project {
            (self.finder, self.clash_key) = (Finder::default(), None);
        }
    }

    /// Build every part that is new or has changed, and forget what is gone.
    pub fn build(&mut self, doc: &Document, fonts: &(dyn FontProvider + Sync)) {
        self.build_all(doc, key_of(doc), fonts);
    }

    fn build_all(&mut self, doc: &Document, doc_key: u64, fonts: &(dyn FontProvider + Sync)) {
        for b in self.built.values_mut() {
            b.frames = b.frames.saturating_add(1);
        }
        if self.built_for == Some(doc_key) {
            return;
        }
        self.built_for = Some(doc_key);
        let keys: Vec<(u64, u64)> = doc.parts.iter().map(|p| (key_of(&(&p.shape, &p.fill, &p.form)), if p.surfaces.is_empty() { 0 } else { key_of(&p.surfaces) })).collect();
        // What is no longer needed in its place may be needed in another.
        let stays: HashMap<Id, u64> = doc.parts.iter().zip(&keys).map(|(p, k)| (p.id, k.0)).collect();
        let mut there: HashMap<u64, Arc<Made>> = self.built.values().map(|b| (b.key, b.made.clone())).collect();
        let gone: Vec<Id> = self.built.iter().filter(|(id, b)| stays.get(id) != Some(&b.key)).map(|(id, _)| *id).collect();
        for id in gone {
            if let Some(b) = self.built.remove(&id) && b.frames >= STOOD && b.is_whole() {
                self.aside.insert(b.key, (b.made, self.version));
            }
        }
        // Each missing shape once, several at a time.
        let mut asked = HashSet::new();
        let missing: Vec<(&Part, u64)> = doc.parts.iter().zip(&keys).filter(|(p, k)| !self.built.contains_key(&p.id) && !there.contains_key(&k.0) && !self.aside.contains_key(&k.0) && asked.insert(k.0)).map(|(p, k)| (p, k.0)).collect();
        let made = gp_kernel::clash::in_parallel(missing.len(), |i| Arc::new(Made::of(missing[i].0, missing[i].1, fonts)));
        let mut took: HashMap<u64, f64> = made.iter().map(|m| (m.key, m.took)).collect();
        there.extend(made.into_iter().map(|m| (m.key, m)));
        for (part, (key, surfaces)) in doc.parts.iter().zip(keys) {
            if let Some(b) = self.built.get_mut(&part.id) {
                if b.painted.0 != surfaces {
                    b.painted = (surfaces, gp_kernel::surfaces::found(part, &b.made.mesh));
                }
                continue;
            }
            // What somebody came back to once is kept again, however soon they leave.
            let (made, frames) = match (there.get(&key), self.aside.remove(&key)) {
                (_, Some(a)) => (a.0, STOOD),
                (Some(made), None) => (made.clone(), 0),
                (None, None) => continue,
            };
            there.entry(key).or_insert_with(|| made.clone());
            self.news.push((part.id, took.remove(&key).unwrap_or(0.0)));
            let painted = (surfaces, gp_kernel::surfaces::found(part, &made.mesh));
            self.built.insert(part.id, Built { made, painted, look: None, frames });
        }
        self.boxes.borrow_mut().retain(|id, _| stays.contains_key(id));
        self.make_room();
    }

    /// Let go of the shapes that were not needed for longest.
    fn make_room(&mut self) {
        let mut left: usize = self.aside.values().map(|a| a.0.mesh.tris.len()).sum();
        while left > ASIDE {
            let Some(oldest) = self.aside.iter().min_by_key(|(_, a)| a.1).map(|(k, _)| *k) else { return };
            left -= self.aside.remove(&oldest).map_or(0, |a| a.0.mesh.tris.len());
        }
    }

    /// Bring the cache and the drawn geometry up to date with the document.
    pub fn refresh(&mut self, doc: &Document, fonts: &(dyn FontProvider + Sync), opts: &DrawOptions) {
        self.doc_key = key_of(doc);
        self.build_all(doc, self.doc_key, fonts);
        let mut h = DefaultHasher::new();
        (self.project, self.doc_key).hash(&mut h);
        opts.selection.hash(&mut h);
        opts.hover.hash(&mut h);
        opts.lit.hash(&mut h);
        opts.focus.hash(&mut h);
        opts.preview.as_ref().map(|p| p.number).hash(&mut h);
        opts.paint.as_ref().map(|p| p.number).hash(&mut h);
        (opts.show_grid, opts.show_edges, opts.check_clashes, opts.grid_step.to_bits(), opts.plate.map(f64::to_bits), opts.plates.0, opts.plates.1.to_bits(), opts.apart.to_bits(), opts.beside).hash(&mut h);
        let c = &opts.colors;
        [c.grid, c.grid_major, c.edge, c.beside, c.selected, c.hover, c.clash, c.axis_x, c.axis_y].hash(&mut h);
        let key = h.finish();
        if key == self.last_key && self.version > 0 {
            return;
        }
        self.last_key = key;
        self.apart = self.pulled(doc, opts.apart);
        // The mouse over a part or another selection moves nothing.
        // While something is held it may come a little later, when it takes
        // long: the hand must not feel it. Let go, it is exact again.
        let wait = opts.held && opts.check_clashes && self.clash_took.is_some_and(|(at, took)| took > SLOW_CLASH && at.elapsed() < took * 4);
        if self.clash_key != Some((self.doc_key, opts.check_clashes)) && wait {
            self.last_key = 0;
        } else if self.clash_key != Some((self.doc_key, opts.check_clashes)) {
            let began = std::time::Instant::now();
            self.clash_key = Some((self.doc_key, opts.check_clashes));
            self.clashes = if opts.check_clashes { self.overlaps(doc) } else { Vec::new() };
            self.clash_took = Some((std::time::Instant::now(), began.elapsed()));
        }

        self.version += 1;
        let mut g = Geometry { version: self.version, drawn: Vec::with_capacity(doc.parts.len() + 3) };
        if opts.show_grid {
            g.drawn.push(Drawn { lines: Some(Color32::default()), ..Drawn::of(self.plates(opts), DMat4::IDENTITY) });
        }
        if let Some(preview) = &opts.preview {
            g.drawn.push(Drawn { faces: Some(crate::render::Faces { alpha: 0.5, ghost: true, ..Default::default() }), lines: Some(opts.colors.selected), ..Drawn::of(preview.look.clone(), DMat4::IDENTITY) });
        }
        self.beside = self.stand_beside(doc, opts, &mut g);
        let replaced = |id: Id| opts.preview.as_ref().is_some_and(|p| p.replaced.contains(&id));
        let clashing: HashSet<Id> = self.clashes.iter().flat_map(|c| [c.a, c.b]).collect();
        for part in doc.parts.iter().filter(|p| p.visible && !replaced(p.id)) {
            let pose = self.pose(doc, part);
            let Some(b) = self.built.get_mut(&part.id) else { continue };
            let ghost = opts.focus.is_some_and(|f| f != part.id);
            let selected = !ghost && opts.selection.contains(&part.id);
            let lit = !ghost && opts.lit.contains(&part.id);
            // The first part selected is the one operations act on.
            let main = opts.selection.first() == Some(&part.id) && opts.selection.len() > 1;
            let clashing = clashing.contains(&part.id);
            let base = Color32::from_rgb(part.color[0], part.color[1], part.color[2]);
            let tint = if ghost {
                // Washed out toward the grid colour.
                (opts.colors.grid_major, 0.7)
            } else if main {
                (opts.colors.selected, 0.5)
            } else if selected {
                (opts.colors.selected, 0.28)
            } else if lit {
                (opts.colors.hover, 0.3)
            } else if opts.hover == Some(part.id) {
                (opts.colors.hover, 0.12)
            } else {
                (base, 0.0)
            };
            let alpha = match (ghost, part.see_through, selected) {
                (true, ..) => 0.16,
                (_, true, true) => 0.45,
                (_, true, false) => 0.28,
                _ => 1.0,
            };
            let paint = opts.paint.as_ref().filter(|p| p.part == part.id && !ghost);
            // A result over the whole part hides what is behind it.
            let result = paint.is_some_and(|p| p.all.is_some());
            let edge = if clashing {
                opts.colors.clash
            } else if selected {
                opts.colors.selected
            } else if lit {
                opts.colors.hover
            } else {
                opts.colors.edge
            };
            g.drawn.push(Drawn {
                faces: Some(crate::render::Faces { color: crate::skin::mix(base, tint.0, tint.1), tint, alpha, ghost: (ghost || part.see_through) && !result }),
                lines: (!ghost && (opts.show_edges || selected || clashing || lit)).then_some(edge),
                // In edit mode it is points and faces that are selected.
                mark: (selected && opts.focus.is_none()).then_some(opts.colors.selected),
                ..Drawn::of(b.drawn(part, paint), pose)
            });
        }
        self.geometry = Arc::new(g);
    }

    /// The parts that share space where they really stand.
    fn overlaps(&mut self, doc: &Document) -> Vec<Clash> {
        let bodies: Vec<Body> = doc
            .parts
            .iter()
            .filter(|p| p.visible && !p.shape.is_line())
            .filter_map(|p| {
                let shell = self.built.get(&p.id)?.shell.as_ref().ok()?.clone();
                Some(Body { id: p.id, shell, pose: doc.pose(p) })
            })
            .collect();
        self.finder.keep(|id| doc.part(id).is_some());
        let running = doc.on_wheels();
        self.finder.find_among(&bodies, 0.01, &|a, b| running.iter().any(|p| *p == [a, b] || *p == [b, a]))
    }

    /// The plates of the printer with their lines.
    fn plates(&mut self, opts: &DrawOptions) -> Arc<Look> {
        let mut h = DefaultHasher::new();
        (opts.grid_step.to_bits(), opts.plate.map(f64::to_bits), opts.plates.0, opts.plates.1.to_bits()).hash(&mut h);
        let c = &opts.colors;
        [c.grid, c.grid_major, c.axis_x, c.axis_y].hash(&mut h);
        let key = h.finish();
        if let Some((_, look)) = self.grid.as_ref().filter(|g| g.0 == key) {
            return look.clone();
        }
        let mut lines = Vec::new();
        grid(&mut lines, opts);
        let look = Arc::new(Look::new(Vec::new(), lines));
        self.grid = Some((key, look.clone()));
        look
    }

    /// The nearest part under a ray, with the world point that was hit. A
    /// see-through part is taken only when nothing else is there, so what
    /// is inside it can be reached. `locked` also takes locked parts.
    pub fn pick(&self, doc: &Document, origin: DVec3, dir: DVec3, locked: bool) -> Option<(Id, DVec3)> {
        self.pick_face(doc, origin, dir, locked).map(|b| (b.0, b.1))
    }

    /// The same, with the way the face that was hit looks.
    pub fn pick_face(&self, doc: &Document, origin: DVec3, dir: DVec3, locked: bool) -> Option<(Id, DVec3, DVec3)> {
        [false, true].into_iter().find_map(|see_through| self.nearest(doc, origin, dir, |p| p.see_through == see_through && (locked || !p.locked)))
    }

    fn nearest(&self, doc: &Document, origin: DVec3, dir: DVec3, take: impl Fn(&Part) -> bool) -> Option<(Id, DVec3, DVec3)> {
        let mut best: Option<(Id, DVec3, DVec3, f64)> = None;
        for part in doc.parts.iter().filter(|p| p.visible && take(p)) {
            let Some((b, shell)) = self.built.get(&part.id).and_then(|b| Some((b, b.shell.as_ref().ok()?))) else { continue };
            let pose = self.pose(doc, part);
            let inv = pose.inverse();
            let (lo, lf) = (inv.transform_point3(origin), inv.transform_point3(origin + dir * 200_000.0));
            // Most parts are passed by, and need not be prepared for it.
            if !passes(b.bounds, lo, lf) {
                continue;
            }
            if let Some((hit, normal)) = shell.skin().hit(lo, lf) {
                let world = pose.transform_point3(hit);
                let dist = (world - origin).dot(dir);
                if best.is_none_or(|b| dist < b.3) {
                    best = Some((part.id, world, pose.transform_vector3(normal), dist));
                }
            }
        }
        best.map(|b| (b.0, b.1, b.2))
    }

    /// Where a part is drawn: its place, or a way off when all is pulled apart.
    pub fn pose(&self, doc: &Document, part: &Part) -> DMat4 {
        let pose = doc.pose(part);
        self.apart.get(&part.id).map_or(pose, |v| DMat4::from_translation(*v) * pose)
    }

    /// Where that stands which shows how large the parts are.
    pub fn beside(&self) -> Option<(DVec3, DVec3)> {
        self.beside
    }

    fn stand_beside(&mut self, doc: &Document, opts: &DrawOptions, g: &mut Geometry) -> Option<(DVec3, DVec3)> {
        if opts.beside == Beside::Nothing {
            return None;
        }
        // Clear of what a form is about to make as well.
        let coming = opts.preview.as_ref().and_then(Preview::bounds);
        let there = match (self.seen(doc, None), coming) {
            (Some((lo, hi)), Some((a, b))) => Some((lo.min(a), hi.max(b))),
            (one, other) => one.or(other),
        };
        let at = opts.beside.place(there);
        if self.standing.as_ref().is_none_or(|s| s.0 != opts.beside) {
            let mesh = opts.beside.mesh();
            self.standing = Some((opts.beside, Arc::new(Look::new(faces(&mesh, |_| Own::None), lines(&mesh.feature_edges(SHARP), Own::None)))));
        }
        if let Some((_, look)) = &self.standing {
            g.drawn.push(Drawn {
                faces: Some(crate::render::Faces { color: opts.colors.beside, ..Default::default() }),
                lines: Some(opts.colors.edge),
                ..Drawn::of(look.clone(), DMat4::from_translation(at))
            });
        }
        let half = (opts.beside.size() / 2.0).with_z(0.0);
        Some((at - half, at + half + DVec3::Z * opts.beside.size().z))
    }

    /// How far each part is drawn from its place.
    fn pulled(&self, doc: &Document, share: f64) -> HashMap<Id, DVec3> {
        if share <= 0.0 {
            return HashMap::new();
        }
        let parts: Vec<(Id, Piece)> = doc.parts.iter().filter(|p| p.visible).filter_map(|p| {
            let (lo, hi) = self.bounds(doc, Some(&[p.id]))?;
            // A bolt is pulled out by its head.
            let bolt = matches!(&p.shape, Shape::Fastener(f) if matches!(f.kind, FastenerKind::Bolt { .. }));
            Some((p.id, Piece { lo, hi, out: bolt.then(|| doc.pose(p).transform_vector3(DVec3::Z)) }))
        }).collect();
        let pieces: Vec<Piece> = parts.iter().map(|p| p.1).collect();
        parts.iter().zip(shifts(&pieces)).map(|(p, v)| (p.0, v * share)).collect()
    }

    /// World-space corners of a part as it is drawn, for snapping.
    pub fn vertices<'a>(&'a self, doc: &'a Document, part: &'a Part) -> impl Iterator<Item = DVec3> + 'a {
        self.corners(part, self.pose(doc, part))
    }

    fn corners<'a>(&'a self, part: &Part, pose: DMat4) -> impl Iterator<Item = DVec3> + 'a {
        self.built
            .get(&part.id)
            .into_iter()
            .flat_map(move |b| b.mesh.positions.iter().map(move |p| pose.transform_point3(DVec3::from_array(*p))))
    }

    /// Bounding box of the given parts in world space, where they really are.
    pub fn bounds(&self, doc: &Document, ids: Option<&[Id]>) -> Option<(DVec3, DVec3)> {
        self.reach(doc, ids, |p| doc.pose(p))
    }

    /// The same, where they are drawn.
    pub fn seen(&self, doc: &Document, ids: Option<&[Id]>) -> Option<(DVec3, DVec3)> {
        self.reach(doc, ids, |p| self.pose(doc, p))
    }

    fn reach(&self, doc: &Document, ids: Option<&[Id]>, pose: impl Fn(&Part) -> DMat4) -> Option<(DVec3, DVec3)> {
        let mut all: Option<(DVec3, DVec3)> = None;
        for part in doc.parts.iter().filter(|p| p.visible && ids.is_none_or(|l| l.contains(&p.id))) {
            if let Some((lo, hi)) = self.boxed(part, pose(part)) {
                all = Some(all.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
            }
        }
        all
    }

    /// The box of a part that stands at `pose`. It is asked for many times
    /// in a frame, and goes over every corner of the part.
    fn boxed(&self, part: &Part, pose: DMat4) -> Option<(DVec3, DVec3)> {
        let key = self.built.get(&part.id).filter(|b| !b.mesh.positions.is_empty())?.key;
        if let Some(b) = self.boxes.borrow().get(&part.id).filter(|b| b.key == key && b.pose == pose) {
            return Some((b.lo, b.hi));
        }
        let (lo, hi) = self.corners(part, pose).fold((DVec3::MAX, DVec3::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        self.boxes.borrow_mut().insert(part.id, Boxed { key, pose, lo, hi });
        Some((lo, hi))
    }

    pub fn triangle_count(&self) -> usize {
        self.built.values().map(|b| b.mesh.tris.len()).sum()
    }
}

/// Does the way from one point to the other go through a box?
fn passes((lo, hi): (DVec3, DVec3), from: DVec3, to: DVec3) -> bool {
    let way = to - from;
    // A little wider, so that nothing is missed by rounding.
    let wide = DVec3::splat(1e-6 * (1.0 + (hi - lo).max_element()));
    let (lo, hi) = (lo - wide, hi + wide);
    let (mut enter, mut leave) = (0.0f64, 1.0f64);
    for i in 0..3 {
        if way[i].abs() < 1e-12 {
            if from[i] < lo[i] || from[i] > hi[i] {
                return false;
            }
            continue;
        }
        let (a, b) = ((lo[i] - from[i]) / way[i], (hi[i] - from[i]) / way[i]);
        enter = enter.max(a.min(b));
        leave = leave.min(a.max(b));
    }
    enter <= leave
}

fn grid(lines: &mut Vec<LineVertex>, opts: &DrawOptions) {
    // A damaged file may ask for any number of them.
    for plate in 0..opts.plates.0.clamp(1, 200) {
        one_plate(lines, opts, opts.plates.1 * plate as f64);
    }
}

fn one_plate(lines: &mut Vec<LineVertex>, opts: &DrawOptions, aside: f64) {
    // The plate of the chosen printer, with 10 mm major lines.
    let half = opts.plate.map(|v| v / 2.0);
    let step = if opts.grid_step >= 2.0 { opts.grid_step } else { 10.0 };
    let mut push = |a: [f64; 2], b: [f64; 2], c: Color32| {
        // Just below the plate so parts resting on it do not flicker.
        lines.push(LineVertex { pos: [(a[0] + aside) as f32, a[1] as f32, -0.01], color: Own::Plain(c).code() });
        lines.push(LineVertex { pos: [(b[0] + aside) as f32, b[1] as f32, -0.01], color: Own::Plain(c).code() });
    };
    let [x, y] = half;
    for (axis, reach) in half.into_iter().enumerate() {
        // A plate of any size from a damaged settings file still draws.
        let n = ((reach / step).floor() as i32).clamp(0, 4000);
        for i in -n..=n {
            let v = f64::from(i) * step;
            let c = if i % 5 == 0 { opts.colors.grid_major } else { opts.colors.grid };
            match (i, axis) {
                (0, 0) => push([0.0, -y], [0.0, y], opts.colors.axis_y),
                (0, _) => push([-x, 0.0], [x, 0.0], opts.colors.axis_x),
                (_, 0) => push([v, -y], [v, y], c),
                _ => push([-x, v], [x, v], c),
            }
        }
    }
    // The edge, which need not fall on a line of the grid.
    for (a, b) in [([-x, -y], [x, -y]), ([x, -y], [x, y]), ([x, y], [-x, y]), ([-x, y], [-x, -y])] {
        push(a, b, opts.colors.grid_major);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::tests::Bench;
    use gp_kernel::shape::Fill;
    use serde_json::json;

    fn made(b: &Bench, at: usize) -> Arc<Made> {
        b.app.scene.built(b.app.doc.parts[at].id).unwrap().made.clone()
    }

    #[test]
    fn a_shape_is_built_once_for_all_who_have_it() {
        let mut b = Bench::new("model-once");
        b.boxes(2);
        for _ in 0..8 {
            b.settle();
        }
        assert!(Arc::ptr_eq(&made(&b, 0), &made(&b, 1)), "two parts alike");
        let first = made(&b, 0);
        // Another project has other parts under the same numbers.
        b.app.new_tab(Document::default(), None);
        b.app.run_command("add_cylinder", json!({"diameter": 8, "height": 10})).unwrap();
        b.settle();
        assert!(!Arc::ptr_eq(&first, &made(&b, 0)));
        for _ in 0..3 {
            b.app.switch_tab(0);
            b.frame(Vec::new());
            assert!(Arc::ptr_eq(&first, &made(&b, 0)), "back in the first one");
            b.app.switch_tab(1);
            b.frame(Vec::new());
        }
        b.app.switch_tab(0);
        b.settle();
        // Changed, and taken back.
        b.app.doc.parts[0].shape = Shape::Box { size: [3.0, 4.0, 5.0] };
        b.settle();
        assert!(!Arc::ptr_eq(&first, &made(&b, 0)) && Arc::ptr_eq(&first, &made(&b, 1)));
        assert!((b.app.scene.built(b.app.doc.parts[0].id).unwrap().report.volume - 60.0).abs() < 1e-6);
        b.app.undo();
        b.settle();
        assert!(Arc::ptr_eq(&first, &made(&b, 0)), "after undo");
    }

    #[test]
    fn steps_of_a_movement_are_not_kept_and_what_is_kept_has_an_end() {
        let mut doc = Document::default();
        let id = doc.add(Shape::Box { size: [1.0; 3] }, Fill::Solid, Default::default());
        let fonts = gp_kernel::text::NoFonts;
        let mut scene = Scene::default();
        for i in 1..50 {
            doc.part_mut(id).unwrap().shape = Shape::Box { size: [f64::from(i); 3] };
            scene.build(&doc, &fonts);
        }
        assert!(scene.aside.is_empty());
        (0..STOOD).for_each(|_| scene.build(&doc, &fonts));
        doc.part_mut(id).unwrap().shape = Shape::Box { size: [99.0; 3] };
        scene.build(&doc, &fonts);
        assert_eq!(scene.aside.len(), 1);
    }

    #[test]
    fn a_painted_surface_has_its_own_colour_in_what_is_drawn() {
        let mut b = Bench::new("model-paint");
        b.boxes(1);
        b.settle();
        let id = b.app.doc.parts[0].id;
        let plain = b.app.scene.geometry.drawn.iter().map(|d| d.look.clone()).find(|l| l.tris.len() == 36).unwrap();
        assert!(plain.tris.iter().all(|v| v.color[3] == 0));
        let faces = Arc::new(HashMap::from([(3usize, Color32::RED)]));
        let paint = Paint { number: 7, part: id, all: None, faces };
        let part = b.app.doc.parts[0].clone();
        let built = b.app.scene.built.get_mut(&id).unwrap();
        let look = built.drawn(&part, Some(&paint));
        let red: Vec<usize> = (0..36).filter(|i| look.tris[*i].color == [255, 0, 0, 255]).collect();
        assert_eq!(red, [9, 10, 11]);
        assert!(Arc::ptr_eq(&look, &built.drawn(&part, Some(&paint))) && Arc::ptr_eq(&plain, &built.drawn(&part, None)));
    }

    #[test]
    fn a_box_is_passed_by_or_not() {
        let b = (DVec3::ZERO, DVec3::splat(10.0));
        assert!(passes(b, DVec3::new(5.0, 5.0, 50.0), DVec3::new(5.0, 5.0, -50.0)));
        assert!(passes(b, DVec3::new(10.0, 5.0, 50.0), DVec3::new(10.0, 5.0, -50.0)), "along a side");
        assert!(!passes(b, DVec3::new(11.0, 5.0, 50.0), DVec3::new(11.0, 5.0, -50.0)));
        assert!(!passes(b, DVec3::new(5.0, 5.0, 50.0), DVec3::new(5.0, 5.0, 20.0)), "it ends before");
        assert!(passes(b, DVec3::splat(5.0), DVec3::splat(6.0)), "inside");
    }
}
