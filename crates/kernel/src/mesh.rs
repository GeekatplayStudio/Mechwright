//! Solids and the plain triangle meshes handed to the renderer and exporters.

use std::collections::HashMap;

use glam::{DMat4, DVec3};
use manifold_rust::linalg::{Mat3x4, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Error as MError, OpType};

use crate::{KernelError, Result};

pub(crate) fn v3(v: DVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

pub(crate) fn dv3(v: Vec3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

/// A closed, manifold solid.
#[derive(Clone)]
pub struct Solid(pub(crate) Manifold);

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BoolOp {
    Add,
    Subtract,
    Intersect,
}

impl Solid {
    /// Wrap a library result, turning its error state into ours.
    pub(crate) fn checked(m: Manifold) -> Result<Self> {
        match m.status() {
            MError::NoError => {}
            MError::InvalidConstruction => {
                return Err(KernelError::InvalidDimension("shape has no volume".into()));
            }
            e => return Err(KernelError::Internal(format!("{e:?}"))),
        }
        if m.is_empty() {
            return Err(KernelError::Empty);
        }
        Ok(Self(m))
    }

    /// Build a solid from a plain triangle mesh, for parts that are edited
    /// as meshes. The mesh must already be a closed, consistently wound
    /// surface with shared vertices (see `edit::weld` for raw imports).
    pub fn from_mesh(mesh: &TriMesh) -> Result<Solid> {
        let bad = |s: &str| Err(KernelError::InvalidDimension(s.into()));
        if mesh.tris.is_empty() {
            return bad("the mesh has no triangles");
        }
        let count = mesh.positions.len() as u32;
        if mesh.tris.iter().flatten().any(|&i| i >= count)
            || mesh.positions.iter().flatten().any(|c| !c.is_finite())
        {
            return bad("the mesh refers to points that do not exist; import it again");
        }
        let r = mesh.report();
        if r.open_edges > 0 || r.non_manifold_edges > 0 {
            return bad("the mesh is not a closed surface; repair its holes and doubled faces first");
        }
        let size = r.size.iter().cloned().fold(0.0, f64::max);
        if r.volume <= 1e-12 * size.powi(3) {
            return bad("the mesh encloses no volume (it is flat or inside out)");
        }
        crate::guarded(|| {
            let gl = manifold_rust::types::MeshGL64 {
                num_prop: 3,
                vert_properties: mesh.positions.iter().flatten().copied().collect(),
                tri_verts: mesh.tris.iter().flatten().map(|&i| i as u64).collect(),
                ..Default::default()
            };
            Solid::checked(Manifold::from_mesh_gl64(&gl))
        })
    }

    pub fn boolean(&self, other: &Solid, op: BoolOp) -> Result<Solid> {
        let op = match op {
            BoolOp::Add => OpType::Add,
            BoolOp::Subtract => OpType::Subtract,
            BoolOp::Intersect => OpType::Intersect,
        };
        Solid::checked(self.0.boolean(&other.0, op))
    }

    /// The separate bodies this solid is made of: one entry for an ordinary
    /// part, several when it holds pieces that do not touch.
    pub fn pieces(&self) -> Vec<Solid> {
        self.0.decompose().into_iter().filter(|m| !m.is_empty()).map(Solid).collect()
    }

    /// Like [`Solid::boolean`], but an empty result is `None`, not an error.
    pub fn intersection_opt(&self, other: &Solid) -> Option<Solid> {
        let m = self.0.intersection(&other.0);
        (m.status() == MError::NoError && !m.is_empty()).then(|| Solid(m))
    }

    /// The solid made larger by `by` mm all round, for cutting a pocket
    /// with clearance. Corners come out faceted, not round.
    pub fn grown(&self, by: f64) -> Result<Solid> {
        if by <= 0.0 {
            return Ok(self.clone());
        }
        crate::guarded(|| {
            // A faceted ball is nearer the middle on its flats than at its
            // corners: size it by the flats, so the gap is never under `by`.
            let ball = Solid(Manifold::sphere(1.0, 12));
            let mesh = ball.mesh();
            let inner = mesh.tris.iter().map(|t| mesh.face_normal(*t).dot(mesh.p(t[0])).abs()).fold(1.0, f64::min);
            let r = by / inner.max(0.5);
            Solid::checked(self.0.minkowski_sum(&ball.0.scale(Vec3::new(r, r, r))))
        })
    }

    /// Cut in two by a plane: (the piece on the side `normal` points to,
    /// the piece behind it). A side with nothing on it is `None`.
    pub fn split(&self, normal: DVec3, offset: f64) -> (Option<Solid>, Option<Solid>) {
        let (a, b) = self.0.split_by_plane(v3(normal), offset);
        (Solid::checked(a).ok(), Solid::checked(b).ok())
    }

    pub fn transformed(&self, m: &DMat4) -> Solid {
        let c = m.to_cols_array_2d();
        let col = |i: usize| Vec3::new(c[i][0], c[i][1], c[i][2]);
        Solid(self.0.transform(&Mat3x4 { x: col(0), y: col(1), z: col(2), w: col(3) }))
    }

    pub fn translated(&self, by: DVec3) -> Solid {
        Solid(self.0.translate(v3(by)))
    }

    pub fn volume(&self) -> f64 {
        self.0.volume()
    }

    pub fn surface_area(&self) -> f64 {
        self.0.surface_area()
    }

    pub fn bounds(&self) -> (DVec3, DVec3) {
        let b = self.0.bounding_box();
        (dv3(b.min), dv3(b.max))
    }

    pub fn triangle_count(&self) -> usize {
        self.0.num_tri()
    }

    /// Smallest distance between the two surfaces, capped at `search`.
    /// Zero when they touch or overlap.
    pub fn min_gap(&self, other: &Solid, search: f64) -> f64 {
        self.0.min_gap(&other.0, search)
    }

    /// First hit of the segment `from`→`to`: (position, face normal).
    pub fn ray_cast(&self, from: DVec3, to: DVec3) -> Option<(DVec3, DVec3)> {
        self.0
            .ray_cast(v3(from), v3(to))
            .first()
            .map(|h| (dv3(h.position), dv3(h.normal)))
    }

    /// Points closer than this, in millimetres, are one point in a file for
    /// printing: a thousandth of the finest step any printer takes.
    pub const PRINT_TOLERANCE: f64 = 1e-6;

    /// Detail finer than this, in mm, is left out of files: a tenth of what
    /// the finest printer can place.
    pub const PRINT_DETAIL: f64 = 1e-3;

    /// The mesh to write to a file. Cutting and joining leave points a
    /// billionth of a millimetre apart, and with them triangles of no
    /// area: still a closed surface, but slicers keep places as 32-bit
    /// numbers, in which those points fall together and leave faults. Here
    /// they are merged, and every place is already a 32-bit number, so what
    /// is checked is what the slicer sees.
    pub fn print_mesh(&self) -> TriMesh {
        let mesh = self.mesh();
        let volume = self.0.volume();
        // Tidying must never cost a closed surface or change the part, so a
        // step is kept only if the result is still the same solid.
        let allowed = self.0.surface_area() * Self::PRINT_DETAIL + 1e-6 * volume.abs();
        let good = |m: &TriMesh| {
            let r = m.report();
            r.is_printable() && (r.volume - volume).abs() <= allowed
        };
        let simpler = self.0.simplify(Self::PRINT_DETAIL);
        let simpler = (simpler.status() == MError::NoError && !simpler.is_empty()).then(|| Solid(simpler).mesh());
        for from in simpler.iter().chain([&mesh]) {
            for merge in [1e-4, 1e-5, Self::PRINT_TOLERANCE] {
                let tidy = from.welded(merge).in_file_numbers();
                let tidy = tidy.without_films().without_flat_triangles(1e-4).without_films().separated().without_crumbs();
                if good(&tidy) {
                    let apart = tidy.pinches_apart(Self::PRINT_DETAIL * 2.0);
                    return if good(&apart) { apart } else { tidy };
                }
            }
        }
        mesh
    }

    pub fn mesh(&self) -> TriMesh {
        let gl = self.0.get_mesh_gl64(-1);
        let stride = (gl.num_prop as usize).max(3);
        let positions = gl
            .vert_properties
            .chunks_exact(stride)
            .map(|c| [c[0], c[1], c[2]])
            .collect();
        let tris = gl
            .tri_verts
            .chunks_exact(3)
            .map(|t| [t[0] as u32, t[1] as u32, t[2] as u32])
            .collect();
        TriMesh { positions, tris }
    }
}

/// Indexed triangle mesh, counter-clockwise when seen from outside.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TriMesh {
    pub positions: Vec<[f64; 3]>,
    pub tris: Vec<[u32; 3]>,
}

/// Result of checking a mesh for printability.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshReport {
    pub vertices: usize,
    pub triangles: usize,
    /// Edges used by only one triangle (holes in the surface).
    pub open_edges: usize,
    /// Edges shared by more than two triangles, or wound inconsistently.
    pub non_manifold_edges: usize,
    /// Triangles with (nearly) no area.
    pub degenerate_triangles: usize,
    pub volume: f64,
    pub size: [f64; 3],
}

impl MeshReport {
    /// Closed, consistently wound and enclosing positive volume.
    pub fn is_printable(&self) -> bool {
        self.triangles > 0
            && self.open_edges == 0
            && self.non_manifold_edges == 0
            && self.volume > 0.0
    }
}

impl TriMesh {
    pub fn p(&self, i: u32) -> DVec3 {
        DVec3::from_array(self.positions[i as usize])
    }

    pub fn face_normal(&self, t: [u32; 3]) -> DVec3 {
        let (a, b, c) = (self.p(t[0]), self.p(t[1]), self.p(t[2]));
        (b - a).cross(c - a).normalize_or_zero()
    }

    pub fn append(&mut self, other: &TriMesh) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.tris
            .extend(other.tris.iter().map(|t| [t[0] + base, t[1] + base, t[2] + base]));
    }

    /// Independent check that does not trust the boolean library: every
    /// directed edge must be matched by exactly one opposite edge.
    pub fn report(&self) -> MeshReport {
        let mut degenerate = 0;
        let mut volume = 0.0;
        let (mut lo, mut hi) = (DVec3::MAX, DVec3::MIN);
        for p in &self.positions {
            let p = DVec3::from_array(*p);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let scale = if self.positions.is_empty() { 1.0 } else { (hi - lo).max_element().max(1e-9) };
        for t in &self.tris {
            let (a, b, c) = (self.p(t[0]), self.p(t[1]), self.p(t[2]));
            if (b - a).cross(c - a).length() < 1e-12 * scale * scale {
                degenerate += 1;
            }
            volume += a.dot(b.cross(c)) / 6.0;
        }
        let mut open = 0usize;
        let mut bad = 0usize;
        let (from, sides) = self.sides();
        for point in 0..self.positions.len() {
            let mut rest = &sides[from[point] as usize..from[point + 1] as usize];
            while let Some(first) = rest.first() {
                let same = rest.iter().take_while(|s| s.0 == first.0).count();
                let up = rest[..same].iter().filter(|s| s.1 & 1 == 1).count();
                let down = same - up;
                if first.0 as usize == point {
                    // A side from a point to itself is its own way back.
                    bad += usize::from(same > 1);
                } else {
                    // Each direction that is there is looked at on its own.
                    for (n, back) in [(up, down), (down, up)] {
                        if n > 1 || n == 1 && back > 1 {
                            bad += 1;
                        } else if n == 1 && back == 0 {
                            open += 1;
                        }
                    }
                }
                rest = &rest[same..];
            }
        }
        MeshReport {
            vertices: self.positions.len(),
            triangles: self.tris.len(),
            open_edges: open,
            // Each bad edge was seen from both directions.
            non_manifold_edges: bad.div_ceil(2),
            degenerate_triangles: degenerate,
            volume,
            size: if self.positions.is_empty() { [0.0; 3] } else { (hi - lo).to_array() },
        }
    }

    /// The sides of all triangles, those at one point together: where the
    /// sides of each point begin, and for every side the point at its other
    /// end, which has the higher number, then twice the number of its
    /// triangle, plus one when it runs from the lower number to the higher.
    /// Sides between the same two points stand together, in the order of
    /// their triangles. The points are numbered, so nothing is searched for:
    /// several times quicker than a table of sides.
    fn sides(&self) -> (Vec<u32>, Vec<(u32, u32)>) {
        let mut from = vec![0u32; self.positions.len() + 1];
        for t in &self.tris {
            for k in 0..3 {
                from[t[k].min(t[(k + 1) % 3]) as usize + 1] += 1;
            }
        }
        for i in 1..from.len() {
            from[i] += from[i - 1];
        }
        let mut next = from.clone();
        let mut sides = vec![(0u32, 0u32); self.tris.len() * 3];
        for (i, t) in self.tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let place = &mut next[a.min(b) as usize];
                sides[*place as usize] = (a.max(b), (i as u32) << 1 | u32::from(a < b));
                *place += 1;
            }
        }
        for point in 0..self.positions.len() {
            let own = &mut sides[from[point] as usize..from[point + 1] as usize];
            if own.windows(2).any(|w| w[0].0 > w[1].0) {
                own.sort_by_key(|s| s.0);
            }
        }
        (from, sides)
    }

    /// The mesh with points no further apart than `tolerance` made one
    /// point, and the triangles that closes up removed.
    pub fn welded(&self, tolerance: f64) -> TriMesh {
        use std::collections::HashMap;
        fn root(parent: &mut [u32], mut i: u32) -> u32 {
            while parent[i as usize] != i {
                parent[i as usize] = parent[parent[i as usize] as usize];
                i = parent[i as usize];
            }
            i
        }
        let cell = |p: &[f64; 3]| p.map(|c| (c / tolerance).floor() as i64);
        let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        for (i, p) in self.positions.iter().enumerate() {
            grid.entry(cell(p)).or_default().push(i as u32);
        }
        let mut parent: Vec<u32> = (0..self.positions.len() as u32).collect();
        for (i, p) in self.positions.iter().enumerate() {
            let c = cell(p);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let Some(near) = grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) else { continue };
                        for &j in near {
                            if j as usize > i && (self.p(j) - self.p(i as u32)).length() <= tolerance {
                                let (a, b) = (root(&mut parent, i as u32), root(&mut parent, j));
                                parent[a.max(b) as usize] = a.min(b);
                            }
                        }
                    }
                }
            }
        }
        let mut new_index = vec![u32::MAX; self.positions.len()];
        let mut out = TriMesh::default();
        for t in &self.tris {
            let t = t.map(|i| root(&mut parent, i));
            if t[0] == t[1] || t[1] == t[2] || t[2] == t[0] {
                continue;
            }
            out.tris.push(t.map(|i| {
                if new_index[i as usize] == u32::MAX {
                    new_index[i as usize] = out.positions.len() as u32;
                    out.positions.push(self.positions[i as usize]);
                }
                new_index[i as usize]
            }));
        }
        out
    }

    /// The mesh with its flat triangles gone: one whose third point lies on
    /// its longest side has no area, and is removed by turning that side to
    /// run from the point to the far corner of the triangle next door.
    /// Points stay where they are.
    pub fn without_flat_triangles(&self, height: f64) -> TriMesh {
        use std::collections::HashMap;
        let mut out = self.clone();
        let flat = |m: &TriMesh, t: [u32; 3]| {
            let (a, b, c) = (m.p(t[0]), m.p(t[1]), m.p(t[2]));
            let longest = (b - a).length().max((c - b).length()).max((a - c).length());
            longest <= 0.0 || (b - a).cross(c - a).length() / longest < height
        };
        for _ in 0..4 {
            // Each directed side, and the triangle and corner it starts at.
            let mut side: HashMap<(u32, u32), (usize, usize)> = HashMap::new();
            for (i, t) in out.tris.iter().enumerate() {
                for k in 0..3 {
                    side.insert((t[k], t[(k + 1) % 3]), (i, k));
                }
            }
            let mut touched = vec![false; out.tris.len()];
            let mut changed = false;
            for i in 0..out.tris.len() {
                let t = out.tris[i];
                if touched[i] || !flat(&out, t) {
                    continue;
                }
                // The longest side runs a -> b; c is the point lying on it.
                let k = (0..3)
                    .max_by(|&x, &y| {
                        let len = |k: usize| (out.p(t[(k + 1) % 3]) - out.p(t[k])).length();
                        len(x).total_cmp(&len(y))
                    })
                    .unwrap_or(0);
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let Some(&(j, kj)) = side.get(&(b, a)) else { continue };
                let d = out.tris[j][(kj + 2) % 3];
                // Turning the side must not make a side that is already there.
                if touched[j] || j == i || d == c || side.contains_key(&(c, d)) || side.contains_key(&(d, c)) {
                    continue;
                }
                let (first, second) = ([a, d, c], [d, b, c]);
                if flat(&out, first) || flat(&out, second) {
                    continue;
                }
                out.tris[i] = first;
                out.tris[j] = second;
                touched[i] = true;
                touched[j] = true;
                changed = true;
            }
            if !changed {
                break;
            }
        }
        out
    }

    /// The mesh with its places as a file holds them, in 32-bit numbers, and
    /// the points that makes one merged.
    fn in_file_numbers(&self) -> TriMesh {
        let rounded = TriMesh { positions: self.positions.iter().map(|p| p.map(|c| f64::from(c as f32) + 0.0)).collect(), tris: self.tris.clone() };
        rounded.merged()
    }

    /// The mesh with points at exactly the same place made one, and the
    /// triangles that closes up removed.
    pub fn merged(&self) -> TriMesh {
        let mut index: HashMap<[u64; 3], u32> = HashMap::new();
        let mut out = TriMesh::default();
        for t in &self.tris {
            let t = t.map(|i| {
                let p = self.positions[i as usize].map(|c| c + 0.0);
                *index.entry(p.map(f64::to_bits)).or_insert_with(|| {
                    out.positions.push(p);
                    out.positions.len() as u32 - 1
                })
            });
            if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                out.tris.push(t);
            }
        }
        out
    }

    /// The mesh without films of no thickness: two faces lying back to back
    /// on the same three points enclose nothing, and both go.
    pub fn without_films(&self) -> TriMesh {
        let key = |t: &[u32; 3]| {
            let mut k = *t;
            k.sort_unstable();
            // Whether the corners run up in number or down.
            let up = [[k[0], k[1], k[2]], [k[1], k[2], k[0]], [k[2], k[0], k[1]]].contains(t);
            (k, up)
        };
        let mut faces: HashMap<[u32; 3], (Vec<usize>, Vec<usize>)> = HashMap::new();
        for (i, t) in self.tris.iter().enumerate() {
            let (k, up) = key(t);
            let e = faces.entry(k).or_default();
            if up { e.0.push(i) } else { e.1.push(i) }
        }
        let mut gone = vec![false; self.tris.len()];
        for (up, down) in faces.values() {
            for (a, b) in up.iter().zip(down) {
                (gone[*a], gone[*b]) = (true, true);
            }
        }
        if !gone.contains(&true) {
            return self.clone();
        }
        TriMesh { positions: self.positions.clone(), tris: self.tris.iter().zip(&gone).filter(|t| !t.1).map(|t| *t.0).collect() }.merged()
    }

    /// Where two bodies, or two corners of one, touch along an edge, four
    /// faces meet in it and it is no longer clear which belong together.
    /// Here each body gets the edge, and its points, for itself. Nothing
    /// moves; edges with a face missing stay open.
    pub fn separated(&self) -> TriMesh {
        // For each edge the sides along it: triangle, corner it starts at,
        // and whether it runs from the lower number to the higher.
        let mut edges: HashMap<(u32, u32), Vec<(u32, u8, bool)>> = HashMap::with_capacity(self.tris.len() * 3 / 2);
        for (i, t) in self.tris.iter().enumerate() {
            for k in 0..3u8 {
                let (a, b) = (t[usize::from(k)], t[(usize::from(k) + 1) % 3]);
                edges.entry((a.min(b), a.max(b))).or_default().push((i as u32, k, a < b));
            }
        }
        // Corners of triangles that are one point of the surface.
        let mut root: Vec<u32> = (0..self.tris.len() as u32 * 3).collect();
        fn find(root: &mut [u32], mut i: u32) -> u32 {
            while root[i as usize] != i {
                root[i as usize] = root[root[i as usize] as usize];
                i = root[i as usize];
            }
            i
        }
        fn join(root: &mut [u32], x: (u32, u8, bool), y: (u32, u8, bool)) {
            let corner = |s: (u32, u8, bool), end: u8| s.0 * 3 + u32::from((s.1 + end) % 3);
            for (p, q) in [(corner(x, 0), corner(y, 1)), (corner(x, 1), corner(y, 0))] {
                let (p, q) = (find(root, p), find(root, q));
                root[p.max(q) as usize] = p.min(q);
            }
        }
        let mut keys: Vec<_> = edges.keys().copied().collect();
        keys.sort_unstable();
        let mut pairs: Vec<[(u32, u8, bool); 2]> = Vec::new();
        for key in keys {
            let sides = &edges[&key];
            let ahead = sides.iter().filter(|s| s.2).count();
            if sides.len() == 2 && ahead == 1 {
                join(&mut root, sides[0], sides[1]);
                continue;
            }
            if ahead * 2 != sides.len() {
                // Not a closed surface here: keep the edge as it is.
                for s in &sides[1..] {
                    let (first, s) = (sides[0], *s);
                    let turned = |s: (u32, u8, bool), from: bool| s.0 * 3 + u32::from((s.1 + u8::from(s.2 != from)) % 3);
                    for end in [true, false] {
                        let (p, q) = (find(&mut root, turned(first, end)), find(&mut root, turned(s, end)));
                        root[p.max(q) as usize] = p.min(q);
                    }
                }
                continue;
            }
            // Go round the edge: with it pointing at the eye, a face that
            // runs along it has its inside clockwise, up to the next face.
            let (from, along) = (self.p(key.0), (self.p(key.1) - self.p(key.0)).normalize_or_zero());
            let right = along.any_orthonormal_vector();
            let up = along.cross(right);
            let mut around: Vec<(f64, (u32, u8, bool))> = sides
                .iter()
                .map(|s| {
                    let w = self.p(self.tris[s.0 as usize][(usize::from(s.1) + 2) % 3]) - from;
                    // In steps, so that faces lying on each other count as
                    // one direction, on either side of the half turn too.
                    let turn = (w.dot(up).atan2(w.dot(right)) * 1e9).round() / 1e9 + 0.0;
                    (if turn <= -3.141592653 { -turn } else { turn }, *s)
                })
                .collect();
            // Of two in one direction the one that ends a body comes before
            // the one that begins the next.
            around.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.2.cmp(&b.1.2)).then(a.1.cmp(&b.1)));
            while !around.is_empty() {
                let n = around.len();
                // Two neighbours that enclose material.
                let i = (0..n).find(|&i| around[i].1.2 && !around[(i + 1) % n].1.2).unwrap_or(0);
                let j = (0..n).map(|d| (i + 1 + d) % n).find(|&j| around[j].1.2 != around[i].1.2).unwrap_or((i + 1) % n);
                join(&mut root, around[i].1, around[j].1);
                pairs.push([around[i].1, around[j].1]);
                around.remove(i.max(j));
                around.remove(i.min(j));
            }
        }
        let mut index = vec![u32::MAX; self.tris.len() * 3];
        let mut out = TriMesh::default();
        for (i, t) in self.tris.iter().enumerate() {
            let mut tri = [0; 3];
            for k in 0..3 {
                let r = find(&mut root, (i * 3 + k) as u32) as usize;
                if index[r] == u32::MAX {
                    index[r] = out.positions.len() as u32;
                    out.positions.push(self.positions[t[k] as usize]);
                }
                tri[k] = index[r];
            }
            out.tris.push(tri);
        }
        // A body that touches itself may hold both ends of the edge in
        // common all the same. Then one of the two gets a point of its own
        // halfway, so that no edge is used twice.
        let mut used: HashMap<(u32, u32), u32> = HashMap::new();
        for [x, _] in &pairs {
            let t = out.tris[x.0 as usize];
            let (a, b) = (t[usize::from(x.1)], t[(usize::from(x.1) + 1) % 3]);
            *used.entry((a.min(b), a.max(b))).or_default() += 1;
        }
        // Which triangles a triangle has become, itself among them.
        let mut parts: HashMap<u32, Vec<usize>> = HashMap::new();
        let ends: Vec<[u32; 2]> = pairs.iter().map(|[x, _]| { let t = out.tris[x.0 as usize]; [t[usize::from(x.1)], t[(usize::from(x.1) + 1) % 3]] }).collect();
        for ([x, y], [a, b]) in pairs.iter().zip(ends) {
            let Some(n) = used.get_mut(&(a.min(b), a.max(b))).filter(|n| **n > 1) else { continue };
            *n -= 1;
            let mid = ((out.p(a) + out.p(b)) / 2.0).to_array().map(|c| f64::from(c as f32));
            let m = out.positions.len() as u32;
            out.positions.push(mid);
            for (tri, (a, b)) in [(x.0, (a, b)), (y.0, (b, a))] {
                let own = parts.entry(tri).or_insert_with(|| vec![tri as usize]);
                let Some((i, k)) = own.iter().find_map(|&i| (0..3).find(|&k| out.tris[i][k] == a && out.tris[i][(k + 1) % 3] == b).map(|k| (i, k))) else { continue };
                let c = out.tris[i][(k + 2) % 3];
                out.tris[i] = [a, m, c];
                own.push(out.tris.len());
                out.tris.push([m, b, c]);
            }
        }
        out
    }

    /// The mesh without crumbs: closed bits that are on average thinner than
    /// `PRINT_DETAIL`, left over where surfaces lay on each other.
    pub fn without_crumbs(&self) -> TriMesh {
        let mut up: Vec<u32> = (0..self.positions.len() as u32).collect();
        fn top(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        }
        for t in &self.tris {
            let a = top(&mut up, t[0]);
            for v in &t[1..] {
                let b = top(&mut up, *v);
                up[b as usize] = a;
            }
        }
        // Six times the volume and twice the area of each bit, measured from
        // a point of its own so that small volumes come out exactly.
        let mut bits: HashMap<u32, (DVec3, f64, f64)> = HashMap::new();
        for t in &self.tris {
            let bit = bits.entry(top(&mut up, t[0])).or_insert((self.p(t[0]), 0.0, 0.0));
            let [a, b, c] = t.map(|i| self.p(i) - bit.0);
            bit.1 += a.dot(b.cross(c));
            bit.2 += (b - a).cross(c - a).length();
        }
        let crumb = |b: &(DVec3, f64, f64)| b.1.abs() / 6.0 <= b.2 / 2.0 * Solid::PRINT_DETAIL;
        if bits.len() < 2 || !bits.values().any(crumb) {
            return self.clone();
        }
        let tris = self.tris.iter().filter(|t| !bits.get(&top(&mut up, t[0])).is_some_and(crumb)).copied().collect();
        TriMesh { positions: self.positions.clone(), tris }.used()
    }

    /// The mesh without points that no triangle uses.
    fn used(&self) -> TriMesh {
        let mut index = vec![u32::MAX; self.positions.len()];
        let mut out = TriMesh::default();
        for t in &self.tris {
            out.tris.push(t.map(|i| {
                if index[i as usize] == u32::MAX {
                    index[i as usize] = out.positions.len() as u32;
                    out.positions.push(self.positions[i as usize]);
                }
                index[i as usize]
            }));
        }
        out
    }

    /// Move the points that lie on one another a hair into their own body.
    /// Formats without point numbers, and slicers, merge points by place,
    /// and would join again what touches along an edge.
    pub fn pinches_apart(&self, by: f64) -> TriMesh {
        let key = |p: &[f64; 3]| p.map(|c| (c as f32 + 0.0).to_bits());
        let mut at: HashMap<[u32; 3], u32> = HashMap::new();
        for p in &self.positions {
            *at.entry(key(p)).or_default() += 1;
        }
        if at.values().all(|n| *n == 1) {
            return self.clone();
        }
        let mut lean = vec![DVec3::ZERO; self.positions.len()];
        for t in &self.tris {
            let n = self.face_normal(*t);
            for k in 0..3 {
                let (p, q, r) = (self.p(t[k]), self.p(t[(k + 1) % 3]), self.p(t[(k + 2) % 3]));
                lean[t[k] as usize] += n * (q - p).angle_between(r - p);
            }
        }
        let mut out = self.clone();
        for (i, p) in out.positions.iter_mut().enumerate() {
            if at[&key(p)] > 1 {
                let moved = DVec3::from_array(*p) - lean[i].normalize_or_zero() * by;
                *p = moved.to_array().map(|c| f64::from(c as f32));
            }
        }
        out
    }

    /// How many triangles are too thin to have an area: lower than
    /// `height` millimetres over their longest side.
    pub fn slivers(&self, height: f64) -> usize {
        self.tris
            .iter()
            .filter(|t| {
                let (a, b, c) = (self.p(t[0]), self.p(t[1]), self.p(t[2]));
                let longest = (b - a).length().max((c - b).length()).max((a - c).length());
                longest <= 0.0 || (b - a).cross(c - a).length() / longest < height
            })
            .count()
    }

    /// Edges where the surface bends by more than `angle_deg`: the outlines a
    /// drawing would show. Coplanar triangulation edges are left out.
    pub fn feature_edges(&self, angle_deg: f64) -> Vec<[[f64; 3]; 2]> {
        let cos_limit = angle_deg.to_radians().cos();
        let normals: Vec<DVec3> = self.tris.iter().map(|t| self.face_normal(*t)).collect();
        let (from, sides) = self.sides();
        let mut out = Vec::new();
        for point in 0..self.positions.len() {
            let mut rest = &sides[from[point] as usize..from[point + 1] as usize];
            while let Some(first) = rest.first() {
                let same = rest.iter().take_while(|s| s.0 == first.0).count();
                let ends = [self.positions[point], self.positions[first.0 as usize]];
                // Two triangles after each other share the edge.
                for pair in rest[..same].chunks(2) {
                    match pair {
                        [one, other] => {
                            if normals[(other.1 >> 1) as usize].dot(normals[(one.1 >> 1) as usize]) < cos_limit {
                                out.push(if other.1 & 1 == 1 { ends } else { [ends[1], ends[0]] });
                            }
                        }
                        // Unmatched edges are open borders; always worth showing.
                        _ => out.push(ends),
                    }
                }
                rest = &rest[same..];
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(at: [f64; 3]) -> Solid {
        Solid(Manifold::cube(Vec3::new(10.0, 10.0, 10.0), false)).translated(DVec3::from_array(at))
    }

    fn both(a: &Solid, b: &Solid) -> TriMesh {
        let mut m = a.mesh();
        m.append(&b.mesh());
        m.merged()
    }

    /// The counts of `report`, found the plain way: a table of all sides.
    fn counted_with_a_table(m: &TriMesh) -> (usize, usize) {
        let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
        for t in &m.tris {
            for k in 0..3 {
                *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        let (mut open, mut bad) = (0usize, 0usize);
        for (&(a, b), &n) in &edges {
            let back = edges.get(&(b, a)).copied().unwrap_or(0);
            if n > 1 || back > 1 {
                bad += 1;
            } else if back == 0 {
                open += 1;
            }
        }
        (open, bad.div_ceil(2))
    }

    /// The edges of `feature_edges`, found the plain way.
    fn edges_with_a_table(m: &TriMesh, angle_deg: f64) -> Vec<[[f64; 3]; 2]> {
        let cos_limit = angle_deg.to_radians().cos();
        let mut first: HashMap<(u32, u32), DVec3> = HashMap::new();
        let mut out = Vec::new();
        for t in &m.tris {
            let n = m.face_normal(*t);
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let key = (a.min(b), a.max(b));
                match first.remove(&key) {
                    Some(other) if n.dot(other) < cos_limit => out.push([m.positions[a as usize], m.positions[b as usize]]),
                    Some(_) => {}
                    None => {
                        first.insert(key, n);
                    }
                }
            }
        }
        out.extend(first.keys().map(|&(a, b)| [m.positions[a as usize], m.positions[b as usize]]));
        out
    }

    #[test]
    fn edges_are_counted_and_found_as_a_table_of_all_sides_would() {
        let ball = Solid(Manifold::sphere(7.0, 24)).mesh();
        let cut = cube([0.0; 3]).boolean(&Solid(Manifold::sphere(7.0, 24)), BoolOp::Subtract).unwrap().mesh();
        let mut open = cut.clone();
        open.tris.truncate(open.tris.len() - 5);
        // Faces twice, a face turned round, three at one edge, and triangles
        // that use a point twice.
        let mut odd = both(&cube([0.0; 3]), &cube([10.0, 0.0, 0.0]));
        odd.tris.extend([odd.tris[0], odd.tris[3], [odd.tris[5][0], odd.tris[5][2], odd.tris[5][1]], [0, 0, 1], [2, 2, 2], [3, 4, 3], [3, 4, 3]]);
        let mut mixed = both(&cube([0.0; 3]), &cube([10.0, 10.0, 0.0]));
        mixed.tris.reverse();
        mixed.tris.swap(3, 17);
        for (name, m) in [("ball", ball), ("cut", cut), ("open", open), ("odd", odd), ("mixed", mixed), ("nothing", TriMesh::default())] {
            let r = m.report();
            assert_eq!((r.open_edges, r.non_manifold_edges), counted_with_a_table(&m), "{name}");
            for angle in [1.0, 28.0, 80.0] {
                let sorted = |mut edges: Vec<[[f64; 3]; 2]>| {
                    edges.sort_by(|a, b| a.as_flattened().iter().zip(b.as_flattened()).map(|(x, y)| x.total_cmp(y)).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal));
                    edges
                };
                let (quick, plain) = (sorted(m.feature_edges(angle)), sorted(edges_with_a_table(&m, angle)));
                assert!(name == "nothing" || angle > 1.0 || !quick.is_empty(), "{name}");
                assert_eq!(quick, plain, "{name} at {angle}");
            }
        }
    }

    #[test]
    fn bodies_that_touch_along_an_edge_or_a_face_are_told_apart() {
        for at in [[10.0, 10.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 10.0]] {
            let m = both(&cube([0.0; 3]), &cube(at));
            let apart = m.separated();
            assert!(apart.report().is_printable(), "{at:?}: {:?}", apart.report());
            assert_eq!(apart.positions.len(), 16, "{at:?}");
            let solid = Solid::from_mesh(&apart).unwrap();
            assert!((solid.volume() - 2000.0).abs() < 1e-6 && solid.pieces().len() == 2, "{at:?}");
        }
        // A bit of nothing beside a body goes, and a small body stays.
        let mut m = cube([0.0; 3]).mesh();
        let flake = cube([0.0; 3]).transformed(&glam::DMat4::from_scale_rotation_translation(DVec3::new(0.1, 0.1, 1e-5), glam::DQuat::IDENTITY, DVec3::splat(30.0)));
        let grain = cube([0.0; 3]).transformed(&glam::DMat4::from_scale_rotation_translation(DVec3::splat(0.01), glam::DQuat::IDENTITY, DVec3::splat(40.0)));
        m.append(&flake.mesh());
        m.append(&grain.mesh());
        let left = m.without_crumbs();
        assert_eq!((left.positions.len(), left.tris.len()), (16, 24));
        assert!(left.report().is_printable());
        // A plain body stays as it is, and a hole stays a hole.
        let one = cube([0.0; 3]).mesh();
        assert_eq!(one.separated().positions.len(), one.positions.len());
        let mut open = one.clone();
        open.tris.pop();
        assert_eq!(open.separated().report().open_edges, 3);
    }

    #[test]
    fn a_printed_mesh_has_no_two_points_in_one_place_and_no_flat_triangles() {
        // A bar cut by another turned a millionth of a degree: points and
        // faces that all but coincide. Then two cubes joined at an edge.
        let turned = DMat4::from_rotation_z(1e-8) * DMat4::from_translation(DVec3::new(5.0, 1e-7, -1.0));
        let cut = cube([0.0; 3]).boolean(&cube([0.0; 3]).transformed(&turned), BoolOp::Subtract).unwrap();
        let kissing = Solid::from_mesh(&both(&cube([0.0; 3]), &cube([10.0, 10.0, 0.0])).separated()).unwrap();
        for solid in [cut, kissing] {
            let m = solid.print_mesh();
            assert!(m.report().is_printable(), "{:?}", m.report());
            assert!((m.report().volume - solid.volume()).abs() < 1.0);
            assert_eq!(m.merged().positions.len(), m.positions.len());
            assert!(m.merged().report().is_printable());
            assert_eq!(m.slivers(1e-5), 0);
        }
    }
}
