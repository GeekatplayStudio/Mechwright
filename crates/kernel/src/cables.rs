//! Cables: a free way from one connector to another, round what stands
//! between them, in bends the cable can take.
//!
//! The way is found on a grid that knows how far the nearest surface is,
//! and then pulled smooth like a cable that is a little stiff. Parts it may
//! go through get a hole.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};

use crate::mesh::{Solid, TriMesh};
use crate::plugs::{self, Need, Turn};
use crate::scene::{Document, Id};
use crate::shape::Shape;
use crate::{KernelError, Result};

/// What the id of a stand-in begins with when it is a cable.
const MARK: &str = "cable:";
/// The most places the grid has, and the smallest distance between them.
const PLACES: f64 = 1.5e6;
const FINEST: f64 = 0.4;
/// So many times harder to go through a wall than through air.
const WALL: f32 = 12.0;
/// And so many times harder where it may turn out to be too narrow.
const NARROW: f32 = 1.5;
/// A hole is this much wider on each side than the room a cable asks for.
const HOLE: f64 = 0.5;

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

/// One end: in a connector of a board, or at a place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct End {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connector: Option<String>,
    /// For a right-angled plug: where the cable leaves it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turned: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point: Option<[f64; 3]>,
    /// The direction in which the cable leaves that place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub way: Option<[f64; 3]>,
}

/// A cable that was laid, as the id of its stand-in says it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cable {
    pub diameter: f64,
    /// The tightest bend that was asked for, mm to the middle of the cable.
    pub bend: f64,
    /// Room to everything else, mm.
    pub gap: f64,
    pub from: End,
    pub to: End,
    /// From connector to connector, plugs included, mm.
    pub length: f64,
    /// The tightest bend there is.
    pub tightest: f64,
    /// Its middle, close together.
    pub points: Vec<[f64; 3]>,
}

impl Cable {
    pub fn id(&self) -> String {
        format!("{MARK}{}", serde_json::to_string(self).unwrap_or_default())
    }

    pub fn from_id(id: &str) -> Option<Cable> {
        serde_json::from_str(id.strip_prefix(MARK)?).ok()
    }

    pub fn of(shape: &Shape) -> Option<Cable> {
        let Shape::Device(key) = shape else { return None };
        Cable::from_id(key)
    }

    /// What to ask for: full centimetres, never less than it needs.
    pub fn to_buy(&self) -> f64 {
        ((self.length - 0.5) / 10.0).ceil().max(1.0) * 10.0
    }

    /// The same without its way, to count alike ones.
    pub fn kind(&self) -> Cable {
        Cable { length: self.to_buy(), from: End::default(), to: End::default(), points: Vec::new(), tightest: 0.0, gap: 0.0, bend: 0.0, ..self.clone() }
    }

    pub fn is_tight(&self) -> bool {
        self.tightest < self.bend * 0.9
    }

    pub fn solid(&self) -> Result<Solid> {
        // These numbers may come from a file, and anything can stand there.
        let fine = self.points.iter().flatten().all(|v| v.is_finite() && v.abs() < 1e5);
        if !fine || !(0.3..=50.0).contains(&self.diameter) || !(2..=50_000).contains(&self.points.len()) {
            return bad("this cable has no way or no thickness");
        }
        tube(&self.points.iter().map(|p| DVec3::from_array(*p)).collect::<Vec<_>>(), self.diameter / 2.0)
    }
}

/// A round bar along points that lie close together.
fn tube(points: &[DVec3], radius: f64) -> Result<Solid> {
    let mut line: Vec<DVec3> = Vec::with_capacity(points.len());
    for p in points {
        if line.last().is_none_or(|l| l.distance(*p) > 1e-4) {
            line.push(*p);
        }
    }
    if line.len() < 2 {
        return bad("this cable has no way or no thickness");
    }
    let sides = ((radius * 8.0) as usize).clamp(10, 32);
    let n = line.len();
    let mut mesh = TriMesh::default();
    let along = |i: usize| (line[(i + 1).min(n - 1)] - line[i.saturating_sub(1)]).normalize_or(DVec3::X);
    let mut side = along(0).any_orthonormal_vector();
    for i in 0..n {
        let way = along(i);
        // Carried along without turning round the cable.
        side = (side - way * side.dot(way)).normalize_or(way.any_orthonormal_vector());
        let up = way.cross(side);
        for k in 0..sides {
            let (sin, cos) = (std::f64::consts::TAU * k as f64 / sides as f64).sin_cos();
            mesh.positions.push((line[i] + (side * cos + up * sin) * radius).to_array());
        }
    }
    let id = |i: usize, k: usize| (i * sides + k % sides) as u32;
    for i in 0..n - 1 {
        for k in 0..sides {
            let (a, b, c, d) = (id(i, k), id(i, k + 1), id(i + 1, k + 1), id(i + 1, k));
            mesh.tris.extend([[a, b, c], [a, c, d]]);
        }
    }
    for k in 1..sides - 1 {
        mesh.tris.push([id(0, 0), id(0, k + 1), id(0, k)]);
        mesh.tris.push([id(n - 1, 0), id(n - 1, k), id(n - 1, k + 1)]);
    }
    Solid::from_mesh(&mesh)
}

// ---------------------------------------------------------------------------
// Where a cable begins
// ---------------------------------------------------------------------------

/// Where a cable begins: behind its plug.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    pub at: DVec3,
    pub way: Option<DVec3>,
    /// From there to the connector, mm.
    pub plug: f64,
}

/// The connectors a cable can begin at, by name. Cards and antennas have none.
pub fn connectors(shape: &Shape) -> Vec<String> {
    let Shape::Device(key) = shape else { return Vec::new() };
    let Some(dev) = crate::devices::find(key) else { return Vec::new() };
    plugs::rooms(dev, Turn::Straight).into_iter().filter(|r| matches!(r.need, Need::Plug | Need::Leads)).map(|r| r.component).collect()
}

pub fn start(doc: &Document, end: &End) -> Result<Start> {
    let Some(board) = end.board else {
        let Some(at) = end.point.map(DVec3::from_array).filter(|p| p.is_finite()) else {
            return bad("an end of a cable is `board` with `connector`, or `point` with `way`");
        };
        let way = match end.way {
            None => None,
            Some(w) => match DVec3::from_array(w).try_normalize() {
                Some(w) => Some(w),
                None => return bad("the `way` of a cable has no direction"),
            },
        };
        return Ok(Start { at, way, plug: 0.0 });
    };
    let Some(part) = doc.part(board) else { return bad(format!("there is no part with id {board} for the cable to begin at")) };
    let Shape::Device(key) = &part.shape else { return bad("a cable begins at a board from the library, or at a `point`") };
    let Some(dev) = crate::devices::find(key) else { return bad("a cable begins at a board from the library, or at a `point`") };
    let turn = match &end.turned {
        None => Turn::Straight,
        Some(t) => match Turn::from_id(t) {
            Some(t) => t,
            None => return bad("`turned` is straight, up, down, left or right"),
        },
    };
    let all = plugs::rooms(dev, turn);
    let named = |name: &String| all.iter().find(|r| matches!(r.need, Need::Plug | Need::Leads) && r.component.eq_ignore_ascii_case(name));
    let Some(room) = end.connector.as_ref().and_then(named) else {
        let names = connectors(&part.shape);
        if names.is_empty() {
            return bad(format!("{} has no connector for a cable", dev.name));
        }
        return bad(format!("`connector` is one of these of {}: {}", dev.name, names.join(", ")));
    };
    let (at, way, plug) = room.leaves(turn);
    let pose = doc.pose(part);
    Ok(Start { at: pose.transform_point3(at), way: Some(pose.transform_vector3(way).normalize_or(DVec3::Z)), plug })
}

// ---------------------------------------------------------------------------
// The grid
// ---------------------------------------------------------------------------

fn to_triangle(p: DVec3, [a, b, c]: [DVec3; 3]) -> f64 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let n = ab.cross(ac);
    let on = |a: DVec3, b: DVec3| {
        let e = b - a;
        p.distance(a + e * ((p - a).dot(e) / e.length_squared().max(1e-18)).clamp(0.0, 1.0))
    };
    let inside = |a: DVec3, b: DVec3| (b - a).cross(p - a).dot(n) >= 0.0;
    let long = n.length();
    if long > 1e-12 && inside(a, b) && inside(b, c) && inside(c, a) { (ap.dot(n) / long).abs() } else { on(a, b).min(on(b, c)).min(on(c, a)) }
}

/// How far the nearest surface is from every place of a box, and what is
/// inside of something.
struct Grid {
    lo: DVec3,
    cell: f64,
    n: [usize; 3],
    /// Up to `far`; further away it says `far`.
    gap: Vec<f32>,
    far: f64,
    inside: Vec<bool>,
}

impl Grid {
    fn new(lo: DVec3, hi: DVec3, cell: f64, far: f64) -> Grid {
        // A little off the round numbers most parts are made of.
        let lo = lo - DVec3::new(0.0137, 0.0219, 0.0173) * cell;
        let n = ((hi - lo) / cell).to_array().map(|v| v.ceil().max(1.0) as usize + 1);
        let all = n[0] * n[1] * n[2];
        Grid { lo, cell, n, gap: vec![far as f32; all], far, inside: vec![false; all] }
    }

    fn id(&self, c: [usize; 3]) -> usize {
        (c[2] * self.n[1] + c[1]) * self.n[0] + c[0]
    }

    fn cell_of(&self, i: usize) -> [usize; 3] {
        [i % self.n[0], i / self.n[0] % self.n[1], i / self.n[0] / self.n[1]]
    }

    fn at(&self, c: [usize; 3]) -> DVec3 {
        self.lo + DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64) * self.cell
    }

    fn range(&self, lo: f64, hi: f64, axis: usize) -> std::ops::Range<usize> {
        let f = |v: f64| (v - self.lo[axis]) / self.cell;
        let from = f(lo).ceil().max(0.0) as usize;
        let to = (f(hi).floor() + 1.0).clamp(0.0, self.n[axis] as f64) as usize;
        from..to.max(from)
    }

    fn add(&mut self, solid: &Solid) {
        let mesh = solid.mesh();
        let mut rows: Vec<(usize, f64)> = Vec::new();
        for t in &mesh.tris {
            let p = t.map(|i| mesh.p(i));
            let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            let (a, b) = (lo - self.far, hi + self.far);
            let (xs, ys, zs) = (self.range(a.x, b.x, 0), self.range(a.y, b.y, 1), self.range(a.z, b.z, 2));
            for z in zs {
                for y in ys.clone() {
                    for x in xs.clone() {
                        let at = self.at([x, y, z]);
                        if n.dot(at - p[0]).abs() < self.far {
                            let i = self.id([x, y, z]);
                            self.gap[i] = self.gap[i].min(to_triangle(at, p) as f32);
                        }
                    }
                }
            }
            // Where a line along X goes through it.
            if n.x == 0.0 {
                continue;
            }
            for z in self.range(lo.z, hi.z, 2) {
                for y in self.range(lo.y, hi.y, 1) {
                    let at = self.at([0, y, z]);
                    let cross = |a: DVec3, b: DVec3| (b.y - a.y) * (at.z - a.z) - (b.z - a.z) * (at.y - a.y);
                    let s = [cross(p[0], p[1]), cross(p[1], p[2]), cross(p[2], p[0])];
                    if s.iter().all(|v| *v > 0.0) || s.iter().all(|v| *v < 0.0) {
                        rows.push((z * self.n[1] + y, p[0].x - (n.y * (at.y - p[0].y) + n.z * (at.z - p[0].z)) / n.x));
                    }
                }
            }
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for pair in rows.chunk_by(|a, b| a.0 == b.0).flat_map(|r| r.chunks_exact(2)) {
            for x in self.range(pair[0].1, pair[1].1, 0) {
                self.inside[pair[0].0 * self.n[0] + x] = true;
            }
        }
    }

    /// The distance at any place, and the direction in which it grows.
    fn look(&self, p: DVec3) -> (f64, DVec3) {
        let f = (p - self.lo) / self.cell;
        let value = |f: DVec3| {
            let c: [usize; 3] = std::array::from_fn(|i| (f[i].floor().max(0.0) as usize).min(self.n[i].saturating_sub(2)));
            let t = (f - DVec3::new(c[0] as f64, c[1] as f64, c[2] as f64)).clamp(DVec3::ZERO, DVec3::ONE);
            let mut v = 0.0;
            for k in 0..8usize {
                let o = [k & 1, k >> 1 & 1, k >> 2];
                let w: f64 = (0..3).map(|i| if o[i] == 1 { t[i] } else { 1.0 - t[i] }).product();
                let at = std::array::from_fn(|i| (c[i] + o[i]).min(self.n[i] - 1));
                v += w * f64::from(self.gap[self.id(at)]);
            }
            v
        };
        let way = DVec3::new(value(f + DVec3::X * 0.5) - value(f - DVec3::X * 0.5), value(f + DVec3::Y * 0.5) - value(f - DVec3::Y * 0.5), value(f + DVec3::Z * 0.5) - value(f - DVec3::Z * 0.5));
        (value(f), way.normalize_or_zero())
    }
}

#[derive(PartialEq)]
struct Next(f32, usize);

impl Eq for Next {}

impl PartialOrd for Next {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Next {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

/// The shortest way over the places that are `least` away from everything.
/// Nearer than `need` it is harder, and hardest where `dear` holds: there is
/// a wall that may be gone through.
fn search(grid: &Grid, least: f64, need: f64, dear: &[bool], from: DVec3, to: DVec3) -> Option<Vec<DVec3>> {
    let free = |i: usize| !grid.inside[i] && f64::from(grid.gap[i]) >= least;
    // The free place nearest to one that may not be free itself.
    let near = |p: DVec3| {
        let reach = (need * 2.0).max(grid.cell * 3.0);
        let mut best: Option<(f64, usize)> = None;
        for z in grid.range(p.z - reach, p.z + reach, 2) {
            for y in grid.range(p.y - reach, p.y + reach, 1) {
                for x in grid.range(p.x - reach, p.x + reach, 0) {
                    let i = grid.id([x, y, z]);
                    let d = grid.at([x, y, z]).distance(p);
                    if d <= reach && free(i) && best.is_none_or(|b| d < b.0) {
                        best = Some((d, i));
                    }
                }
            }
        }
        best.map(|b| b.1)
    };
    let (a, b) = (near(from)?, near(to)?);
    let goal = grid.at(grid.cell_of(b));
    let left = |i: usize| (grid.at(grid.cell_of(i)).distance(goal) / grid.cell) as f32;
    let mut cost = vec![f32::MAX; grid.gap.len()];
    let mut came = vec![u32::MAX; grid.gap.len()];
    let mut open = BinaryHeap::from([Next(left(a), a)]);
    cost[a] = 0.0;
    while let Some(Next(f, i)) = open.pop() {
        if i == b {
            let mut out = vec![goal];
            let mut at = i;
            while came[at] != u32::MAX {
                at = came[at] as usize;
                out.push(grid.at(grid.cell_of(at)));
            }
            out.reverse();
            return Some(out);
        }
        if f > cost[i] + left(i) + 1e-3 {
            continue;
        }
        let c = grid.cell_of(i);
        for k in (0..27usize).filter(|k| *k != 13) {
            let step = [k % 3, k / 3 % 3, k / 9];
            if (0..3).any(|a| c[a] + step[a] == 0 || c[a] + step[a] > grid.n[a]) {
                continue;
            }
            let j = grid.id(std::array::from_fn(|a| c[a] + step[a] - 1));
            if !free(j) {
                continue;
            }
            let long = (step.iter().filter(|s| **s != 1).count() as f32).sqrt();
            let now = cost[i] + long * if dear[j] { WALL } else if f64::from(grid.gap[j]) < need { NARROW } else { 1.0 };
            if now < cost[j] {
                cost[j] = now;
                came[j] = i as u32;
                open.push(Next(now + left(j), j));
            }
        }
    }
    None
}

fn evenly(line: &[DVec3], step: f64) -> Vec<DVec3> {
    let long: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let n = (long / step).ceil().max(2.0) as usize;
    let (mut out, mut i, mut before) = (vec![line[0]], 0, 0.0);
    for k in 1..n {
        let want = long * k as f64 / n as f64;
        while i + 2 < line.len() && before + line[i].distance(line[i + 1]) < want {
            before += line[i].distance(line[i + 1]);
            i += 1;
        }
        let piece = line[i].distance(line[i + 1]);
        out.push(line[i].lerp(line[i + 1], ((want - before) / piece.max(1e-9)).clamp(0.0, 1.0)));
    }
    out.push(line[line.len() - 1]);
    out
}

/// Something a place of a cable lies against: the way out, and how far along
/// it the place has to be.
type Against = (DVec3, f64);

/// How a line is drawn towards its shape.
struct Pull {
    /// How strongly it keeps from bending against how strongly it is pulled.
    stiff: f64,
    /// How far this step goes.
    dt: f64,
    /// How far apart the places are, and want to be: with 0 it pulls itself
    /// as short as it can.
    apart: f64,
    rest: f64,
    /// How hard it is pushed out of what it lies against.
    hard: f64,
}

/// One step of a line towards the shape of a stiff, lightly pulled cable.
/// Both ends stay, and leave in their direction when they have one.
fn relax(line: &[DVec3], pull: &Pull, ends: [Option<DVec3>; 2], against: &[[Option<Against>; 2]]) -> Vec<DVec3> {
    let n = line.len();
    let (stiff, dt) = (pull.stiff, pull.dt);
    // The places between the ends, each row with two neighbours after it.
    let m = n - 2;
    let all = |v: f64| DMat3::from_diagonal(DVec3::splat(v));
    let (mut d, mut e, mut f) = (vec![all(1.0 + dt * (2.0 + 6.0 * stiff)); m], vec![all(-dt * (1.0 + 4.0 * stiff)); m], vec![all(dt * stiff); m]);
    let mut r: Vec<DVec3> = line[1..n - 1].to_vec();
    let (first, last) = (line[0], line[n - 1]);
    if pull.rest > 0.0 {
        let along = |i: usize| (line[i + 1] - line[i]).normalize_or_zero();
        r.iter_mut().enumerate().for_each(|(i, r)| *r += (along(i) - along(i + 1)) * (dt * pull.rest));
    }
    for (i, (out, far)) in against.iter().enumerate().take(n - 1).skip(1).flat_map(|(i, a)| a.iter().flatten().map(move |a| (i - 1, *a))) {
        d[i] += DMat3::from_cols(out * out.x, out * out.y, out * out.z) * (dt * pull.hard);
        r[i] += out * (far * dt * pull.hard);
    }
    for (row, next, fixed, way) in [(0, 1, first, ends[0]), (m - 1, m.wrapping_sub(2), last, ends[1])] {
        r[row] += fixed * (dt * (1.0 + 4.0 * stiff));
        match way {
            // The place before the first lies straight behind it.
            Some(w) => r[row] -= (fixed - w * pull.apart) * (dt * stiff),
            None => {
                r[row] -= fixed * (2.0 * dt * stiff);
                d[row] -= all(dt * stiff);
            }
        }
        if m > 1 {
            r[next] -= fixed * (dt * stiff);
        }
    }
    // Solved from the top down and back up again.
    for i in 0..m {
        let back = d[i].inverse();
        let (ei, fi) = (e[i], f[i]);
        if i + 1 < m {
            let a = ei.transpose() * back;
            let ri = r[i];
            d[i + 1] -= a * ei;
            r[i + 1] -= a * ri;
            if i + 2 < m {
                let b = fi.transpose() * back;
                e[i + 1] -= a * fi;
                d[i + 2] -= b * fi;
                r[i + 2] -= b * ri;
            }
        }
        (e[i], f[i], r[i]) = (back * ei, back * fi, back * r[i]);
    }
    for i in (0..m).rev() {
        if i + 1 < m {
            r[i] = r[i] - e[i] * r[i + 1];
        }
        if i + 2 < m {
            r[i] = r[i] - f[i] * r[i + 2];
        }
    }
    let mut out = vec![first];
    out.append(&mut r);
    out.push(last);
    out
}

/// How a way is pulled smooth.
#[derive(Clone, Copy)]
struct Try {
    /// How much stiffer than it takes for the widest bend.
    stiff: f64,
    /// How much longer than it is now, and not as short as it can be.
    longer: Option<f64>,
    /// What it lies against is part of each step, and not put right after it.
    leans: bool,
}

/// Pull a way smooth, as a stiff cable would lie. It stays `need` away from
/// everything and over the `floor`. Where that leaves a bend tighter than
/// `bend` it is tried stiffer, and then longer, and the widest is taken.
fn smooth(grid: &Grid, need: f64, bend: f64, way: Vec<DVec3>, ends: [Option<DVec3>; 2], lead: f64, floor: f64) -> Vec<DVec3> {
    const STEPS: i32 = 300;
    let step = (bend / 8.0).clamp(0.25, 2.0);
    // The grid is a little wrong beside an edge.
    let need = need + grid.cell * 0.15;
    let long = |line: &[DVec3]| line.windows(2).map(|w| w[0].distance(w[1])).sum::<f64>();
    let (first, last) = (way[0], way[way.len() - 1]);
    let near = |p: DVec3| p.distance(first) < lead || p.distance(last) < lead;
    let settle = |mut line: Vec<DVec3>, how: Try| {
        let whole = how.longer.map(|l| long(&line) * l);
        for k in 0..STEPS {
            // Before they slide apart to both sides of an edge.
            if k % 2 == 0 && k < STEPS * 9 / 10 {
                line = evenly(&line, step);
            }
            let apart = line[0].distance(line[1]);
            // Large steps first, and then small ones to settle.
            let (large, small): (f64, f64) = if how.leans { (3.0, 0.05) } else { (200.0, 0.005) };
            let dt = large * (small / large).powf(f64::from(k) / f64::from(STEPS - 1));
            let rest = whole.map_or(0.0, |w| w / (line.len() - 1) as f64);
            let pull = Pull { stiff: (bend * how.stiff / apart).powi(2), dt, apart, rest, hard: 30.0 * (1.0 + how.stiff * how.stiff) };
            let most = grid.cell * 0.5;
            line = if how.leans { lean(grid, &line, &pull, ends, need, floor, near) } else {
                let mut next = relax(&line, &pull, ends, &[]);
                for (to, was) in next.iter_mut().zip(&line) {
                    *to = *was + (*to - *was).clamp_length_max(most);
                    if near(*to) {
                        continue;
                    }
                    for _ in 0..4 {
                        let (gap, off) = grid.look(*to);
                        if gap >= need {
                            break;
                        }
                        *to += off * (need - gap).min(most);
                    }
                    to.z = to.z.max(floor);
                }
                next
            };
        }
        line
    };
    // One that is too near something is worse than any bend.
    let worth = |line: &[DVec3]| {
        let gap = line.iter().filter(|p| !near(**p)).map(|p| grid.look(*p).0).fold(need, f64::min);
        if gap < need - grid.cell * 0.15 { gap - need } else { tightest(line, bend) }
    };
    let pulled = settle(way, Try { stiff: 1.0, longer: None, leans: false });
    let mut best = (worth(&pulled), pulled.clone());
    let stiffer = [1.6, 2.6, 4.2, 7.0].map(|stiff| (stiff, None));
    let longer = [1.02, 1.03, 1.04, 1.05, 1.06, 1.08, 1.1, 1.1, 1.1].map(|l| (0.3, Some(l)));
    let plans: [(bool, &[(f64, Option<f64>)]); 4] = [(false, &stiffer), (true, &[(1.0, None), (1.6, None), (2.6, None)]), (false, &longer), (true, &longer)];
    for (leans, plan) in plans {
        let mut line = pulled.clone();
        for &(stiff, longer) in plan {
            if best.0 >= bend {
                return best.1;
            }
            line = settle(line, Try { stiff, longer, leans });
            let worth = worth(&line);
            if worth > best.0 {
                best = (worth, line.clone());
            }
        }
    }
    best.1
}

/// One step of a line that lies against things: it is pressed only against
/// what it would else go into.
fn lean(grid: &Grid, line: &[DVec3], pull: &Pull, ends: [Option<DVec3>; 2], need: f64, floor: f64, near: impl Fn(DVec3) -> bool) -> Vec<DVec3> {
    let beside: Vec<[Option<Against>; 2]> = line.iter().map(|p| {
        if near(*p) {
            return [None; 2];
        }
        let (gap, out) = grid.look(*p);
        [(gap < need + grid.cell).then(|| (out, out.dot(*p) + need - gap)), (p.z < floor + grid.cell).then_some((DVec3::Z, floor))]
    }).collect();
    let pressed = |at: &[DVec3]| -> Vec<[Option<Against>; 2]> { beside.iter().zip(at).map(|(a, p)| a.map(|a| a.filter(|(out, far)| out.dot(*p) < *far))).collect() };
    let mut holds = pressed(line);
    let mut next = relax(line, pull, ends, &holds);
    for _ in 0..8 {
        let now = pressed(&next);
        if now == holds {
            break;
        }
        holds = now;
        next = relax(line, pull, ends, &holds);
    }
    // All of it goes the same part of the way, or it would get kinks.
    let far = next.iter().zip(line).map(|(a, b)| a.distance(*b)).fold(0.0, f64::max);
    let part = (grid.cell * 0.5 / far.max(1e-9)).min(1.0);
    next.iter().zip(line).map(|(to, was)| was.lerp(*to, part)).collect()
}

/// The tightest bend of a line, mm.
fn tightest(line: &[DVec3], bend: f64) -> f64 {
    let step = line[0].distance(line[1]).max(1e-6);
    let k = ((bend / 3.0 / step).round() as usize).clamp(1, (line.len() - 1) / 2);
    (k..line.len() - k).map(|i| {
        let (a, b, c) = (line[i - k], line[i], line[i + k]);
        let area = (b - a).cross(c - a).length();
        if area < 1e-9 { f64::MAX } else { a.distance(b) * b.distance(c) * c.distance(a) / (2.0 * area) }
    }).fold(f64::MAX, f64::min).min(9999.0)
}

/// Something a cable goes round, in world axes.
pub struct Other<'a> {
    pub id: Id,
    pub solid: &'a Solid,
    /// It may get a hole.
    pub through: bool,
}

#[derive(Clone, Debug)]
pub struct Wanted {
    pub diameter: f64,
    pub bend: f64,
    pub gap: f64,
}

pub struct Laid {
    pub points: Vec<DVec3>,
    /// From connector to connector, mm.
    pub length: f64,
    pub tightest: f64,
    /// The parts it goes through.
    pub through: Vec<Id>,
}

/// Why there is no way.
pub enum Blocked {
    /// No room behind the plug of the first or the second end.
    End(usize),
    /// Nothing free leads there.
    NoWay,
}

/// Find the way of a cable.
pub fn lay(from: Start, to: Start, want: &Wanted, others: &[Other]) -> Result<std::result::Result<Laid, Blocked>> {
    if !(0.3..=50.0).contains(&want.diameter) {
        return bad("a cable is 0.3 to 50 mm thick");
    }
    if !(want.diameter / 2.0..=500.0).contains(&want.bend) {
        return bad("the tightest bend is at least half the thickness of the cable and at most 500 mm");
    }
    if !(0.0..=50.0).contains(&want.gap) {
        return bad("the room beside a cable is 0 to 50 mm");
    }
    if from.at.distance(to.at) < want.diameter {
        return bad("both ends of the cable are in the same place");
    }
    let need = want.diameter / 2.0 + want.gap;
    let (mut lo, mut hi) = (from.at.min(to.at), from.at.max(to.at));
    let mut floor = f64::MAX;
    for o in others {
        let (a, b) = o.solid.bounds();
        (lo, hi, floor) = (lo.min(a), hi.max(b), floor.min(a.z));
    }
    let around = (need + want.bend).max(10.0) * 1.5;
    (lo, hi) = (lo - around, hi + around);
    // Nothing lies under what everything stands on.
    lo.z = lo.z.max(floor.min(from.at.z - need).min(to.at.z - need) + want.diameter / 2.0);
    let size = hi - lo;
    let cell = (size.x * size.y * size.z / PLACES).cbrt().max(FINEST).max(need * 0.5);
    // A wall is never thinner than what the grid sees of it.
    let clear = need.max(cell * 0.9);
    let mut grid = Grid::new(lo, hi, cell, clear + cell * 2.0);
    for o in others.iter().filter(|o| !o.through) {
        grid.add(o.solid);
    }
    let mut dear = vec![false; grid.gap.len()];
    if others.iter().any(|o| o.through) {
        let mut walls = Grid::new(lo, hi, cell, clear);
        others.iter().filter(|o| o.through).for_each(|o| walls.add(o.solid));
        dear.iter_mut().enumerate().for_each(|(i, d)| *d = walls.inside[i] || f64::from(walls.gap[i]) < clear);
    }
    // Straight out of the plug first.
    let lead = clear + cell * 1.5;
    let out = |s: &Start| s.at + s.way.map_or(DVec3::ZERO, |w| w * lead);
    // The middle of a narrow hole lies between the places of the grid: first
    // what may be wide enough, and when it is not, only what surely is. At
    // the last the cable may bend more than it should, and that is said.
    let line = [((clear - cell * 0.8).max(cell * 0.9), want.bend), (clear, want.bend), (clear, want.diameter.min(want.bend))].into_iter().find_map(|(least, bend)| {
        let found = search(&grid, least, clear, &dear, out(&from), out(&to))?;
        let mut way = vec![from.at];
        way.extend(from.way.map(|_| out(&from)));
        way.extend(found);
        way.extend(to.way.map(|_| out(&to)));
        way.push(to.at);
        way.dedup_by(|a, b| a.distance(*b) < 1e-6);
        let line = smooth(&grid, need, bend, way, [from.way, to.way], lead, lo.z);
        let free: Vec<DVec3> = line.iter().copied().filter(|p| p.distance(from.at) > lead && p.distance(to.at) > lead).collect();
        let fits = free.len() < 2 || tube(&free, want.diameter / 2.0).is_ok_and(|t| others.iter().filter(|o| !o.through).all(|o| t.min_gap(o.solid, want.gap + 1.0) >= want.gap - 0.15));
        fits.then_some(line)
    });
    let Some(line) = line else {
        let shut = |p: DVec3| {
            let (gap, _) = grid.look(p);
            gap < need * 0.5
        };
        return Ok(Err(if shut(out(&from)) { Blocked::End(0) } else if shut(out(&to)) { Blocked::End(1) } else { Blocked::NoWay }));
    };
    let long: f64 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let through = others.iter().filter(|o| o.through && tube(&line, want.diameter / 2.0).is_ok_and(|t| t.intersection_opt(o.solid).is_some_and(|s| s.volume() > 1e-3))).map(|o| o.id).collect();
    Ok(Ok(Laid { tightest: tightest(&line, want.bend), points: line, length: long + from.plug + to.plug, through }))
}

/// What is taken out of a wall for a cable, in world axes.
pub fn hole(points: &[DVec3], want: &Wanted) -> Result<Solid> {
    tube(points, want.diameter / 2.0 + want.gap + HOLE)
}
