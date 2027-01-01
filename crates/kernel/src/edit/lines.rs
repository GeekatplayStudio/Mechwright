//! Cut lines: edges that stay although the surface is flat on both sides.
//!
//! Neighbours that lie in one plane are one face. To reshape the middle of
//! a flat wall it needs an edge there first, so a pair of points may be
//! marked as a line (`EditMesh::seams`): the face ends at it, and the line
//! can be picked, moved and stretched like any other edge.

use std::collections::{HashMap, HashSet};

use super::*;

/// A point where a cut crosses the mesh: on the edge between two points,
/// or on a point itself, which is then given twice.
type Node = (u32, u32);

pub(super) fn key(a: u32, b: u32) -> Node {
    (a.min(b), a.max(b))
}

/// The triangles of a flat (or nearly flat) face from its outlines, seen
/// from where `view` points to. What can stay flat does. `None` when the
/// outlines cross.
pub(super) fn fill(loops: &[Vec<u32>], at: &dyn Fn(u32) -> DVec3, view: DVec3, scale: f64) -> Option<Vec<[u32; 3]>> {
    let (ex, ey) = plane_basis(view);
    let flat = |v: u32| DVec2::new(at(v).dot(ex), at(v).dot(ey));
    let eps = 1e-10 * scale * scale;
    let polys: Vec<Vec<DVec2>> = loops.iter().map(|l| l.iter().map(|&v| flat(v)).collect()).collect();
    let whole: f64 = polys.iter().map(|p| area2(p)).sum();
    if whole <= eps {
        return None;
    }
    if let ([only], [pts]) = (loops, &polys[..]) {
        if only.len() <= 400 {
            // Flattest corner first, then the one that leaves no splinter.
            let score = |a: usize, b: usize, c: usize| {
                let (pa, pb, pc) = (at(only[a]), at(only[b]), at(only[c]));
                let level = (pb - pa).cross(pc - pa).normalize_or_zero().dot(view);
                let (x, y, z) = (pa.distance(pb), pb.distance(pc), pc.distance(pa));
                let full = (pb - pa).cross(pc - pa).length() / (x * x + y * y + z * z).max(1e-300);
                (level * 1e6).round() + full.min(0.99)
            };
            if let Some(t) = ear_clip(pts, &score, eps) {
                return Some(t.into_iter().map(|t| t.map(|i| only[i])).collect());
            }
        }
    }
    let named: Vec<Vec<PolyVert>> = loops.iter().zip(&polys).map(|(l, p)| l.iter().zip(p).map(|(&v, q)| PolyVert { pos: Vec2::new(q.x, q.y), idx: v as i32 }).collect()).collect();
    let tris: Vec<[u32; 3]> = manifold_rust::polygon::triangulate_idx(&named, 1e-9 * scale, false).into_iter().map(|t| [t.x as u32, t.y as u32, t.z as u32]).collect();
    let areas: Vec<f64> = tris.iter().map(|t| area2(&t.map(flat))).collect();
    let good = areas.iter().all(|a| *a > eps / 2.0) && (areas.iter().sum::<f64>() - whole).abs() <= 1e-6 * whole;
    good.then_some(tris)
}

/// A mesh while lines are being drawn on it.
struct Draft {
    verts: Vec<DVec3>,
    tris: Vec<[u32; 3]>,
    face: Vec<u32>,
    seams: HashSet<Node>,
    half: HashMap<(u32, u32), u32>,
}

impl Draft {
    fn of(m: &EditMesh) -> Self {
        let half = m.tris.iter().enumerate().flat_map(|(t, tri)| (0..3).map(move |k| ((tri[k], tri[(k + 1) % 3]), t as u32))).collect();
        Draft { verts: m.verts.clone(), tris: m.tris.clone(), face: m.tri_face.clone(), seams: m.seams.iter().map(|s| key(s[0], s[1])).collect(), half }
    }

    /// Put a point on the line between two neighbours.
    fn split(&mut self, a: u32, b: u32, p: DVec3) -> u32 {
        let m = self.verts.len() as u32;
        self.verts.push(p);
        for (a, b) in [(a, b), (b, a)] {
            let Some(t) = self.half.remove(&(a, b)) else { continue };
            let Some(&z) = self.tris[t as usize].iter().find(|v| **v != a && **v != b) else { continue };
            let n = self.tris.len() as u32;
            self.tris[t as usize] = [a, m, z];
            self.tris.push([m, b, z]);
            self.face.push(self.face[t as usize]);
            for (edge, t) in [((a, m), t), ((m, z), t), ((m, b), n), ((b, z), n), ((z, m), n)] {
                self.half.insert(edge, t);
            }
        }
        if self.seams.remove(&key(a, b)) {
            self.seams.insert(key(a, m));
            self.seams.insert(key(m, b));
        }
        m
    }
}

/// Where a cut runs: its points, and which of them are joined across which
/// face.
struct Course {
    at: HashMap<Node, DVec3>,
    joined: Vec<([Node; 2], u32)>,
}

impl EditMesh {
    /// True for a line that was drawn on the part: an edge that is there
    /// whether or not the surface bends at it.
    pub fn is_line(&self, edge: u32) -> bool {
        self.edges.get(edge as usize).is_some_and(|e| self.seams.binary_search(&key(e.verts[0], e.verts[1]).into()).is_ok())
    }

    /// Whether any lines are drawn on the part.
    pub fn has_lines(&self) -> bool {
        !self.seams.is_empty()
    }

    /// Cut lines all around the part, `count` of them, evenly along `edge`;
    /// a single one stands at `at` (0 to 1, from the start of the edge).
    ///
    /// Where the edge lies between four-sided faces the line goes from side
    /// to side through them, as on a tapered post. Otherwise it is where a
    /// level cut, square to the edge, would come out of the part. The shape
    /// does not change. Gives the new mesh and its new lines.
    pub fn cut_around(&self, edge: u32, count: u32, at: f64) -> Result<(EditMesh, Vec<u32>)> {
        guarded(|| {
            let Some([a, b]) = self.edge_points(edge) else {
                return say("that edge no longer exists; select it again");
            };
            if !(1..=50).contains(&count) {
                return say("between 1 and 50 lines can be cut at once");
            }
            let places: Vec<f64> = if count == 1 { vec![at] } else { (1..=count).map(|i| f64::from(i) / f64::from(count + 1)).collect() };
            if places.iter().any(|t| !(t.is_finite() && *t > 0.001 && *t < 0.999)) {
                return say("the line has to lie between the two ends of the edge");
            }
            let scale = self.extent();
            let along = (b - a).normalize_or_zero();
            let mut mesh = self.clone();
            for t in places {
                let p = a.lerp(b, t);
                let piece = (0..mesh.edges.len() as u32).find_map(|i| {
                    let [s, e] = mesh.edge_points(i)?;
                    let t = (p - s).dot(e - s) / (e - s).length_squared();
                    let same = (e - s).normalize_or_zero().dot(along).abs() > 1.0 - 1e-9 && s.lerp(e, t).distance(p) < 1e-7 * scale;
                    (same && t > 1e-6 && t < 1.0 - 1e-6).then_some((i, t))
                });
                let Some((piece, t)) = piece else {
                    return say("there is a line at this place already");
                };
                mesh = mesh.one_cut(piece, t)?;
            }
            let lines = mesh.lines_since(self);
            if lines.is_empty() {
                return say("the cut would run along edges that are there already; put it at another place");
            }
            Ok((mesh, lines))
        })
    }

    /// The drawn lines of this mesh that `before` did not have.
    fn lines_since(&self, before: &EditMesh) -> Vec<u32> {
        let scale = self.extent();
        let old: Vec<[DVec3; 2]> = before.seams.iter().map(|s| [before.p(s[0]), before.p(s[1])]).collect();
        (0..self.edges.len() as u32)
            .filter(|&i| self.is_line(i))
            .filter(|&i| {
                let [a, b] = self.edges[i as usize].verts.map(|v| self.p(v));
                let mid = (a + b) / 2.0;
                !old.iter().any(|[s, e]| {
                    let d = *e - *s;
                    let t = ((mid - *s).dot(d) / d.length_squared()).clamp(0.0, 1.0);
                    (*s + d * t).distance(mid) < 1e-7 * scale && (b - a).normalize_or_zero().dot(d.normalize_or_zero()).abs() > 0.999
                })
            })
            .collect()
    }

    fn one_cut(&self, edge: u32, t: f64) -> Result<EditMesh> {
        let course = match self.through_sides(edge, t) {
            Some(c) => c,
            None => self.level_cut(edge, t)?,
        };
        let mut draft = Draft::of(self);
        let mut names: HashMap<Node, u32> = HashMap::new();
        let mut nodes: Vec<(&Node, &DVec3)> = course.at.iter().collect();
        nodes.sort_by_key(|n| *n.0);
        for (&(a, b), &p) in nodes {
            names.insert((a, b), if a == b { a } else { draft.split(a, b, p) });
        }
        for ([x, y], _) in &course.joined {
            let (x, y) = (names[x], names[y]);
            let face = |a, b| draft.half.get(&(a, b)).map(|&t| draft.face[t as usize]);
            // Along an edge that is there nothing has to be drawn.
            if let (Some(f), Some(g)) = (face(x, y), face(y, x)) {
                if f == g {
                    draft.seams.insert(key(x, y));
                }
            }
        }
        let new: Vec<u32> = (self.verts.len() as u32..draft.verts.len() as u32).collect();
        let seams = draft.seams.into_iter().map(Into::into).collect();
        Ok(assemble(draft.verts, draft.tris, None, seams)?.without_points(&new))
    }

    /// From side to side through faces with four sides, back to the start.
    fn through_sides(&self, edge: u32, t: f64) -> Option<Course> {
        let start = self.edges.get(edge as usize)?;
        let mut course = Course { at: HashMap::new(), joined: Vec::new() };
        let (mut from, mut face) = ((start.verts[0], start.verts[1]), start.faces[0]);
        let spot = |(a, b): Node| self.p(a).lerp(self.p(b), t);
        let mut of_line: HashMap<Node, u32> = HashMap::new();
        for (i, e) in self.edges.iter().enumerate() {
            of_line.insert(key(e.verts[0], e.verts[1]), i as u32);
        }
        for _ in 0..=self.faces.len() {
            let f = &self.faces[face as usize];
            let [ring] = &f.loops[..] else { return None };
            let n = ring.len();
            // Points in a straight side are not corners.
            let corner: Vec<usize> = (0..n).filter(|&i| {
                let (a, b, c) = (self.p(ring[(i + n - 1) % n]), self.p(ring[i]), self.p(ring[(i + 1) % n]));
                (b - a).normalize_or_zero().cross((c - b).normalize_or_zero()).length() > 1e-6
            }).collect();
            if corner.len() != 4 {
                return None;
            }
            let side = (0..4).find(|&k| key(ring[corner[k]], ring[corner[(k + 1) % 4]]) == key(from.0, from.1))?;
            let ends = [ring[corner[(side + 2) % 4]], ring[corner[(side + 3) % 4]]];
            // The far side runs the other way round the face.
            let to = if ring[corner[side]] == from.0 { (ends[1], ends[0]) } else { (ends[0], ends[1]) };
            let &next = of_line.get(&key(to.0, to.1))?;
            let (p, q) = (spot(from), spot(to));
            course.at.insert(key(from.0, from.1), p);
            course.at.insert(key(to.0, to.1), q);
            let across = f.normal.cross(q - p).normalize_or_zero();
            self.joined_in(&f.tris, &|v| (self.p(v) - p).dot(across), &mut course);
            let pair = self.edges[next as usize].faces;
            face = if pair[0] == face { pair[1] } else { pair[0] };
            from = to;
            if next == edge {
                // Back at the start, and the same way round.
                return (from == (start.verts[0], start.verts[1]) && face == start.faces[0]).then_some(course);
            }
        }
        None
    }

    /// The pieces of a cut through these triangles. `side` says how far a
    /// point is to one side of it.
    fn joined_in(&self, tris: &[u32], side: &dyn Fn(u32) -> f64, course: &mut Course) {
        let small = 1e-6 * self.extent();
        for &t in tris {
            let tri = self.tris[t as usize];
            let d = tri.map(|v| Some(side(v)).filter(|d| d.abs() > small).unwrap_or(0.0));
            let mut nodes: Vec<Node> = (0..3).filter(|&k| d[k] == 0.0).map(|k| (tri[k], tri[k])).collect();
            for k in 0..3 {
                let (x, y) = (d[k], d[(k + 1) % 3]);
                if x * y < 0.0 {
                    let (a, b) = (tri[k], tri[(k + 1) % 3]);
                    let node = key(a, b);
                    course.at.entry(node).or_insert_with(|| self.p(a).lerp(self.p(b), x / (x - y)));
                    nodes.push(node);
                }
            }
            if let [x, y] = nodes[..] {
                for n in [x, y].into_iter().filter(|n| n.0 == n.1) {
                    course.at.insert(n, self.p(n.0));
                }
                course.joined.push(([x, y], self.tri_face[t as usize]));
            }
        }
    }

    /// The line in which a plane square to the edge leaves the part, as far
    /// as it hangs together with the edge.
    fn level_cut(&self, edge: u32, t: f64) -> Result<Course> {
        let e = &self.edges[edge as usize];
        let (a, b) = (self.p(e.verts[0]), self.p(e.verts[1]));
        let (p, n) = (a.lerp(b, t), (b - a).normalize_or_zero());
        let mut all = Course { at: HashMap::from([(key(e.verts[0], e.verts[1]), p)]), joined: Vec::new() };
        let every: Vec<u32> = (0..self.tris.len() as u32).collect();
        self.joined_in(&every, &|v| (self.p(v) - p).dot(n), &mut all);
        let mut next: HashMap<Node, Vec<usize>> = HashMap::new();
        for (i, j) in all.joined.iter().enumerate() {
            for n in &j.0 {
                next.entry(*n).or_default().push(i);
            }
        }
        let beyond = self.beyond_holes(&all);
        let mut out = Course { at: HashMap::new(), joined: Vec::new() };
        let mut open = vec![key(e.verts[0], e.verts[1])];
        let mut done = vec![false; all.joined.len()];
        while let Some(n) = open.pop() {
            if out.at.insert(n, all.at[&n]).is_some() {
                continue;
            }
            for &i in next.get(&n).into_iter().flatten() {
                if !std::mem::replace(&mut done[i], true) {
                    out.joined.push(all.joined[i]);
                    open.extend(all.joined[i].0);
                    open.extend(beyond.get(&i).into_iter().flatten());
                }
            }
        }
        if out.joined.len() < 3 {
            return say("no line can be cut here; choose a longer edge");
        }
        Ok(out)
    }

    /// A cut that runs from the outline of a face to a hole in it parts
    /// nothing until it goes on behind the hole. For each such piece of the
    /// cut: where the others begin that belong to it.
    fn beyond_holes(&self, all: &Course) -> HashMap<usize, Vec<Node>> {
        let mut of_face: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, j) in all.joined.iter().enumerate().filter(|(_, j)| self.faces[j.1 as usize].loops.len() > 1) {
            of_face.entry(j.1).or_default().push(i);
        }
        let mut out = HashMap::new();
        for (f, pieces) in of_face {
            let mut ring_at: HashMap<Node, usize> = HashMap::new();
            for (k, l) in self.faces[f as usize].loops.iter().enumerate() {
                for i in 0..l.len() {
                    ring_at.insert((l[i], l[i]), k);
                    ring_at.insert(key(l[i], l[(i + 1) % l.len()]), k);
                }
            }
            // Runs: pieces that follow one another inside the face.
            let mut run: Vec<usize> = (0..pieces.len()).collect();
            let mut inner: HashMap<Node, usize> = HashMap::new();
            for (i, &p) in pieces.iter().enumerate() {
                for n in all.joined[p].0.iter().filter(|n| !ring_at.contains_key(n)) {
                    if let Some(&o) = inner.get(n) {
                        let (from, to) = (run[i], run[o]);
                        run.iter_mut().filter(|r| **r == from).for_each(|r| *r = to);
                    } else {
                        inner.insert(*n, i);
                    }
                }
            }
            let rings = |r: usize| -> HashSet<usize> { (0..pieces.len()).filter(|&i| run[i] == r).flat_map(|i| all.joined[pieces[i]].0).filter_map(|n| ring_at.get(&n).copied()).collect() };
            let touched: HashMap<usize, HashSet<usize>> = run.iter().map(|&r| (r, rings(r))).collect();
            for (i, &p) in pieces.iter().enumerate() {
                let own = &touched[&run[i]];
                if own.len() > 1 {
                    out.insert(p, (0..pieces.len()).filter(|&o| run[o] != run[i] && !touched[&run[o]].is_disjoint(own)).map(|o| all.joined[pieces[o]].0[0]).collect());
                }
            }
        }
        out
    }

    /// Draw the outline of a face once more, `margin` inside it. Nothing
    /// moves yet, but the middle is a face of its own then, to be pulled,
    /// moved, turned or stretched. Gives the new mesh and the middle.
    pub fn inner_outline(&self, face: u32, margin: f64) -> Result<(EditMesh, Vec<u32>)> {
        guarded(|| {
            let Some(f) = self.faces.get(face as usize) else {
                return say("that face no longer exists; select it again");
            };
            let scale = self.extent();
            if !(margin.is_finite() && margin > 1e-6 * scale) {
                return say("the margin has to be greater than 0");
            }
            let inner = self.smaller(f, margin)?;
            let first = self.verts.len() as u32;
            let mut verts = self.verts.clone();
            let mut rings: Vec<Vec<u32>> = Vec::new();
            for ring in &inner {
                let from = verts.len() as u32;
                verts.extend(ring);
                rings.push((from..verts.len() as u32).collect());
            }
            let mut around = f.loops.clone();
            around.extend(rings.iter().map(|r| r.iter().rev().copied().collect()));
            let at = |v: u32| verts[v as usize];
            let (Some(middle), Some(rim)) = (fill(&rings, &at, f.normal, scale), fill(&around, &at, f.normal, scale)) else {
                return say("the outline of this face cannot be drawn smaller; try another margin");
            };
            let mut tris: Vec<[u32; 3]> = (0..self.tris.len()).filter(|&t| self.tri_face[t] != face).map(|t| self.tris[t]).collect();
            tris.extend(rim);
            tris.extend(middle);
            let mut seams = self.seams.clone();
            seams.extend(rings.iter().flat_map(|r| (0..r.len()).map(|i| <[u32; 2]>::from(key(r[i], r[(i + 1) % r.len()])))));
            let mesh = assemble(verts, tris, None, seams)?;
            let new = (0..mesh.faces.len() as u32).filter(|&i| mesh.faces[i as usize].loops.iter().flatten().all(|&v| v >= first)).collect();
            Ok((mesh, new))
        })
    }

    /// The outlines of a face drawn `margin` smaller, in space.
    pub(super) fn smaller(&self, f: &Face, margin: f64) -> Result<Vec<Vec<DVec3>>> {
        let (ex, ey) = plane_basis(f.normal);
        let outline: Vec<Vec<Vec2>> = f
            .loops
            .iter()
            .map(|l| {
                l.iter()
                    .map(|&v| {
                        let q = self.p(v) - f.centroid;
                        Vec2::new(q.dot(ex), q.dot(ey))
                    })
                    .collect()
            })
            .collect();
        let smaller = crate::profile::offset(&CrossSection::new(outline), -margin);
        let scale = self.extent();
        if smaller.is_empty() || smaller.area() <= 1e-9 * scale * scale {
            return say(format!("an inset of {margin} mm leaves nothing of this face; use a smaller inset"));
        }
        Ok(smaller.to_polygons().iter().map(|r| r.iter().map(|p| f.centroid + ex * p.x + ey * p.y).collect()).collect())
    }

    /// The same mesh without those of the given points that shape nothing:
    /// points in the middle of a straight edge or of a flat face. When that
    /// cannot be done the mesh stays as it is.
    pub(super) fn without_points(self, wanted: &[u32]) -> EditMesh {
        self.try_without(wanted).unwrap_or(self)
    }

    fn try_without(&self, wanted: &[u32]) -> Option<EditMesh> {
        let wanted: HashSet<u32> = wanted.iter().copied().collect();
        let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
        for e in &self.edges {
            for (a, b) in [(e.verts[0], e.verts[1]), (e.verts[1], e.verts[0])] {
                if wanted.contains(&a) {
                    next.entry(a).or_default().push(b);
                }
            }
        }
        let scale = self.extent();
        let needless = |v: u32| match next.get(&v).map(Vec::as_slice) {
            None => true,
            Some(&[a, b]) => {
                let (x, y) = (self.p(a) - self.p(v), self.p(b) - self.p(v));
                x.dot(y) < 0.0 && x.cross(y).length() <= 1e-9 * scale * (x - y).length()
            }
            _ => false,
        };
        let drop: HashSet<u32> = wanted.iter().copied().filter(|&v| needless(v)).collect();
        if drop.is_empty() {
            return None;
        }
        let mut tris = Vec::with_capacity(self.tris.len());
        let mut seams: HashSet<Node> = self.seams.iter().filter(|s| !drop.contains(&s[0]) && !drop.contains(&s[1])).map(|s| (s[0], s[1])).collect();
        let was_line = |a: u32, b: u32| self.seams.binary_search(&key(a, b).into()).is_ok();
        for f in &self.faces {
            let own: HashSet<u32> = f.tris.iter().flat_map(|&t| self.tris[t as usize]).collect();
            if own.is_disjoint(&drop) {
                tris.extend(f.tris.iter().map(|&t| self.tris[t as usize]));
                continue;
            }
            let on: HashSet<u32> = f.loops.iter().flatten().copied().collect();
            if own.iter().any(|v| !on.contains(v) && !drop.contains(v)) {
                return None;
            }
            let mut loops = Vec::new();
            for l in &f.loops {
                let kept: Vec<usize> = (0..l.len()).filter(|&i| !drop.contains(&l[i])).collect();
                if kept.len() < 3 {
                    return None;
                }
                for (k, &i) in kept.iter().enumerate() {
                    if was_line(l[i], l[(i + 1) % l.len()]) {
                        seams.insert(key(l[i], l[kept[(k + 1) % kept.len()]]));
                    }
                }
                loops.push(kept.into_iter().map(|i| l[i]).collect::<Vec<u32>>());
            }
            tris.extend(fill(&loops, &|v| self.p(v), f.normal, scale)?);
        }
        compact(&self.verts, &tris, seams).ok()
    }

    // -- lines and cutting with other bodies --------------------------------

    /// The part as a body whose pieces remember which face they came from.
    pub(super) fn tagged(&self) -> Result<(Solid, u32)> {
        let id = Manifold::reserve_ids(1);
        let gl = MeshGL64 {
            num_prop: 3,
            vert_properties: self.verts.iter().flat_map(|p| p.to_array()).collect(),
            tri_verts: self.tris.iter().flatten().map(|&i| i as u64).collect(),
            face_id: self.tri_face.iter().map(|&f| f as u64).collect(),
            run_original_id: vec![id],
            ..Default::default()
        };
        Ok((Solid::checked(Manifold::from_mesh_gl64(&gl))?, id))
    }

    /// What became of this part after it was cut or added to, with the
    /// lines that were drawn on it.
    pub(super) fn with_lines_of(&self, body: &Solid, id: u32) -> Result<EditMesh> {
        let gl = body.0.get_mesh_gl64(-1);
        let stride = (gl.num_prop as usize).max(3);
        let raw = TriMesh {
            positions: gl.vert_properties.chunks_exact(stride).map(|c| [c[0], c[1], c[2]]).collect(),
            tris: gl.tri_verts.chunks_exact(3).map(|t| [t[0] as u32, t[1] as u32, t[2] as u32]).collect(),
        };
        let mut from = vec![None; raw.tris.len()];
        for (run, &original) in gl.run_original_id.iter().enumerate() {
            let end = gl.run_index.get(run + 1).map_or(from.len(), |&i| i as usize / 3);
            for t in (gl.run_index.get(run).map_or(0, |&i| i as usize / 3))..end.min(from.len()) {
                if original == id {
                    from[t] = gl.face_id.get(t).map(|&f| f as u32);
                }
            }
        }
        // Points that lie on each other are one, as everywhere here.
        let joined = weld(&raw);
        if joined.tris.len() != raw.tris.len() {
            return EditMesh::new(&raw);
        }
        let verts: Vec<DVec3> = joined.positions.iter().map(|p| DVec3::from_array(*p)).collect();
        let parted: HashSet<Node> = self.seams.iter().filter_map(|s| self.edges.iter().find(|e| key(e.verts[0], e.verts[1]) == (s[0], s[1]))).map(|e| key(e.faces[0], e.faces[1])).collect();
        let half: HashMap<(u32, u32), usize> = joined.tris.iter().enumerate().flat_map(|(t, tri)| (0..3).map(move |k| ((tri[k], tri[(k + 1) % 3]), t))).collect();
        let mut seams = Vec::new();
        for (&(a, b), &t) in &half {
            if let (true, Some(&u)) = (a < b, half.get(&(b, a))) {
                if let (Some(f), Some(g)) = (from[t], from[u]) {
                    if f != g && parted.contains(&key(f, g)) {
                        seams.push([a, b]);
                    }
                }
            }
        }
        // Points the person has put on an edge stay; what the cutting left
        // in straight edges and flat faces goes.
        let scale = self.extent();
        let own = self.verts.iter().copied().collect::<Vec<_>>();
        let mesh = assemble(verts, joined.tris, None, seams)?;
        let all: Vec<u32> = (0..mesh.verts.len() as u32).filter(|&v| !own.iter().any(|p| p.distance(mesh.p(v)) < 1e-9 * scale)).collect();
        let mesh = mesh.without_points(&all);
        let left: Vec<u32> = (0..mesh.verts.len() as u32).collect();
        // Old corners that now lie in a straight edge were corners before.
        let plain: Vec<u32> = left.into_iter().filter(|&v| self.point_at(mesh.p(v)).is_some_and(|o| !self.straight(o))).collect();
        Ok(mesh.without_points(&plain))
    }

    /// The point of the mesh at a place, if there is one.
    pub(super) fn point_at(&self, p: DVec3) -> Option<u32> {
        let near = 1e-7 * self.extent();
        self.verts.iter().position(|q| q.distance(p) <= near).map(|i| i as u32)
    }

    /// Whether a point lies in the middle of one straight edge.
    fn straight(&self, v: u32) -> bool {
        let ends: Vec<DVec3> = self.edges.iter().filter(|e| e.verts.contains(&v)).map(|e| self.p(if e.verts[0] == v { e.verts[1] } else { e.verts[0] }) - self.p(v)).collect();
        matches!(ends[..], [x, y] if x.dot(y) < 0.0 && x.cross(y).length() <= 1e-9 * self.extent() * (x - y).length())
    }

    /// Like [`Self::push_pull`] and [`Self::inset_push_pull`], with the
    /// lines drawn on the part kept.
    pub fn pushed(&self, face: u32, margin: f64, distance: f64) -> Result<EditMesh> {
        if !self.has_lines() {
            return EditMesh::from_solid(&if margin > 0.0 { self.inset_push_pull(face, margin, distance)? } else { self.push_pull(face, distance)? });
        }
        guarded(|| {
            let (body, id) = self.tagged()?;
            self.with_lines_of(&self.push_on(body, face, margin, distance)?, id)?.sound("this push does not leave a clean printable part; try a slightly different distance")
        })
    }

    /// Like [`Self::chamfer`] (no `segments`) and [`Self::fillet`], with the
    /// lines drawn on the part kept.
    pub fn beveled(&self, edges: &[u32], size: f64, segments: Option<u32>) -> Result<EditMesh> {
        if !self.has_lines() {
            return EditMesh::from_solid(&match segments {
                Some(n) => self.fillet(edges, size, n)?,
                None => self.chamfer(edges, size)?,
            });
        }
        guarded(|| {
            let (body, id) = self.tagged()?;
            self.with_lines_of(&self.blend_on(body, edges, size, segments)?, id)?.sound("this size does not leave a clean printable part here; try a slightly different value")
        })
    }
}

/// A mesh from the points its triangles use, numbered in their order.
pub(super) fn compact(verts: &[DVec3], tris: &[[u32; 3]], seams: impl IntoIterator<Item = Node>) -> Result<EditMesh> {
    let mut used = vec![false; verts.len()];
    for v in tris.iter().flatten() {
        used[*v as usize] = true;
    }
    let mut name = vec![u32::MAX; verts.len()];
    let mut kept = Vec::new();
    for (i, p) in verts.iter().enumerate().filter(|(i, _)| used[*i]) {
        name[i] = kept.len() as u32;
        kept.push(*p);
    }
    let seams = seams.into_iter().map(|(a, b)| [name[a as usize], name[b as usize]]).filter(|s| s[0] != u32::MAX && s[1] != u32::MAX).collect();
    assemble(kept, tris.iter().map(|t| t.map(|v| name[v as usize])).collect(), None, seams)
}
