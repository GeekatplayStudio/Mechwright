//! Built solids for the document's parts, kept until a part changes, and the
//! geometry the viewport draws from them.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, OnceLock};

use eframe::egui::Color32;
use gp_kernel::apart::{Piece, shifts};
use gp_kernel::fasteners::FastenerKind;
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::shape::Shape;
use gp_kernel::clash::{Body, Finder, Skin};
use gp_kernel::scene::{Clash, Document, Id, Part};
use gp_kernel::text::FontProvider;
use gp_kernel::{MeshReport, Solid, TriMesh};

use crate::beside::Beside;
use crate::render::{Geometry, LineVertex, Vertex};

pub struct Built {
    key: u64,
    /// Milliseconds it took to build.
    pub took: f64,
    pub solid: Result<Arc<Solid>, String>,
    /// Its surface, prepared for collision checks when first needed.
    skin: OnceLock<Arc<Skin>>,
    pub mesh: TriMesh,
    edges: Vec<[[f64; 3]; 2]>,
    pub report: MeshReport,
    /// The middle of its box, in the part's own axes.
    pub centre: DVec3,
    /// The triangles of each surface with a filament of its own, and for
    /// which surfaces they were looked up.
    painted: (u64, Vec<Option<Vec<usize>>>),
}

impl Built {
    /// Changes whenever the part's shape or fill does.
    pub fn key(&self) -> u64 {
        self.key
    }

    /// The triangles of each painted surface; none for one that is gone.
    pub fn painted(&self) -> &[Option<Vec<usize>>] {
        &self.painted.1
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

fn hash_of(value: &impl serde::Serialize) -> u64 {
    let mut h = DefaultHasher::new();
    serde_json::to_string(value).unwrap_or_default().hash(&mut h);
    h.finish()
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
    tris: Arc<Vec<Vertex>>,
    edges: Arc<Vec<[f32; 3]>>,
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
            let mut color = rgba(Color32::from_rgb(part.color[0], part.color[1], part.color[2]));
            color[3] = 0.5;
            let painted = paints(part, &gp_kernel::surfaces::found(part, &mesh));
            for (i, t) in mesh.tris.iter().enumerate() {
                let color = painted.get(&i).map_or(color, |c| {
                    let c = rgba(*c);
                    [c[0], c[1], c[2], color[3]]
                });
                let p = t.map(|i| pose.transform_point3(mesh.p(i)));
                let normal = f3((p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero());
                for v in p {
                    lo = lo.min(v);
                    hi = hi.max(v);
                    tris.push(Vertex { pos: f3(v), normal, color });
                }
            }
            edges.extend(mesh.feature_edges(28.0).into_iter().flatten().map(|v| f3(pose.transform_point3(DVec3::from_array(v)))));
        }
        let replaced = before.parts.iter().filter(|p| after.part(p.id).is_none_or(|now| !same(now))).map(|p| p.id).collect();
        Ok(Preview {
            number: NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            replaced: Arc::new(replaced),
            bounds: (!tris.is_empty()).then_some((lo, hi)),
            tris: Arc::new(tris),
            edges: Arc::new(edges),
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
    /// How far the parts are pulled apart to be looked at, 0 to 1.
    pub apart: f64,
    /// What stands beside the parts to show how large they are.
    pub beside: Beside,
    pub colors: ViewColors,
}

#[derive(Default)]
pub struct Scene {
    built: HashMap<Id, Built>,
    pub geometry: Arc<Geometry>,
    pub clashes: Vec<Clash>,
    /// Parts built since this was last emptied, with the milliseconds each took.
    pub news: Vec<(Id, f64)>,
    finder: Finder,
    /// How far each part is drawn from its place, when they are pulled apart.
    apart: HashMap<Id, DVec3>,
    /// The box of what stands beside the parts.
    beside: Option<(DVec3, DVec3)>,
    last_key: u64,
    doc_key: u64,
    version: u64,
}

fn rgba(c: Color32) -> [f32; 4] {
    [f32::from(c.r()) / 255.0, f32::from(c.g()) / 255.0, f32::from(c.b()) / 255.0, 1.0]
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

    /// Build every part that is new or has changed, and forget what is gone.
    pub fn build(&mut self, doc: &Document, fonts: &dyn FontProvider) {
        self.built.retain(|id, _| doc.part(*id).is_some());
        for part in &doc.parts {
            let key = hash_of(&(&part.shape, &part.fill, &part.form));
            let surfaces = if part.surfaces.is_empty() { 0 } else { hash_of(&part.surfaces) };
            if let Some(b) = self.built.get_mut(&part.id).filter(|b| b.key == key) {
                if b.painted.0 != surfaces {
                    b.painted = (surfaces, gp_kernel::surfaces::found(part, &b.mesh));
                }
                continue;
            }
            let began = std::time::Instant::now();
            let solid = part.solid(fonts).map(Arc::new).map_err(|e| e.to_string());
            let mesh = solid.as_ref().map(|s| s.mesh()).unwrap_or_default();
            let edges = mesh.feature_edges(28.0);
            let report = mesh.report();
            let (lo, hi) = mesh.positions.iter().map(|p| DVec3::from_array(*p)).fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
            let centre = if mesh.positions.is_empty() { DVec3::ZERO } else { (lo + hi) / 2.0 };
            let took = began.elapsed().as_secs_f64() * 1000.0;
            self.news.push((part.id, took));
            let painted = (surfaces, gp_kernel::surfaces::found(part, &mesh));
            self.built.insert(part.id, Built { key, took, solid, skin: OnceLock::new(), mesh, edges, report, centre, painted });
        }
    }

    /// Bring the cache and the drawn geometry up to date with the document.
    pub fn refresh(&mut self, doc: &Document, fonts: &dyn FontProvider, opts: &DrawOptions) {
        self.build(doc, fonts);
        let mut h = DefaultHasher::new();
        self.doc_key = hash_of(doc);
        self.doc_key.hash(&mut h);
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

        self.clashes = if opts.check_clashes {
            let bodies: Vec<Body> = doc
                .parts
                .iter()
                .filter(|p| p.visible && !p.shape.is_line())
                .filter_map(|p| {
                    let b = self.built.get(&p.id)?;
                    let solid = b.solid.as_ref().ok()?.clone();
                    let skin = b.skin.get_or_init(|| Arc::new(Skin::new(&b.mesh))).clone();
                    Some(Body { id: p.id, solid, skin, pose: doc.pose(p) })
                })
                .collect();
            self.finder.keep(|id| doc.part(id).is_some());
            let running = doc.on_wheels();
            self.finder.find(&bodies, 0.01, &|a, b| running.iter().any(|p| *p == [a, b] || *p == [b, a]))
        } else {
            Vec::new()
        };

        self.version += 1;
        let mut g = Geometry { version: self.version, ..Default::default() };
        if opts.show_grid {
            grid(&mut g.lines, opts);
        }
        if let Some(preview) = &opts.preview {
            g.ghosts.extend_from_slice(&preview.tris);
            let color = rgba(opts.colors.selected);
            g.lines.extend(preview.edges.iter().map(|pos| LineVertex { pos: *pos, color }));
        }
        self.beside = self.stand_beside(doc, opts, &mut g);
        let replaced = |id: Id| opts.preview.as_ref().is_some_and(|p| p.replaced.contains(&id));
        for part in doc.parts.iter().filter(|p| p.visible && !replaced(p.id)) {
            let Some(b) = self.built.get(&part.id) else { continue };
            let pose = self.pose(doc, part);
            let ghost = opts.focus.is_some_and(|f| f != part.id);
            let selected = !ghost && opts.selection.contains(&part.id);
            let lit = !ghost && opts.lit.contains(&part.id);
            // The first part selected is the one operations act on.
            let main = opts.selection.first() == Some(&part.id) && opts.selection.len() > 1;
            let clashing = self.clashes.iter().any(|c| c.a == part.id || c.b == part.id);
            let base = Color32::from_rgb(part.color[0], part.color[1], part.color[2]);
            let shade = |base: Color32| {
                let face = if main {
                    crate::skin::mix(base, opts.colors.selected, 0.5)
                } else if selected {
                    crate::skin::mix(base, opts.colors.selected, 0.28)
                } else if lit {
                    crate::skin::mix(base, opts.colors.hover, 0.3)
                } else if opts.hover == Some(part.id) {
                    crate::skin::mix(base, opts.colors.hover, 0.12)
                } else {
                    base
                };
                let mut color = rgba(face);
                if ghost {
                    // Washed out toward the grid colour and mostly transparent.
                    color = rgba(crate::skin::mix(base, opts.colors.grid_major, 0.7));
                    color[3] = 0.16;
                } else if part.see_through {
                    color[3] = if selected { 0.45 } else { 0.28 };
                }
                color
            };
            let color = shade(base);
            let painted = paints(part, &b.painted.1);
            let out = if ghost || part.see_through { &mut g.ghosts } else { &mut g.tris };
            let paint = opts.paint.as_ref().filter(|p| p.part == part.id && !ghost);
            if let Some(all) = paint.and_then(|p| p.all.as_ref()) {
                for t in all.iter() {
                    let p = t.map(|c| pose.transform_point3(c.0));
                    let n = f3((p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero());
                    g.tris.extend([0, 1, 2].map(|k| Vertex { pos: f3(p[k]), normal: n, color: rgba(t[k].1) }));
                }
            } else {
                for (i, t) in b.mesh.tris.iter().enumerate() {
                    let p = t.map(|i| pose.transform_point3(b.mesh.p(i)));
                    let n = f3((p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero());
                    let own = || painted.get(&i).map_or(color, |c| shade(*c));
                    let color = paint.and_then(|p| p.faces.get(&i)).map_or_else(own, |c| rgba(*c));
                    out.extend(p.map(|v| Vertex { pos: f3(v), normal: n, color }));
                }
            }
            if ghost {
                continue;
            }
            // In edit mode it is points and faces that are selected.
            if selected && opts.focus.is_none() {
                let color = rgba(opts.colors.selected);
                g.marked.extend(b.mesh.tris.iter().flat_map(|t| t.map(|i| Vertex { pos: f3(pose.transform_point3(b.mesh.p(i))), normal: [0.0; 3], color })));
            }
            if opts.show_edges || selected || clashing || lit {
                let edge = rgba(if clashing {
                    opts.colors.clash
                } else if selected {
                    opts.colors.selected
                } else if lit {
                    opts.colors.hover
                } else {
                    opts.colors.edge
                });
                for e in &b.edges {
                    for v in e {
                        g.lines.push(LineVertex { pos: f3(pose.transform_point3(DVec3::from_array(*v))), color: edge });
                    }
                }
            }
        }
        self.geometry = Arc::new(g);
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
            let Some(Ok(solid)) = self.built.get(&part.id).map(|b| b.solid.as_ref()) else { continue };
            let pose = self.pose(doc, part);
            let inv = pose.inverse();
            let (lo, lf) = (inv.transform_point3(origin), inv.transform_point3(origin + dir * 200_000.0));
            if let Some((hit, normal)) = solid.ray_cast(lo, lf) {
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

    fn stand_beside(&self, doc: &Document, opts: &DrawOptions, g: &mut Geometry) -> Option<(DVec3, DVec3)> {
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
        let mesh = opts.beside.mesh();
        let (color, edge) = (rgba(opts.colors.beside), rgba(opts.colors.edge));
        for t in &mesh.tris {
            let p = t.map(|i| mesh.p(i) + at);
            let normal = f3((p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero());
            g.tris.extend(p.map(|v| Vertex { pos: f3(v), normal, color }));
        }
        g.lines.extend(mesh.feature_edges(28.0).into_iter().flatten().map(|v| LineVertex { pos: f3(DVec3::from_array(v) + at), color: edge }));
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
        let mut any = false;
        let (mut lo, mut hi) = (DVec3::MAX, DVec3::MIN);
        for part in doc.parts.iter().filter(|p| p.visible && ids.is_none_or(|l| l.contains(&p.id))) {
            for v in self.corners(part, pose(part)) {
                lo = lo.min(v);
                hi = hi.max(v);
                any = true;
            }
        }
        any.then_some((lo, hi))
    }

    pub fn triangle_count(&self) -> usize {
        self.built.values().map(|b| b.mesh.tris.len()).sum()
    }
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
        lines.push(LineVertex { pos: [(a[0] + aside) as f32, a[1] as f32, -0.01], color: rgba(c) });
        lines.push(LineVertex { pos: [(b[0] + aside) as f32, b[1] as f32, -0.01], color: rgba(c) });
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
