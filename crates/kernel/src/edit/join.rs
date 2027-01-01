//! Bringing things together: several points into one, two faces by walls.

use std::collections::HashSet;

use super::lines::{compact, fill};
use super::*;

impl EditMesh {
    /// Bring the selected points, or the ends of the selected edges, or the
    /// corners of the selected faces together in one point at their middle.
    /// Gives the new mesh and that point.
    pub fn merge(&self, elements: &[Element]) -> Result<(EditMesh, u32)> {
        guarded(|| {
            let ids = self.element_vertices(elements)?;
            if ids.len() < 2 {
                return say("select two points or more, or an edge, to merge");
            }
            let scale = self.extent();
            let middle = ids.iter().map(|&v| self.p(v)).sum::<DVec3>() / ids.len() as f64;
            let one = ids[0];
            let together: HashSet<u32> = ids.into_iter().collect();
            let name = |v: u32| if together.contains(&v) { one } else { v };
            let mut verts = self.verts.clone();
            verts[one as usize] = middle;
            let cannot = "these points cannot come together: the part would touch itself. Merge points that are next to each other";
            let mut tris: Vec<[u32; 3]> = Vec::with_capacity(self.tris.len());
            for f in &self.faces {
                let own = || f.tris.iter().map(|&t| self.tris[t as usize]);
                if !own().flatten().any(|v| together.contains(&v)) {
                    tris.extend(own());
                    continue;
                }
                let on: HashSet<u32> = f.loops.iter().flatten().copied().collect();
                if own().flatten().any(|v| !on.contains(&v)) {
                    tris.extend(own().map(|t| t.map(name)).filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]));
                    continue;
                }
                let mut loops: Vec<Vec<u32>> = Vec::new();
                for l in &f.loops {
                    let mut l: Vec<u32> = l.iter().map(|&v| name(v)).collect();
                    l.dedup();
                    while l.len() > 1 && l.first() == l.last() {
                        l.pop();
                    }
                    if l.iter().filter(|v| **v == one).count() > 1 {
                        return say(cannot);
                    }
                    if l.len() >= 3 {
                        loops.push(l);
                    }
                }
                if !loops.is_empty() {
                    tris.extend(fill(&loops, &|v| verts[v as usize], f.normal, scale).ok_or_else(|| KernelError::InvalidDimension(cannot.into()))?);
                }
            }
            let seams: Vec<(u32, u32)> = self.seams.iter().map(|s| (name(s[0]), name(s[1]))).filter(|s| s.0 != s.1).collect();
            let mesh = compact(&verts, &tris, seams).and_then(|m| m.sound(cannot)).map_err(|_| KernelError::InvalidDimension(cannot.into()))?;
            let point = mesh.point_at(middle).unwrap_or(0);
            Ok((mesh, point))
        })
    }

    /// Take two faces away and join their outlines by walls: a tunnel when
    /// they lie on two sides of the part, an arm when they face each other.
    pub fn bridge(&self, a: u32, b: u32) -> Result<EditMesh> {
        guarded(|| {
            let (Some(f), Some(g)) = (self.faces.get(a as usize), self.faces.get(b as usize)) else {
                return say("one of the faces no longer exists; select them again");
            };
            if a == b {
                return say("select two different faces to bridge");
            }
            let ([x], [y]) = (&f.loops[..], &g.loops[..]) else {
                return say("a face with a hole in it cannot be bridged");
            };
            if x.iter().any(|v| y.contains(v)) {
                return say("these two faces touch; bridge faces that lie apart");
            }
            let mut tris: Vec<[u32; 3]> = (0..self.tris.len()).filter(|&t| self.tri_face[t] != a && self.tri_face[t] != b).map(|t| self.tris[t]).collect();
            // The second outline runs the other way, seen along the walls.
            let y: Vec<u32> = y.iter().rev().copied().collect();
            tris.extend(self.walls(x, &y, f.centroid, g.centroid));
            let mesh = compact(&self.verts, &tris, self.seams.iter().map(|s| (s[0], s[1])))?;
            let rim: Vec<u32> = x.iter().chain(&y).filter_map(|&v| mesh.point_at(self.p(v))).collect();
            mesh.without_points(&rim).sound("the walls between these faces would pass through the part or through each other; draw a smaller outline inside the faces first")
        })
    }

    /// Triangles between two outlines that run the same way round.
    fn walls(&self, x: &[u32], y: &[u32], from: DVec3, to: DVec3) -> Vec<[u32; 3]> {
        let (n, m) = (x.len(), y.len());
        // Compared as if the two lay on each other, so that a tunnel that
        // leans does not wind.
        let gap = |i: usize, j: usize| ((self.p(x[i % n]) - from) - (self.p(y[j % m]) - to)).length_squared();
        let start = if n == m {
            (0..m).min_by(|&s, &t| (0..n).map(|i| gap(i, i + s)).sum::<f64>().total_cmp(&(0..n).map(|i| gap(i, i + t)).sum::<f64>())).unwrap_or(0)
        } else {
            (0..m).min_by(|&s, &t| gap(0, s).total_cmp(&gap(0, t))).unwrap_or(0)
        };
        let (mut i, mut j) = (0, 0);
        let mut out = Vec::with_capacity(n + m);
        while i < n || j < m {
            let (a, b) = (x[i % n], y[(start + j) % m]);
            let on_x = j >= m || i < n && if n == m { i <= j } else { gap(i + 1, start + j) * 1.000_001 <= gap(i, start + j + 1) };
            if on_x {
                out.push([a, x[(i + 1) % n], b]);
                i += 1;
            } else {
                out.push([a, y[(start + j + 1) % m], b]);
                j += 1;
            }
        }
        out
    }

    /// Whether two faces share no corner, so that walls can stand between
    /// them.
    pub fn apart(&self, a: u32, b: u32) -> bool {
        let of = |f: u32| self.faces.get(f as usize).map(|f| f.loops.iter().flatten().copied().collect::<HashSet<u32>>());
        matches!((of(a), of(b)), (Some(x), Some(y)) if x.is_disjoint(&y))
    }
}
