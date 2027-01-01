//! Edit mode: pick points, edges and flat faces of one part and change them.
//!
//! An [`EditMesh`] is a view of a plain triangle mesh in the terms a person
//! thinks in. Triangles that lie in one plane form one *face* (a box has six,
//! not twelve), and an *edge* is where two different faces meet; the hidden
//! diagonals inside a flat face are never offered for selection.
//!
//! Lines can be drawn on flat faces ([`EditMesh::cut_around`],
//! [`EditMesh::inner_outline`]); faces end at them although nothing bends.
//!
//! Two kinds of operation live here:
//!
//! * direct edits, which move or add vertices and give back a new
//!   [`EditMesh`] ([`EditMesh::translate`], [`EditMesh::split_edge`]);
//! * boolean edits, which cut or add a helper body and give back a
//!   [`Solid`] ([`EditMesh::push_pull`], [`EditMesh::chamfer`],
//!   [`EditMesh::fillet`]). After these, build a fresh `EditMesh` from the
//!   result; every element id is new.
//!
//! Nothing here returns an unprintable result: an edit that would is refused
//! with a sentence, and the mesh it was called on is never changed.

use std::collections::HashMap;
use std::f64::consts::PI;

use glam::{DMat4, DVec2, DVec3};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Error as MError, MeshGL64, PolyVert};
use serde::{Deserialize, Serialize};

use crate::mesh::{BoolOp, Solid, TriMesh};
use crate::{KernelError, Result, guarded};

mod join;
mod lines;
mod mirror;
mod remove;
mod smooth;

/// Neighbouring triangles whose normals agree this well are one flat face.
const COPLANAR_COS: f64 = 1.0 - 1e-10;
/// Edges that bend less than this cannot be chamfered or rounded.
const MIN_BEND_DEG: f64 = 0.5;

fn say<T>(s: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(s.into()))
}

/// One selectable thing. Ids index [`EditMesh::vertices`],
/// [`EditMesh::edges`] and [`EditMesh::faces`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Element {
    Vertex(u32),
    Edge(u32),
    Face(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ElementKind {
    Vertex,
    Edge,
    Face,
}

/// A flat face: every triangle of the mesh that lies in one plane and is
/// connected to the others.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Face {
    /// Unit normal pointing out of the part.
    pub normal: DVec3,
    pub area: f64,
    pub centroid: DVec3,
    /// Boundary as vertex ids. The first loop is the outline, anticlockwise
    /// seen from outside; any further loops are holes and run clockwise.
    pub loops: Vec<Vec<u32>>,
    /// Indices into [`EditMesh::triangles`].
    pub tris: Vec<u32>,
}

/// Where two faces meet. A long straight edge that passes through a vertex
/// is two edges; [`EditMesh::edge_chain`] joins them for selection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    /// Start and end, in the direction the edge runs around `faces[0]`.
    pub verts: [u32; 2],
    /// The two faces, lower id first.
    pub faces: [u32; 2],
    pub length: f64,
    /// Angle through the material: 90 for a cube edge, 270 for the inside
    /// corner of an L-shaped block.
    pub dihedral_deg: f64,
    /// True for an outside corner (dihedral below 180).
    pub convex: bool,
}

/// Measurements of one element, for the status bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ElementInfo {
    Vertex { position: DVec3 },
    Edge { length: f64, dihedral_deg: f64, convex: bool, start: DVec3, end: DVec3 },
    Face { area: f64, perimeter: f64, normal: DVec3, centroid: DVec3 },
}

/// An editable view of a closed triangle mesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "StoredMesh")]
pub struct EditMesh {
    verts: Vec<DVec3>,
    tris: Vec<[u32; 3]>,
    tri_face: Vec<u32>,
    faces: Vec<Face>,
    edges: Vec<Edge>,
    renumbered: bool,
    /// Pairs of neighbours, lower id first and sorted, whose edge stays when
    /// both sides are flat: the lines drawn on the part.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    seams: Vec<[u32; 2]>,
}

/// A mesh as a project file holds it, before it is checked.
#[derive(Deserialize)]
struct StoredMesh {
    verts: Vec<DVec3>,
    tris: Vec<[u32; 3]>,
    tri_face: Vec<u32>,
    faces: Vec<Face>,
    edges: Vec<Edge>,
    renumbered: bool,
    #[serde(default)]
    seams: Vec<[u32; 2]>,
}

impl TryFrom<StoredMesh> for EditMesh {
    type Error = String;

    /// Everything else here trusts these numbers, so a file that points at
    /// points, triangles or faces that are not there is refused on reading.
    fn try_from(m: StoredMesh) -> std::result::Result<Self, String> {
        let damaged = |what: &str| -> std::result::Result<EditMesh, String> {
            Err(format!("the mesh in this file is damaged ({what}); import the part again"))
        };
        let (nv, nt, nf) = (m.verts.len(), m.tris.len(), m.faces.len());
        if !m.verts.iter().all(|p| p.is_finite()) {
            return damaged("a point is not a number");
        }
        if !m.tris.iter().flatten().all(|&v| (v as usize) < nv) {
            return damaged("a triangle uses a point that does not exist");
        }
        if m.tri_face.len() != nt || !m.tri_face.iter().all(|&f| (f as usize) < nf) {
            return damaged("its triangles and faces do not belong together");
        }
        for f in &m.faces {
            if !(f.normal.is_finite() && f.centroid.is_finite() && f.area.is_finite()) {
                return damaged("a face has a measure that is not a number");
            }
            if !f.tris.iter().all(|&t| (t as usize) < nt) {
                return damaged("a face uses a triangle that does not exist");
            }
            let own: std::collections::HashSet<u32> = f.tris.iter().flat_map(|&t| m.tris[t as usize]).collect();
            if f.loops.iter().any(|l| l.len() < 3) || !f.loops.iter().flatten().all(|v| own.contains(v)) {
                return damaged("the outline of a face is not its own");
            }
        }
        for e in &m.edges {
            let known = e.verts.iter().all(|&v| (v as usize) < nv) && e.faces.iter().all(|&f| (f as usize) < nf);
            if !(known && e.length.is_finite() && e.dihedral_deg.is_finite()) {
                return damaged("an edge uses a point or a face that does not exist");
            }
        }
        if !m.seams.iter().flatten().all(|&v| (v as usize) < nv) {
            return damaged("a line uses a point that does not exist");
        }
        Ok(EditMesh { verts: m.verts, tris: m.tris, tri_face: m.tri_face, faces: m.faces, edges: m.edges, renumbered: m.renumbered, seams: m.seams })
    }
}

/// Merge points that sit on top of each other and drop the triangles that
/// collapse, so a mesh read from a file (three loose points per triangle)
/// becomes a connected surface. Points keep the order of first appearance.
pub fn weld(mesh: &TriMesh) -> TriMesh {
    let pts: Vec<DVec3> = mesh.positions.iter().map(|p| DVec3::from_array(*p)).collect();
    let tol = (extent(&pts) * 1e-9).max(1e-12);
    let key = |p: DVec3| [(p.x / tol).round() as i64, (p.y / tol).round() as i64, (p.z / tol).round() as i64];
    let mut seen: HashMap<[i64; 3], u32> = HashMap::new();
    let mut map = vec![u32::MAX; pts.len()];
    let mut used = vec![false; pts.len()];
    for t in &mesh.tris {
        for &i in t {
            if let Some(u) = used.get_mut(i as usize) {
                *u = true;
            }
        }
    }
    let mut out = TriMesh::default();
    for (i, p) in pts.iter().enumerate() {
        if used[i] && p.is_finite() {
            map[i] = *seen.entry(key(*p)).or_insert_with(|| {
                out.positions.push(p.to_array());
                out.positions.len() as u32 - 1
            });
        }
    }
    for t in &mesh.tris {
        let m = |i: u32| map.get(i as usize).copied().unwrap_or(u32::MAX);
        let (a, b, c) = (m(t[0]), m(t[1]), m(t[2]));
        if a != b && b != c && a != c && a.max(b).max(c) != u32::MAX {
            out.tris.push([a, b, c]);
        }
    }
    out
}

/// Merge the needless triangles of flat areas so the polygon count stays as
/// low as the shape allows. The boolean library only does this within faces
/// that came from the same input body; a face pieced together from two
/// bodies (a pushed-out face and the wall below it, say) keeps the seam
/// until this is called. All boolean edits in this module call it already.
pub fn simplify_coplanar(solid: &Solid) -> Solid {
    let tidy = guarded(|| {
        let m = solid.0.as_original().simplify(0.0);
        let ok = m.status() == MError::NoError && !m.is_empty();
        if ok { Ok(Solid(m)) } else { Err(KernelError::Empty) }
    });
    match tidy {
        // Only take the tidied mesh when it is the same body.
        Ok(s) if (s.volume() - solid.volume()).abs() <= 1e-9 * solid.volume().abs().max(1.0)
            && s.mesh().report().is_printable() =>
        {
            s
        }
        _ => solid.clone(),
    }
}

// ---------------------------------------------------------------------------
// Small geometry helpers
// ---------------------------------------------------------------------------

/// Diagonal of the bounding box: the yardstick for every tolerance.
fn extent(pts: &[DVec3]) -> f64 {
    if pts.is_empty() {
        return 1.0;
    }
    let (mut lo, mut hi) = (DVec3::MAX, DVec3::MIN);
    for p in pts {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    (hi - lo).length().max(1e-9)
}

/// Two unit vectors spanning the plane with normal `n`, with `x × y = n`.
fn plane_basis(n: DVec3) -> (DVec3, DVec3) {
    let helper = if n.x.abs() < 0.6 { DVec3::X } else { DVec3::Y };
    let x = helper.cross(n).normalize();
    (x, n.cross(x))
}

fn cross2(a: DVec2, b: DVec2) -> f64 {
    a.x * b.y - a.y * b.x
}

fn area2(p: &[DVec2]) -> f64 {
    (0..p.len()).map(|i| cross2(p[i], p[(i + 1) % p.len()])).sum::<f64>() / 2.0
}

fn mesh_volume(verts: &[DVec3], tris: &[[u32; 3]]) -> f64 {
    tris.iter()
        .map(|t| verts[t[0] as usize].dot(verts[t[1] as usize].cross(verts[t[2] as usize])) / 6.0)
        .sum()
}

/// Cut a simple anticlockwise polygon into triangles by removing one corner
/// at a time. When several corners can go, the one `score` likes best goes
/// first. `None` when the outline crosses itself or has no area.
fn ear_clip(pts: &[DVec2], score: &dyn Fn(usize, usize, usize) -> f64, eps: f64) -> Option<Vec<[usize; 3]>> {
    let mut ring: Vec<usize> = (0..pts.len()).collect();
    let mut out = Vec::with_capacity(pts.len().saturating_sub(2));
    let turn = |a: usize, b: usize, c: usize| cross2(pts[b] - pts[a], pts[c] - pts[a]);
    while ring.len() > 3 {
        let m = ring.len();
        let mut best: Option<(f64, usize)> = None;
        for i in 0..m {
            let (a, b, c) = (ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]);
            if turn(a, b, c) <= eps {
                continue;
            }
            let blocked = ring.iter().any(|&j| {
                j != a && j != b && j != c && turn(a, b, j) >= -eps && turn(b, c, j) >= -eps && turn(c, a, j) >= -eps
            });
            if blocked {
                continue;
            }
            let s = score(a, b, c);
            if best.is_none_or(|(bs, _)| s > bs) {
                best = Some((s, i));
            }
        }
        let (_, i) = best?;
        out.push([ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]]);
        ring.remove(i);
    }
    if ring.len() != 3 || turn(ring[0], ring[1], ring[2]) <= eps {
        return None;
    }
    out.push([ring[0], ring[1], ring[2]]);
    Some(out)
}

/// Distance along the ray to a triangle, if the ray passes through it.
fn ray_triangle(o: DVec3, d: DVec3, a: DVec3, b: DVec3, c: DVec3) -> Option<f64> {
    let (e1, e2) = (b - a, c - a);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-300 {
        return None;
    }
    let s = o - a;
    let u = s.dot(p) / det;
    let q = s.cross(e1);
    let v = d.dot(q) / det;
    if u < 0.0 || v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) / det;
    (t > 0.0).then_some(t)
}

/// Closest approach of a ray to a segment: (gap, distance along the ray).
fn ray_segment(o: DVec3, d: DVec3, a: DVec3, b: DVec3) -> (f64, f64) {
    let (w, e) = (a - o, b - a);
    let (bb, cc, dd, ee) = (d.dot(e), e.dot(e), d.dot(w), e.dot(w));
    let denom = cc - bb * bb;
    let s = if denom < 1e-18 * cc.max(1e-300) { 0.0 } else { ((bb * dd - ee) / denom).clamp(0.0, 1.0) };
    let t = (dd + s * bb).max(0.0);
    ((o + d * t - a - e * s).length(), t)
}

/// What an edit wants to keep of the numbering it started from.
struct Keep {
    /// For every triangle of the new mesh, the old face it belongs to.
    tri_face: Vec<u32>,
    /// Old edge ids by their two vertices (lower id first).
    edge_ids: HashMap<(u32, u32), u32>,
    faces: usize,
    edges: usize,
}

/// Work out faces and edges for a triangle list.
///
/// Without `keep` the numbering depends only on the triangle order: faces
/// are numbered by their first triangle, edges in the order a walk over the
/// triangles meets them. With `keep`, old faces and edges hold on to their
/// ids and new ones are added at the end; if that is impossible (two old
/// faces became one) everything is numbered afresh and the mesh says so.
///
/// Faces end at the `seams`, flat or not.
fn assemble(verts: Vec<DVec3>, tris: Vec<[u32; 3]>, keep: Option<Keep>, seams: Vec<[u32; 2]>) -> Result<EditMesh> {
    let mut seams: Vec<[u32; 2]> = seams.into_iter().map(|[a, b]| [a.min(b), a.max(b)]).collect();
    seams.sort_unstable();
    seams.dedup();
    let open = || KernelError::InvalidDimension(
        "the mesh is not a closed surface; repair its holes and doubled faces first".into(),
    );
    if tris.is_empty() {
        return say("the mesh has no triangles");
    }
    let nv = verts.len() as u32;
    let mut half: HashMap<(u32, u32), u32> = HashMap::with_capacity(tris.len() * 3);
    for (t, tri) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            if a >= nv || b >= nv {
                return say("the mesh refers to points that do not exist; import it again");
            }
            if a == b || half.insert((a, b), t as u32).is_some() {
                return Err(open());
            }
        }
    }
    if half.keys().any(|&(a, b)| !half.contains_key(&(b, a))) {
        return Err(open());
    }

    let scale = extent(&verts);
    let p = |i: u32| verts[i as usize];
    let mut tri_cross = Vec::with_capacity(tris.len());
    for t in &tris {
        let c = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
        if c.is_nan() || c.length() <= 1e-12 * scale * scale {
            return say("the mesh has triangles with no area; repair it before editing");
        }
        tri_cross.push(c);
    }

    // Join coplanar neighbours.
    let mut parent: Vec<u32> = (0..tris.len() as u32).collect();
    fn find(parent: &mut [u32], mut i: u32) -> u32 {
        while parent[i as usize] != i {
            parent[i as usize] = parent[parent[i as usize] as usize];
            i = parent[i as usize];
        }
        i
    }
    for (&(a, b), &t) in &half {
        if a < b && seams.binary_search(&[a, b]).is_err() {
            let t2 = half[&(b, a)];
            let (n1, n2) = (tri_cross[t as usize].normalize(), tri_cross[t2 as usize].normalize());
            if n1.dot(n2) > COPLANAR_COS {
                let (r1, r2) = (find(&mut parent, t), find(&mut parent, t2));
                parent[r1.max(r2) as usize] = r1.min(r2);
            }
        }
    }
    let mut group_of_root: HashMap<u32, usize> = HashMap::new();
    let mut groups: Vec<Vec<u32>> = Vec::new();
    for t in 0..tris.len() as u32 {
        let r = find(&mut parent, t);
        let g = *group_of_root.entry(r).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[g].push(t);
    }

    // Face ids: the old ones where they can be kept.
    let fresh = |verts: Vec<DVec3>, tris: Vec<[u32; 3]>, seams: Vec<[u32; 2]>| {
        assemble(verts, tris, None, seams).map(|mut m| {
            m.renumbered = true;
            m
        })
    };
    let mut ids: Vec<u32> = (0..groups.len() as u32).collect();
    if let Some(k) = &keep {
        let mut taken = vec![false; k.faces];
        let mut ok = k.tri_face.len() == tris.len();
        ids.fill(u32::MAX);
        if ok {
            for (g, list) in groups.iter().enumerate() {
                let h = k.tri_face[list[0] as usize];
                if h as usize >= k.faces || list.iter().any(|&t| k.tri_face[t as usize] != h) {
                    ok = false;
                    break;
                }
                if !taken[h as usize] {
                    taken[h as usize] = true;
                    ids[g] = h;
                }
            }
        }
        if !(ok && taken.iter().all(|t| *t)) {
            return fresh(verts, tris, seams);
        }
        for (id, next) in ids.iter_mut().filter(|id| **id == u32::MAX).zip(k.faces as u32..) {
            *id = next;
        }
    }
    let mut tri_face = vec![0u32; tris.len()];
    let mut face_tris: Vec<Vec<u32>> = vec![Vec::new(); groups.len()];
    for (g, list) in groups.into_iter().enumerate() {
        for &t in &list {
            tri_face[t as usize] = ids[g];
        }
        face_tris[ids[g] as usize] = list;
    }

    let mut faces = Vec::with_capacity(face_tris.len());
    for (f, list) in face_tris.into_iter().enumerate() {
        let mut sum = DVec3::ZERO;
        let mut centroid = DVec3::ZERO;
        let mut area = 0.0;
        let mut border: Vec<(u32, u32)> = Vec::new();
        for &t in &list {
            let tri = tris[t as usize];
            let c = tri_cross[t as usize];
            sum += c;
            area += c.length() / 2.0;
            centroid += (p(tri[0]) + p(tri[1]) + p(tri[2])) / 3.0 * (c.length() / 2.0);
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                if tri_face[half[&(b, a)] as usize] != f as u32 {
                    border.push((a, b));
                }
            }
        }
        let normal = sum.normalize_or_zero();
        // Chain the border pieces into closed loops.
        let mut from: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, &(a, _)) in border.iter().enumerate() {
            from.entry(a).or_default().push(i);
        }
        let mut used = vec![false; border.len()];
        let mut loops: Vec<Vec<u32>> = Vec::new();
        for start in 0..border.len() {
            if used[start] {
                continue;
            }
            let mut lp = Vec::new();
            let mut cur = start;
            loop {
                used[cur] = true;
                lp.push(border[cur].0);
                let b = border[cur].1;
                if b == border[start].0 {
                    break;
                }
                match from.get(&b).and_then(|c| c.iter().copied().find(|&j| !used[j])) {
                    Some(n) => cur = n,
                    None => break,
                }
            }
            loops.push(lp);
        }
        // The outline is the loop that encloses the most; put it first.
        let (ex, ey) = plane_basis(if normal == DVec3::ZERO { DVec3::Z } else { normal });
        let enclosed = |lp: &Vec<u32>| {
            area2(&lp.iter().map(|&v| DVec2::new(p(v).dot(ex), p(v).dot(ey))).collect::<Vec<_>>())
        };
        if let Some(outer) = (0..loops.len()).max_by(|&a, &b| enclosed(&loops[a]).total_cmp(&enclosed(&loops[b]))) {
            let lp = loops.remove(outer);
            loops.insert(0, lp);
        }
        faces.push(Face { normal, area, centroid: centroid / area, loops, tris: list });
    }

    // Edges, in the order a walk over the triangles meets them.
    let mut seen: HashMap<(u32, u32), usize> = HashMap::new();
    let mut found: Vec<((u32, u32), Edge)> = Vec::new();
    for (t, tri) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            let (f, g) = (tri_face[t], tri_face[half[&(b, a)] as usize]);
            let key = (a.min(b), a.max(b));
            if f == g || seen.contains_key(&key) {
                continue;
            }
            let (fa, fb, va, vb) = if f < g { (f, g, a, b) } else { (g, f, b, a) };
            let (na, nb) = (faces[fa as usize].normal, faces[fb as usize].normal);
            let along = p(vb) - p(va);
            let bend = na.cross(nb).length().atan2(na.dot(nb)).to_degrees();
            // A line on a flat face bends neither way.
            let convex = bend > 1e-3 && na.cross(nb).dot(along) > 0.0;
            seen.insert(key, found.len());
            found.push((key, Edge {
                verts: [va, vb],
                faces: [fa, fb],
                length: along.length(),
                dihedral_deg: if convex { 180.0 - bend } else { 180.0 + bend },
                convex,
            }));
        }
    }
    let edges: Vec<Edge> = match &keep {
        None => found.into_iter().map(|(_, e)| e).collect(),
        Some(k) => {
            let mut slots: Vec<Option<Edge>> = vec![None; k.edges];
            let mut extra = Vec::new();
            for (key, e) in found {
                match k.edge_ids.get(&key) {
                    Some(&id) if (id as usize) < k.edges && slots[id as usize].is_none() => {
                        slots[id as usize] = Some(e)
                    }
                    _ => extra.push(e),
                }
            }
            if slots.iter().any(|s| s.is_none()) {
                return fresh(verts, tris, seams);
            }
            slots.into_iter().flatten().chain(extra).collect()
        }
    };
    // A line that ends in the middle of a face parts nothing.
    seams.retain(|&[a, b]| half.get(&(a, b)).zip(half.get(&(b, a))).is_some_and(|(&t, &u)| tri_face[t as usize] != tri_face[u as usize]));
    Ok(EditMesh { verts, tris, tri_face, faces, edges, renumbered: false, seams })
}

/// Add the block of a push or pull to the part, or take it away.
fn finish_push(body: &Solid, block: &Solid, distance: f64) -> Result<Solid> {
    let op = if distance > 0.0 { BoolOp::Add } else { BoolOp::Subtract };
    match body.boolean(block, op) {
        Err(KernelError::Empty) => say(format!("pushing this face in by {} mm would remove the whole part; use a smaller distance", -distance)),
        result => result,
    }
}

fn tidy_push(result: Solid) -> Result<Solid> {
    let result = simplify_coplanar(&result);
    if !result.mesh().report().is_printable() || EditMesh::from_solid(&result).is_err() {
        return say("this push does not leave a clean printable part; try a slightly different distance");
    }
    Ok(result)
}

/// Section and placement of the helper body for one chamfered or rounded
/// edge, before its two ends are decided.
struct EdgeFrame {
    id: u32,
    a: DVec3,
    b: DVec3,
    /// Unit direction from `a` to `b`.
    u: DVec3,
    /// Outward normals of the two faces.
    n: [DVec3; 2],
    /// Directions lying in each face, square to the edge, pointing away from it.
    d: [DVec3; 2],
    len: f64,
    /// Angle between the two face directions: the corner being cut (outside
    /// corner) or the gap being filled (inside corner).
    psi: f64,
    /// How far from the edge the cut reaches along each face.
    setback: f64,
    convex: bool,
}

impl EditMesh {
    // -- construction and plain access --------------------------------------

    /// Build the editable view of a mesh. Points on top of each other are
    /// merged first. Numbering depends only on the order of the mesh's points
    /// and triangles, so the same mesh always gives the same ids.
    pub fn new(mesh: &TriMesh) -> Result<Self> {
        let welded = weld(mesh);
        let verts: Vec<DVec3> = welded.positions.iter().map(|p| DVec3::from_array(*p)).collect();
        let me = assemble(verts, welded.tris, None, Vec::new())?;
        if mesh_volume(&me.verts, &me.tris) <= 1e-12 * extent(&me.verts).powi(3) {
            return say("the mesh encloses no volume (it is flat or inside out)");
        }
        Ok(me)
    }

    pub fn from_solid(solid: &Solid) -> Result<Self> {
        Self::new(&solid.mesh())
    }

    /// The same for a part that is opened for editing: what cutting and
    /// joining left behind, slivers without area, is tidied away first.
    pub fn open(solid: &Solid) -> Result<Self> {
        Self::from_solid(solid).or_else(|e| Self::new(&solid.print_mesh()).map_err(|_| e))
    }

    /// Vertex positions; the index is the vertex id.
    pub fn vertices(&self) -> &[DVec3] {
        &self.verts
    }

    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.tris
    }

    /// For every triangle, the face it belongs to.
    pub fn triangle_faces(&self) -> &[u32] {
        &self.tri_face
    }

    pub fn faces(&self) -> &[Face] {
        &self.faces
    }

    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    /// True when the edit that produced this mesh could not keep the face
    /// and edge ids of the mesh it started from (vertex ids are always kept).
    pub fn renumbered(&self) -> bool {
        self.renumbered
    }

    /// The two ends of an edge.
    pub fn edge_points(&self, edge: u32) -> Option<[DVec3; 2]> {
        let e = self.edges.get(edge as usize)?;
        Some([self.verts[e.verts[0] as usize], self.verts[e.verts[1] as usize]])
    }

    /// The outline of a face (first) and its holes as closed polylines.
    pub fn face_loops(&self, face: u32) -> Vec<Vec<DVec3>> {
        self.faces.get(face as usize).map_or(Vec::new(), |f| {
            f.loops.iter().map(|l| l.iter().map(|&v| self.verts[v as usize]).collect()).collect()
        })
    }

    /// The triangles of a face, for filling it when highlighted.
    pub fn face_triangles(&self, face: u32) -> Vec<[DVec3; 3]> {
        self.faces.get(face as usize).map_or(Vec::new(), |f| {
            f.tris.iter().map(|&t| self.tris[t as usize].map(|v| self.verts[v as usize])).collect()
        })
    }

    /// Every vertex the elements touch, sorted, each once.
    pub fn element_vertices(&self, elements: &[Element]) -> Result<Vec<u32>> {
        let gone = || say("part of the selection no longer exists; select it again");
        let mut out = Vec::new();
        for el in elements {
            match *el {
                Element::Vertex(v) if (v as usize) < self.verts.len() => out.push(v),
                Element::Edge(e) if (e as usize) < self.edges.len() => out.extend(self.edges[e as usize].verts),
                Element::Face(f) if (f as usize) < self.faces.len() => {
                    out.extend(self.faces[f as usize].tris.iter().flat_map(|&t| self.tris[t as usize]))
                }
                _ => return gone(),
            }
        }
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    pub fn to_mesh(&self) -> TriMesh {
        TriMesh { positions: self.verts.iter().map(|p| p.to_array()).collect(), tris: self.tris.clone() }
    }

    pub fn to_solid(&self) -> Result<Solid> {
        Solid::from_mesh(&self.to_mesh())
    }

    fn extent(&self) -> f64 {
        extent(&self.verts)
    }

    fn p(&self, v: u32) -> DVec3 {
        self.verts[v as usize]
    }

    // -- selection helpers --------------------------------------------------

    /// Faces grouped so that neighbours meeting at less than `angle_deg`
    /// share a group: with 30 degrees the side of a cylinder is one group
    /// and each end cap its own. Groups are sorted by their lowest face id.
    pub fn smooth_groups(&self, angle_deg: f64) -> Vec<Vec<u32>> {
        let mut parent: Vec<u32> = (0..self.faces.len() as u32).collect();
        fn find(parent: &mut [u32], mut i: u32) -> u32 {
            while parent[i as usize] != i {
                parent[i as usize] = parent[parent[i as usize] as usize];
                i = parent[i as usize];
            }
            i
        }
        for e in &self.edges {
            if (180.0 - e.dihedral_deg).abs() < angle_deg {
                let (a, b) = (find(&mut parent, e.faces[0]), find(&mut parent, e.faces[1]));
                parent[a.max(b) as usize] = a.min(b);
            }
        }
        let mut index: HashMap<u32, usize> = HashMap::new();
        let mut groups: Vec<Vec<u32>> = Vec::new();
        for f in 0..self.faces.len() as u32 {
            let r = find(&mut parent, f);
            let g = *index.entry(r).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[g].push(f);
        }
        groups
    }

    /// The smooth group one face belongs to (see [`Self::smooth_groups`]).
    pub fn smooth_group(&self, face: u32, angle_deg: f64) -> Vec<u32> {
        self.smooth_groups(angle_deg).into_iter().find(|g| g.contains(&face)).unwrap_or_default()
    }

    /// The run of edges that continues `edge` in both directions without
    /// turning by more than `max_turn_deg` at any vertex: the whole rim of a
    /// cylinder from one click. Only edges of the same kind (outside or
    /// inside corner) are followed. Returned in order along the run.
    pub fn edge_chain(&self, edge: u32, max_turn_deg: f64) -> Vec<u32> {
        let Some(first) = self.edges.get(edge as usize) else {
            return Vec::new();
        };
        let mut at: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, e) in self.edges.iter().enumerate() {
            at.entry(e.verts[0]).or_default().push(i as u32);
            at.entry(e.verts[1]).or_default().push(i as u32);
        }
        let mut in_chain = vec![false; self.edges.len()];
        in_chain[edge as usize] = true;
        let walk = |mut cur: u32, mut v: u32, in_chain: &mut Vec<bool>| {
            let mut run = Vec::new();
            loop {
                let e = &self.edges[cur as usize];
                let other = if e.verts[0] == v { e.verts[1] } else { e.verts[0] };
                let heading = (self.p(v) - self.p(other)).normalize_or_zero();
                let mut best: Option<(f64, u32, u32)> = None;
                for &c in &at[&v] {
                    let ce = &self.edges[c as usize];
                    if c == cur || ce.convex != first.convex {
                        continue;
                    }
                    let far = if ce.verts[0] == v { ce.verts[1] } else { ce.verts[0] };
                    let turn = heading.angle_between((self.p(far) - self.p(v)).normalize_or_zero()).to_degrees();
                    if turn <= max_turn_deg && best.is_none_or(|(t, _, _)| turn < t) {
                        best = Some((turn, c, far));
                    }
                }
                match best {
                    Some((_, c, far)) if !in_chain[c as usize] => {
                        in_chain[c as usize] = true;
                        run.push(c);
                        cur = c;
                        v = far;
                    }
                    _ => return run,
                }
            }
        };
        let forward = walk(edge, first.verts[1], &mut in_chain);
        let mut chain = walk(edge, first.verts[0], &mut in_chain);
        chain.reverse();
        chain.push(edge);
        chain.extend(forward);
        chain
    }

    /// What the ray from `origin` along `dir` points at. Faces are hit
    /// exactly; a vertex or edge counts when the ray passes within
    /// `tolerance` (world units) of it and it is not hidden behind the part.
    /// The closest to the ray wins.
    pub fn pick(&self, origin: DVec3, dir: DVec3, kind: ElementKind, tolerance: f64) -> Option<Element> {
        let d = dir.try_normalize()?;
        let mut hit: Option<(f64, usize)> = None;
        for (i, t) in self.tris.iter().enumerate() {
            if let Some(dist) = ray_triangle(origin, d, self.p(t[0]), self.p(t[1]), self.p(t[2]))
                && hit.is_none_or(|(h, _)| dist < h)
            {
                hit = Some((dist, i));
            }
        }
        let limit = hit.map_or(f64::INFINITY, |(h, _)| h + tolerance + 1e-9 * self.extent());
        let mut best: Option<(f64, f64, Element)> = None;
        let mut offer = |gap: f64, along: f64, el: Element| {
            if gap <= tolerance && along <= limit && best.is_none_or(|(g, a, _)| (gap, along) < (g, a)) {
                best = Some((gap, along, el));
            }
        };
        match kind {
            ElementKind::Face => return hit.map(|(_, t)| Element::Face(self.tri_face[t])),
            ElementKind::Vertex => {
                for (i, p) in self.verts.iter().enumerate() {
                    let along = (*p - origin).dot(d);
                    if along >= 0.0 {
                        offer((origin + d * along - *p).length(), along, Element::Vertex(i as u32));
                    }
                }
            }
            ElementKind::Edge => {
                for (i, e) in self.edges.iter().enumerate() {
                    let (gap, along) = ray_segment(origin, d, self.p(e.verts[0]), self.p(e.verts[1]));
                    offer(gap, along, Element::Edge(i as u32));
                }
            }
        }
        best.map(|(_, _, el)| el)
    }

    // -- measurements -------------------------------------------------------

    pub fn element_info(&self, element: Element) -> Option<ElementInfo> {
        Some(match element {
            Element::Vertex(v) => ElementInfo::Vertex { position: *self.verts.get(v as usize)? },
            Element::Edge(e) => {
                let ed = self.edges.get(e as usize)?;
                ElementInfo::Edge {
                    length: ed.length,
                    dihedral_deg: ed.dihedral_deg,
                    convex: ed.convex,
                    start: self.p(ed.verts[0]),
                    end: self.p(ed.verts[1]),
                }
            }
            Element::Face(f) => {
                let fa = self.faces.get(f as usize)?;
                let perimeter = fa
                    .loops
                    .iter()
                    .map(|l| (0..l.len()).map(|i| (self.p(l[i]) - self.p(l[(i + 1) % l.len()])).length()).sum::<f64>())
                    .sum();
                ElementInfo::Face { area: fa.area, perimeter, normal: fa.normal, centroid: fa.centroid }
            }
        })
    }

    /// Angle between the directions two faces look in, in degrees: 0 for
    /// parallel faces looking the same way, 90 for neighbouring cube faces,
    /// 180 for opposite ones.
    pub fn face_angle_deg(&self, a: u32, b: u32) -> Option<f64> {
        let (fa, fb) = (self.faces.get(a as usize)?, self.faces.get(b as usize)?);
        Some(fa.normal.angle_between(fb.normal).to_degrees())
    }

    /// Whether a point is inside the material.
    fn contains(&self, point: DVec3) -> bool {
        // A direction unlikely to run along any face or through any edge.
        let d = DVec3::new(0.537_731, 0.293_917, 0.790_233).normalize();
        let hits = self
            .tris
            .iter()
            .filter(|t| ray_triangle(point, d, self.p(t[0]), self.p(t[1]), self.p(t[2])).is_some())
            .count();
        hits % 2 == 1
    }

    fn keep(&self) -> Keep {
        Keep {
            tri_face: self.tri_face.clone(),
            edge_ids: self
                .edges
                .iter()
                .enumerate()
                .map(|(i, e)| ((e.verts[0].min(e.verts[1]), e.verts[0].max(e.verts[1])), i as u32))
                .collect(),
            faces: self.faces.len(),
            edges: self.edges.len(),
        }
    }

    // -- direct edits -------------------------------------------------------

    /// Move the vertices of the given elements by `delta`.
    ///
    /// A face that is bent by the move is split along new creases, keeping
    /// as much of it flat as possible: lift one corner of a square face and
    /// that corner folds up as a triangle while the rest stays flat.
    ///
    /// Vertex ids never change. Face and edge ids are kept too, with the
    /// pieces of a split face and the new creases numbered after the
    /// existing ones; only when the move makes two faces line up into one is
    /// everything renumbered ([`Self::renumbered`] then says so).
    ///
    /// Refused when the part would pass through itself, fold over, be
    /// squashed flat or turn inside out.
    pub fn translate(&self, elements: &[Element], delta: DVec3) -> Result<EditMesh> {
        if !delta.is_finite() {
            return say("the move distance is not a number");
        }
        if delta.length() <= 1e-12 * self.extent() {
            let mut out = self.clone();
            out.renumbered = false;
            return Ok(out);
        }
        self.reshape(elements, &|p| p + delta)
    }

    /// Move the vertices of the given elements each to where `map` sends
    /// it: a turn or a stretch as well as a plain move. The same rules as
    /// for [`Self::translate`] apply.
    pub fn reshape(&self, elements: &[Element], map: &dyn Fn(DVec3) -> DVec3) -> Result<EditMesh> {
        let to: Vec<(u32, DVec3)> = self.element_vertices(elements)?.into_iter().map(|v| (v, map(self.p(v)))).collect();
        self.relocate(&to)
    }

    /// Move each of these points to its new place.
    fn relocate(&self, to: &[(u32, DVec3)]) -> Result<EditMesh> {
        guarded(|| {
            if to.is_empty() {
                return say("select a point, an edge or a face to move");
            }
            let scale = self.extent();
            let mut out = self.clone();
            out.renumbered = false;
            let mut moved = vec![false; self.verts.len()];
            let mut verts = self.verts.clone();
            let mut furthest = 0.0f64;
            for &(v, to) in to {
                if !to.is_finite() {
                    return say("the move distance is not a number");
                }
                furthest = furthest.max((to - verts[v as usize]).length());
                moved[v as usize] = true;
                verts[v as usize] = to;
            }
            if furthest <= 1e-12 * scale {
                return Ok(out);
            }
            let mut tris = self.tris.clone();
            for face in &self.faces {
                let count = face.tris.iter().flat_map(|&t| self.tris[t as usize]).filter(|&v| moved[v as usize]).count();
                if count == 0 || count == face.tris.len() * 3 {
                    continue; // untouched, or moved as a whole
                }
                if let Some(new) = self.retriangulate(face, &verts, scale)? {
                    for (&slot, tri) in face.tris.iter().zip(new) {
                        tris[slot as usize] = tri;
                    }
                }
            }
            let flat = tris.iter().any(|t| {
                let (a, b, c) = (verts[t[0] as usize], verts[t[1] as usize], verts[t[2] as usize]);
                (b - a).cross(c - a).length() <= 1e-9 * scale * scale
            });
            if flat {
                return say("this move would squash part of the surface flat; move it less far");
            }
            if mesh_volume(&verts, &tris) <= 1e-9 * scale.powi(3) {
                return say("this move would turn the part inside out; move it less far");
            }
            assemble(verts, tris, Some(self.keep()), self.seams.clone())?.sound("this move would make the part pass through itself; move it less far")
        })
    }

    /// The mesh itself when it is a part that can be printed: closed, right
    /// side out and not passing through itself. Otherwise `why`.
    fn sound(self, why: &str) -> Result<EditMesh> {
        if mesh_volume(&self.verts, &self.tris) <= 1e-9 * self.extent().powi(3) {
            return say(why);
        }
        let gl = MeshGL64 {
            num_prop: 3,
            vert_properties: self.verts.iter().flat_map(|p| p.to_array()).collect(),
            tri_verts: self.tris.iter().flatten().map(|&i| i as u64).collect(),
            ..Default::default()
        };
        let m = Manifold::from_mesh_gl64(&gl);
        if m.status() != MError::NoError || m.is_empty() || m.has_self_intersections() {
            return say(why);
        }
        Ok(self)
    }

    /// New triangles for a face some of whose corners moved, or `None` when
    /// the ones it has still do. They fill the same slots, in order.
    fn retriangulate(&self, face: &Face, verts: &[DVec3], scale: f64) -> Result<Option<Vec<[u32; 3]>>> {
        let fold = || say("this move would fold a face over itself; move it less far");
        let at = |v: u32| verts[v as usize];
        let Some(outer) = face.loops.first() else {
            return Ok(None);
        };
        let around = (0..outer.len())
            .map(|i| at(outer[i]).cross(at(outer[(i + 1) % outer.len()])))
            .sum::<DVec3>()
            .normalize_or_zero();
        let on_loops: Vec<u32> = face.loops.iter().flatten().copied().collect();
        let still_flat = around != DVec3::ZERO
            && on_loops.iter().all(|&v| ((at(v) - at(outer[0])).dot(around)).abs() < 1e-9 * scale);
        let tris_fine = still_flat
            && face.tris.iter().all(|&t| {
                let [a, b, c] = self.tris[t as usize];
                (at(b) - at(a)).cross(at(c) - at(a)).dot(around) > 1e-9 * scale * scale
            });
        if tris_fine {
            return Ok(None);
        }
        // A face with a point in its middle, or an outline that touches
        // itself, keeps its triangles; the checks after the move decide.
        let mut unique = on_loops.clone();
        unique.sort_unstable();
        unique.dedup();
        let mut all: Vec<u32> = face.tris.iter().flat_map(|&t| self.tris[t as usize]).collect();
        all.sort_unstable();
        all.dedup();
        if unique.len() != on_loops.len() || all.len() != unique.len() {
            return Ok(None);
        }
        // Look at the face from where it used to face (or, if it is still
        // flat, from where it faces now) and cut the outline seen from there.
        let view = if still_flat { around } else { face.normal };
        let (ex, ey) = plane_basis(view);
        let flat = |v: u32| DVec2::new(at(v).dot(ex), at(v).dot(ey));
        let eps = 1e-10 * scale * scale;
        let new: Vec<[u32; 3]> = if face.loops.len() == 1 {
            let pts: Vec<DVec2> = outer.iter().map(|&v| flat(v)).collect();
            // Flattest corner first, so what did not move stays one face.
            let score = |a: usize, b: usize, c: usize| {
                let (pa, pb, pc) = (at(outer[a]), at(outer[b]), at(outer[c]));
                (pb - pa).cross(pc - pa).normalize_or_zero().dot(view)
            };
            match ear_clip(&pts, &score, eps) {
                Some(t) => t.into_iter().map(|t| t.map(|i| outer[i])).collect(),
                None => return fold(),
            }
        } else {
            let polys: Vec<Vec<PolyVert>> = face
                .loops
                .iter()
                .map(|l| {
                    l.iter()
                        .map(|&v| PolyVert { pos: Vec2::new(flat(v).x, flat(v).y), idx: v as i32 })
                        .collect()
                })
                .collect();
            manifold_rust::polygon::triangulate_idx(&polys, 1e-9 * scale, false)
                .into_iter()
                .map(|t| [t.x as u32, t.y as u32, t.z as u32])
                .collect()
        };
        if new.len() != face.tris.len() {
            return fold();
        }
        Ok(Some(new))
    }

    /// Put a new vertex on an edge, `t` of the way from its start to its
    /// end (0 < t < 1), so it can then be moved.
    ///
    /// The new vertex gets the next free vertex id. All faces keep their
    /// ids. The edge keeps its id for the part from its start to the new
    /// vertex; the other part gets the next free edge id.
    pub fn split_edge(&self, edge: u32, t: f64) -> Result<EditMesh> {
        let Some(e) = self.edges.get(edge as usize) else {
            return say("that edge no longer exists; select it again");
        };
        if !(t.is_finite() && t > 1e-6 && t < 1.0 - 1e-6) {
            return say("the split point must lie between the two ends of the edge");
        }
        let [a, b] = e.verts;
        let m = self.verts.len() as u32;
        let mut verts = self.verts.clone();
        verts.push(self.p(a).lerp(self.p(b), t));
        let mut tris = self.tris.clone();
        let mut keep = self.keep();
        for i in 0..self.tris.len() {
            let tri = self.tris[i];
            for k in 0..3 {
                let (x, y, z) = (tri[k], tri[(k + 1) % 3], tri[(k + 2) % 3]);
                if (x == a && y == b) || (x == b && y == a) {
                    tris[i] = [x, m, z];
                    tris.push([m, y, z]);
                    keep.tri_face.push(self.tri_face[i]);
                }
            }
        }
        keep.edge_ids.remove(&(a.min(b), a.max(b)));
        keep.edge_ids.insert((a, m), edge);
        let mut seams = self.seams.clone();
        if let Ok(i) = seams.binary_search(&[a.min(b), a.max(b)]) {
            seams.swap_remove(i);
            seams.extend([[a, m], [b, m]]);
        }
        assemble(verts, tris, Some(keep), seams)
    }

    // -- boolean edits ------------------------------------------------------

    /// Move a flat face along its normal by adding (positive `distance`) or
    /// cutting away (negative) a straight-walled block with the outline of
    /// the face. The walls of the block are square to the face, so sloping
    /// neighbours are not extended; where the neighbours are already square
    /// to the face, as on a box, they simply grow or shrink.
    ///
    /// Pushing in further than the part is thick makes a hole; pushing in so
    /// far that nothing is left is refused. All ids are new afterwards.
    pub fn push_pull(&self, face: u32, distance: f64) -> Result<Solid> {
        guarded(|| tidy_push(self.push_on(self.to_solid()?, face, 0.0, distance)?))
    }

    /// Add the block of a push or pull to `body`, which is this part, or
    /// take it away.
    fn push_on(&self, body: Solid, face: u32, inset: f64, distance: f64) -> Result<Solid> {
        let Some(f) = self.faces.get(face as usize) else {
            return say("that face no longer exists; select it again");
        };
        if !distance.is_finite() {
            return say("the distance is not a number");
        }
        if !(inset.is_finite() && inset >= 0.0) {
            return say("the inset cannot be negative");
        }
        if distance.abs() <= 1e-9 * self.extent() {
            return Ok(body);
        }
        if inset > 1e-9 * self.extent() {
            return self.push_middle(&body, f, inset, distance);
        }
        // The block reuses the face's own points and triangles, so its
        // base lies exactly on the face.
        let mut local: HashMap<u32, u32> = HashMap::new();
        let mut ids: Vec<u32> = Vec::new();
        for &t in &f.tris {
            for v in self.tris[t as usize] {
                local.entry(v).or_insert_with(|| {
                    ids.push(v);
                    ids.len() as u32 - 1
                });
            }
        }
        let n = ids.len() as u32;
        let (low, high) = if distance > 0.0 { (0.0, distance) } else { (distance, 0.0) };
        let mut block = TriMesh::default();
        for shift in [low, high] {
            block.positions.extend(ids.iter().map(|&v| (self.p(v) + f.normal * shift).to_array()));
        }
        for &t in &f.tris {
            let [a, b, c] = self.tris[t as usize].map(|v| local[&v]);
            block.tris.push([a, c, b]);
            block.tris.push([a + n, b + n, c + n]);
        }
        for lp in &f.loops {
            for i in 0..lp.len() {
                let (a, b) = (local[&lp[i]], local[&lp[(i + 1) % lp.len()]]);
                block.tris.push([a, b, b + n]);
                block.tris.push([a, b + n, a + n]);
            }
        }
        let block = Solid::from_mesh(&block)?;
        finish_push(&body, &block, distance)
    }

    /// The same as [`Self::push_pull`]: pull a face out into a boss.
    pub fn extrude_face(&self, face: u32, distance: f64) -> Result<Solid> {
        self.push_pull(face, distance)
    }

    /// Like [`Self::push_pull`], but the block is `inset` smaller than the
    /// face all round: a boss standing on the face (positive `distance`) or
    /// a pocket sunk into it (negative). An inset of 0 is a plain push/pull.
    pub fn inset_push_pull(&self, face: u32, inset: f64, distance: f64) -> Result<Solid> {
        guarded(|| tidy_push(self.push_on(self.to_solid()?, face, inset, distance)?))
    }

    fn push_middle(&self, body: &Solid, f: &Face, inset: f64, distance: f64) -> Result<Solid> {
        let scale = self.extent();
        let (ex, ey) = plane_basis(f.normal);
        let smaller: Vec<Vec<Vec2>> = self
            .smaller(f, inset)?
            .iter()
            .map(|r| r.iter().map(|p| Vec2::new((*p - f.centroid).dot(ex), (*p - f.centroid).dot(ey))).collect())
            .collect();
        // Start a hair inside the part (or end a hair above the face
        // when cutting) so the two bodies overlap instead of touching.
        let hair = 1e-6 * scale;
        let start = if distance > 0.0 { -hair } else { distance };
        let block = Manifold::extrude(&smaller, distance.abs() + hair, 0, 0.0, Vec2::new(1.0, 1.0));
        let place = DMat4::from_cols(ex.extend(0.0), ey.extend(0.0), f.normal.extend(0.0), (f.centroid + f.normal * start).extend(1.0));
        finish_push(body, &Solid::checked(block)?.transformed(&place), distance)
    }

    /// Cut the selected edges off at an angle. `distance` is how far the cut
    /// starts from the edge on each of its two faces, whatever angle they
    /// meet at. Outside corners lose material; inside corners gain a
    /// matching wedge of material instead. All ids are new afterwards.
    ///
    /// Selected edges that follow one another along a face (the rim of a
    /// cylinder, two neighbouring edges of a box top) are treated as one
    /// run and mitred into each other. Any other edge gets its own cut, as
    /// if the rest were not selected. Where three selected edges meet at a
    /// corner, the corner keeps whatever all three cuts leave: on a cube the
    /// three sloping faces run on until they meet in a blunt point lying
    /// `distance / 2` inside each of the three original faces; no extra flat
    /// is added on the corner itself.
    ///
    /// Outside and inside corners may be selected together, but where one
    /// of each meet at a vertex each is shaped as if the other were sharp,
    /// which leaves a small step there. For a clean result do the outside
    /// corners first and the inside corners on the result.
    pub fn chamfer(&self, edges: &[u32], distance: f64) -> Result<Solid> {
        self.blend(edges, distance, None)
    }

    /// Round the selected edges with the given radius, using `segments`
    /// flat strips across each round. Outside corners are rounded off;
    /// inside corners are filled with a rounded fillet of material.
    /// Corners behave as for [`Self::chamfer`]: where three rounded edges
    /// meet, the three rounds simply cross each other in three creases that
    /// run to a point; there is no ball-shaped corner patch.
    pub fn fillet(&self, edges: &[u32], radius: f64, segments: u32) -> Result<Solid> {
        self.blend(edges, radius, Some(segments.clamp(1, 64)))
    }

    fn frame(&self, id: u32, size: f64, round: bool) -> Result<EdgeFrame> {
        let e = &self.edges[id as usize];
        let (a, b) = (self.p(e.verts[0]), self.p(e.verts[1]));
        let u = (b - a).normalize();
        let n = [self.faces[e.faces[0] as usize].normal, self.faces[e.faces[1] as usize].normal];
        // The edge runs anticlockwise round the first face and clockwise
        // round the second, which fixes which way "into the face" is.
        let d = [n[0].cross(u).normalize(), u.cross(n[1]).normalize()];
        let psi = d[0].angle_between(d[1]);
        if (PI - psi).to_degrees() < MIN_BEND_DEG {
            return say("one of the selected edges is almost flat, so there is nothing to cut or round there");
        }
        let setback = if round { size / (psi / 2.0).tan() } else { size };
        Ok(EdgeFrame { id, a, b, u, n, d, len: e.length, psi, setback, convex: e.convex })
    }

    fn blend(&self, edges: &[u32], size: f64, arc: Option<u32>) -> Result<Solid> {
        guarded(|| {
            let body = simplify_coplanar(&self.blend_on(self.to_solid()?, edges, size, arc)?);
            if !body.mesh().report().is_printable() || EditMesh::from_solid(&body).is_err() {
                let what = if arc.is_some() { "fillet radius" } else { "chamfer" };
                return say(format!(
                    "the {what} of {size} mm does not leave a clean printable part here; try a slightly different value"
                ));
            }
            Ok(body)
        })
    }

    /// Cut and fill along the edges on `body`, which is this part.
    fn blend_on(&self, mut body: Solid, edges: &[u32], size: f64, arc: Option<u32>) -> Result<Solid> {
        let what = if arc.is_some() { "fillet radius" } else { "chamfer" };
        if !(size.is_finite() && size > 0.0) {
            return say(format!("the {what} must be greater than 0"));
        }
        let mut sel = edges.to_vec();
        sel.sort_unstable();
        sel.dedup();
        if sel.is_empty() {
            return say("select at least one edge");
        }
        if sel.iter().any(|&e| e as usize >= self.edges.len()) {
            return say("one of the selected edges no longer exists; select it again");
        }
        let scale = self.extent();
        let frames = sel.iter().map(|&e| self.frame(e, size, arc.is_some())).collect::<Result<Vec<_>>>()?;

        // How big may it be? Each cut must fit on both faces beside its
        // edge, and two cuts coming from opposite sides of one face
        // have to share it.
        let mut allowed = f64::INFINITY;
        for (i, fr) in frames.iter().enumerate() {
            let e = &self.edges[fr.id as usize];
            for side in 0..2 {
                let face = &self.faces[e.faces[side] as usize];
                let reach = |v: u32| (self.p(v) - fr.a).dot(fr.d[side]);
                let mut room = face.loops.iter().flatten().map(|&v| reach(v)).fold(0.0, f64::max);
                for (j, other) in frames.iter().enumerate() {
                    let oe = &self.edges[other.id as usize];
                    let Some(oside) = oe.faces.iter().position(|&f| f == e.faces[side]) else {
                        continue;
                    };
                    let apart = oe.verts.iter().all(|v| !e.verts.contains(v));
                    // Only edges that really lie across from this one,
                    // not ones further along that merely face this way.
                    let along = [(other.a - fr.a).dot(fr.u), (other.b - fr.a).dot(fr.u)];
                    let beside = along[0].max(along[1]) > -fr.setback
                        && along[0].min(along[1]) < fr.len + fr.setback;
                    if j != i && apart && beside && fr.d[side].dot(other.d[oside]) < -0.7 {
                        let gap = reach(oe.verts[0]).min(reach(oe.verts[1]));
                        if gap > 1e-9 * scale {
                            room = room.min(gap / 2.0);
                        }
                    }
                }
                allowed = allowed.min(room * size / fr.setback);
            }
        }
        let too_big = |allowed: f64| {
            say(format!(
                "the {what} of {size} mm is too large for the faces beside the selected edges; \
                 the largest that fits is {} mm",
                // Rounded down, but not when it is a round number to
                // begin with (9.9999999 is 10, not 9.999).
                (allowed * 1000.0 + 1e-4).floor() / 1000.0
            ))
        };
        if size > allowed * (1.0 + 1e-7) {
            return too_big(allowed);
        }

        let mut vert_faces: Vec<Vec<u32>> = vec![Vec::new(); self.verts.len()];
        for (t, tri) in self.tris.iter().enumerate() {
            for &v in tri {
                if !vert_faces[v as usize].contains(&self.tri_face[t]) {
                    vert_faces[v as usize].push(self.tri_face[t]);
                }
            }
        }
        // Selected edges that follow one another are swept as one body
        // with shared, mitred joints; everything else gets its own.
        let chains = self.chains(&frames);
        let mut helpers: Vec<(bool, Solid)> = Vec::with_capacity(chains.len());
        for (chain, closed) in &chains {
            match self.helper(chain, *closed, &frames, &vert_faces, size, arc, scale) {
                Ok(s) => helpers.push((frames[chain[0].0].convex, s)),
                Err(HelperError::TooLong(largest)) => return too_big(largest.min(allowed)),
                Err(HelperError::Other(e)) => return Err(e),
            }
        }
        // Cuts first, then fills, one at a time: the helpers never have
        // to be combined with each other, only with the part.
        helpers.sort_by_key(|(convex, _)| !*convex);
        for (convex, h) in &helpers {
            let op = if *convex { BoolOp::Subtract } else { BoolOp::Add };
            body = match body.boolean(h, op) {
                Ok(b) => b,
                Err(KernelError::Empty) => return too_big(allowed * 0.5),
                Err(e) => return Err(e),
            };
        }
        Ok(body)
    }

    /// Sort the selected edges into runs. Two edges join when, at a vertex
    /// they share, each is the only selected edge of the same kind that
    /// carries on from the other along a common face. Every run is a list of
    /// (index into `frames`, travelled from end to start?) and a flag saying
    /// whether it closes on itself.
    fn chains(&self, frames: &[EdgeFrame]) -> Vec<(Vec<(usize, bool)>, bool)> {
        let edge = |i: usize| &self.edges[frames[i].id as usize];
        let partner = |i: usize, vid: u32| -> Option<usize> {
            let out = if edge(i).verts[0] == vid { -frames[i].u } else { frames[i].u };
            let mut found = (0..frames.len()).filter(|&j| {
                let away = if edge(j).verts[0] == vid { frames[j].u } else { -frames[j].u };
                j != i
                    && frames[j].convex == frames[i].convex
                    && edge(j).verts.contains(&vid)
                    && edge(j).faces.iter().any(|f| edge(i).faces.contains(f))
                    && (out + away).length() > 0.3
            });
            match (found.next(), found.next()) {
                (Some(j), None) => Some(j),
                _ => None,
            }
        };
        let link = |i: usize, vid: u32| partner(i, vid).filter(|&j| partner(j, vid) == Some(i));

        let mut done = vec![false; frames.len()];
        let mut chains = Vec::new();
        let walk = |first: usize, mut reversed: bool, done: &mut Vec<bool>| {
            let mut run = Vec::new();
            let mut cur = first;
            loop {
                done[cur] = true;
                run.push((cur, reversed));
                let end = edge(cur).verts[if reversed { 0 } else { 1 }];
                match link(cur, end) {
                    Some(next) if !done[next] => {
                        reversed = edge(next).verts[0] != end;
                        cur = next;
                    }
                    Some(next) if next == first && run.len() > 2 => return (run, true),
                    _ => return (run, false),
                }
            }
        };
        // Runs with loose ends first, starting from a loose end.
        for i in 0..frames.len() {
            let (at_start, at_end) = (link(i, edge(i).verts[0]), link(i, edge(i).verts[1]));
            if !done[i] && (at_start.is_none() || at_end.is_none()) {
                chains.push(walk(i, at_start.is_some(), &mut done));
            }
        }
        // What is left goes round in rings.
        for i in 0..frames.len() {
            if !done[i] {
                chains.push(walk(i, false, &mut done));
            }
        }
        chains
    }

    /// The body to subtract (outside corners) or add (inside corners) for a
    /// run of edges: the cross-section swept along them, mitred where two
    /// edges of the run meet, and with each loose end cut to suit what the
    /// edge runs into there.
    #[allow(clippy::too_many_arguments)]
    fn helper(
        &self,
        chain: &[(usize, bool)],
        closed: bool,
        frames: &[EdgeFrame],
        vert_faces: &[Vec<u32>],
        size: f64,
        arc: Option<u32>,
        scale: f64,
    ) -> std::result::Result<Solid, HelperError> {
        let internal = |s: &str| HelperError::Other(KernelError::Internal(s.into()));
        let convex = frames[chain[0].0].convex;
        let sign = if convex { 1.0 } else { -1.0 };

        // One stretch of the run: where it starts and ends, the direction
        // of travel, and its cross-section. Seen along the travel direction
        // the "left" face is the one the edge runs anticlockwise around.
        struct Stretch {
            from: (u32, DVec3),
            to: (u32, DVec3),
            travel: DVec3,
            flat: Vec<DVec2>,
            offsets: Vec<DVec3>,
        }
        let mut flip = None;
        let mut stretches = Vec::with_capacity(chain.len());
        for &(i, reversed) in chain {
            let fr = &frames[i];
            let e = &self.edges[fr.id as usize];
            let (l, r) = if reversed { (1, 0) } else { (0, 1) };
            // The helper pokes this far past the two faces (into the air
            // for a cut, into the material for a fill) so that it never
            // merely touches the part along them.
            let over = (1e-4 * fr.setback).max(1e-6 * scale) * sign;
            // Cross-section in the plane square to the edge: x runs into
            // the left face, y along its outward normal, the edge is at
            // the origin.
            let to_flat = |v: DVec3| DVec2::new(v.dot(fr.d[l]), v.dot(fr.n[l]));
            let (d1, n1, d2, n2) = (DVec2::X, DVec2::Y, to_flat(fr.d[r]), to_flat(fr.n[r]));
            let (t1, t2) = (d1 * fr.setback, d2 * fr.setback);
            let mut flat = vec![t1];
            if let Some(segments) = arc {
                // Points on the circle that touches both faces at t1 and t2.
                let centre = (d1 + d2).normalize() * (size / (fr.psi / 2.0).sin());
                let (v1, v2) = (t1 - centre, t2 - centre);
                let sweep = PI - fr.psi;
                for k in 1..segments {
                    let t = k as f64 / segments as f64;
                    flat.push(centre + (v1 * ((1.0 - t) * sweep).sin() + v2 * (t * sweep).sin()) / sweep.sin());
                }
            }
            flat.extend([t2, t2 + n2 * over, n2 * over, n1 * over, t1 + n1 * over]);
            // Anticlockwise for the triangulation; the same choice for the
            // whole run so that the points of neighbouring stretches pair up.
            if *flip.get_or_insert(area2(&flat) < 0.0) {
                flat.reverse();
            }
            let offsets = flat.iter().map(|q| fr.d[l] * q.x + fr.n[l] * q.y).collect();
            let ends = if reversed { [1, 0] } else { [0, 1] };
            let at = |k: usize| (e.verts[k], if k == 0 { fr.a } else { fr.b });
            let travel = if reversed { -fr.u } else { fr.u };
            stretches.push(Stretch { from: at(ends[0]), to: at(ends[1]), travel, flat, offsets });
        }

        // A loose end is a plane through (or just past) the end vertex,
        // given by a normal pointing away from the edge.
        let loose_end = |s: &Stretch, fr: &EdgeFrame, (vid, at): (u32, DVec3), out: DVec3| -> Vec<DVec3> {
            let e = &self.edges[fr.id as usize];
            let others = || {
                vert_faces[vid as usize]
                    .iter()
                    .filter(|f| !e.faces.contains(f))
                    .map(|&f| self.faces[f as usize].normal)
            };
            // A face at this vertex that looks straight back along the edge
            // (or straight on, for a fill): finish flush with it.
            let flush = |want_back: bool| {
                others()
                    .filter(|n| if want_back { n.dot(out) < -0.5 } else { n.dot(out).abs() > 0.5 })
                    .max_by(|a, b| a.dot(out).abs().total_cmp(&b.dot(out).abs()))
                    .map(|n| if n.dot(out) < 0.0 { -n } else { n })
            };
            let inward = (fr.d[0] + fr.d[1]).normalize();
            let (m, base) = if !convex {
                // A fill ends on whatever closes off the gap it fills.
                (flush(false).unwrap_or(out), at)
            } else if self.contains(at + out * (1e-4 * scale) + inward * (1e-7 * scale)) {
                // A cut where the material carries on past the end of the
                // edge: stop against it.
                (flush(true).unwrap_or(out), at)
            } else {
                // A cut with open air beyond: run on until the cut has left
                // the part, which takes longer when the end face leans out.
                let mut need = 0.0f64;
                for n3 in others() {
                    let c = n3.dot(out);
                    if c > 1e-3 {
                        for q in [fr.d[0], fr.d[1]] {
                            need = need.max(-n3.dot(q) * fr.setback / c);
                        }
                    }
                }
                let hair = (1e-4 * fr.setback).max(1e-6 * scale);
                (out, at + out * (need.min(8.0 * fr.setback) + hair))
            };
            s.offsets.iter().map(|q| base + *q - out * (m.dot(*q) / m.dot(out))).collect()
        };
        // Where two stretches meet, both are cut by the plane that halves
        // the turn between them and share the points on it.
        let joint = |a: &Stretch, b: &Stretch| -> Vec<DVec3> {
            let m = (a.travel + b.travel).normalize();
            let on = |s: &Stretch, q: DVec3| a.to.1 + q - s.travel * (m.dot(q) / m.dot(s.travel));
            a.offsets.iter().zip(&b.offsets).map(|(qa, qb)| (on(a, *qa) + on(b, *qb)) / 2.0).collect()
        };
        let count = stretches.len();
        let frame_of = |k: usize| &frames[chain[k].0];
        let mut rings: Vec<Vec<DVec3>> = Vec::with_capacity(count + 1);
        for k in 0..count {
            rings.push(if k == 0 && !closed {
                loose_end(&stretches[0], frame_of(0), stretches[0].from, -stretches[0].travel)
            } else {
                joint(&stretches[(k + count - 1) % count], &stretches[k])
            });
        }
        if !closed {
            let last = &stretches[count - 1];
            rings.push(loose_end(last, frame_of(count - 1), last.to, last.travel));
        }
        // Slanted ends eat into the length; the two must not cross.
        for (k, s) in stretches.iter().enumerate() {
            let (a, b) = (&rings[k], &rings[(k + 1) % rings.len()]);
            let shortest = a.iter().zip(b).map(|(p, q)| (*q - *p).dot(s.travel)).fold(f64::INFINITY, f64::min);
            if shortest <= 1e-9 * scale {
                let len = frame_of(k).len;
                return Err(HelperError::TooLong(size * len / (len - shortest) * 0.99));
            }
        }

        let n = stretches[0].flat.len() as u32;
        let mut mesh = TriMesh::default();
        mesh.positions.extend(rings.iter().flatten().map(|p| p.to_array()));
        let ring_count = rings.len() as u32;
        for k in 0..count as u32 {
            let (a, b) = (k * n, (k + 1) % ring_count * n);
            for i in 0..n {
                let j = (i + 1) % n;
                mesh.tris.push([a + i, a + j, b + j]);
                mesh.tris.push([a + i, b + j, b + i]);
            }
        }
        if !closed {
            let cap = |s: &Stretch| {
                ear_clip(&s.flat, &|_, _, _| 0.0, 1e-14 * size * size).ok_or_else(|| internal("edge section could not be triangulated"))
            };
            for t in cap(&stretches[0])? {
                let [a, b, c] = t.map(|i| i as u32);
                mesh.tris.push([a, c, b]);
            }
            let last = (ring_count - 1) * n;
            for t in cap(&stretches[count - 1])? {
                let [a, b, c] = t.map(|i| i as u32 + last);
                mesh.tris.push([a, b, c]);
            }
        }
        Solid::from_mesh(&mesh).map_err(HelperError::Other)
    }
}

enum HelperError {
    /// The cut does not fit along the edge; carries the largest size that does.
    TooLong(f64),
    Other(KernelError),
}
