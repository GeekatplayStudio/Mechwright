//! The body around a path: its shape is set up at many places on the way,
//! and the skin goes from each to the next. Where a bend is tighter than
//! the shape is wide the skin would fold into itself; there the body is put
//! together from convex pieces.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use glam::{DQuat, DVec3};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{OpType, PolyVert};

use super::{LINE, PathShape, Section, Slice, bad};
use crate::mesh::{Solid, TriMesh};
use crate::profile::{Profile, Pt, offset};
use crate::{KernelError, Result};

/// A corner sharper than this has no mitre: it is filled in.
const MOST_MITRE: f64 = 4.0;
/// Pieces of a full circle of a round shape.
const ROUND: u32 = 48;
/// Pieces of a rounded corner.
const CORNER: usize = 6;

/// How something stands on the path at one place.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub at: DVec3,
    pub way: DVec3,
    pub left: DVec3,
    pub up: DVec3,
}

/// A place on the path where the shape is set up.
struct Node {
    at: DVec3,
    far: f64,
}

/// The outline of a shape: each corner with its share of the way round, by
/// which one outline goes over into another.
type Loop = Vec<(f64, Pt)>;

fn angle(p: Pt) -> f64 {
    (p[1].atan2(p[0]) / TAU).rem_euclid(1.0)
}

/// Corners within one unit of the middle, or on the circle around it.
fn corners(section: &Section) -> Loop {
    let ring = |n: u32, from: f64, far: &dyn Fn(u32) -> f64| -> Vec<Pt> {
        (0..n).map(|i| (from + TAU * f64::from(i) / f64::from(n), far(i))).map(|(a, r)| [a.cos() * r, a.sin() * r]).collect()
    };
    let points = match section {
        Section::Line => ring(8, 0.0, &|_| 1.0),
        Section::Round => ring(ROUND, 0.0, &|_| 1.0),
        Section::Rectangle | Section::Wall | Section::Filled => vec![[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]],
        // One side is always down.
        Section::Polygon { corners } => ring(*corners, PI / f64::from(*corners) - FRAC_PI_2, &|_| 1.0),
        Section::Star { points, inner } => ring(points * 2, FRAC_PI_2, &|i| if i % 2 == 0 { 1.0 } else { *inner }),
        Section::Own { points } => {
            let area: f64 = points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum();
            if area < 0.0 { points.iter().rev().copied().collect() } else { points.clone() }
        }
    };
    let n = points.len();
    let first = (0..n).min_by(|a, b| angle(points[*a]).total_cmp(&angle(points[*b]))).unwrap_or(0);
    let points: Vec<Pt> = (0..n).map(|i| points[(first + i) % n]).collect();
    let angles: Vec<f64> = points.iter().map(|p| angle(*p)).collect();
    if angles.windows(2).all(|w| w[1] > w[0] + 1e-9) {
        return angles.into_iter().zip(points).collect();
    }
    // Not seen whole from the middle: by the way round it.
    let long: Vec<f64> = (0..n).map(|i| { let (a, b) = (points[i], points[(i + 1) % n]); (b[0] - a[0]).hypot(b[1] - a[1]) }).collect();
    let all: f64 = long.iter().sum::<f64>().max(1e-12);
    let mut so_far = 0.0;
    points.into_iter().zip(long).map(|(p, l)| { let at = so_far / all; so_far += l; (at, p) }).collect()
}

fn toward(a: Pt, b: Pt) -> (Pt, f64) {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    let long = x.hypot(y);
    ([x / long.max(1e-300), y / long.max(1e-300)], long)
}

/// The corners of an outline as arcs, as far as its sides allow.
fn rounded(of: Loop, radius: f64) -> Loop {
    let n = of.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (share, at) = of[i];
        let (before, after) = (of[(i + n - 1) % n], of[(i + 1) % n]);
        let ((a, along_a), (b, along_b)) = (toward(before.1, at), toward(at, after.1));
        let turn = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]);
        if turn.abs() < 0.17 || turn.abs() > PI - 1e-6 {
            out.push((share, at));
            continue;
        }
        let takes = (radius * (turn.abs() / 2.0).tan()).min(0.49 * along_a.min(along_b));
        let r = takes / (turn.abs() / 2.0).tan() * turn.signum();
        let middle = [at[0] - a[0] * takes - a[1] * r, at[1] - a[1] * takes + a[0] * r];
        let room = 0.4 * (share - before.0).rem_euclid(1.0).min((after.0 - share).rem_euclid(1.0));
        for k in 0..=CORNER {
            let t = k as f64 / CORNER as f64;
            let (sin, cos) = (turn * t).sin_cos();
            // From the middle to where the arc begins: to the right of `a`.
            let arm = [a[1] * r, -a[0] * r];
            out.push((share + room * (t - 0.5), [middle[0] + arm[0] * cos - arm[1] * sin, middle[1] + arm[0] * sin + arm[1] * cos]));
        }
    }
    out.iter_mut().for_each(|p| p.0 = p.0.rem_euclid(1.0));
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The outline so much farther in on all sides. Sides that have no room
/// left are gone: the corners at their ends fall together. None when
/// nothing is left.
fn inside(of: &Loop, wall: f64) -> Option<Loop> {
    let n = of.len();
    // Each side as a point on it and its direction.
    let sides: Vec<(Pt, Pt)> = (0..n).map(|i| {
        let (way, _) = toward(of[i].1, of[(i + 1) % n].1);
        ([of[i].1[0] - way[1] * wall, of[i].1[1] + way[0] * wall], way)
    }).collect();
    let mut alive: Vec<usize> = (0..n).filter(|i| toward(of[*i].1, of[(i + 1) % n].1).1 > 1e-9).collect();
    let meet = |i: usize, j: usize| -> Option<Pt> {
        let ((p, a), (q, b)) = (sides[i], sides[j]);
        let cross = a[0] * b[1] - a[1] * b[0];
        if cross.abs() < 1e-7 {
            return (a[0] * b[0] + a[1] * b[1] > 0.0).then(|| [q[0], q[1]]);
        }
        let t = ((q[0] - p[0]) * b[1] - (q[1] - p[1]) * b[0]) / cross;
        Some([p[0] + a[0] * t, p[1] + a[1] * t])
    };
    let met = loop {
        let m = alive.len();
        if m < 3 {
            return None;
        }
        // Where each side begins.
        let starts = (0..m).map(|k| meet(alive[(k + m - 1) % m], alive[k])).collect::<Option<Vec<Pt>>>()?;
        let long = |k: usize| {
            let (a, b, way) = (starts[k], starts[(k + 1) % m], sides[alive[k]].1);
            (b[0] - a[0]) * way[0] + (b[1] - a[1]) * way[1]
        };
        let worst = (0..m).map(|k| (k, long(k))).min_by(|a, b| a.1.total_cmp(&b.1))?;
        if worst.1 > 1e-7 {
            break starts;
        }
        alive.remove(worst.0);
    };
    // A corner is between the last side left before it and the next one.
    Some((0..n).map(|i| (of[i].0, met[alive.iter().position(|s| *s >= i).unwrap_or(0)])).collect())
}

/// Points of an outline at the given shares of the way round.
fn seen_at(of: &Loop, shares: &[f64]) -> Vec<Pt> {
    let n = of.len();
    let mut next = 0;
    shares.iter().map(|share| {
        while next < n && of[next].0 <= *share + 1e-9 {
            next += 1;
        }
        let (a, b) = (of[(next + n - 1) % n], of[next % n]);
        let whole = (b.0 - a.0).rem_euclid(1.0);
        let t = if whole < 1e-12 { 0.0 } else { ((share - a.0).rem_euclid(1.0) / whole).min(1.0) };
        // Right on a corner, also when a hair before it.
        let t = if (share - a.0).abs() < 1e-9 { 0.0 } else { t };
        [a.1[0] + (b.1[0] - a.1[0]) * t, a.1[1] + (b.1[1] - a.1[1]) * t]
    }).collect()
}

/// A closed skin over rings of the same number of points, each seen from
/// ahead to the left.
fn skin(rings: &[&Vec<DVec3>], flat: [&[Pt]; 2], round: bool) -> Result<Solid> {
    let mut mesh = TriMesh::default();
    // Points that fall together are one: where a side has no room left, and
    // at a crease.
    let mut known: HashMap<[i64; 3], u32> = HashMap::new();
    let places: Vec<Vec<u32>> = rings.iter().map(|ring| ring.iter().map(|p| {
        *known.entry(p.to_array().map(|v| (v * 1e7).round() as i64)).or_insert_with(|| {
            mesh.positions.push(p.to_array());
            mesh.positions.len() as u32 - 1
        })
    }).collect()).collect();
    let mut add = |t: [u32; 3]| if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] { mesh.tris.push(t) };
    let count = rings.len();
    for r in 0..if round { count } else { count - 1 } {
        let (a, b) = (&places[r], &places[(r + 1) % count]);
        for i in 0..a.len() {
            let j = (i + 1) % a.len();
            add([a[i], a[j], b[j]]);
            add([a[i], b[j], b[i]]);
        }
    }
    if !round {
        for (places, flat, ahead) in [(&places[0], flat[0], false), (&places[count - 1], flat[1], true)] {
            let mut corners: Vec<PolyVert> = Vec::new();
            for (i, p) in places.iter().zip(flat) {
                if corners.last().is_none_or(|l| l.idx != *i as i32) && corners.first().is_none_or(|f| f.idx != *i as i32) {
                    corners.push(PolyVert { pos: Vec2::new(p[0], p[1]), idx: *i as i32 });
                }
            }
            let want = corners.len().saturating_sub(2);
            let tris = manifold_rust::polygon::triangulate_idx(&vec![corners], -1.0, true);
            if tris.len() != want {
                return bad("this cross-section cannot be filled");
            }
            for t in tris {
                let t = [t.x as u32, t.y as u32, t.z as u32];
                add(if ahead { t } else { [t[0], t[2], t[1]] });
            }
        }
    }
    Solid::from_mesh(&mesh)
}

fn is_convex(l: &[Pt]) -> bool {
    let n = l.len();
    (0..n).all(|i| {
        let (a, b, c) = (l[i], l[(i + 1) % n], l[(i + 2) % n]);
        let ((u, lu), (v, lv)) = (toward(a, b), toward(b, c));
        lu < 1e-9 || lv < 1e-9 || u[0] * v[1] - u[1] * v[0] > -1e-6
    })
}

fn hull(points: impl Iterator<Item = DVec3>) -> Option<Manifold> {
    let points: Vec<Vec3> = points.map(|p| Vec3::new(p.x, p.y, p.z)).collect();
    let piece = Manifold::hull(&points);
    (!piece.is_empty() && piece.volume() > 1e-9).then_some(piece)
}

/// Where two lines with ends come nearest to each other, on both.
fn nearest(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> (DVec3, DVec3) {
    let (u, v, w) = (b - a, d - c, a - c);
    let (uu, uv, vv, uw, vw) = (u.dot(u), u.dot(v), v.dot(v), u.dot(w), v.dot(w));
    let det = uu * vv - uv * uv;
    if uu < 1e-18 || vv < 1e-18 {
        return (a, c);
    }
    let s = if det > 1e-12 * uu * vv { ((uv * vw - vv * uw) / det).clamp(0.0, 1.0) } else { 0.0 };
    let t = ((uv * s + vw) / vv).clamp(0.0, 1.0);
    let s = ((uv * t - uw) / uu).clamp(0.0, 1.0);
    (a + u * s, c + v * t)
}

fn between(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> f64 {
    let (p, q) = nearest(a, b, c, d);
    p.distance(q)
}

/// One ring of the body: seen flat, and in space as the way before it
/// arrives there and as the way after it leaves. Both are the same but at a
/// corner too sharp for a mitre.
#[derive(Clone)]
struct Ring {
    flat: Vec<Pt>,
    /// What is up on the way from here.
    up: DVec3,
    arrives: Vec<DVec3>,
    leaves: Vec<DVec3>,
}

/// Where a bend is tighter than the shape is wide, the lines along the
/// inside of it run back and cross themselves. Each is cut short where it
/// does, which leaves a crease. Gives the stretches with one, as pieces of
/// the way; what cannot be done this way is left as it was.
fn creased(rings: &mut [Ring], nodes: &[Node], ways: &[DVec3]) -> Vec<(usize, usize)> {
    let (m, n) = (ways.len(), rings.len());
    let closed = n == m;
    let back: Vec<bool> = (0..m).map(|i| !forward(&rings[i], &rings[(i + 1) % n], ways[i])).collect();
    // Together what is bad with little between.
    let mut stretches: Vec<(isize, isize)> = Vec::new();
    for i in (0..m).filter(|i| back[*i]).map(|i| i as isize) {
        match stretches.last_mut() {
            Some(s) if i - s.1 <= 3 => s.1 = i,
            _ => stretches.push((i, i)),
        }
    }
    if let (true, Some(f), Some(l)) = (closed && stretches.len() > 1, stretches.first().copied(), stretches.last().copied()) {
        if f.0 + m as isize - l.1 <= 3 {
            stretches.remove(0);
            stretches.last_mut().map(|s| s.1 = f.1 + m as isize).unwrap_or(());
        }
    }
    let as_drawn = rings.to_vec();
    let mut found: Vec<(isize, isize)> = Vec::new();
    let mut failed: Vec<(isize, isize)> = Vec::new();
    for s in stretches {
        match crease(rings, nodes, ways, s) {
            Some((range, moved)) => {
                for (ring, k, at) in moved {
                    (rings[ring].arrives[k], rings[ring].leaves[k]) = (at, at);
                }
                found.push(range);
            }
            None => failed.push(s),
        }
    }
    // A crease that reaches into what could not be done is taken back.
    let touch = |a: (isize, isize), b: (isize, isize)| [-(m as isize), 0, m as isize].iter().any(|by| a.0 <= b.1 + by + 1 && b.0 + by <= a.1 + 1);
    while let Some(i) = found.iter().position(|f| failed.iter().any(|x| touch(*f, *x)) || !(f.0..=f.1).all(|i| {
        let i = i.rem_euclid(m as isize) as usize;
        rings[i].leaves.iter().zip(&rings[(i + 1) % n].arrives).all(|(p, q)| (*q - *p).dot(ways[i]) > -1e-6)
    })) {
        let f = found.remove(i);
        for j in f.0..=f.1 + 1 {
            let j = j.rem_euclid(n as isize) as usize;
            rings[j] = as_drawn[j].clone();
        }
        failed.push(f);
    }
    found.into_iter().flat_map(|(a, b)| {
        let all = m as isize;
        // Over the beginning of a closed path: seen from both ends.
        if a < 0 { vec![(0, b as usize), ((a + all) as usize, m - 1)] } else if b >= all { vec![(0, (b - all) as usize), (a as usize, m - 1)] } else { vec![(a as usize, b as usize)] }
    }).collect()
}

fn forward(a: &Ring, b: &Ring, way: DVec3) -> bool {
    a.leaves.iter().zip(&b.arrives).all(|(p, q)| (*q - *p).dot(way) > 1e-6)
}

/// What a crease reaches over, and the points that fall together in it, each
/// as its ring and its place there.
type Crease = ((isize, isize), Vec<(usize, usize, DVec3)>);

/// One crease: where each line that runs back in this stretch is cut short.
fn crease(rings: &[Ring], nodes: &[Node], ways: &[DVec3], stretch: (isize, isize)) -> Option<Crease> {
    let (m, n) = (ways.len() as isize, rings.len() as isize);
    let closed = n == m;
    let wrap = |i: isize| i.rem_euclid(n) as usize;
    let inside = |i: isize| closed || i >= 0 && i < m;
    let way = |i: isize| ways[i.rem_euclid(m) as usize];
    let long = |i: isize| { let i = i.rem_euclid(m) as usize; nodes[i + 1].far - nodes[i].far };
    let wide = (stretch.0..=stretch.1 + 1).flat_map(|i| &rings[wrap(i)].flat).map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
    let (mut range, mut moved) = (stretch, Vec::new());
    for k in 0..rings[0].flat.len() {
        let line = |i: isize| rings[wrap(i)].leaves[k];
        let back = |i: isize| (line(i + 1) - line(i)).dot(way(i)) <= 1e-6;
        let Some(first) = (stretch.0..=stretch.1).find(|i| back(*i)) else { continue };
        let last = (first..=stretch.1).rev().find(|i| back(*i)).unwrap_or(first);
        // Outwards from where it turns back, until both sides meet.
        let mut best: Option<(f64, isize, isize, DVec3)> = None;
        'search: for around in 1..240 {
            let mut room = false;
            for before in 0..=around {
                let (a, b) = (first - before, last + around - before);
                if !inside(a) || !inside(b) || b - a >= n - 1 || (a + 1..b).map(long).sum::<f64>() > 6.0 * wide {
                    continue;
                }
                room = true;
                let (u, v) = nearest(line(a), line(a + 1), line(b), line(b + 1));
                let off = u.distance(v);
                if best.is_none_or(|t| off < t.0) {
                    best = Some((off, a, b, (u + v) / 2.0));
                }
                if off < 1e-7 * wide {
                    break 'search;
                }
            }
            if !room {
                break;
            }
        }
        let (_, mut a, mut b, at) = best.filter(|t| t.0 < 0.05 * wide)?;
        // Where the size changes they only come near each other: what is a
        // hair behind the crease then goes into it as well.
        while inside(a - 1) && b - a < n - 2 && (at - line(a)).dot(way(a)) < 0.0 {
            a -= 1;
        }
        while inside(b + 1) && b - a < n - 2 && (line(b + 1) - at).dot(way(b)) < 0.0 {
            b += 1;
        }
        moved.extend((a + 1..=b).map(|j| (wrap(j), k, at)));
        range = (range.0.min(a), range.1.max(b));
    }
    // Both ends of a path stay as they are, and corners without a mitre.
    let free = closed || range.0 >= 0 && range.1 < m;
    (free && range.1 - range.0 < n - 2 && (range.0..=range.1 + 1).all(|i| !rings[wrap(i)].is_parted())).then_some((range, moved))
}

/// A flat outline as few convex pieces, each by the places of its corners.
fn convex_pieces(l: &[Pt]) -> Vec<Vec<usize>> {
    let corners: Vec<PolyVert> = l.iter().enumerate().map(|(i, p)| PolyVert { pos: Vec2::new(p[0], p[1]), idx: i as i32 }).collect();
    let mut pieces: Vec<Vec<usize>> = manifold_rust::polygon::triangulate_idx(&vec![corners], -1.0, true).into_iter().map(|t| vec![t.x as usize, t.y as usize, t.z as usize]).collect();
    // Two that share a side become one as long as that stays convex.
    let join = |a: &[usize], b: &[usize]| -> Option<Vec<usize>> {
        let (i, j) = (0..a.len()).find_map(|i| (0..b.len()).find(|j| a[i] == b[(j + 1) % b.len()] && a[(i + 1) % a.len()] == b[*j]).map(|j| (i, j)))?;
        let all: Vec<usize> = (1..=a.len()).map(|k| a[(i + k) % a.len()]).chain((2..b.len()).map(|k| b[(j + k) % b.len()])).collect();
        is_convex(&all.iter().map(|i| l[*i]).collect::<Vec<_>>()).then_some(all)
    };
    let mut i = 0;
    while i < pieces.len() {
        match (i + 1..pieces.len()).find_map(|j| join(&pieces[i], &pieces[j]).map(|all| (j, all))) {
            Some((j, all)) => {
                pieces[i] = all;
                pieces.remove(j);
            }
            None => i += 1,
        }
    }
    pieces
}

impl Ring {
    fn is_parted(&self) -> bool {
        self.arrives != self.leaves
    }
}

impl PathShape {
    /// Every place where the sizes are given: the slices, and the sizes of
    /// the whole at the ends; on a closed path those are in the middle of
    /// the longest way without a slice.
    pub(super) fn stops(&self) -> Vec<Slice> {
        let own = |at: f64| Slice { at, width: self.width, height: self.height, turn: 0.0, shift: [0.0; 2], section: None };
        let mut stops = self.slices.clone();
        stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        if self.closed {
            let n = stops.len();
            let widest = (0..n).map(|i| (stops[i].at, if i + 1 < n { stops[i + 1].at - stops[i].at } else { 1.0 - stops[i].at + stops[0].at })).max_by(|a, b| a.1.total_cmp(&b.1));
            let at = widest.map_or(0.0, |(at, gap)| (at + gap / 2.0).rem_euclid(1.0));
            let place = stops.iter().position(|s| s.at > at).unwrap_or(n);
            stops.insert(place, own(at));
        } else {
            if stops.first().is_none_or(|s| s.at > 1e-6) {
                stops.insert(0, own(0.0));
            }
            if stops.last().is_none_or(|s| s.at < 1.0 - 1e-6) {
                stops.push(own(1.0));
            }
        }
        stops
    }

    /// The stops around a place: before, after, and how far between them it
    /// is, with the slope of each size at both.
    fn around(&self, stops: &[Slice], at: f64) -> ([f64; 5], usize, usize, f64) {
        let n = stops.len();
        let sizes = |i: usize| { let s = &stops[i]; [s.width, s.height, s.turn, s.shift[0], s.shift[1]] };
        if n == 1 {
            return (sizes(0), 0, 0, 0.0);
        }
        let next = stops.iter().position(|s| s.at > at);
        let (i, j) = match next {
            Some(0) | None if self.closed => (n - 1, 0),
            Some(0) => (0, 1),
            Some(k) => (k - 1, k),
            None => (n - 2, n - 1),
        };
        let gap = |a: usize, b: usize| { let g = stops[b].at - stops[a].at; if g <= 0.0 { g + 1.0 } else { g } };
        let h = gap(i, j);
        let mut far = at - stops[i].at;
        if far < 0.0 && self.closed {
            far += 1.0;
        }
        let t = (far / h).clamp(0.0, 1.0);
        let (a, b) = (sizes(i), sizes(j));
        if !self.smooth {
            return (std::array::from_fn(|c| a[c] + (b[c] - a[c]) * t), i, j, t);
        }
        // Soft, and never beyond the sizes that were given.
        let before = if i > 0 { Some(i - 1) } else { self.closed.then(|| n - 1) };
        let after = if j + 1 < n { Some(j + 1) } else { self.closed.then_some(0) };
        let out = std::array::from_fn(|c| {
            let here = (b[c] - a[c]) / h;
            let soft = |other: Option<f64>| other.map_or(here, |o| if o * here > 0.0 { 2.0 * o * here / (o + here) } else { 0.0 });
            let from = soft(before.map(|k| (a[c] - sizes(k)[c]) / gap(k, i)));
            let to = soft(after.map(|k| (sizes(k)[c] - b[c]) / gap(j, k)));
            let (t2, t3) = (t * t, t * t * t);
            (2.0 * t3 - 3.0 * t2 + 1.0) * a[c] + (t3 - 2.0 * t2 + t) * h * from + (3.0 * t2 - 2.0 * t3) * b[c] + (t3 - t2) * h * to
        });
        (out, i, j, t * t * (3.0 - 2.0 * t))
    }

    /// Width, height, turn and shift at a place.
    pub(super) fn sizes_at(&self, at: f64) -> [f64; 5] {
        self.around(&self.stops(), at).0
    }

    fn shape_of(&self, slice: &Slice) -> Section {
        slice.section.clone().unwrap_or_else(|| self.section.clone())
    }

    /// The outline of the shape at a place, with a wall taken off it, and
    /// before it is turned. None when the wall leaves nothing.
    fn outline(&self, stops: &[Slice], at: f64, shares: &[f64], wall: f64) -> Option<(Vec<Pt>, [f64; 5])> {
        let (sizes, i, j, t) = self.around(stops, at);
        let one = |k: usize| -> Option<Vec<Pt>> {
            let of: Loop = corners(&self.shape_of(&stops[k])).into_iter().map(|(s, p)| (s, [p[0] * sizes[0] / 2.0, p[1] * sizes[1] / 2.0])).collect();
            let of = if self.round > 1e-6 && self.shape_of(&stops[k]) != Section::Round { rounded(of, self.round) } else { of };
            Some(seen_at(&if wall > 0.0 { inside(&of, wall)? } else { of }, shares))
        };
        let a = one(i)?;
        if self.shape_of(&stops[i]) == self.shape_of(&stops[j]) {
            return Some((a, sizes));
        }
        let b = one(j)?;
        Some((a.iter().zip(&b).map(|(a, b)| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]).collect(), sizes))
    }

    /// Where every outline on the way has a corner.
    fn shares(&self, stops: &[Slice]) -> Vec<f64> {
        let mut all: Vec<f64> = Vec::new();
        let mut done: Vec<Section> = Vec::new();
        for s in stops {
            let section = self.shape_of(s);
            if done.contains(&section) {
                continue;
            }
            let of = corners(&section);
            let of = if self.round > 1e-6 && section != Section::Round { rounded(of.into_iter().map(|(s, p)| (s, [p[0] * 100.0, p[1] * 100.0])).collect(), 1.0) } else { of };
            all.extend(of.iter().map(|p| p.0));
            done.push(section);
        }
        all.sort_by(f64::total_cmp);
        all.dedup_by(|a, b| (*a - *b).abs() < 1e-7);
        all
    }

    /// Turned and put beside the path; a wall stands on it.
    fn set(&self, flat: Vec<Pt>, sizes: [f64; 5]) -> Vec<Pt> {
        let (sin, cos) = (self.turn + sizes[2]).to_radians().sin_cos();
        let up = sizes[4] + if self.section == Section::Wall { sizes[1] / 2.0 } else { 0.0 };
        flat.into_iter().map(|p| [p[0] * cos - p[1] * sin + sizes[3], p[0] * sin + p[1] * cos + up]).collect()
    }

    /// The way of each piece of a line, and what is up on it.
    fn frames(&self, nodes: &[Node]) -> (Vec<DVec3>, Vec<DVec3>) {
        let ways: Vec<DVec3> = nodes.windows(2).map(|w| (w[1].at - w[0].at).normalize()).collect();
        let level = |way: DVec3| (way.z.abs() < 0.999).then(|| (DVec3::Z - way * way.z).normalize());
        let start = level(ways[0]).unwrap_or_else(|| (DVec3::Y - ways[0] * ways[0].y).normalize());
        let mut up = vec![start];
        for w in ways.windows(2) {
            let carried = (DQuat::from_rotation_arc(w[0], w[1]) * up[up.len() - 1]).normalize();
            up.push(if self.section == Section::Wall { level(w[1]).unwrap_or(carried) } else { carried });
        }
        if self.closed && self.section != Section::Wall {
            // In space it may come round turned: that is shared out.
            let last = ways.len() - 1;
            let back = DQuat::from_rotation_arc(ways[last], ways[0]) * up[last];
            let off = back.cross(up[0]).dot(ways[0]).atan2(back.dot(up[0]));
            for (i, (u, w)) in up.iter_mut().zip(&ways).enumerate() {
                *u = DQuat::from_axis_angle(*w, off * i as f64 / ways.len() as f64) * *u;
            }
        }
        (ways, up)
    }

    /// The places on the way from one distance to another.
    fn nodes(&self, stops: &[Slice], from: f64, to: f64) -> Vec<Node> {
        let line = self.line();
        let long = line.last().map_or(0.0, |s| s.far);
        let mut far: Vec<f64> = line.iter().map(|s| s.far).filter(|f| *f > from + 1e-6 && *f < to - 1e-6).collect();
        far.extend([from, to]);
        // Between two slices as many as the change needs.
        let around = self.closed.then(|| stops.len()).filter(|n| *n > 1).map(|n| (n - 1, 0));
        for (i, j) in (1..stops.len()).map(|k| (k - 1, k)).chain(around) {
            let (a, b) = (&stops[i], &stops[j]);
            let gap = if b.at > a.at { b.at - a.at } else { b.at - a.at + 1.0 };
            let alike = a.width == b.width && a.height == b.height && a.shift == b.shift && a.turn == b.turn && self.shape_of(a) == self.shape_of(b);
            let pieces = if alike { 1 } else { ((b.turn - a.turn).abs() / 6.0).ceil().max(if self.smooth { 20.0 } else { 8.0 }).min(600.0) as usize };
            far.extend((0..=pieces).map(|k| (a.at + gap * k as f64 / pieces as f64).rem_euclid(1.0) * long).filter(|f| *f > from + 1e-3 && *f < to - 1e-3));
        }
        far.sort_by(f64::total_cmp);
        // Too near to another to make a difference; corners of the line stay.
        let corner = |f: f64| line.iter().any(|s| (s.far - f).abs() < 1e-9);
        let mut kept: Vec<f64> = Vec::new();
        for f in far {
            match kept.last().copied() {
                Some(l) if f - l < 1e-3 => if corner(f) && !corner(l) && kept.len() > 1 { *kept.last_mut().unwrap_or(&mut 0.0) = f },
                _ => kept.push(f),
            }
        }
        if let Some(l) = kept.last_mut().filter(|l| to - **l < 2e-3) {
            *l = to;
        }
        let mut k = 0;
        kept.into_iter().map(|f| {
            while k + 2 < line.len() && line[k + 1].far < f {
                k += 1;
            }
            let (a, b) = (&line[k], &line[(k + 1).min(line.len() - 1)]);
            let t = if b.far > a.far { ((f - a.far) / (b.far - a.far)).clamp(0.0, 1.0) } else { 0.0 };
            Node { at: a.at + (b.at - a.at) * t, far: f }
        }).collect()
    }

    /// How a slice stands at a place on the way, 0 to 1.
    pub fn frame(&self, at: f64) -> Option<Frame> {
        let long = self.length();
        if long < 1e-6 {
            return None;
        }
        let stops = self.stops();
        let nodes = self.nodes(&stops, 0.0, long);
        let (ways, up) = self.frames(&nodes);
        let far = at.clamp(0.0, 1.0) * long;
        let i = nodes.iter().skip(1).position(|n| n.far >= far - 1e-9).unwrap_or(ways.len() - 1).min(ways.len() - 1);
        Some(Frame { at: nodes[i].at + ways[i] * (far - nodes[i].far), way: ways[i], left: up[i].cross(ways[i]), up: up[i] })
    }

    /// The outline of the shape at a place on the way, in space.
    pub fn ring(&self, at: f64) -> Vec<DVec3> {
        let Some(f) = self.frame(at) else { return Vec::new() };
        let stops = self.stops();
        let Some((flat, sizes)) = self.outline(&stops, at, &self.shares(&stops), 0.0) else { return Vec::new() };
        self.set(flat, sizes).into_iter().map(|p| f.at + f.left * p[0] + f.up * p[1]).collect()
    }

    /// The body, or with a wall the room inside it. `past` lets the room
    /// come out at the ends; otherwise it stops a wall before them.
    fn swept(&self, wall: f64, past: bool) -> Result<Option<Manifold>> {
        let stops = self.stops();
        let long = self.length();
        if long < 1e-3 {
            return bad("a path needs at least two points");
        }
        let (from, to) = if wall > 0.0 && !past && !self.closed { (wall, long - wall) } else { (0.0, long) };
        if to - from < 1e-3 {
            return Ok(None);
        }
        let mut nodes = self.nodes(&stops, from, to);
        if nodes.len() < 2 || self.closed && nodes.len() < 4 {
            return bad("a path needs at least two points");
        }
        if wall > 0.0 && past && !self.closed {
            let n = nodes.len();
            let (a, b) = ((nodes[0].at - nodes[1].at).normalize(), (nodes[n - 1].at - nodes[n - 2].at).normalize());
            nodes[0].at += a;
            nodes[n - 1].at += b;
        }
        let (ways, up) = self.frames(&nodes);
        let shares = self.shares(&stops);
        let (m, count) = (ways.len(), if self.closed { nodes.len() - 1 } else { nodes.len() });
        let put = |flat: &[Pt], at: DVec3, way: DVec3, high: DVec3, plane: DVec3| -> Vec<DVec3> {
            let left = high.cross(way);
            flat.iter().map(|p| {
                let off = left * p[0] + high * p[1];
                at + off - way * (off.dot(plane) / way.dot(plane))
            }).collect()
        };
        let rings: Vec<Option<Ring>> = (0..count).map(|i| {
            let (flat, sizes) = self.outline(&stops, (nodes[i].far / long).clamp(0.0, 1.0), &shares, wall)?;
            let flat = self.set(flat, sizes);
            let (b, a) = match (self.closed, i) {
                (true, _) => ((i + m - 1) % m, i % m),
                (false, 0) => (0, 0),
                (false, _) => (i - 1, i.min(m - 1)),
            };
            let at = nodes[i].at;
            let plane = (ways[b] + ways[a]).normalize_or_zero();
            let (arrives, leaves) = if plane.dot(ways[a]) * MOST_MITRE < 1.0 {
                (put(&flat, at, ways[b], up[b], ways[b]), put(&flat, at, ways[a], up[a], ways[a]))
            } else {
                let ring = put(&flat, at, ways[a], up[a], plane);
                (ring.clone(), ring)
            };
            Some(Ring { flat, up: up[a], arrives, leaves })
        }).collect();
        self.joined(&nodes, &ways, rings)
    }

    /// Put the body together from its rings.
    fn joined(&self, nodes: &[Node], ways: &[DVec3], mut rings: Vec<Option<Ring>>) -> Result<Option<Manifold>> {
        let (m, n) = (ways.len(), rings.len());
        let mut creases: Vec<(usize, usize)> = Vec::new();
        if rings.iter().all(Option::is_some) {
            let mut whole: Vec<Ring> = rings.into_iter().flatten().collect();
            creases = creased(&mut whole, nodes, ways);
            rings = whole.into_iter().map(Some).collect();
        }
        let rings = &rings[..];
        let reach: Vec<f64> = rings.iter().map(|r| r.as_ref().map_or(0.0, |r| r.flat.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max))).collect();
        // A piece that can be part of one skin.
        let plain: Vec<bool> = (0..m).map(|i| match (&rings[i], &rings[(i + 1) % n]) {
            (Some(a), Some(b)) => creases.iter().any(|c| (c.0..=c.1).contains(&i)) || forward(a, b, ways[i]),
            _ => false,
        }).collect();
        let parted = |i: usize| rings[i % n].as_ref().is_some_and(Ring::is_parted);
        // Where the path comes near an earlier piece of itself another skin
        // begins, and both are joined.
        let near = |i: usize, j: usize| {
            let wide = reach[i].max(reach[(i + 1) % n]) + reach[j].max(reach[(j + 1) % n]);
            let (a, b, c, d) = (nodes[i].at, nodes[i + 1].at, nodes[j].at, nodes[j + 1].at);
            if a.distance(c) > wide + a.distance(b) + c.distance(d) {
                return false;
            }
            let on = nodes[j].far - nodes[i + 1].far;
            let all = nodes[m].far - nodes[0].far;
            let apart = if self.closed { on.min(all - (nodes[j + 1].far - nodes[i].far)) } else { on };
            apart > 1.6 * wide && between(a, b, c, d) < wide
        };
        // On both sides of a crease the path is near itself without more.
        let folds = creases.clone();
        let creases: Vec<(usize, usize)> = creases.into_iter().map(|(mut a, mut b)| {
            while a > 0 && b + 1 < m && near(a, b) {
                (a, b) = (a - 1, b + 1);
            }
            (a.saturating_sub(2), b + 2)
        }).collect();
        let near = |i: usize, j: usize| near(i, j) && !creases.iter().any(|(a, b)| i >= *a && j <= *b);
        let mut pieces: Vec<Manifold> = Vec::new();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut cut = false;
        let mut begun: Option<usize> = None;
        for j in 0..m {
            if let Some(from) = begun {
                let crossing = plain[j] && (from..j.saturating_sub(1)).any(|i| near(i, j));
                if !plain[j] || parted(j) || crossing {
                    cut |= crossing;
                    // Not within a crease: its rings are not flat.
                    let at = folds.iter().find(|c| crossing && c.0 < j && j <= c.1 && c.0 > from).map_or(j, |c| c.0);
                    runs.push((from, at));
                    begun = (at < j).then_some(at);
                }
            }
            if plain[j] && begun.is_none() {
                begun = Some(j);
            }
        }
        if let Some(from) = begun {
            runs.push((from, m));
        }
        let ring = |i: usize| rings[i % n].as_ref();
        // One skin all round has no ends.
        let round = self.closed && !cut && runs == [(0, m)] && !parted(0);
        let mut left: Vec<usize> = (0..m).filter(|i| !plain[*i]).collect();
        for (from, to) in runs {
            let mut skins: Vec<&Vec<DVec3>> = Vec::new();
            for i in from..if round { to } else { to + 1 } {
                if let Some(r) = ring(i) {
                    skins.push(if i == to { &r.arrives } else { &r.leaves });
                }
            }
            if let (Some(a), Some(b)) = (ring(from), ring(to)) {
                match skin(&skins, [&a.flat, &b.flat], round) {
                    Ok(s) => pieces.push(s.0),
                    Err(_) => left.extend(from..to),
                }
            }
        }
        // What is left: from one ring to another a little on, and what fills
        // the outside of a corner without a mitre.
        let mut known: Option<(Vec<Pt>, Vec<Vec<usize>>)> = None;
        let mut fill = |pieces: &mut Vec<Manifold>, flat: &[Pt], a: &[DVec3], b: &[DVec3]| {
            if is_convex(flat) {
                pieces.extend(hull(a.iter().chain(b).copied()));
                return;
            }
            if known.as_ref().is_none_or(|k| k.0 != flat) {
                known = Some((flat.to_vec(), convex_pieces(flat)));
            }
            for piece in known.iter().flat_map(|k| &k.1) {
                pieces.extend(hull(piece.iter().map(|i| a[*i]).chain(piece.iter().map(|i| b[*i]))));
            }
        };
        left.sort_unstable();
        let mut next = 0;
        while next < left.len() {
            let first = left[next];
            let mut last = first;
            let most = if ring(first).is_some_and(|r| is_convex(&r.flat)) { 0.28 } else { 0.16 };
            while left.get(next + 1) == Some(&(last + 1)) && !parted(last + 1) && ways[first].angle_between(ways[last + 1]) < most {
                (last, next) = (last + 1, next + 1);
            }
            next += 1;
            let (Some(a), Some(b)) = (ring(first), ring(last + 1)) else { continue };
            if !is_convex(&a.flat) || !is_convex(&b.flat) {
                // A straight piece for each, so much longer that it meets the
                // next one on the outside of the bend.
                let (from, to) = (nodes[first].at, nodes[last + 1].at);
                let way = (to - from).normalize_or(ways[first]);
                let longer = |other: Option<usize>, wide: f64| other.map_or(0.0, |i| wide * (ways[i].angle_between(way).min(1.0) / 2.0).tan());
                let before = if first > 0 { Some(first - 1) } else { self.closed.then(|| m - 1) };
                let after = if last + 1 < m { Some(last + 1) } else { self.closed.then_some(0) };
                let set = |r: &Ring, at: DVec3| -> Vec<DVec3> {
                    let up = (a.up - way * a.up.dot(way)).normalize_or(way.any_orthonormal_vector());
                    r.flat.iter().map(|p| at + up.cross(way) * p[0] + up * p[1]).collect()
                };
                let ends = [set(a, from - way * longer(before, reach[first])), set(b, to + way * longer(after, reach[(last + 1) % n]))];
                if let Ok(piece) = skin(&[&ends[0], &ends[1]], [&a.flat, &b.flat], false) {
                    pieces.push(piece.0);
                    continue;
                }
            }
            fill(&mut pieces, &a.flat, &a.leaves, &b.arrives);
        }
        for i in (0..n).filter(|i| parted(*i)) {
            if let Some(r) = ring(i) {
                fill(&mut pieces, &r.flat, &r.arrives, &r.leaves);
            }
        }
        Ok(match pieces.len() {
            0 => None,
            1 => pieces.pop(),
            _ => Some(Manifold::batch_boolean(&pieces, OpType::Add)),
        })
    }

    /// What a closed path runs around.
    fn area(&self) -> Result<CrossSection> {
        Profile::Polygon { points: self.line().iter().map(|s| [s.at.x, s.at.y]).collect() }.section(4)
    }

    fn floor(&self) -> f64 {
        self.knots.first().map_or(0.0, |k| k.at[2])
    }

    pub(crate) fn solid(&self) -> Result<Manifold> {
        self.check()?;
        if self.section == Section::Filled {
            return Ok(Manifold::extrude(&self.area()?.to_polygons(), self.height, 0, 0.0, Vec2::new(1.0, 1.0)).translate(Vec3::new(0.0, 0.0, self.floor())));
        }
        let body = if self.is_line() {
            PathShape { width: LINE, height: LINE, turn: 0.0, round: 0.0, slices: Vec::new(), ..self.clone() }.swept(0.0, false)?
        } else {
            self.swept(0.0, false)?
        };
        body.filter(|b| !b.is_empty()).ok_or(KernelError::Empty)
    }

    /// The room inside a shell: along the path, out at both ends when they
    /// are open. None when the wall leaves none.
    pub(crate) fn cavity(&self, wall: f64, open: bool) -> Result<Option<Manifold>> {
        self.check()?;
        match self.section {
            Section::Line => Ok(None),
            Section::Filled => {
                let tall = self.height - wall * if open { 1.0 } else { 2.0 };
                let inner = offset(&self.area()?, -wall);
                if tall <= 0.0 || inner.is_empty() || inner.area() < 1e-9 {
                    return Ok(None);
                }
                let tall = if open { tall + 1.0 } else { tall };
                Ok(Some(Manifold::extrude(&inner.to_polygons(), tall, 0, 0.0, Vec2::new(1.0, 1.0)).translate(Vec3::new(0.0, 0.0, self.floor() + wall))))
            }
            _ => Ok(self.swept(wall, open)?.filter(|c| !c.is_empty())),
        }
    }
}

#[cfg(test)]
#[path = "path_body_tests.rs"]
mod tests;
