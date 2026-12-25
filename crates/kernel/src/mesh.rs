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

    /// The mesh to write to a file. Cutting and joining leave points a
    /// billionth of a millimetre apart, and with them triangles of no
    /// area: still a closed surface, but programs that throw such
    /// triangles away then find holes. Here those points are merged.
    pub fn print_mesh(&self) -> TriMesh {
        let mesh = self.mesh();
        if mesh.slivers(Self::PRINT_TOLERANCE) == 0 {
            return mesh;
        }
        // Tidying must never cost a closed surface, so each step is kept
        // only if the result is still one.
        let mut best = mesh;
        let welded = best.welded(Self::PRINT_TOLERANCE);
        if welded.report().is_printable() {
            best = welded;
        } else {
            // Where plain merging would pinch the surface, the library's own
            // tidying knows which points may go.
            let simpler = self.0.simplify(Self::PRINT_TOLERANCE);
            let same = (simpler.volume() - self.0.volume()).abs() <= 1e-6 * self.0.volume().abs().max(1.0);
            if simpler.status() == MError::NoError && !simpler.is_empty() && same {
                let simpler = Solid(simpler).mesh();
                let welded = simpler.welded(Self::PRINT_TOLERANCE);
                if welded.report().is_printable() {
                    best = welded;
                } else if simpler.report().is_printable() && simpler.slivers(Self::PRINT_TOLERANCE) < best.slivers(Self::PRINT_TOLERANCE) {
                    best = simpler;
                }
            }
        }
        let flipped = best.without_flat_triangles(Self::PRINT_TOLERANCE);
        if flipped.report().is_printable() {
            best = flipped;
        }
        best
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
        let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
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
            for k in 0..3 {
                *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
            }
        }
        let mut open = 0usize;
        let mut bad = 0usize;
        for (&(a, b), &n) in &edges {
            let back = edges.get(&(b, a)).copied().unwrap_or(0);
            if n > 1 || back > 1 {
                bad += 1;
            } else if back == 0 {
                open += 1;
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

    /// Edges where the surface bends by more than `angle_deg`: the outlines a
    /// drawing would show. Coplanar triangulation edges are left out.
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

        pub fn feature_edges(&self, angle_deg: f64) -> Vec<[[f64; 3]; 2]> {
        let cos_limit = angle_deg.to_radians().cos();
        let mut first: HashMap<(u32, u32), DVec3> = HashMap::new();
        let mut out = Vec::new();
        for t in &self.tris {
            let n = self.face_normal(*t);
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let key = (a.min(b), a.max(b));
                match first.remove(&key) {
                    Some(other) => {
                        if n.dot(other) < cos_limit {
                            out.push([self.positions[a as usize], self.positions[b as usize]]);
                        }
                    }
                    None => {
                        first.insert(key, n);
                    }
                }
            }
        }
        // Unmatched edges are open borders; always worth showing.
        out.extend(
            first
                .keys()
                .map(|&(a, b)| [self.positions[a as usize], self.positions[b as usize]]),
        );
        out
    }
}
