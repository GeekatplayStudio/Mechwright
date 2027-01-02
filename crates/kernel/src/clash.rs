//! Which parts are inside each other. The exact answer needs the common
//! volume of two solids, which is slow; most pairs never need it. A tree of
//! boxes over the triangles of each part tells quickly that two surfaces
//! do not meet, and a pair that has not moved against each other since the
//! last look keeps its answer.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use glam::{DMat4, DVec3};

use crate::scene::{Clash, Id};
use crate::{Solid, TriMesh};

/// Surfaces nearer than this count as meeting, and are measured exactly.
const NEAR: f64 = 1e-7;
/// Triangles in the smallest box of the tree.
const LEAF: usize = 4;

struct Node {
    mid: DVec3,
    half: DVec3,
    /// The first triangle of a leaf, or the second branch; the first branch
    /// is always the next node.
    at: u32,
    /// How many triangles a leaf holds; 0 for a branch.
    count: u32,
}

/// The surface of a part in its own axes, ready to be tested against others.
pub struct Skin {
    tris: Vec<[DVec3; 3]>,
    nodes: Vec<Node>,
    /// A point of each separate piece of the surface.
    pieces: Vec<DVec3>,
}

impl Skin {
    pub fn new(mesh: &TriMesh) -> Skin {
        let mut skin = Skin { tris: mesh.tris.iter().map(|t| t.map(|i| mesh.p(i))).collect(), nodes: Vec::new(), pieces: pieces(mesh) };
        let n = skin.tris.len();
        if n > 0 {
            skin.grow(0, n);
        }
        skin
    }

    fn grow(&mut self, from: usize, to: usize) {
        let (mut lo, mut hi) = (DVec3::MAX, DVec3::MIN);
        let (mut clo, mut chi) = (DVec3::MAX, DVec3::MIN);
        for t in &self.tris[from..to] {
            for p in t {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            let c = t[0] + t[1] + t[2];
            clo = clo.min(c);
            chi = chi.max(c);
        }
        let me = self.nodes.len();
        self.nodes.push(Node { mid: (lo + hi) / 2.0, half: (hi - lo) / 2.0, at: from as u32, count: (to - from) as u32 });
        if to - from <= LEAF {
            return;
        }
        let span = chi - clo;
        let axis = if span.x >= span.y && span.x >= span.z { 0 } else if span.y >= span.z { 1 } else { 2 };
        let half = (to - from) / 2;
        let key = |t: &[DVec3; 3]| t[0][axis] + t[1][axis] + t[2][axis];
        self.tris[from..to].select_nth_unstable_by(half, |a, b| key(a).total_cmp(&key(b)));
        self.grow(from, from + half);
        self.nodes[me].count = 0;
        self.nodes[me].at = self.nodes.len() as u32;
        self.grow(from + half, to);
    }

    /// Does the surface of `other`, moved by `m` into the axes of this one,
    /// meet this surface anywhere?
    pub fn meets(&self, other: &Skin, m: &DMat4) -> bool {
        if self.nodes.is_empty() || other.nodes.is_empty() {
            return false;
        }
        let turned = [m.x_axis.truncate().abs(), m.y_axis.truncate().abs(), m.z_axis.truncate().abs()];
        let placed = |n: &Node| (m.transform_point3(n.mid), turned[0] * n.half.x + turned[1] * n.half.y + turned[2] * n.half.z);
        let mut open = vec![(0u32, 0u32)];
        while let Some((i, j)) = open.pop() {
            let (a, b) = (&self.nodes[i as usize], &other.nodes[j as usize]);
            let (mid, half) = placed(b);
            if (a.mid - mid).abs().cmpgt(a.half + half + NEAR).any() {
                continue;
            }
            match (a.count, b.count) {
                (0, 0) if a.half.length_squared() >= half.length_squared() => open.extend([(i + 1, j), (a.at, j)]),
                (0, 0) | (1.., 0) => open.extend([(i, j + 1), (i, b.at)]),
                (0, 1..) => open.extend([(i + 1, j), (a.at, j)]),
                _ => {
                    for t in &other.tris[b.at as usize..(b.at + b.count) as usize] {
                        let t = t.map(|p| m.transform_point3(p));
                        if self.tris[a.at as usize..(a.at + a.count) as usize].iter().any(|s| touch(s, &t)) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

impl Skin {
    /// Where the way from one point to another first meets the surface, from
    /// either side, and the way the surface faces there.
    pub fn hit(&self, from: DVec3, to: DVec3) -> Option<(DVec3, DVec3)> {
        let reach = (to - from).length();
        if self.nodes.is_empty() || !(reach > 0.0 && reach.is_finite()) {
            return None;
        }
        let way = (to - from) / reach;
        let per = way.recip();
        // How far off a box is met; none when it is passed by.
        let enters = |n: &Node, best: f64| {
            let (lo, hi) = (n.mid - n.half - NEAR - from, n.mid + n.half + NEAR - from);
            let (mut near, mut far) = (0.0f64, best);
            for i in 0..3 {
                if way[i] == 0.0 {
                    if lo[i] > 0.0 || hi[i] < 0.0 {
                        return None;
                    }
                } else {
                    let (a, b) = (lo[i] * per[i], hi[i] * per[i]);
                    near = near.max(a.min(b));
                    far = far.min(a.max(b));
                }
            }
            (near <= far).then_some(near)
        };
        let mut best: Option<(f64, DVec3)> = None;
        let mut open = Vec::with_capacity(64);
        open.extend(enters(&self.nodes[0], reach).map(|d| (d, 0u32)));
        while let Some((near, i)) = open.pop() {
            let limit = best.map_or(reach, |b| b.0);
            if near > limit {
                continue;
            }
            let n = &self.nodes[i as usize];
            if n.count > 0 {
                for t in &self.tris[n.at as usize..(n.at + n.count) as usize] {
                    if let Some((d, normal)) = pierced(t, from, way).filter(|h| h.0 <= best.map_or(reach, |b| b.0)) {
                        best = Some((d, normal));
                    }
                }
                continue;
            }
            // The nearer branch first: what it finds rules out most of the other.
            let (a, b) = (enters(&self.nodes[i as usize + 1], limit).map(|d| (d, i + 1)), enters(&self.nodes[n.at as usize], limit).map(|d| (d, n.at)));
            match (a, b) {
                (Some(a), Some(b)) => open.extend(if a.0 <= b.0 { [b, a] } else { [a, b] }),
                (one, other) => open.extend(one.or(other)),
            }
        }
        best.map(|(d, normal)| (from + way * d, normal))
    }
}

/// How far along a way a triangle is pierced, and the way it faces. A hit on
/// an edge counts for both sides, so nothing slips through between them.
fn pierced(t: &[DVec3; 3], from: DVec3, way: DVec3) -> Option<(f64, DVec3)> {
    let (ab, ac) = (t[1] - t[0], t[2] - t[0]);
    let normal = ab.cross(ac);
    let size = normal.length();
    let slant = normal.dot(way);
    if size < 1e-14 || slant.abs() < 1e-12 * size {
        return None;
    }
    let to = t[0] - from;
    let side = to.cross(way);
    let (u, v) = (ac.dot(side) / slant, -ab.dot(side) / slant);
    const EDGE: f64 = 1e-9;
    let d = to.dot(normal) / slant;
    (u >= -EDGE && v >= -EDGE && u + v <= 1.0 + EDGE && d >= 0.0).then(|| (d, normal / size))
}

/// One point of each connected piece of a mesh.
fn pieces(mesh: &TriMesh) -> Vec<DVec3> {
    let mut root: Vec<u32> = (0..mesh.positions.len() as u32).collect();
    fn find(root: &mut [u32], mut i: u32) -> u32 {
        while root[i as usize] != i {
            root[i as usize] = root[root[i as usize] as usize];
            i = root[i as usize];
        }
        i
    }
    for t in &mesh.tris {
        for k in 1..3 {
            let (a, b) = (find(&mut root, t[0]), find(&mut root, t[k]));
            root[a.max(b) as usize] = a.min(b);
        }
    }
    let mut seen = std::collections::HashSet::new();
    mesh.tris.iter().filter_map(|t| seen.insert(find(&mut root, t[0])).then(|| mesh.p(t[0]))).collect()
}

/// Do two triangles meet? They do not when some direction shows a gap.
fn touch(a: &[DVec3; 3], b: &[DVec3; 3]) -> bool {
    let apart = |axis: DVec3| {
        let len = axis.length();
        if len < 1e-14 {
            return false;
        }
        let span = |t: &[DVec3; 3]| {
            let d = t.map(|p| (p - a[0]).dot(axis));
            (d[0].min(d[1]).min(d[2]), d[0].max(d[1]).max(d[2]))
        };
        let ((alo, ahi), (blo, bhi)) = (span(a), span(b));
        blo - ahi > NEAR * len || alo - bhi > NEAR * len
    };
    let edges = |t: &[DVec3; 3]| [t[1] - t[0], t[2] - t[1], t[0] - t[2]];
    let (ea, eb) = (edges(a), edges(b));
    let (na, nb) = (ea[0].cross(ea[1]), eb[0].cross(eb[1]));
    if apart(na) || apart(nb) {
        return false;
    }
    for x in ea {
        for y in eb {
            if apart(x.cross(y)) {
                return false;
            }
        }
    }
    // Both in one plane.
    !(ea.iter().any(|e| apart(na.cross(*e))) || eb.iter().any(|e| apart(nb.cross(*e))))
}

/// A part as it stands: its solid and surface in its own axes, and where
/// they are.
#[derive(Clone)]
pub struct Body {
    pub id: Id,
    pub solid: Arc<Solid>,
    pub skin: Arc<Skin>,
    pub pose: DMat4,
}

/// What was found for a pair, in the axes of the first part.
struct Known {
    skins: [Arc<Skin>; 2],
    /// Where the second part stands, seen from the first.
    seen: DMat4,
    common: Option<(f64, Arc<TriMesh>)>,
}

/// Finds collisions and remembers what it found.
#[derive(Default)]
pub struct Finder {
    known: HashMap<(Id, Id), Known>,
}

fn same_place(a: &DMat4, b: &DMat4) -> bool {
    let (a, b) = (a.to_cols_array(), b.to_cols_array());
    (0..16).all(|i| (a[i] - b[i]).abs() < if i < 12 { 1e-10 } else { 1e-8 })
}

/// The common volume of two parts, seen from the first.
fn common(a: &Body, b: &Body, seen: &DMat4) -> Option<(f64, Arc<TriMesh>)> {
    crate::guarded(|| {
        if !a.skin.meets(&b.skin, seen) {
            // The surfaces are apart: only a part, or a loose piece of one,
            // wholly inside the other can still share its space.
            let back = seen.inverse();
            let far = |s: &Solid| {
                let (lo, hi) = s.bounds();
                (hi - lo).length() * 2.0 + 1.0
            };
            let inside = |s: &Solid, p: DVec3| {
                let (lo, hi) = s.bounds();
                p.cmpge(lo).all() && p.cmple(hi).all() && {
                    // An odd direction, so the ray does not run along a face.
                    let dir = DVec3::new(0.5773, 0.1931, 0.7934).normalize();
                    s.ray_cast(p, p + dir * far(s)).is_some_and(|(_, n)| n.dot(dir) > 0.0)
                }
            };
            if !b.skin.pieces.iter().any(|p| inside(&a.solid, seen.transform_point3(*p))) && !a.skin.pieces.iter().any(|p| inside(&b.solid, back.transform_point3(*p))) {
                return Ok(None);
            }
        }
        Ok(a.solid.intersection_opt(&b.solid.transformed(seen)).map(|s| (s.volume(), Arc::new(s.mesh()))))
    })
    .ok()
    .flatten()
}

/// Do a job for each number below `n`, on several cores, and give the
/// results in order.
pub fn in_parallel<T: Send>(n: usize, job: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let cores = std::thread::available_parallelism().map_or(1, |c| c.get()).div_ceil(2).min(12).min(n);
    if cores < 2 {
        return (0..n).map(job).collect();
    }
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, T)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..cores)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            return mine;
                        }
                        mine.push((i, job(i)));
                    }
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    done.sort_unstable_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

impl Finder {
    /// Every pair of parts that share more than `min_volume` mm³. Touching
    /// faces do not count. Pairs for which `skip` is true are not looked at.
    pub fn find(&mut self, bodies: &[Body], min_volume: f64, skip: &(dyn Fn(Id, Id) -> bool + Sync)) -> Vec<Clash> {
        let boxes: Vec<(DVec3, DVec3)> = bodies.iter().map(|b| placed_bounds(&b.solid, &b.pose)).collect();
        let mut pairs = Vec::new();
        for i in 0..bodies.len() {
            for j in i + 1..bodies.len() {
                let ((alo, ahi), (blo, bhi)) = (boxes[i], boxes[j]);
                if !(alo.cmpgt(bhi).any() || blo.cmpgt(ahi).any() || skip(bodies[i].id, bodies[j].id)) {
                    pairs.push((i, j, bodies[i].pose.inverse() * bodies[j].pose));
                }
            }
        }
        let fresh: Vec<&(usize, usize, DMat4)> = pairs
            .iter()
            .filter(|(i, j, seen)| {
                let (a, b) = (&bodies[*i], &bodies[*j]);
                !self.known.get(&(a.id, b.id)).is_some_and(|k| Arc::ptr_eq(&k.skins[0], &a.skin) && Arc::ptr_eq(&k.skins[1], &b.skin) && same_place(&k.seen, seen))
            })
            .collect();
        let found = in_parallel(fresh.len(), |n| {
            let (i, j, seen) = fresh[n];
            common(&bodies[*i], &bodies[*j], seen)
        });
        for ((i, j, seen), common) in fresh.into_iter().zip(found) {
            let (a, b) = (&bodies[*i], &bodies[*j]);
            self.known.insert((a.id, b.id), Known { skins: [a.skin.clone(), b.skin.clone()], seen: *seen, common });
        }
        let mut out = Vec::new();
        for (i, j, _) in &pairs {
            let (a, b) = (&bodies[*i], &bodies[*j]);
            let Some((volume, region)) = self.known.get(&(a.id, b.id)).and_then(|k| k.common.as_ref()) else { continue };
            if *volume > min_volume {
                let mut region = TriMesh::clone(region);
                for p in &mut region.positions {
                    *p = a.pose.transform_point3(DVec3::from_array(*p)).to_array();
                }
                out.push(Clash { a: a.id, b: b.id, volume: *volume, region });
            }
        }
        out
    }

    /// Whether nothing is known yet.
    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    /// Forget pairs with a part that is gone.
    pub fn keep(&mut self, exists: impl Fn(Id) -> bool) {
        self.known.retain(|(a, b), _| exists(*a) && exists(*b));
    }
}

/// A box around a placed solid. It may be a little larger than the solid.
fn placed_bounds(solid: &Solid, m: &DMat4) -> (DVec3, DVec3) {
    let (lo, hi) = solid.bounds();
    let (mid, half) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
    let c = m.transform_point3(mid);
    let h = m.x_axis.truncate().abs() * half.x + m.y_axis.truncate().abs() * half.y + m.z_axis.truncate().abs() * half.z;
    (c - h, c + h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::{Fill, Shape, build};

    fn body(id: Id, shape: Shape, pose: DMat4) -> Body {
        let solid = build(&shape, &Fill::Solid, &crate::text::NoFonts).unwrap();
        Body { id, skin: Arc::new(Skin::new(&solid.mesh())), solid: Arc::new(solid), pose }
    }

    fn cube(id: Id, size: f64, at: [f64; 3]) -> Body {
        body(id, Shape::Box { size: [size; 3] }, DMat4::from_translation(DVec3::from_array(at)))
    }

    #[test]
    fn parts_apart_touching_overlapping_and_inside_are_told_apart() {
        let none = |_, _| false;
        let find = |b: Body| Finder::default().find(&[cube(1, 10.0, [0.0; 3]), b], 0.01, &none).first().map(|c| c.volume);
        assert_eq!(find(cube(2, 10.0, [10.5, 0.0, 0.0])), None);
        assert_eq!(find(cube(2, 10.0, [10.0, 0.0, 0.0])), None, "touching faces do not count");
        assert!((find(cube(2, 10.0, [9.0, 0.0, 0.0])).unwrap() - 100.0).abs() < 1e-6);
        // Wholly inside: the surfaces never meet.
        assert!((find(cube(2, 2.0, [0.0, 0.0, 3.0])).unwrap() - 8.0).abs() < 1e-6);
        assert!((find(cube(2, 40.0, [0.0, 0.0, -9.0])).unwrap() - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn the_quick_test_agrees_with_the_exact_one_wherever_a_part_is_turned() {
        let none = |_, _| false;
        let a = cube(1, 10.0, [0.0; 3]);
        let mut finder = Finder::default();
        let (mut hits, mut misses) = (0, 0);
        for i in 0..240 {
            let t = f64::from(i);
            let pose = DMat4::from_translation(DVec3::new((t * 0.7).sin() * 12.0, (t * 1.3).cos() * 12.0, (t * 0.37).sin() * 12.0)) * DMat4::from_euler(glam::EulerRot::XYZ, t * 0.31, t * 0.53, t * 0.17);
            let b = Body { pose, ..cube(2, 7.0, [0.0; 3]) };
            let exact = a.solid.intersection_opt(&b.solid.transformed(&pose)).map_or(0.0, |s| s.volume());
            let quick = finder.find(&[a.clone(), b], 0.0, &none).first().map_or(0.0, |c| c.volume);
            assert!((exact - quick).abs() < 1e-6, "step {i}: {quick} instead of {exact}");
            if exact > 0.0 { hits += 1 } else { misses += 1 }
        }
        assert!(hits > 20 && misses > 20, "{hits} hits, {misses} misses");
    }

    #[test]
    fn a_way_meets_the_surface_where_the_solid_says() {
        let shapes = [
            Shape::Box { size: [10.0, 20.0, 5.0] },
            Shape::Sphere { radius: 9.0, segments: 48 },
            Shape::Gear(crate::gears::GearSpec::default()),
        ];
        let (mut hits, mut misses) = (0, 0);
        for shape in shapes {
            let b = body(1, shape, DMat4::IDENTITY);
            for i in 0..400 {
                let t = f64::from(i) + 0.5;
                let from = DVec3::new((t * 0.71).sin(), (t * 1.37).cos(), (t * 0.39).sin()).normalize() * 90.0;
                let aim = DVec3::new((t * 0.13).sin() * 12.0, (t * 0.29).cos() * 12.0, (t * 0.53).sin() * 6.0);
                let to = from + (aim - from) * 3.0;
                match (b.solid.ray_cast(from, to), b.skin.hit(from, to)) {
                    (Some(a), Some(b)) => {
                        assert!((a.0 - b.0).length() < 1e-6 && (a.1 - b.1).length() < 1e-4, "{i}: {a:?} {b:?}");
                        hits += 1;
                    }
                    (None, None) => misses += 1,
                    other => panic!("{i}: {other:?}"),
                }
            }
        }
        assert!(hits > 300 && misses > 100, "{hits} hits, {misses} misses");
        // From inside, and along a face's diagonal where two triangles meet.
        let b = cube(1, 10.0, [0.0; 3]);
        assert!((b.skin.hit(DVec3::new(0.0, 0.0, 5.0), DVec3::new(0.0, 0.0, 50.0)).unwrap().0.z - 10.0).abs() < 1e-9);
        assert!((b.skin.hit(DVec3::new(1.0, 1.0, 50.0), DVec3::new(1.0, 1.0, -50.0)).unwrap().0.z - 10.0).abs() < 1e-9);
        assert!(b.skin.hit(DVec3::new(0.0, 0.0, 50.0), DVec3::new(0.0, 0.0, 20.0)).is_none(), "the way ends before");
    }

    #[test]
    fn a_pair_moved_together_keeps_its_answer() {
        let none = |_, _| false;
        let (mut a, mut b) = (cube(1, 10.0, [0.0; 3]), cube(2, 10.0, [6.0, 0.0, 0.0]));
        let mut finder = Finder::default();
        let first = finder.find(&[a.clone(), b.clone()], 0.01, &none);
        let kept = finder.known[&(1, 2)].common.as_ref().unwrap().1.clone();
        let shift = DMat4::from_translation(DVec3::new(0.0, 50.0, 0.0));
        a.pose = shift * a.pose;
        b.pose = shift * b.pose;
        let second = finder.find(&[a, b], 0.01, &none);
        assert!(Arc::ptr_eq(&kept, &finder.known[&(1, 2)].common.as_ref().unwrap().1));
        assert_eq!(first[0].volume, second[0].volume);
        assert!((second[0].region.positions[0][1] - first[0].region.positions[0][1] - 50.0).abs() < 1e-9);
    }
}
