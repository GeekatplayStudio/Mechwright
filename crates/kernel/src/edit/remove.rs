//! Taking points, lines and faces away, and closing what is left open.

use std::collections::{HashMap, HashSet};

use super::lines::{compact, fill, key};
use super::*;

/// A cover over `loops`, each given in the direction the cover goes round
/// it. Openings in one plane are covered together, so a ring stays a ring.
/// `None` when an opening cannot be covered.
fn cover(verts: &[DVec3], loops: &[Vec<u32>], scale: f64) -> Option<Vec<[u32; 3]>> {
    let at = |v: u32| verts[v as usize];
    let newell = |l: &[u32]| (0..l.len()).map(|i| at(l[i]).cross(at(l[(i + 1) % l.len()]))).sum::<DVec3>();
    let mut planes: Vec<(DVec3, f64, Vec<Vec<u32>>)> = Vec::new();
    let mut bent: Vec<&Vec<u32>> = Vec::new();
    let mut order: Vec<&Vec<u32>> = loops.iter().collect();
    order.sort_by(|a, b| newell(b).length().total_cmp(&newell(a).length()));
    for l in order {
        let n = newell(l).normalize_or_zero();
        let height = at(l[0]).dot(n);
        if n == DVec3::ZERO || l.iter().any(|&v| (at(v).dot(n) - height).abs() > 1e-7 * scale) {
            bent.push(l);
            continue;
        }
        match planes.iter_mut().find(|(m, h, _)| m.dot(n).abs() > 1.0 - 1e-9 && (at(l[0]).dot(*m) - *h).abs() < 1e-7 * scale) {
            Some(p) => p.2.push(l.clone()),
            None => planes.push((n, height, vec![l.clone()])),
        }
    }
    let mut out = Vec::new();
    for (n, _, loops) in &planes {
        out.extend(fill(loops, &at, *n, scale)?);
    }
    for l in bent {
        out.extend(stretch_over(verts, l)?);
    }
    Some(out)
}

/// The smallest skin over an opening that does not lie in a plane.
fn stretch_over(verts: &[DVec3], ring: &[u32]) -> Option<Vec<[u32; 3]>> {
    let n = ring.len();
    if !(3..=240).contains(&n) {
        return None;
    }
    let p = |i: usize| verts[ring[i] as usize];
    let area = |a: usize, b: usize, c: usize| (p(b) - p(a)).cross(p(c) - p(a)).length();
    let mut best = vec![vec![0.0f64; n]; n];
    let mut by = vec![vec![0usize; n]; n];
    for span in 2..n {
        for i in 0..n - span {
            let j = i + span;
            (best[i][j], by[i][j]) = (i + 1..j).map(|k| (best[i][k] + best[k][j] + area(i, k, j), k)).min_by(|a, b| a.0.total_cmp(&b.0))?;
        }
    }
    let mut out = Vec::with_capacity(n - 2);
    let mut open = vec![(0, n - 1)];
    while let Some((i, j)) = open.pop() {
        if j > i + 1 {
            let k = by[i][j];
            out.push([ring[i], ring[k], ring[j]]);
            open.extend([(i, k), (k, j)]);
        }
    }
    Some(out)
}

/// Pairs of points as closed rings. `None` when they do not close.
fn rings(pairs: &[(u32, u32)]) -> Option<Vec<Vec<u32>>> {
    let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(a, b) in pairs {
        next.entry(a).or_default().push(b);
    }
    let mut out = Vec::new();
    for &(start, _) in pairs {
        while let Some(mut v) = next.get_mut(&start).and_then(Vec::pop) {
            let mut ring = vec![start];
            while v != start {
                if ring.len() > pairs.len() {
                    return None;
                }
                ring.push(v);
                v = next.get_mut(&v)?.pop()?;
            }
            out.push(ring);
        }
    }
    Some(out)
}

impl EditMesh {
    /// Take the selected elements away and close the part again.
    ///
    /// * Faces: what they stood on or led into is covered flat. All faces of
    ///   a hole fill the hole, all faces of a boss take the boss off.
    /// * Edges: lines that were drawn go, and the faces beside them are one
    ///   again. An edge at which the part bends cannot be taken alone.
    /// * Points: a corner is cut off along the points next to it.
    pub fn remove(&self, elements: &[Element]) -> Result<EditMesh> {
        guarded(|| {
            self.element_vertices(elements)?;
            let pick = |f: &dyn Fn(&Element) -> Option<u32>| elements.iter().filter_map(f).collect::<HashSet<u32>>();
            let faces = pick(&|e| if let Element::Face(i) = e { Some(*i) } else { None });
            let edges = pick(&|e| if let Element::Edge(i) = e { Some(*i) } else { None });
            let points = pick(&|e| if let Element::Vertex(i) = e { Some(*i) } else { None });
            match (faces.is_empty(), edges.is_empty(), points.is_empty()) {
                (false, true, true) => self.without_faces(&faces),
                (true, false, true) => self.without_edges(&edges),
                (true, true, false) => self.without_corners(&points),
                (true, true, true) => say("select points, lines or faces to remove"),
                _ => say("remove points, lines and faces one kind at a time"),
            }
        })
    }

    fn without_faces(&self, gone: &HashSet<u32>) -> Result<EditMesh> {
        if gone.len() == self.faces.len() {
            return say("these are all faces of the part; delete the part instead");
        }
        let scale = self.extent();
        let keeps = |t: usize| !gone.contains(&self.tri_face[t]);
        let mut tris: Vec<[u32; 3]> = (0..self.tris.len()).filter(|&t| keeps(t)).map(|t| self.tris[t]).collect();
        let half: HashSet<(u32, u32)> = tris.iter().flat_map(|t| (0..3).map(move |k| (t[k], t[(k + 1) % 3]))).collect();
        let mut open: Vec<(u32, u32)> = half.iter().filter(|(a, b)| !half.contains(&(*b, *a))).map(|(a, b)| (*b, *a)).collect();
        open.sort_unstable();
        let covered = rings(&open).and_then(|r| cover(&self.verts, &r, scale));
        let Some(lid) = covered else {
            return say("what these faces leave open cannot be closed; choose all faces of the hole, the pocket or the boss");
        };
        tris.extend(lid);
        let rim: HashSet<u32> = open.iter().map(|o| o.0).collect();
        let places: Vec<DVec3> = rim.iter().map(|&v| self.p(v)).collect();
        let mesh = compact(&self.verts, &tris, self.seams.iter().map(|s| (s[0], s[1])))
            .map_err(|_| KernelError::InvalidDimension("the part would touch itself without these faces; choose all faces of the hole, the pocket or the boss".into()))?;
        if (mesh_volume(&mesh.verts, &mesh.tris) - mesh_volume(&self.verts, &self.tris)).abs() <= 1e-9 * scale.powi(3) && !self.has_lines() {
            return say("the same face would close this again; choose all faces of the hole, the pocket or the boss");
        }
        // The rim of a hole that is filled is no edge any more.
        let old: Vec<u32> = places.iter().filter_map(|p| mesh.point_at(*p)).collect();
        mesh.without_points(&old).sound("the part would pass through itself without these faces; choose all faces of the hole, the pocket or the boss")
    }

    fn without_edges(&self, gone: &HashSet<u32>) -> Result<EditMesh> {
        if gone.iter().any(|&e| !self.is_line(e)) {
            return say("only lines that were drawn can be removed; the part needs the edges at which it bends. Remove a face or a point, or merge points");
        }
        let pairs: HashSet<(u32, u32)> = gone.iter().map(|&e| self.edges[e as usize].verts).map(|[a, b]| key(a, b)).collect();
        let bent = gone.iter().any(|&e| (self.edges[e as usize].dihedral_deg - 180.0).abs() > 1e-2);
        if bent {
            return say("the part bends at this line now, so it is needed");
        }
        let left = self.seams.iter().copied().filter(|s| !pairs.contains(&(s[0], s[1]))).collect();
        let ends: Vec<u32> = pairs.iter().flat_map(|p| [p.0, p.1]).collect::<HashSet<u32>>().into_iter().collect();
        Ok(assemble(self.verts.clone(), self.tris.clone(), None, left)?.without_points(&ends))
    }

    fn without_corners(&self, gone: &HashSet<u32>) -> Result<EditMesh> {
        let places: Vec<DVec3> = gone.iter().map(|&v| self.p(v)).collect();
        let mut mesh = self.clone();
        for p in places {
            // A neighbour may have gone together with another point.
            if let Some(v) = mesh.point_at(p) {
                mesh = mesh.without_corner(v)?;
            }
        }
        mesh.sound("the part would pass through itself without this point")
    }

    fn without_corner(&self, v: u32) -> Result<EditMesh> {
        let simpler = self.clone().without_points(&[v]);
        if simpler.verts.len() < self.verts.len() {
            return Ok(simpler);
        }
        let scale = self.extent();
        let cannot = || say("this point cannot be removed: what is left would not close");
        let mut tris = Vec::with_capacity(self.tris.len());
        let mut open = Vec::new();
        for f in &self.faces {
            if !f.loops.iter().flatten().any(|&u| u == v) {
                tris.extend(f.tris.iter().map(|&t| self.tris[t as usize]));
                continue;
            }
            let mut loops = Vec::new();
            for l in &f.loops {
                let at: Vec<usize> = (0..l.len()).filter(|&i| l[i] == v).collect();
                match at[..] {
                    [] => loops.push(l.clone()),
                    [i] => {
                        open.push((l[(i + 1) % l.len()], l[(i + l.len() - 1) % l.len()]));
                        let left: Vec<u32> = l.iter().copied().filter(|u| *u != v).collect();
                        if left.len() >= 3 {
                            loops.push(left);
                        }
                        // A triangle that loses a corner is gone: its far
                        // side opens, which is the same pair of points.
                    }
                    _ => return cannot(),
                }
            }
            if loops.is_empty() {
                continue;
            }
            match fill(&loops, &|u| self.p(u), f.normal, scale) {
                Some(t) => tris.extend(t),
                None => return cannot(),
            }
        }
        let Some(lid) = rings(&open).and_then(|r| cover(&self.verts, &r, scale)) else { return cannot() };
        tris.extend(lid);
        compact(&self.verts, &tris, self.seams.iter().filter(|s| !s.contains(&v)).map(|s| (s[0], s[1]))).or_else(|_| cannot())
    }
}
