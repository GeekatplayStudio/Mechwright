//! Which parts are inside each other. The exact answer needs the common
//! volume of two solids, which is slow; most pairs never need it. A tree of
//! boxes over the triangles of each part tells quickly that two surfaces
//! do not meet, and a pair that has not moved against each other since the
//! last look keeps its answer. A part that changes while it runs, like a
//! chain, brings only its surface: its tree is made when another part
//! comes near, and a solid only when the two have to be measured.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use glam::{DMat4, DVec3};

use crate::scene::{Clash, Id};
use crate::{Solid, TriMesh};

/// Surfaces nearer than this count as meeting, and are measured exactly.
const NEAR: f64 = 1e-7;
/// Triangles in the smallest box of the tree.
const LEAF: usize = 4;
/// Pairs to look at from which the quick look is shared between the cores.
/// Below that, starting the helpers takes longer than the looking.
const MANY: usize = 24;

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

/// Spreads the ten bits of a number so that two free bits follow each.
fn spread(n: u32) -> u32 {
    let n = (n | n << 16) & 0x0300_00ff;
    let n = (n | n << 8) & 0x0300_f00f;
    let n = (n | n << 4) & 0x030c_30c3;
    (n | n << 2) & 0x0924_9249
}

impl Skin {
    pub fn new(mesh: &TriMesh) -> Skin {
        // Triangles that lie together come to stand together: space is cut
        // into small cubes, each with a number that winds through them so
        // that every half, quarter and eighth of space is one run of
        // numbers, and the triangles are put in the order of their cubes.
        // The boxes of the tree are then runs of that row.
        let middles: Vec<DVec3> = mesh.tris.iter().map(|t| mesh.p(t[0]) + mesh.p(t[1]) + mesh.p(t[2])).collect();
        let (lo, hi) = middles.iter().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        let widest = (hi - lo).max_element();
        let cubes = if widest > 0.0 { 1023.999 / widest } else { 0.0 };
        let mut order: Vec<(u32, u32)> = middles
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let cube = ((*p - lo) * cubes).as_uvec3();
                (spread(cube.x) << 2 | spread(cube.y) << 1 | spread(cube.z), i as u32)
            })
            .collect();
        let mut other = vec![(0u32, 0u32); order.len()];
        for shift in [0, 10, 20] {
            let mut from = [0u32; 1025];
            order.iter().for_each(|o| from[(o.0 >> shift & 1023) as usize + 1] += 1);
            (1..1025).for_each(|i| from[i] += from[i - 1]);
            for o in &order {
                let place = &mut from[(o.0 >> shift & 1023) as usize];
                other[*place as usize] = *o;
                *place += 1;
            }
            std::mem::swap(&mut order, &mut other);
        }
        let mut skin = Skin { tris: order.iter().map(|o| mesh.tris[o.1 as usize].map(|i| mesh.p(i))).collect(), nodes: Vec::with_capacity(order.len() / 2 + 1), pieces: pieces(mesh) };
        if !order.is_empty() {
            skin.grow(&order, 0, order.len());
        }
        skin
    }

    /// Make the box of these triangles and the boxes in it, and give its
    /// lowest and highest corner. `cubes` are the numbers of the cubes the
    /// triangles lie in.
    fn grow(&mut self, cubes: &[(u32, u32)], from: usize, to: usize) -> (DVec3, DVec3) {
        let me = self.nodes.len();
        self.nodes.push(Node { mid: DVec3::ZERO, half: DVec3::ZERO, at: from as u32, count: (to - from) as u32 });
        let (lo, hi) = if to - from <= LEAF {
            self.tris[from..to].iter().flatten().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
        } else {
            // Cut where the run passes from one half of its part of space
            // into the other; triangles all in one cube are just halved.
            let differ = cubes[from].0 ^ cubes[to - 1].0;
            let cut = if differ == 0 {
                (to - from) / 2
            } else {
                let bit = 1 << (31 - differ.leading_zeros());
                cubes[from..to].partition_point(|c| c.0 & bit == 0)
            };
            let first = self.grow(cubes, from, from + cut);
            self.nodes[me].count = 0;
            self.nodes[me].at = self.nodes.len() as u32;
            let second = self.grow(cubes, from + cut, to);
            (first.0.min(second.0), first.1.max(second.1))
        };
        self.nodes[me].mid = (lo + hi) / 2.0;
        self.nodes[me].half = (hi - lo) / 2.0;
        (lo, hi)
    }

    /// Is this point inside the closed surface? A ray from it in an odd
    /// direction, so that it does not run along a face, must first meet
    /// the surface from within.
    fn holds(&self, p: DVec3) -> bool {
        let Some(root) = self.nodes.first() else { return false };
        if (p - root.mid).abs().cmpgt(root.half).any() {
            return false;
        }
        let dir = DVec3::new(0.5773, 0.1931, 0.7934).normalize();
        self.hit(p, p + dir * (root.half.length() * 4.0 + 1.0)).is_some_and(|(_, facing)| facing.dot(dir) > 0.0)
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
                        // The boxes of single triangles rule most of them out.
                        let t = t.map(|p| m.transform_point3(p));
                        let (lo, hi) = (t[0].min(t[1]).min(t[2]) - NEAR, t[0].max(t[1]).max(t[2]) + NEAR);
                        if (a.mid - (lo + hi) / 2.0).abs().cmpgt(a.half + (hi - lo) / 2.0).any() {
                            continue;
                        }
                        if self.tris[a.at as usize..(a.at + a.count) as usize].iter().any(|s| !(s[0].min(s[1]).min(s[2]).cmpgt(hi).any() || s[0].max(s[1]).max(s[2]).cmplt(lo).any()) && touch(s, &t)) {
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
    let mut seen = vec![false; root.len()];
    mesh.tris.iter().filter_map(|t| (!std::mem::replace(&mut seen[find(&mut root, t[0]) as usize], true)).then(|| mesh.p(t[0]))).collect()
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
    // Every direction is tried in the end. For triangles in one plane, as
    // on the flat sides of two wheels beside each other, only those across
    // the edges within the plane can show a gap: then they come first.
    let across = || ea.iter().any(|e| apart(na.cross(*e))) || eb.iter().any(|e| apart(nb.cross(*e)));
    let flat = na.cross(nb).length_squared() < 1e-6 * na.length_squared() * nb.length_squared();
    if flat && across() {
        return false;
    }
    for x in ea {
        for y in eb {
            if apart(x.cross(y)) {
                return false;
            }
        }
    }
    flat || !across()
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

/// What the check needs of a part in its own axes, made as far as it was
/// needed. A part that brings only its surface gets its tree of boxes when
/// another part comes near its box, and its solid when the two have to be
/// measured: a chain that runs is a new part many times a second, and most
/// of the time neither is asked for.
pub struct Shell {
    /// The surface, when the rest is made of it.
    mesh: Option<Arc<TriMesh>>,
    bounds: (DVec3, DVec3),
    skin: OnceLock<Arc<Skin>>,
    /// Nothing when the surface does not close a solid.
    solid: OnceLock<Option<Arc<Solid>>>,
}

impl Shell {
    /// A part of which there is only the surface so far. It has to be
    /// closed, as for [`Solid::from_mesh`].
    pub fn new(mesh: Arc<TriMesh>) -> Shell {
        let bounds = mesh.positions.iter().map(|p| DVec3::from_array(*p)).fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        Shell { bounds: if mesh.positions.is_empty() { (DVec3::ZERO, DVec3::ZERO) } else { bounds }, mesh: Some(mesh), skin: OnceLock::new(), solid: OnceLock::new() }
    }

    /// A part whose solid is there already, with the surface of that
    /// solid: only the tree of boxes is left for when it is needed.
    pub fn of(solid: Arc<Solid>, mesh: Arc<TriMesh>) -> Shell {
        Shell { solid: OnceLock::from(Some(solid)), ..Shell::new(mesh) }
    }

    /// A part whose solid and tree of boxes are there already.
    pub fn ready(solid: Arc<Solid>, skin: Arc<Skin>) -> Shell {
        Shell { mesh: None, bounds: solid.bounds(), skin: OnceLock::from(skin), solid: OnceLock::from(Some(solid)) }
    }

    pub fn skin(&self) -> &Arc<Skin> {
        self.skin.get_or_init(|| Arc::new(self.mesh.as_ref().map_or_else(|| Skin::new(&TriMesh::default()), |m| Skin::new(m))))
    }

    /// Nothing when the surface does not close one.
    pub fn solid(&self) -> Option<&Arc<Solid>> {
        self.solid.get_or_init(|| self.mesh.as_ref().and_then(|m| Solid::from_mesh(m).ok()).map(Arc::new)).as_ref()
    }

    /// Is this the same part as it was? Then what is known of it holds.
    fn is(&self, other: &Shell) -> bool {
        std::ptr::eq(self, other) || self.skin.get().zip(other.skin.get()).is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    }

    /// Whether the tree of boxes and the solid have been made.
    pub fn made(&self) -> (bool, bool) {
        (self.skin.get().is_some(), self.solid.get().is_some_and(|s| s.is_some()))
    }
}

/// A part as it stands, for [`Finder::find_among`]: like a [`Body`], but
/// it may be one that is only made as far as it is needed. Keep the shell
/// for as long as the part stays the same, so that answers can be kept.
#[derive(Clone)]
pub struct Part {
    pub id: Id,
    pub shell: Arc<Shell>,
    pub pose: DMat4,
}

impl From<&Body> for Part {
    fn from(b: &Body) -> Part {
        Part { id: b.id, shell: Arc::new(Shell::ready(b.solid.clone(), b.skin.clone())), pose: b.pose }
    }
}

/// What was found for a pair, in the axes of the first part.
struct Known {
    shells: [Arc<Shell>; 2],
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

/// Can two parts share space at all? `seen` is where the second stands,
/// seen from the first. When their surfaces are apart, only a part, or a
/// loose piece of one, wholly inside the other can.
fn may_share(a: &Shell, b: &Shell, seen: &DMat4) -> bool {
    crate::guarded(|| {
        let (a, b) = (a.skin(), b.skin());
        Ok(a.meets(b, seen) || {
            let back = seen.inverse();
            b.pieces.iter().any(|p| a.holds(seen.transform_point3(*p))) || a.pieces.iter().any(|p| b.holds(back.transform_point3(*p)))
        })
    })
    .unwrap_or(false)
}

/// The common volume of two parts, seen from the first.
fn common(a: &Shell, b: &Shell, seen: &DMat4) -> Option<(f64, Arc<TriMesh>)> {
    crate::guarded(|| Ok(a.solid().zip(b.solid()).and_then(|(a, b)| a.intersection_opt(&b.transformed(seen))).map(|s| (s.volume(), Arc::new(s.mesh())))))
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
    let work = || {
        let mut mine = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                return mine;
            }
            mine.push((i, job(i)));
        }
    };
    let mut done: Vec<(usize, T)> = std::thread::scope(|s| {
        // This thread works too: one helper less to start.
        let helpers: Vec<_> = (1..cores).map(|_| s.spawn(work)).collect();
        let mut done = work();
        done.extend(helpers.into_iter().flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e))));
        done
    });
    done.sort_unstable_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

impl Finder {
    /// Every pair of parts that share more than `min_volume` mm³. Touching
    /// faces do not count. Pairs for which `skip` is true are not looked at.
    pub fn find(&mut self, bodies: &[Body], min_volume: f64, skip: &(dyn Fn(Id, Id) -> bool + Sync)) -> Vec<Clash> {
        let parts: Vec<Part> = bodies.iter().map(Part::from).collect();
        self.find_among(&parts, min_volume, skip)
    }

    /// The same for parts that may be made only as far as they are needed.
    pub fn find_among(&mut self, parts: &[Part], min_volume: f64, skip: &(dyn Fn(Id, Id) -> bool + Sync)) -> Vec<Clash> {
        let boxes: Vec<(DVec3, DVec3)> = parts.iter().map(|p| placed_bounds(p.shell.bounds, &p.pose)).collect();
        let mut pairs = Vec::new();
        for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                let ((alo, ahi), (blo, bhi)) = (boxes[i], boxes[j]);
                if !(alo.cmpgt(bhi).any() || blo.cmpgt(ahi).any() || skip(parts[i].id, parts[j].id)) {
                    pairs.push((i, j, parts[i].pose.inverse() * parts[j].pose));
                }
            }
        }
        let fresh: Vec<&(usize, usize, DMat4)> = pairs
            .iter()
            .filter(|(i, j, seen)| {
                let (a, b) = (&parts[*i], &parts[*j]);
                !self.known.get(&(a.id, b.id)).is_some_and(|k| k.shells[0].is(&a.shell) && k.shells[1].is(&b.shell) && same_place(&k.seen, seen))
            })
            .collect();
        // First the quick look at all of them, then the measuring of those
        // that need it: each is shared between the cores only when there
        // is enough of it to be worth starting them.
        let look = |n: usize| {
            let (i, j, seen) = fresh[n];
            may_share(&parts[*i].shell, &parts[*j].shell, seen)
        };
        let near: Vec<bool> = if fresh.len() < MANY { (0..fresh.len()).map(look).collect() } else { in_parallel(fresh.len(), look) };
        let close: Vec<usize> = (0..fresh.len()).filter(|n| near[*n]).collect();
        let mut found = in_parallel(close.len(), |n| {
            let (i, j, seen) = fresh[close[n]];
            common(&parts[*i].shell, &parts[*j].shell, seen)
        })
        .into_iter();
        for (n, (i, j, seen)) in fresh.into_iter().enumerate() {
            let (a, b) = (&parts[*i], &parts[*j]);
            let common = if near[n] { found.next().flatten() } else { None };
            self.known.insert((a.id, b.id), Known { shells: [a.shell.clone(), b.shell.clone()], seen: *seen, common });
        }
        let mut out = Vec::new();
        for (i, j, _) in &pairs {
            let (a, b) = (&parts[*i], &parts[*j]);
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

/// A box around a placed part. It may be a little larger than the part.
fn placed_bounds((lo, hi): (DVec3, DVec3), m: &DMat4) -> (DVec3, DVec3) {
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

    fn chain() -> crate::drives::Strand {
        use crate::drives::{ANSI25, Kind, Setup, drive};
        drive(&Setup { kind: Kind::Chain(&ANSI25), sizes: vec![12.0, 20.0], shafts: vec![glam::DVec2::ZERO, glam::DVec2::new(70.0, 0.0)], fixed: false, idler: false, bores: vec![4.0], width: 6.0, rims: true, play: 0.1, printed: false }).unwrap().strand
    }

    #[test]
    fn a_point_is_inside_a_surface_where_the_solid_says_so() {
        let cube = build(&Shape::Box { size: [10.0; 3] }, &Fill::Solid, &crate::text::NoFonts).unwrap();
        let ball = build(&Shape::Sphere { radius: 6.0, segments: 24 }, &Fill::Solid, &crate::text::NoFonts).unwrap();
        let hollow = cube.boolean(&ball.translated(DVec3::new(5.0, 5.0, 5.0)), crate::mesh::BoolOp::Subtract).unwrap();
        let gear = crate::gears::GearSpec::default().build().unwrap();
        for (name, solid) in [("hollow", hollow), ("gear", gear), ("chain", chain().solid().unwrap())] {
            let skin = Skin::new(&solid.mesh());
            let (lo, hi) = solid.bounds();
            let dir = DVec3::new(0.5773, 0.1931, 0.7934).normalize();
            let (mut inside, mut seed) = (0, 12345u64);
            let mut any = || {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (seed >> 11) as f64 / (1u64 << 53) as f64 * 1.1 - 0.05
            };
            for _ in 0..6000 {
                let p = lo + (hi - lo) * DVec3::new(any(), any(), any());
                let by_solid = p.cmpge(lo).all() && p.cmple(hi).all() && solid.ray_cast(p, p + dir * ((hi - lo).length() * 2.0 + 1.0)).is_some_and(|(_, n)| n.dot(dir) > 0.0);
                assert_eq!(skin.holds(p), by_solid, "{name} at {p}");
                inside += usize::from(by_solid);
            }
            assert!(inside > 100 && inside < 5900, "{name}: {inside} inside");
        }
    }

    #[test]
    fn a_part_that_brings_only_its_surface_is_found_alike_and_made_no_further_than_needed() {
        let none = |_, _| false;
        let strand = chain();
        let rod = |id: Id, radius: f64, at: [f64; 3]| body(id, Shape::Cylinder { radius, top_radius: radius, height: 30.0, segments: 24 }, DMat4::from_translation(DVec3::from_array(at)));
        // A rod in the loop of the chain, one that stands in its way, and one far off.
        let (within, in_the_way, far) = (rod(2, 3.0, [35.0, 0.0, -15.0]), rod(3, 2.0, [35.0, 16.0, -15.0]), rod(4, 3.0, [300.0, 0.0, -15.0]));
        let (mut ready, mut later) = (Finder::default(), Finder::default());
        let mut hits = 0;
        for step in 0..5 {
            let run = strand.moved_to(f64::from(step) * 1.3).unwrap();
            let solid = run.solid().unwrap();
            let whole = Body { id: 1, skin: Arc::new(Skin::new(&solid.mesh())), solid: Arc::new(solid), pose: DMat4::IDENTITY };
            let mesh = Arc::new(run.looks().unwrap().mesh);
            // With its solid given it gets its boxes as late, and is found alike.
            let given = Part { id: 1, shell: Arc::new(Shell::of(whole.solid.clone(), mesh.clone())), pose: DMat4::IDENTITY };
            assert!(Finder::default().find_among(&[Part::from(&far), given.clone()], 0.001, &none).is_empty() && given.shell.made() == (false, true), "step {step}");
            assert!(Finder::default().find_among(&[Part::from(&in_the_way), given.clone()], 0.001, &none).len() == 1 && given.shell.made() == (true, true), "step {step}");
            let shell = Arc::new(Shell::new(mesh));
            for others in [vec![&far], vec![&within, &far], vec![&within, &in_the_way, &far]] {
                let mut parts: Vec<Part> = others.iter().map(|b| Part::from(*b)).collect();
                parts.push(Part { id: 1, shell: shell.clone(), pose: DMat4::IDENTITY });
                let mut bodies: Vec<Body> = others.into_iter().cloned().collect();
                bodies.push(whole.clone());
                let (a, b) = (ready.find(&bodies, 0.001, &none), later.find_among(&parts, 0.001, &none));
                assert_eq!(a.iter().map(|c| (c.a, c.b)).collect::<Vec<_>>(), b.iter().map(|c| (c.a, c.b)).collect::<Vec<_>>(), "step {step}");
                assert!(a.iter().zip(&b).all(|(a, b)| (a.volume - b.volume).abs() < 1e-9 && a.region.tris.len() == b.region.tris.len()), "step {step}");
                assert_eq!(a.len(), usize::from(bodies.len() == 4), "step {step}");
                // Alone it is left as it came; with a rod in its loop it gets
                // its boxes, and a solid only to be measured.
                assert_eq!(shell.made(), (bodies.len() > 2, bodies.len() == 4), "step {step}");
                hits += a.len();
            }
        }
        assert_eq!(hits, 5);
    }
}
