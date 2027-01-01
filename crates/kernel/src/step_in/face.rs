//! A face of a STEP solid as triangles.
//!
//! The face is laid flat in the parameters of its surface, cut open where it
//! goes all the way round, filled with triangles between the points of its
//! edges, and refined until the triangles lie on the surface. Points of
//! edges are never added or moved: the face beside it uses the same ones.

use std::collections::{HashMap, HashSet};

use glam::{DVec2, DVec3};
use manifold_rust::linalg::Vec2;
use manifold_rust::types::PolyVert;

use super::curve::{Surface, turn};

/// Triangles may be this far from the true surface, mm.
pub const SAG: f64 = 0.02;
/// A turn of about 15° from one end of an edge to the other.
const BEND: f64 = 0.033;
/// Small things need not be finer than this, mm.
const FINE: f64 = 0.003;
/// More points than this in one face help nobody.
const MOST: usize = 150_000;

/// Whether a chord is too far from what it stands for.
pub fn coarse(chord: f64, off: f64) -> bool {
    off > SAG || off > FINE && off > BEND * chord
}

/// A corner of the flat picture of a face, and its point in space.
#[derive(Clone, Copy, Debug)]
struct Spot {
    q: DVec2,
    id: u32,
}

struct Flat<'a> {
    surface: &'a Surface,
    points: &'a mut Vec<DVec3>,
    /// What a step along each parameter is in space.
    scale: DVec2,
}

fn area(ring: &[Spot]) -> f64 {
    (0..ring.len()).map(|i| ring[i].q.perp_dot(ring[(i + 1) % ring.len()].q)).sum::<f64>() / 2.0
}

fn inside(ring: &[Spot], q: DVec2) -> bool {
    let mut odd = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i].q, ring[(i + 1) % ring.len()].q);
        if (a.y > q.y) != (b.y > q.y) && q.x < a.x + (b.x - a.x) * (q.y - a.y) / (b.y - a.y) {
            odd = !odd;
        }
    }
    odd
}

fn cross(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let side = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// The same, and also where the first only meets a corner of the second.
fn meets(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> bool {
    let side = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
    side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// A ball with its axis through a place outside of the face, so that the
/// face never runs over the pole there.
fn turned(surface: &Surface, rings: &[Vec<u32>], points: &[DVec3]) -> Option<Surface> {
    let Surface::Ball { at, radius, x, y, up } = surface else { return None };
    if rings.is_empty() {
        return Some(surface.clone());
    }
    let handed = x.cross(*y).dot(*up).signum();
    let way = |id: u32| (points[id as usize] - *at).normalize_or_zero();
    let bits: Vec<Vec<DVec3>> = rings.iter().map(|r| r.iter().map(|id| way(*id)).collect()).collect();
    // How far from the edges, and on which side.
    let look = |p: DVec3| {
        let mut best = (f64::INFINITY, 0.0);
        for ring in &bits {
            let n = ring.len();
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-300)).clamp(0.0, 1.0);
                let d = a.lerp(b, t).distance_squared(p);
                if d < best.0 - 1e-15 {
                    let mut side = a.cross(b).normalize_or_zero();
                    if t <= 0.0 {
                        side += ring[(i + n - 1) % n].cross(a).normalize_or_zero();
                    } else if t >= 1.0 {
                        side += b.cross(ring[(i + 2) % n]).normalize_or_zero();
                    }
                    best = (d, side.dot(p) * handed);
                }
            }
        }
        best
    };
    let golden = PI_GOLD;
    let mut tries: Vec<DVec3> = vec![*up, -*up, *x, -*x, *y, -*y];
    tries.extend((0..300).map(|i| {
        let z = 1.0 - (2.0 * f64::from(i) + 1.0) / 300.0;
        let r = (1.0 - z * z).sqrt();
        DVec3::new(r * (golden * f64::from(i)).cos(), r * (golden * f64::from(i)).sin(), z)
    }));
    for ring in &bits {
        let middle = ring.iter().sum::<DVec3>();
        tries.extend([middle, -middle].into_iter().filter_map(DVec3::try_normalize));
        for i in (0..ring.len()).step_by(ring.len().div_ceil(12)) {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            tries.extend(((a + b) / 2.0 - a.cross(b).normalize_or_zero() * handed * a.distance(b) * 0.3).try_normalize());
        }
    }
    let up = tries.into_iter().map(|p| (look(p), p)).filter(|t| t.0.1 < 0.0 && t.0.0 > 1e-10).max_by(|a, b| a.0.0.total_cmp(&b.0.0))?.1;
    let x = up.any_orthonormal_vector();
    Some(Surface::Ball { at: *at, x, y: up.cross(x) * handed, up, radius: *radius })
}

const PI_GOLD: f64 = std::f64::consts::PI * (3.0 - 2.236_067_977_499_79);

impl Flat<'_> {
    fn point(&self, id: u32) -> DVec3 {
        self.points[id as usize]
    }
    fn add(&mut self, q: DVec2) -> Spot {
        let p = self.surface.at(q);
        self.points.push(p);
        Spot { q, id: self.points.len() as u32 - 1 }
    }

    /// An outline laid flat: its corners, and how many times it goes round
    /// each parameter. At a tip there are two ways to go on; the right one
    /// has the surface on its left.
    fn lay(&self, ring: &[u32]) -> Option<(Vec<Spot>, [i32; 2])> {
        let (first, turns, tips) = self.follow(ring, 0)?;
        if tips.is_empty() || turns == [0, 0] && area(&first) > 0.0 {
            return Some((first, turns));
        }
        let mut closed = None;
        for ways in 1..1_u32 << tips.len().min(6) {
            let (spots, turns, _) = self.follow(ring, ways)?;
            if turns == [0, 0] && area(&spots) > 0.0 {
                return Some((spots, turns));
            }
            // Once round: then another tip has to close it.
            for axis in 0..2 {
                let way = f64::from(turns[axis]) * if axis == 0 { 1.0 } else { -1.0 };
                if turns[axis].abs() == 1 && turns[1 - axis] == 0 && let Some(end) = self.surface.beyond(axis, spots[0].q[1 - axis], way) && tips.iter().all(|t| (t[1 - axis] - end).abs() > 1e-6 * (1.0 + end.abs())) {
                    closed = closed.or(Some((spots.clone(), turns)));
                }
            }
        }
        closed.or(Some((first, turns)))
    }

    /// The same with one choice at each tip: bits of `ways` say where to go
    /// on the long way. Also says where the tips are.
    fn follow(&self, ring: &[u32], ways: u32) -> Option<(Vec<Spot>, [i32; 2], Vec<DVec2>)> {
        let period = self.surface.period();
        let mut tips: Vec<DVec2> = Vec::new();
        let mut spots: Vec<(Spot, Option<usize>)> = Vec::new();
        // Begin at a corner that is no tip.
        let first = (0..ring.len()).find(|i| {
            let q = self.surface.uv(self.point(ring[*i]), None);
            self.surface.tip(q).is_none()
        })?;
        let mut near: Option<DVec2> = None;
        let mut long: Option<usize> = None;
        for i in 0..=ring.len() {
            let id = ring[(first + i) % ring.len()];
            let mut q = self.surface.uv(self.point(id), near);
            let tip = self.surface.tip(q);
            if let (Some(axis), Some(n), None) = (long, near, tip) {
                let by = period[axis].unwrap_or(0.0);
                q[axis] -= by * if q[axis] >= n[axis] { 1.0 } else { -1.0 };
                long = None;
            }
            if let (Some(axis), Some(n)) = (tip, near) {
                q[axis] = n[axis];
                if ways >> tips.len() & 1 == 1 {
                    long = Some(axis);
                }
                tips.push(q);
            }
            near = Some(q);
            spots.push((Spot { q, id }, tip));
        }
        let (start, end) = (spots[0].0.q, spots[ring.len()].0.q);
        let mut round = [0; 2];
        for k in 0..2 {
            if let Some(by) = period[k] {
                round[k] = ((end[k] - start[k]) / by).round() as i32;
            }
        }
        spots.pop();
        // At a tip the outline goes along the whole side it is drawn as.
        let mut out = Vec::new();
        let n = spots.len();
        for i in 0..n {
            let (s, tip) = spots[i];
            out.push(s);
            let Some(axis) = tip else { continue };
            let mut to = spots[(i + 1) % n].0.q[axis];
            if i + 1 == n && let Some(by) = period[axis] {
                to += by * f64::from(round[axis]);
            }
            let by = to - s.q[axis];
            let step = period[axis].map_or(by.abs() / 16.0, |p| p / 64.0).max(1e-12);
            let steps = (by.abs() / step).ceil() as usize;
            if by.abs() > step * 1e-3 {
                for j in 1..=steps {
                    let mut q = s.q;
                    q[axis] += by * j as f64 / steps as f64;
                    out.push(Spot { q, id: s.id });
                }
            }
        }
        out.dedup_by(|a, b| a.q.distance_squared(b.q) == 0.0);
        Some((out, round, tips))
    }

    /// New points on the way from one place to another, without the ends.
    fn cut(&mut self, a: DVec2, b: DVec2) -> Vec<Spot> {
        fn split(s: &Surface, a: (DVec2, DVec3), b: (DVec2, DVec3), deep: u32, out: &mut Vec<DVec2>) {
            let q = (a.0 + b.0) / 2.0;
            let p = s.at(q);
            if deep < 12 && (deep < 1 || coarse(a.1.distance(b.1), p.distance((a.1 + b.1) / 2.0))) {
                split(s, a, (q, p), deep + 1, out);
                out.push(q);
                split(s, (q, p), b, deep + 1, out);
            }
        }
        let mut found = Vec::new();
        split(self.surface, (a, self.surface.at(a)), (b, self.surface.at(b)), 0, &mut found);
        found.into_iter().map(|q| self.add(q)).collect()
    }

    /// The side a tip is drawn as, from one place to a period further.
    fn side(&mut self, axis: usize, from: DVec2, by: f64) -> Vec<Spot> {
        let tip = self.add(from);
        (0..=64).map(|i| {
            let mut q = from;
            q[axis] += by * f64::from(i) / 64.0;
            Spot { q, id: tip.id }
        }).collect()
    }

    /// The outlines of the face as one outer ring and the holes in it, and
    /// whether it is seen from behind.
    fn open(&mut self, rings: &[Vec<u32>]) -> Option<(Vec<Vec<Spot>>, bool)> {
        let mut behind = false;
        let period = self.surface.period();
        let mut whole: Vec<Vec<Spot>> = Vec::new();
        let mut round: Vec<(usize, i32, Vec<Spot>)> = Vec::new();
        for ring in rings {
            let (spots, turns) = self.lay(ring)?;
            match turns {
                [0, 0] => whole.push(spots),
                [n, 0] if n.abs() == 1 => round.push((0, n, spots)),
                [0, n] if n.abs() == 1 => round.push((1, n, spots)),
                _ => return None,
            }
        }
        let outer = if round.is_empty() {
            let largest = (0..whole.len()).max_by(|a, b| area(&whole[*a]).abs().total_cmp(&area(&whole[*b]).abs()));
            let endless = period[0].is_some() && period[1].is_some();
            match largest {
                Some(i) if !endless || area(&whole[i]) > 0.0 => {
                    let mut ring = whole.remove(i);
                    // Its outline decides, and not what the face says of
                    // itself: the one beside it goes by that too.
                    behind = area(&ring) < 0.0;
                    if behind {
                        ring.reverse();
                    }
                    ring
                }
                _ => self.all_of_it(&whole)?,
            }
        } else {
            self.band(round, &whole)?
        };
        // Holes go to where the outer ring is, and run the other way.
        let mut out = vec![outer];
        for mut hole in whole {
            let turns = |k: usize| if period[k].is_some() { -2..=2 } else { 0..=0 };
            let shift = turns(0).flat_map(|i| turns(1).map(move |j| (i, j))).map(|(i, j)| DVec2::new(f64::from(i) * period[0].unwrap_or(0.0), f64::from(j) * period[1].unwrap_or(0.0))).max_by_key(|d| hole.iter().filter(|s| inside(&out[0], s.q + *d)).count())?;
            hole.iter_mut().for_each(|s| s.q += shift);
            if area(&hole) > 0.0 {
                hole.reverse();
            }
            out.push(hole);
        }
        Some((out, behind))
    }

    /// A face that goes all the way round, cut open along a line that
    /// crosses nothing.
    fn band(&mut self, mut round: Vec<(usize, i32, Vec<Spot>)>, holes: &[Vec<Spot>]) -> Option<Vec<Spot>> {
        let axis = round[0].0;
        let by = self.surface.period()[axis]?;
        if round.len() > 2 || round.iter().any(|r| r.0 != axis) || round.len() == 2 && round[0].1 == round[1].1 {
            return None;
        }
        let (_, turns, low) = round.remove(0);
        let mut along = DVec2::ZERO;
        along[axis] = by * f64::from(turns);
        let other = 1 - axis;
        // The side the surface is on.
        let way = f64::from(turns) * if axis == 0 { 1.0 } else { -1.0 };
        if let Some((_, _, mut high)) = round.pop() {
            if let Some(by) = self.surface.period()[other] {
                let middle = |l: &[Spot]| l.iter().map(|s| s.q[other]).sum::<f64>() / l.len() as f64;
                let far = (middle(&high) - middle(&low)) * way;
                let shift = (far.rem_euclid(by) - far) * way;
                high.iter_mut().for_each(|s| s.q[other] += shift);
            }
            // The shortest way between both that is free.
            let mut ways: Vec<(f64, usize, usize, DVec2)> = Vec::new();
            for (i, a) in low.iter().enumerate() {
                for (j, b) in high.iter().enumerate() {
                    let mut shift = DVec2::ZERO;
                    shift[axis] = ((a.q[axis] - b.q[axis]) / by).round() * by;
                    ways.push((((b.q + shift - a.q) * self.scale).length_squared(), i, j, shift));
                }
            }
            ways.sort_by(|a, b| a.0.total_cmp(&b.0));
            let free = |a: DVec2, b: DVec2| (-3..=3).all(|k| {
                let d = along * f64::from(k);
                holes.iter().all(|h| (0..h.len()).all(|i| !meets(a, b, h[i].q + d, h[(i + 1) % h.len()].q + d)))
            });
            let (_, i, j, shift) = ways.into_iter().take(20_000).find(|w| free(low[w.1].q, high[w.2].q + w.3))?;
            let (a, b) = (low[i], Spot { q: high[j].q + shift, ..high[j] });
            let between = if a.id == b.id { Vec::new() } else { self.cut(a.q, b.q) };
            let mut out: Vec<Spot> = (0..=low.len()).map(|k| Spot { q: low[(i + k) % low.len()].q + if i + k >= low.len() { along } else { DVec2::ZERO }, ..low[(i + k) % low.len()] }).collect();
            out.extend(between.iter().map(|s| Spot { q: s.q + along, ..*s }));
            out.extend((0..=high.len()).map(|k| Spot { q: high[(j + k) % high.len()].q + shift + along - if j + k >= high.len() { along } else { DVec2::ZERO }, ..high[(j + k) % high.len()] }));
            out.extend(between.iter().rev());
            return Some(out);
        }
        // One outline: the rest is closed by a tip.
        let end = self.surface.beyond(axis, low[0].q[other], way)?;
        let mut best = 0;
        for i in 0..low.len() {
            if (low[i].q[other] - low[best].q[other]) * way > 0.0 {
                best = i;
            }
        }
        // From the place nearest to the tip nothing is in the way but holes.
        let order = (0..low.len()).map(|k| (best + k) % low.len());
        let free = |a: DVec2, b: DVec2| (-3..=3).all(|k| {
            let d = along * f64::from(k);
            let next = |i: usize| if i + 1 == low.len() { low[0].q + along } else { low[i + 1].q };
            holes.iter().all(|h| (0..h.len()).all(|i| !meets(a, b, h[i].q + d, h[(i + 1) % h.len()].q + d))) && (0..low.len()).all(|i| !cross(a, b, low[i].q + d, next(i) + d))
        });
        let goal = |i: usize| {
            let mut q = low[i].q;
            q[other] = end;
            q
        };
        let i = order.into_iter().find(|i| free(low[*i].q, goal(*i)))?;
        let between = self.cut(low[i].q, goal(i));
        let mut out: Vec<Spot> = (0..=low.len()).map(|k| Spot { q: low[(i + k) % low.len()].q + if i + k >= low.len() { along } else { DVec2::ZERO }, ..low[(i + k) % low.len()] }).collect();
        out.extend(between.iter().map(|s| Spot { q: s.q + along, ..*s }));
        out.extend(self.side(axis, goal(i) + along, -along[axis]));
        out.extend(between.iter().rev());
        Some(out)
    }

    /// The whole of a closed surface, cut open beside all holes.
    fn all_of_it(&mut self, holes: &[Vec<Spot>]) -> Option<Vec<Spot>> {
        let period = self.surface.period();
        let clear = |k: usize, by: f64| (0..97).map(|i| by * (f64::from(i) + 0.37) / 97.0).find(|t| holes.iter().all(|h| {
            let side = |q: DVec2| ((q[k] - t) / by).floor();
            h.iter().all(|s| side(s.q) == side(h[0].q))
        }));
        let line = |flat: &mut Self, a: DVec2, b: DVec2| {
            let first = flat.add(a);
            let mut out = vec![first];
            out.extend(flat.cut(a, b));
            out
        };
        match period {
            [Some(u), Some(v)] => {
                let at = DVec2::new(clear(0, u)?, clear(1, v)?);
                let (right, up) = (DVec2::new(u, 0.0), DVec2::new(0.0, v));
                let bottom = line(self, at, at + right);
                let mut left = line(self, at, at + up);
                left[0].id = bottom[0].id;
                let moved = |l: &[Spot], d: DVec2| l.iter().map(|s| Spot { q: s.q + d, ..*s }).collect::<Vec<_>>();
                let corner = |d: DVec2| Spot { q: at + d, id: bottom[0].id };
                let mut out = bottom.clone();
                out.extend(moved(&left, right));
                out.push(corner(right + up));
                out.extend(moved(&bottom[1..], up).into_iter().rev());
                out.push(corner(up));
                out.extend(left[1..].iter().rev());
                Some(out)
            }
            [Some(u), None] if holes.is_empty() => {
                // From tip to tip.
                let middle = match self.surface {
                    Surface::Turn { curve, .. } => curve.range().map_or(0.0, |(a, b)| (a + b) / 2.0),
                    Surface::Spline(p) => (p.v.range().0 + p.v.range().1) / 2.0,
                    _ => 0.0,
                };
                let (low, high) = (self.surface.beyond(0, middle, -1.0)?, self.surface.beyond(0, middle, 1.0)?);
                let mut out = self.side(0, DVec2::new(0.0, low), u);
                let between = self.cut(DVec2::new(0.0, low), DVec2::new(0.0, high));
                out.extend(between.iter().map(|s| Spot { q: s.q + DVec2::X * u, ..*s }));
                out.extend(self.side(0, DVec2::new(u, high), -u));
                out.extend(between.iter().rev());
                Some(out)
            }
            _ => None,
        }
    }

    /// Triangles between the corners of these rings; the numbers count
    /// through all of them.
    fn fill(&self, rings: &[Vec<Spot>]) -> Option<Vec<[u32; 3]>> {
        let all: Vec<Spot> = rings.concat();
        let low = all.iter().fold(DVec2::INFINITY, |a, s| a.min(s.q * self.scale));
        let size = all.iter().map(|s| (s.q * self.scale - low).max_element()).fold(0.0, f64::max).max(1e-9);
        let mut n = 0;
        let polys: Vec<Vec<PolyVert>> = rings.iter().map(|r| r.iter().map(|s| {
            let p = (s.q * self.scale - low) / size;
            n += 1;
            PolyVert { pos: Vec2::new(p.x, p.y), idx: n - 1 }
        }).collect()).collect();
        // All of the face, and nothing twice. Arcs that touch may cross a
        // little once they are short lines: then with more patience.
        let want: f64 = rings.iter().map(|r| area(r)).sum();
        let sides = rings.iter().map(Vec::len).sum::<usize>() + 2 * rings.len() - 4;
        [1e-10, 1e-7, 1e-5, 1e-4, 1e-3, 4e-3].into_iter().filter(|_| want > 0.0).find_map(|room| {
            let tris: Vec<[u32; 3]> = manifold_rust::polygon::triangulate_idx(&polys, room, false).into_iter().map(|t| [t.x as u32, t.y as u32, t.z as u32]).collect();
            let got: f64 = tris.iter().map(|t| {
                let [a, b, c] = t.map(|i| all[i as usize].q);
                ((b - a).perp_dot(c - a) / 2.0).abs()
            }).sum();
            (tris.len() == sides && (got - want).abs() < (1e-3 + room * 3.0) * want).then_some(tris)
        })
    }
}

/// The triangles of a face with what is beside each of their sides.
struct Web<'a> {
    surface: &'a Surface,
    spots: Vec<Spot>,
    points: &'a mut Vec<DVec3>,
    tris: Vec<[u32; 3]>,
    beside: HashMap<(u32, u32), u32>,
}

impl Web<'_> {
    fn p(&self, v: u32) -> DVec3 {
        self.points[self.spots[v as usize].id as usize]
    }
    fn q(&self, v: u32) -> DVec2 {
        self.spots[v as usize].q
    }
    fn put(&mut self, i: usize, t: [u32; 3]) {
        self.tris[i] = t;
        for k in 0..3 {
            self.beside.insert((t[k], t[(k + 1) % 3]), i as u32);
        }
    }
    /// How far the surface is from the middle of a line between two corners.
    fn off(&self, a: u32, b: u32) -> f64 {
        self.surface.at((self.q(a) + self.q(b)) / 2.0).distance((self.p(a) + self.p(b)) / 2.0)
    }
    /// The corner of a triangle that is not on this side of it.
    fn tip(&self, a: u32, b: u32) -> Option<(usize, u32)> {
        let i = *self.beside.get(&(a, b))? as usize;
        self.tris[i].iter().find(|v| **v != a && **v != b).map(|v| (i, *v))
    }

    /// Turns the line between two triangles when the other way lies closer
    /// to the surface, or makes better triangles.
    fn flip(&mut self, a: u32, b: u32) -> Option<[(u32, u32); 4]> {
        let ((i, c), (j, d)) = (self.tip(a, b)?, self.tip(b, a)?);
        if c == d || self.beside.contains_key(&(c, d)) || self.beside.contains_key(&(d, c)) {
            return None;
        }
        let [qa, qb, qc, qd] = [a, b, c, d].map(|v| self.q(v));
        let side = |a: DVec2, b: DVec2, c: DVec2| (b - a).perp_dot(c - a);
        let size = side(qa, qb, qc) + side(qb, qa, qd);
        if side(qd, qb, qc) <= 1e-9 * size || side(qc, qa, qd) <= 1e-9 * size {
            return None;
        }
        let (now, then) = (self.off(a, b), self.off(c, d));
        let even = 1e-4 * SAG;
        let better = if (now - then).abs() > even {
            then < now
        } else {
            let corner = |p: u32, l: u32, r: u32| (self.p(l) - self.p(p)).angle_between(self.p(r) - self.p(p));
            corner(c, a, b) + corner(d, a, b) > std::f64::consts::PI + 1e-6
        };
        if !better {
            return None;
        }
        self.beside.remove(&(a, b));
        self.beside.remove(&(b, a));
        self.put(i, [d, b, c]);
        self.put(j, [c, a, d]);
        Some([(b, c), (c, a), (a, d), (d, b)])
    }

    fn settle(&mut self, mut open: Vec<(u32, u32)>) {
        let mut left = 20 * open.len() + 200;
        while let Some((a, b)) = open.pop() {
            if left == 0 {
                return;
            }
            if let Some(more) = self.flip(a, b) {
                open.extend(more);
                left -= 1;
            }
        }
    }

    fn add(&mut self, q: DVec2) -> u32 {
        self.points.push(self.surface.at(q));
        self.spots.push(Spot { q, id: self.points.len() as u32 - 1 });
        self.spots.len() as u32 - 1
    }

    fn split(&mut self, a: u32, b: u32) {
        let (Some((i, c)), Some((j, d))) = (self.tip(a, b), self.tip(b, a)) else { return };
        let m = self.add((self.q(a) + self.q(b)) / 2.0);
        self.beside.remove(&(a, b));
        self.beside.remove(&(b, a));
        let (k, l) = (self.tris.len(), self.tris.len() + 1);
        self.tris.extend([[0; 3]; 2]);
        self.put(i, [a, m, c]);
        self.put(k, [m, b, c]);
        self.put(j, [b, m, d]);
        self.put(l, [m, a, d]);
        self.settle(vec![(b, c), (c, a), (a, d), (d, b)]);
    }

    fn refine(&mut self) {
        let all: Vec<(u32, u32)> = self.beside.keys().copied().filter(|e| e.0 < e.1).collect();
        let sorted = |mut l: Vec<(u32, u32)>| {
            l.sort_unstable();
            l
        };
        self.settle(sorted(all));
        for _ in 0..40 {
            let bad: Vec<(u32, u32)> = self.beside.keys().copied().filter(|(a, b)| a < b && self.beside.contains_key(&(*b, *a)) && coarse(self.p(*a).distance(self.p(*b)), self.off(*a, *b))).collect();
            let mut bad: Vec<(f64, (u32, u32))> = sorted(bad).into_iter().map(|e| (self.off(e.0, e.1), e)).collect();
            bad.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut any = !bad.is_empty();
            for (_, (a, b)) in bad {
                if self.spots.len() > MOST {
                    return;
                }
                if self.beside.contains_key(&(a, b)) && coarse(self.p(a).distance(self.p(b)), self.off(a, b)) {
                    self.split(a, b);
                }
            }
            // A bump in the middle of a triangle that its sides do not show.
            for i in 0..self.tris.len() {
                let t = self.tris[i];
                let [a, b, c] = t;
                let q = (self.q(a) + self.q(b) + self.q(c)) / 3.0;
                let (flat, chord) = ((self.p(a) + self.p(b) + self.p(c)) / 3.0, self.p(a).distance(self.p(b)).min(self.p(b).distance(self.p(c))).min(self.p(c).distance(self.p(a))));
                let n = (self.p(b) - self.p(a)).cross(self.p(c) - self.p(a)).normalize_or_zero();
                let off = (self.surface.at(q) - flat).dot(n).abs();
                if chord > 0.0 && off > SAG && coarse(chord, off) && self.spots.len() < MOST {
                    let m = self.add(q);
                    let (k, l) = (self.tris.len(), self.tris.len() + 1);
                    self.tris.extend([[0; 3]; 2]);
                    self.put(i, [a, b, m]);
                    self.put(k, [b, c, m]);
                    self.put(l, [c, a, m]);
                    self.settle(vec![(a, b), (b, c), (c, a)]);
                    any = true;
                }
            }
            if !any {
                return;
            }
        }
    }
}

/// The triangles of a face, running round as its outlines do. The surface is
/// on the left of those, as seen from the side that it faces.
pub fn mesh(surface: &Surface, rings: &[Vec<u32>], points: &mut Vec<DVec3>) -> Option<Vec<[u32; 3]>> {
    let other = turned(surface, rings, points);
    if other.is_none() && matches!(surface, Surface::Ball { .. }) {
        return None;
    }
    let surface = other.as_ref().unwrap_or(surface);
    let keep = points.len();
    let some = rings.first().and_then(|r| r.first()).map(|id| surface.uv(points[*id as usize], None));
    let [a, b] = surface.ways(some.unwrap_or(DVec2::splat(0.1))).map(|w| w.length());
    let scale = DVec2::new(if a > 1e-9 { a } else { 1.0 }, if b > 1e-9 { b } else { 1.0 });
    let mut flat = Flat { surface, points, scale };
    let found = flat.open(rings).and_then(|(r, behind)| flat.fill(&r).map(|t| (r.concat(), t, behind)));
    let Some((spots, tris, behind)) = found else {
        points.truncate(keep);
        return None;
    };
    let corners: Vec<[u32; 3]> = if matches!(surface, Surface::Plane { .. }) {
        tris.into_iter().map(|t| t.map(|i| spots[i as usize].id)).collect()
    } else {
        let mut web = Web { surface, spots, points, tris: vec![[0; 3]; tris.len()], beside: HashMap::new() };
        for (i, t) in tris.into_iter().enumerate() {
            web.put(i, t);
        }
        web.refine();
        let ids: Vec<u32> = web.spots.iter().map(|s| s.id).collect();
        web.tris.iter().map(|t| t.map(|i| ids[i as usize])).collect()
    };
    Some(corners.into_iter().filter(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]).map(|[a, b, c]| if behind { [a, c, b] } else { [a, b, c] }).collect())
}

/// Edges that a face uses both ways are where it was cut open; without them
/// its outlines are whole again.
pub fn unseamed(rings: Vec<Vec<(u64, bool)>>, ends: impl Fn(u64, bool) -> [u32; 2]) -> Vec<Vec<(u64, bool)>> {
    let used: HashSet<(u64, bool)> = rings.iter().flatten().copied().collect();
    let seam = |e: &(u64, bool)| used.contains(&(e.0, !e.1));
    if !rings.iter().flatten().any(seam) {
        return rings;
    }
    let mut left: Vec<(u64, bool)> = rings.into_iter().flatten().filter(|e| !seam(e)).collect();
    let mut out = Vec::new();
    while !left.is_empty() {
        let mut ring = vec![left.remove(0)];
        let start = ends(ring[0].0, ring[0].1)[0];
        loop {
            let (last, with) = ring[ring.len() - 1];
            let at = ends(last, with)[1];
            if at == start {
                break;
            }
            let Some(next) = left.iter().position(|e| ends(e.0, e.1)[0] == at) else { break };
            ring.push(left.remove(next));
        }
        out.push(ring);
    }
    out
}

/// Where round a circle points go: the same for all circles about one axis,
/// so that they stand above each other.
pub fn round(x: DVec3, y: DVec3, from: f64, to: f64) -> Vec<f64> {
    let radius = x.length();
    let mut n = 64.0;
    while radius * (1.0 - (std::f64::consts::PI / n).cos()) > SAG && n < 2000.0 {
        n *= 2.0;
    }
    let step = std::f64::consts::TAU / n;
    let mut up = x.cross(y).normalize_or(DVec3::Z);
    if up.to_array().into_iter().rev().find(|c| c.abs() > 1e-6).is_some_and(|c| c < 0.0) {
        up = -up;
    }
    let side = up.any_orthonormal_vector();
    let zero = (side.dot(y) / radius).atan2(side.dot(x) / radius);
    let zero = from + turn(from, zero);
    let first = ((from - zero) / step).floor() as i64;
    let last = ((to - zero) / step).ceil() as i64;
    (first..=last).map(|i| zero + step * i as f64).filter(|t| *t > from + step * 0.25 && *t < to - step * 0.25).collect()
}
