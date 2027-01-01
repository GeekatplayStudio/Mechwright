//! Making a whole part round and smooth from its rough shape, by dividing
//! its faces again and again (the rule of Catmull and Clark).

use std::collections::{HashMap, HashSet};

use super::lines::key;
use super::*;

/// More triangles than this are of no use to a printer.
const MOST: usize = 300_000;

impl EditMesh {
    /// The part with its corners and edges smoothed out. Each step makes
    /// four faces of one. At the edges in `sharp` the surface keeps its
    /// bend: the rim a part stands on stays flat and gets round. Where three
    /// of them meet the corner stays. Lines drawn
    /// near an edge hold the surface closer to it. The part gets a little
    /// smaller, since its corners are drawn in.
    pub fn smoothed(&self, steps: u32, sharp: &[u32]) -> Result<EditMesh> {
        guarded(|| {
            if !(1..=5).contains(&steps) {
                return say("smoothing takes 1 to 5 steps");
            }
            let mut creases: HashSet<(u32, u32)> = HashSet::new();
            for &e in sharp {
                let Some(e) = self.edges.get(e as usize) else {
                    return say("one of the selected edges no longer exists; select it again");
                };
                creases.insert(key(e.verts[0], e.verts[1]));
            }
            let mut faces = self.plates();
            if faces.iter().map(Vec::len).sum::<usize>() * 2 * 4usize.pow(steps - 1) > MOST {
                return say("this would make too many triangles; take fewer steps, or a part with fewer faces");
            }
            let mut verts = self.verts.clone();
            for _ in 0..steps {
                (verts, faces, creases) = divide(&verts, &faces, &creases);
            }
            let d = |a: u32, b: u32| verts[a as usize].distance_squared(verts[b as usize]);
            let tris = faces.iter().flat_map(|f| {
                let [a, b, c, e] = [f[0], f[1], f[2], f[3]];
                if d(a, c) <= d(b, e) { [[a, b, c], [a, c, e]] } else { [[a, b, e], [b, c, e]] }
            }).collect();
            let refused = "this shape folds over itself when it is smoothed; draw lines around its thin places first";
            assemble(verts, tris, None, Vec::new()).and_then(|m| m.sound(refused)).map_err(|_| KernelError::InvalidDimension(refused.into()))
        })
    }

    /// The faces as rings of points: whole where that divides well, in
    /// triangles where a face has holes or hollow corners.
    fn plates(&self) -> Vec<Vec<u32>> {
        let mut out = Vec::new();
        for f in &self.faces {
            let plain = match &f.loops[..] {
                [l] => {
                    let on: HashSet<u32> = l.iter().copied().collect();
                    let n = l.len();
                    let round = (0..n).all(|i| {
                        let (a, b, c) = (self.p(l[i]), self.p(l[(i + 1) % n]), self.p(l[(i + 2) % n]));
                        (b - a).cross(c - b).dot(f.normal) >= -1e-12 * self.extent().powi(2)
                    });
                    round && on.len() == n && f.tris.iter().flat_map(|&t| self.tris[t as usize]).all(|v| on.contains(&v))
                }
                _ => false,
            };
            if plain {
                out.push(f.loops[0].clone());
            } else {
                out.extend(f.tris.iter().map(|&t| self.tris[t as usize].to_vec()));
            }
        }
        out
    }
}

type Plates = (Vec<DVec3>, Vec<Vec<u32>>, HashSet<(u32, u32)>);

/// One step: a point in each face and on each edge, and four-sided faces
/// between them.
fn divide(verts: &[DVec3], faces: &[Vec<u32>], creases: &HashSet<(u32, u32)>) -> Plates {
    let at = |v: u32| verts[v as usize];
    let middle: Vec<DVec3> = faces.iter().map(|f| f.iter().map(|&v| at(v)).sum::<DVec3>() / f.len() as f64).collect();
    // Edges in the order they are met, so that the result is always the same.
    let mut edge: HashMap<(u32, u32), usize> = HashMap::new();
    let mut edges: Vec<((u32, u32), DVec3, usize)> = Vec::new();
    for (i, f) in faces.iter().enumerate() {
        for k in 0..f.len() {
            let pair = key(f[k], f[(k + 1) % f.len()]);
            let e = *edge.entry(pair).or_insert_with(|| {
                edges.push((pair, DVec3::ZERO, 0));
                edges.len() - 1
            });
            edges[e].1 += middle[i];
            edges[e].2 += 1;
        }
    }
    let n = verts.len();
    #[derive(Clone, Default)]
    struct Around {
        faces: DVec3,
        sides: f64,
        edges: DVec3,
        sharp: Vec<u32>,
    }
    let mut around = vec![Around::default(); n];
    for (i, f) in faces.iter().enumerate() {
        for &v in f {
            around[v as usize].faces += middle[i];
            around[v as usize].sides += 1.0;
        }
    }
    let mut out = Vec::with_capacity(n + edges.len() + faces.len());
    out.resize(n, DVec3::ZERO);
    let mut next = HashSet::new();
    for (i, &((a, b), sum, _)) in edges.iter().enumerate() {
        let half = (at(a) + at(b)) / 2.0;
        for (v, w) in [(a, b), (b, a)] {
            around[v as usize].edges += half;
            if creases.contains(&(a, b)) {
                around[v as usize].sharp.push(w);
            }
        }
        if creases.contains(&(a, b)) {
            out.push(half);
            let m = (n + i) as u32;
            next.extend([key(a, m), key(m, b)]);
        } else {
            out.push((at(a) + at(b) + sum) / 4.0);
        }
    }
    for (v, a) in around.iter().enumerate() {
        let p = verts[v];
        out[v] = match a.sharp[..] {
            _ if a.sides == 0.0 => p,
            [] | [_] => (a.faces / a.sides + a.edges / a.sides * 2.0 + p * (a.sides - 3.0)) / a.sides,
            // A sharp edge is a smooth curve itself: a square rim gets round.
            [x, y] => (p * 6.0 + at(x) + at(y)) / 8.0,
            _ => p,
        };
    }
    let mut plates = Vec::new();
    for (i, f) in faces.iter().enumerate() {
        let m = out.len() as u32;
        out.push(middle[i]);
        for k in 0..f.len() {
            let side = |k: usize| (n + edge[&key(f[k % f.len()], f[(k + 1) % f.len()])]) as u32;
            plates.push(vec![f[k], side(k), m, side(k + f.len() - 1)]);
        }
    }
    (out, plates, next)
}
