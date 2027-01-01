//! Finding the round surfaces of a solid made of triangles again, for STEP.
//!
//! A drilled hole is a ring of narrow flat faces. Here such rings and parts
//! of rings are recognised as the cylinder, cone, ball or ring (torus) they
//! stand for, and the short chords along their ends as one arc. What does not
//! fit within a few tenths of a micron stays flat, so nothing is made up.
//!
//! Where a cut ends in the middle of a facet its corner lies a little inside
//! the true surface. Such corners are moved to where the surfaces meet.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::f64::consts::{PI, TAU};

use glam::{DMat3, DVec2, DVec3};

use crate::mesh::TriMesh;
use crate::step::{Flats, ROUND_FROM};

/// Corners this close to a round surface lie on it, mm.
const ON: f64 = 3e-4;
/// The least and the most two facets of one surface turn, degrees. Small
/// holes have few sides; with fewer than this the corners may be meant.
const LEAST: f64 = 0.3;
const MOST: f64 = 360.0 / ROUND_FROM as f64 + 0.3;
/// Fewer facets than this may as well be meant as they are.
const FEW: usize = 4;

/// A surface about an axis. Without `tube` a cylinder or a cone: its radius
/// is `radius` at `at` and grows by `slope`, never negative, along `up`. With
/// it a ring: a circle of that radius led round the axis at `radius` from it;
/// a ball when `radius` is 0.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Round {
    pub at: DVec3,
    pub up: DVec3,
    pub radius: f64,
    pub slope: f64,
    pub tube: f64,
}

impl Round {
    fn is_cylinder(&self) -> bool {
        self.slope == 0.0 && self.tube == 0.0
    }
    pub(crate) fn is_ball(&self) -> bool {
        self.tube > 0.0 && self.radius == 0.0
    }
    fn height(&self, p: DVec3) -> f64 {
        (p - self.at).dot(self.up)
    }
    fn middle(&self, height: f64) -> DVec3 {
        self.at + self.up * height
    }
    /// How far from the axis, and how high.
    fn profile(&self, p: DVec3) -> DVec2 {
        let h = self.height(p);
        DVec2::new((p - self.middle(h)).length(), h)
    }
    fn off(&self, p: DVec3) -> f64 {
        let q = self.profile(p);
        if self.tube > 0.0 { q.distance(DVec2::new(self.radius, 0.0)) - self.tube } else { q.x - self.radius - self.slope * q.y }
    }
    /// Whether a point can be on a facet of this surface.
    fn under(&self, p: DVec3) -> bool {
        let flat = 1.0 - (MOST.to_radians() / 2.0).cos();
        let sag = if self.tube > 0.0 { (self.radius + 2.0 * self.tube) * flat } else { self.radius * flat };
        // Inside a ring the surface curves the other way.
        let over = if self.radius > 0.0 && self.tube > 0.0 { sag } else { 0.0 };
        (-sag - ON..over + 2.0 * ON).contains(&self.off(p))
    }
    /// Away from the axis, or the middle of the tube, square to the surface.
    fn normal(&self, p: DVec3) -> DVec3 {
        let out = (p - self.middle(self.height(p))).normalize_or(self.up.any_orthonormal_vector());
        if self.tube > 0.0 { (p - self.at - out * self.radius).normalize_or(out) } else { (out - self.up * self.slope).normalize() }
    }
    fn angle(&self, p: DVec3) -> f64 {
        let side = self.up.any_orthonormal_vector();
        let d = p - self.at;
        d.dot(self.up.cross(side)).atan2(d.dot(side))
    }
    /// Where round the tube a point is.
    fn tube_angle(&self, p: DVec3) -> f64 {
        let q = self.profile(p);
        q.y.atan2(q.x - self.radius)
    }
    /// Whether an edge runs straight along the surface, not round it.
    fn along(&self, a: DVec3, b: DVec3) -> bool {
        self.tube == 0.0 && turn(self.angle(a), self.angle(b)).abs() * (self.profile(a).x + self.profile(b).x) / 2.0 < 2.0 * ON
    }
    /// The circle round the axis through both points.
    fn level(&self, a: DVec3, b: DVec3) -> Curve {
        let (p, q) = (self.profile(a), self.profile(b));
        let (far, h) = ((p.x + q.x) / 2.0, (p.y + q.y) / 2.0);
        let exact = if self.tube == 0.0 {
            self.radius + self.slope * h
        } else if h.abs() > self.tube * 0.99 {
            far
        } else {
            let out = (self.tube * self.tube - h * h).sqrt();
            if far < self.radius { self.radius - out } else { self.radius + out }
        };
        about(self.middle(h), self.up, exact, a, b)
    }
    /// The circle both surfaces have in common at this edge: about the axis
    /// they share, or that of one through the middle of a ball.
    fn shared(&self, other: &Round, a: DVec3, b: DVec3) -> Option<Curve> {
        let both = [*self, *other].map(|round| Surface::Round { round, out: true });
        let [a, b] = [a, b].map(|p| meeting(&both, p).unwrap_or(p));
        let even = |s: &Round| (s.height(a) - s.height(b)).abs() < 2.0 * ON;
        let centred = |s: &Round, p: DVec3| s.profile(p).x < 2.0 * ON;
        match (self.is_ball(), other.is_ball()) {
            (true, true) => {
                let line = Round { up: (other.at - self.at).try_normalize()?, ..*self };
                even(&line).then(|| line.level(a, b))
            }
            (true, false) => (centred(other, self.at) && even(other)).then(|| other.level(a, b)),
            (false, true) => (centred(self, other.at) && even(self)).then(|| self.level(a, b)),
            (false, false) => {
                let one = self.up.cross(other.up).length() < 2e-3 && (self.middle(self.height(a)) - other.middle(other.height(a))).length() < 2.0 * ON;
                (one && even(self) && even(other) && !other.along(a, b)).then(|| self.level(a, b))
            }
        }
    }
    /// A flat cut through a cylinder.
    fn cut(&self, at: DVec3, n: DVec3, a: DVec3, b: DVec3) -> Curve {
        let cos = n.dot(self.up);
        let middle = self.at + self.up * ((at - self.at).dot(n) / cos);
        let up = n * (a - middle).cross(b - middle).dot(n).signum();
        Curve::Arc { middle, up, side: (self.up - n * cos).normalize(), long: self.radius / cos.abs(), short: self.radius }
    }
    /// Two cylinders of one size whose axes cross meet in a plane, as the
    /// mitre of a picture frame does.
    fn mitre(&self, other: &Round, a: DVec3, b: DVec3) -> Option<Curve> {
        let across = self.up.cross(other.up);
        if !self.is_cylinder() || !other.is_cylinder() || (self.radius - other.radius).abs() > ON || across.length() < 0.05 {
            return None;
        }
        let between = other.at - self.at;
        if between.dot(across.normalize()).abs() > 2.0 * ON {
            return None;
        }
        let at = self.middle(between.cross(other.up).dot(across) / across.length_squared());
        let sag = self.radius * (1.0 - (MOST.to_radians() / 2.0).cos());
        [self.up - other.up, self.up + other.up].into_iter().map(|n| n.normalize()).map(|n| (((a - at).dot(n)).abs().max((b - at).dot(n).abs()), n)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|n| n.0 < 2.0 * ON + sag / 4.0).map(|(_, n)| self.cut(at, n, a, b))
    }
}

/// The circle about an axis from `a` to `b`.
fn about(middle: DVec3, up: DVec3, radius: f64, a: DVec3, b: DVec3) -> Curve {
    let up = up * (a - middle).cross(b - middle).dot(up).signum();
    Curve::Arc { middle, up, side: up.any_orthonormal_vector(), long: radius, short: radius }
}

/// From one angle to another the short way.
fn turn(a: f64, b: f64) -> f64 {
    (b - a + PI).rem_euclid(TAU) - PI
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Surface {
    Plane { at: DVec3, normal: DVec3 },
    /// `out` when the solid is inside of it, as a shaft; not as a hole.
    Round { round: Round, out: bool },
}

impl Surface {
    /// How far a point is from it, and the way there.
    fn miss(&self, p: DVec3) -> (f64, DVec3) {
        match self {
            Surface::Plane { at, normal } => ((p - *at).dot(*normal), *normal),
            Surface::Round { round, .. } => (round.off(p) / (1.0 + round.slope * round.slope).sqrt(), round.normal(p)),
        }
    }
}

/// The point nearest to `p` where all these surfaces meet.
fn meeting(surfaces: &[Surface], p: DVec3) -> Option<DVec3> {
    let worst = |p: DVec3| surfaces.iter().map(|s| s.miss(p).0.abs()).fold(0.0, f64::max);
    let before = worst(p);
    if before < 1e-9 {
        return Some(p);
    }
    let mut q = p;
    for _ in 0..12 {
        let (mut m, mut v) = (DMat3::from_diagonal(DVec3::splat(1e-6)), DVec3::ZERO);
        for s in surfaces {
            let (off, n) = s.miss(q);
            m += DMat3::from_cols(n * n.x, n * n.y, n * n.z);
            v -= n * off;
        }
        q += m.inverse() * v;
        if v.length_squared() < 1e-24 {
            break;
        }
    }
    let good = q.is_finite() && worst(q) < ON / 3.0 && q.distance(p) < 8.0 * before;
    if good { Some(q) } else if before < ON { Some(p) } else { None }
}

#[derive(Clone, Debug)]
pub(crate) enum Curve {
    Line,
    /// Counterclockwise about `up`; `long` lies along `side`. A circle when
    /// both are equal.
    Arc { middle: DVec3, up: DVec3, side: DVec3, long: f64, short: f64 },
    /// Where two surfaces cross otherwise: through these points, in these
    /// directions.
    Free(Vec<(DVec3, DVec3)>),
}

pub(crate) struct Edge {
    pub ends: [u32; 2],
    pub curve: Curve,
}

pub(crate) struct Patch {
    pub surface: Surface,
    /// One of the flat faces it is made of.
    pub face: usize,
    /// Edges by number and whether they are followed as they were made; the
    /// outer loop is first.
    pub loops: Vec<Vec<(usize, bool)>>,
}

/// A circle through points in a plane, by least squares.
fn circle(points: &[DVec2]) -> Option<(DVec2, f64)> {
    let mean = points.iter().sum::<DVec2>() / points.len() as f64;
    let (mut xx, mut xy, mut yy, mut xz, mut yz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in points {
        let d = *p - mean;
        let z = d.length_squared();
        xx += d.x * d.x;
        xy += d.x * d.y;
        yy += d.y * d.y;
        xz += d.x * z;
        yz += d.y * z;
    }
    let det = xx * yy - xy * xy;
    if det <= 1e-12 * (xx + yy).powi(2) {
        return None;
    }
    let c = DVec2::new(xz * yy - yz * xy, yz * xx - xz * xy) / (2.0 * det);
    let radius = (c.length_squared() + (xx + yy) / points.len() as f64).sqrt();
    Some((mean + c, radius))
}

/// A ball through points, by least squares.
fn ball(points: &[DVec3]) -> Option<(DVec3, f64)> {
    let mean = points.iter().sum::<DVec3>() / points.len() as f64;
    let (mut m, mut v, mut all) = (DMat3::ZERO, DVec3::ZERO, 0.0);
    for p in points {
        let d = *p - mean;
        m += DMat3::from_cols(d * d.x, d * d.y, d * d.z);
        v += d * d.length_squared() / 2.0;
        all += d.length_squared();
    }
    if m.determinant() <= 1e-9 * all.powi(3) {
        return None;
    }
    let c = m.inverse() * v;
    Some((mean + c, (c.length_squared() + all / points.len() as f64).sqrt()))
}

struct Net<'a> {
    m: &'a TriMesh,
    flats: std::borrow::Cow<'a, Flats>,
    /// The face on the left of an edge, and where its outline goes on.
    left: HashMap<(u32, u32), (usize, u32)>,
}

/// Facets that may be one round surface.
struct Found {
    round: Round,
    own: Vec<usize>,
}

impl<'a> Net<'a> {
    fn new(m: &'a TriMesh, flats: std::borrow::Cow<'a, Flats>) -> Option<Net<'a>> {
        let mut left = HashMap::new();
        for (f, (_, _, loops)) in flats.faces.iter().enumerate() {
            for r in loops {
                for i in 0..r.len() {
                    if left.insert((r[i], r[(i + 1) % r.len()]), (f, r[(i + 2) % r.len()])).is_some() {
                        return None;
                    }
                }
            }
        }
        left.keys().all(|(a, b)| left.contains_key(&(*b, *a))).then_some(Net { m, flats, left })
    }
    fn p(&self, v: u32) -> DVec3 {
        self.m.p(v)
    }
    fn normal(&self, f: usize) -> DVec3 {
        self.flats.faces[f].1
    }
    /// The outline of a face without holes.
    fn ring(&self, f: usize) -> Option<&[u32]> {
        let loops = &self.flats.faces[f].2;
        (loops.len() == 1).then(|| &loops[0][..])
    }
    fn beyond(&self, a: u32, b: u32) -> usize {
        self.left[&(b, a)].0
    }
    fn bend(&self, f: usize, g: usize) -> f64 {
        self.normal(f).cross(self.normal(g)).length().atan2(self.normal(f).dot(self.normal(g))).to_degrees()
    }
    fn smooth(&self, f: usize, g: usize) -> bool {
        f != g && (LEAST..MOST).contains(&self.bend(f, g))
    }
    /// Also when they hardly turn: the facets of a ball are not all alike.
    fn near(&self, f: usize, g: usize) -> bool {
        f != g && self.bend(f, g) < MOST
    }
    fn edges(&self, f: usize) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.flats.faces[f].2.iter().flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])))
    }

    /// Seen along `way` a facet of a cylinder is a line between two of its
    /// edges, however its ends were cut: that line, the corners at its ends,
    /// and the facets that follow on either side.
    fn seen(&self, f: usize, way: DVec3, side: DVec3) -> Option<([DVec2; 2], Vec<u32>, Vec<usize>)> {
        let across = way.cross(side);
        let flat = |v: u32| DVec2::new(self.p(v).dot(side), self.p(v).dot(across));
        let rulings: Vec<(u32, u32)> = self.edges(f).filter(|(a, b)| flat(*a).distance(flat(*b)) < ON && self.p(*a).distance(self.p(*b)) > 4.0 * ON).collect();
        let first = flat(rulings.first()?.0);
        let end = |from: DVec2| rulings.iter().map(|e| flat(e.0)).max_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)));
        let far = end(first)?;
        let first = end(far)?;
        let length = far.distance(first);
        if length < 4.0 * ON {
            return None;
        }
        let line = (far - first) / length;
        if self.edges(f).any(|(v, _)| {
            let d = flat(v) - first;
            d.perp_dot(line).abs() > ON || !(-ON..length + ON).contains(&d.dot(line))
        }) {
            return None;
        }
        let (mut corners, mut next) = (Vec::new(), Vec::new());
        for (a, b) in rulings.into_iter().filter(|e| flat(e.0).distance(first).min(flat(e.0).distance(far)) < ON) {
            corners.extend([a, b]);
            let g = self.beyond(a, b);
            if self.smooth(f, g) && !next.contains(&g) {
                next.push(g);
            }
        }
        Some(([first, far], corners, next))
    }

    /// The cylinder round a facet, along one of its edges.
    fn cylinder(&self, seed: usize, way: DVec3) -> Option<Found> {
        let side = way.any_orthonormal_vector();
        let (ends, mut corners, next) = self.seen(seed, way, side)?;
        let fits = |points: &[DVec2], room: f64| circle(points).filter(|(c, r)| points.iter().all(|p| (p.distance(*c) - r).abs() < room));
        let wide = |e: &[DVec2; 2], r: f64| e[0].distance(e[1]) < 2.0 * r * (MOST.to_radians() / 2.0).sin();
        // A facet and its two neighbours are needed to tell a circle: with
        // one neighbour anything fits.
        let (mut points, mut own) = (Vec::new(), Vec::new());
        'start: for (i, a) in next.iter().enumerate() {
            for b in &next[i + 1..] {
                if let (Some(pa), Some(pb)) = (self.seen(*a, way, side), self.seen(*b, way, side)) {
                    let all = [ends, pa.0, pb.0].concat();
                    if fits(&all, ON).is_some_and(|(_, r)| [&ends, &pa.0, &pb.0].into_iter().all(|e| wide(e, r))) {
                        points = all;
                        corners.extend(pa.1.iter().chain(&pb.1));
                        own = vec![seed, *a, *b];
                        break 'start;
                    }
                }
            }
        }
        let (mut c, mut r) = circle(&points)?;
        let mut queue: VecDeque<usize> = own.iter().copied().collect();
        let mut tried: HashSet<usize> = own.iter().copied().collect();
        while let Some(f) = queue.pop_front() {
            for g in self.seen(f, way, side)?.2 {
                if !tried.insert(g) {
                    continue;
                }
                let Some((e, more, _)) = self.seen(g, way, side) else { continue };
                if wide(&e, r) && e.iter().all(|p| (p.distance(c) - r).abs() < 2.0 * ON) {
                    points.extend(e);
                    corners.extend(more);
                    own.push(g);
                    queue.push_back(g);
                    if own.len() < 64 || own.len().is_multiple_of(16) {
                        (c, r) = circle(&points)?;
                    }
                }
            }
        }
        // The edges give the direction; a flat face square to them gives it
        // better, and then its outline is a circle and not nearly one.
        let mut ways = Vec::new();
        for &f in &own {
            for (a, b) in self.edges(f) {
                let n = self.normal(self.beyond(a, b));
                let n = n * n.dot(way).signum();
                if n.cross(way).length() < 3e-3 && !ways.iter().any(|w: &DVec3| w.distance(n) < 1e-7) && ways.len() < 4 {
                    ways.push(n);
                }
            }
        }
        ways.push(way);
        let corners: Vec<DVec3> = corners.into_iter().map(|v| self.p(v)).collect();
        let round = ways.into_iter().find_map(|up| {
            let side = up.any_orthonormal_vector();
            let across = up.cross(side);
            let flat: Vec<DVec2> = corners.iter().map(|p| DVec2::new(p.dot(side), p.dot(across))).collect();
            let (c, radius) = fits(&flat, ON)?;
            let low = corners.iter().map(|p| p.dot(up)).fold(f64::INFINITY, f64::min);
            Some(Round { at: side * c.x + across * c.y + up * low, up, radius, slope: 0.0, tube: 0.0 })
        })?;
        self.pieces_of(&mut own, &round, |_| true);
        (own.len() >= FEW).then_some(Found { round, own })
    }

    /// Facets that were cut across their width belong to a cylinder or cone
    /// as well.
    fn pieces_of(&self, own: &mut Vec<usize>, round: &Round, free: impl Fn(usize) -> bool) {
        let mut all: HashSet<usize> = own.iter().copied().collect();
        let mut i = 0;
        while i < own.len() {
            for (a, b) in self.edges(own[i]) {
                let g = self.beyond(a, b);
                let ruling = || round.along(self.p(a), self.p(b)) && round.off(self.p(a)).abs() < 2.0 * ON;
                let level = self.bend(own[i], g) < LEAST;
                if (level || self.smooth(own[i], g) && ruling()) && !all.contains(&g) && free(g) && self.lies(g, round) {
                    all.insert(g);
                    own.push(g);
                }
            }
            i += 1;
        }
    }

    /// Whether a facet is a piece of a strip along this cylinder or cone.
    fn lies(&self, f: usize, round: &Round) -> bool {
        let Some(first) = self.edges(f).next().map(|e| round.angle(self.p(e.0))) else { return false };
        let (mut least, mut most, mut low, mut high) = (0.0_f64, 0.0_f64, f64::INFINITY, f64::NEG_INFINITY);
        for (a, _) in self.edges(f) {
            if !round.under(self.p(a)) {
                return false;
            }
            let t = turn(first, round.angle(self.p(a)));
            (least, most) = (least.min(t), most.max(t));
            (low, high) = (low.min(round.height(self.p(a))), high.max(round.height(self.p(a))));
        }
        // A corner taken over from a facet beside it makes one lean a little.
        let out = self.edges(f).map(|e| round.normal(self.p(e.0))).sum::<DVec3>();
        // The facets of a cone are all a little steeper than the cone.
        let steep = round.slope / (1.0 + round.slope * round.slope).sqrt();
        let lean = (self.normal(f).dot(round.up) * self.normal(f).dot(out).signum() + steep).abs() - steep * (1.0 - (MOST.to_radians() / 2.0).cos());
        most - least < MOST.to_radians() && (lean < ON || lean * (high - low) < 2.0 * ON)
    }

    /// The facet after `f` in a band of four-sided facets, over the edge
    /// from `a` to `b` of `f`; and its far edge the same way round.
    fn step(&self, f: usize, a: u32, b: u32) -> Option<(usize, u32, u32)> {
        let g = self.beyond(a, b);
        let ring = self.ring(g)?;
        if ring.len() != 4 || !self.smooth(f, g) {
            return None;
        }
        let i = ring.iter().position(|v| *v == b)?;
        (ring[(i + 1) % 4] == a).then(|| (g, ring[(i + 2) % 4], ring[(i + 3) % 4]))
    }

    /// The cone through two rows of points, one at each end of its facets.
    fn cone(&self, rows: [&[u32]; 2], ups: &[DVec3]) -> Option<Round> {
        let mut area = DVec3::ZERO;
        for row in rows {
            let first = self.p(row[0]);
            area += row.windows(2).map(|w| (self.p(w[0]) - first).cross(self.p(w[1]) - first)).sum::<DVec3>();
        }
        let about = area.try_normalize()?;
        let mut all: Vec<DVec3> = ups.iter().map(|n| *n * n.dot(about).signum()).filter(|n| n.cross(about).length() < 3e-3).collect();
        all.push(about);
        all.into_iter().find_map(|up| {
            let side = up.any_orthonormal_vector();
            let across = up.cross(side);
            let mut ends = Vec::new();
            for row in rows {
                let height = row.iter().map(|v| self.p(*v).dot(up)).sum::<f64>() / row.len() as f64;
                let flat: Vec<DVec2> = row.iter().map(|v| DVec2::new(self.p(*v).dot(side), self.p(*v).dot(across))).collect();
                let (c, r) = circle(&flat)?;
                if row.iter().zip(&flat).any(|(v, p)| (self.p(*v).dot(up) - height).abs() > ON || (p.distance(c) - r).abs() > ON) {
                    return None;
                }
                ends.push((height, c, r));
            }
            if ends[0].2 > ends[1].2 {
                ends.reverse();
            }
            let [(h0, c0, r0), (h1, c1, r1)] = ends[..] else { return None };
            if c0.distance(c1) > ON || r1 - r0 < 4.0 * ON || (h1 - h0).abs() < 4.0 * ON {
                return None;
            }
            let c = (c0 + c1) / 2.0;
            let way = (h1 - h0).signum();
            Some(Round { at: side * c.x + across * c.y + up * h0, up: up * way, radius: r0, slope: (r1 - r0) / (h1 - h0).abs(), tube: 0.0 })
        })
    }

    /// Cones in the band of facets through `seed`, across the edge that
    /// starts at its corner `k`.
    fn cones(&self, seed: usize, k: usize, found: &mut Vec<Found>, tried: &mut HashSet<(u32, u32)>) {
        let Some(ring) = self.ring(seed).filter(|r| r.len() == 4) else { return };
        let (a, b, c, d) = (ring[k], ring[(k + 1) % 4], ring[(k + 2) % 4], ring[(k + 3) % 4]);
        if tried.contains(&(a, b)) || tried.contains(&(c, d)) {
            return;
        }
        // Forward over a–b, and back over c–d; one row runs d, a, … and the
        // other c, b, …
        let mut band = VecDeque::from([(d, c), (a, b)]);
        let mut facets = VecDeque::from([seed]);
        let mut closed = false;
        let (mut f, mut e) = (seed, (a, b));
        while let Some((g, x, y)) = self.step(f, e.0, e.1) {
            if g == seed {
                closed = true;
                break;
            }
            if facets.contains(&g) {
                return;
            }
            band.push_back((x, y));
            facets.push_back(g);
            (f, e) = (g, (x, y));
        }
        (f, e) = (seed, (c, d));
        while !closed && let Some((g, x, y)) = self.step(f, e.0, e.1) {
            if facets.contains(&g) {
                return;
            }
            band.push_front((y, x));
            facets.push_front(g);
            (f, e) = (g, (x, y));
        }
        let facets = Vec::from(facets);
        for s in &band {
            tried.insert(*s);
            tried.insert((s.1, s.0));
        }
        let (one, two): (Vec<u32>, Vec<u32>) = band.into_iter().unzip();
        let mut ups = Vec::new();
        for w in one.windows(2).chain(two.windows(2)) {
            for (a, b) in [(w[0], w[1]), (w[1], w[0])] {
                if let Some((g, _)) = self.left.get(&(a, b)).filter(|g| !facets.contains(&g.0)) {
                    let n = self.normal(*g);
                    if ups.len() < 8 && !ups.iter().any(|u: &DVec3| u.distance(n) < 1e-7) {
                        ups.push(n);
                    }
                }
            }
        }
        if closed && let Some(round) = self.cone([&one, &two], &ups) {
            found.push(Found { round, own: facets });
            return;
        }
        let mut from = 0;
        while from + FEW <= facets.len() {
            let fit = |to: usize| self.cone([&one[from..=to], &two[from..=to]], &ups);
            let mut to = from + FEW;
            let Some(mut round) = fit(to) else {
                from += 1;
                continue;
            };
            while to < facets.len() && let Some(more) = fit(to + 1) {
                round = more;
                to += 1;
            }
            found.push(Found { round, own: facets[from..to].to_vec() });
            from = to;
        }
    }

    /// Facets that hang together along the surface.
    fn pieces(&self, own: &[usize]) -> Vec<Vec<usize>> {
        let all: HashSet<usize> = own.iter().copied().collect();
        let mut done = HashSet::new();
        let mut out = Vec::new();
        for &f in own {
            if !done.insert(f) {
                continue;
            }
            let mut piece = vec![f];
            let mut i = 0;
            while i < piece.len() {
                for (a, b) in self.edges(piece[i]) {
                    let g = self.beyond(a, b);
                    if all.contains(&g) && done.insert(g) {
                        piece.push(g);
                    }
                }
                i += 1;
            }
            out.push(piece);
        }
        out
    }

    fn surface(&self, f: usize, round: Option<&Round>) -> Surface {
        match round {
            Some(round) => Surface::Round { round: *round, out: true },
            None => Surface::Plane { at: self.flats.faces[f].0, normal: self.normal(f) },
        }
    }

    /// The line where two surfaces cross, past these corners.
    fn crossing(&self, both: [Surface; 2], corners: &[DVec3]) -> Option<Curve> {
        let length: f64 = corners.windows(2).map(|w| w[0].distance(w[1])).sum();
        let few = length / (corners.len() - 1) as f64 * 0.3;
        let (first, last) = (corners[0], corners[corners.len() - 1]);
        let mut points = vec![first];
        for p in &corners[1..corners.len() - 1] {
            if p.distance(points[points.len() - 1]) > few && p.distance(last) > few {
                points.push(*p);
            }
        }
        points.push(last);
        let mut all = vec![first];
        for w in points.windows(2) {
            all.push(meeting(&both, (w[0] + w[1]) / 2.0)?);
            all.push(w[1]);
        }
        (0..all.len()).map(|i| {
            let way = all[(i + 1).min(all.len() - 1)] - all[i.saturating_sub(1)];
            let along = both[0].miss(all[i]).1.cross(both[1].miss(all[i]).1);
            (along.length() > 0.1).then(|| (all[i], along.normalize() * along.dot(way).signum()))
        }).collect::<Option<Vec<_>>>().map(Curve::Free)
    }

    /// Whether the end of a round surface at this edge is an arc, given what
    /// is on the other side.
    fn arc(&self, round: &Round, f: usize, other: (usize, Option<&Round>), a: DVec3, b: DVec3) -> Option<Curve> {
        let (g, beside) = other;
        // Two surfaces that cross at a fair angle have a clear line between
        // them; where they only touch there is none.
        let crossing = |n: DVec3| (round.normal((a + b) / 2.0).cross(n).length() > 0.15).then(|| Curve::Free(Vec::new()));
        if let Some(other) = beside {
            return round.shared(other, a, b).or_else(|| round.mitre(other, a, b)).or_else(|| crossing(other.normal((a + b) / 2.0)));
        }
        let (at, n) = (self.flats.faces[g].0, self.normal(g));
        if round.is_ball() {
            let d = (at - round.at).dot(n);
            let radius = (round.tube * round.tube - d * d).max(0.0).sqrt();
            return (!self.near(f, g) && radius > 10.0 * ON).then(|| about(round.at + n * d, n, radius, a, b));
        }
        if n.cross(round.up).length() < 1e-4 {
            return Some(round.level(a, b));
        }
        if self.near(f, g) {
            return None;
        }
        if !round.is_cylinder() || n.dot(round.up).abs() < 0.1 {
            return crossing(n);
        }
        // A plane at an angle cuts a cylinder in an ellipse.
        Some(round.cut(at, n, a, b))
    }

    /// The edge between two halves of one surface.
    fn seam(&self, round: &Round, a: DVec3, b: DVec3) -> Option<Curve> {
        if round.tube > 0.0 && turn(round.angle(a), round.angle(b)).abs() * round.profile(a).x < 2.0 * ON {
            let out = ((a + b) / 2.0 - round.middle(round.height((a + b) / 2.0))).try_normalize()?;
            return Some(about(round.at + out * round.radius, out.cross(round.up), round.tube, a, b));
        }
        round.shared(round, a, b)
    }

    /// Facets round these that lie on the same ring or ball.
    fn spread(&self, own: &mut Vec<usize>, round: &Round, free: impl Fn(usize) -> bool) {
        let mut all: HashSet<usize> = own.iter().copied().collect();
        // A flat end that touches a ring all round has its corners on it too,
        // but not what lies between them.
        let fits = |f: usize| {
            let first = self.edges(f).next().map_or(DVec3::ZERO, |e| self.p(e.0));
            self.edges(f).all(|(v, _)| {
                let p = self.p(v);
                round.under(p) && round.under((p + first) / 2.0) && round.normal(p).dot(self.normal(f)).abs() > MOST.to_radians().cos()
            })
        };
        let mut i = 0;
        while i < own.len() {
            for (a, b) in self.edges(own[i]) {
                let g = self.beyond(a, b);
                if !all.contains(&g) && free(g) && self.near(own[i], g) && fits(g) {
                    all.insert(g);
                    own.push(g);
                }
            }
            i += 1;
        }
    }

    /// The ball a facet and its neighbours lie on.
    fn ball(&self, seed: usize, free: &impl Fn(usize) -> bool) -> Option<Found> {
        let mut own = vec![seed];
        let on = |own: &[usize]| {
            let mut corners: Vec<u32> = own.iter().flat_map(|f| self.edges(*f).map(|e| e.0)).collect();
            corners.sort_unstable();
            corners.dedup();
            let points: Vec<DVec3> = corners.into_iter().map(|v| self.p(v)).collect();
            ball(&points).filter(|(c, r)| points.len() > 5 && points.iter().all(|p| (p.distance(*c) - r).abs() < ON))
        };
        // Two rings of neighbours, all with their corners on it.
        for _ in 0..2 {
            for i in 0..own.len() {
                for (a, b) in self.edges(own[i]) {
                    let g = self.beyond(a, b);
                    if free(g) && self.near(own[i], g) && !own.contains(&g) {
                        own.push(g);
                    }
                }
            }
            on(&own)?;
        }
        let (at, tube) = on(&own)?;
        let round = Round { at, up: DVec3::Z, radius: 0.0, slope: 0.0, tube };
        self.spread(&mut own, &round, free);
        // A little of it could be anything curved; and the ends of any
        // cylinder or cone lie on a ball too, but that turns only one way:
        // its normals lie in a plane.
        let wide = own.iter().any(|f| self.normal(*f).dot(self.normal(seed)) < 0.95);
        let mean = own.iter().map(|f| self.normal(*f)).sum::<DVec3>() / own.len() as f64;
        let (mut m, mut all) = (DMat3::ZERO, 0.0);
        for f in &own {
            let d = self.normal(*f) - mean;
            m += DMat3::from_cols(d * d.x, d * d.y, d * d.z);
            all += d.length_squared();
        }
        (own.len() >= 3 * FEW && wide && m.determinant() > 3e-3 * (all / 3.0).powi(3)).then_some(Found { round, own })
    }

    /// The axis for a part of a ball that keeps the poles furthest from its
    /// edges: programs lose accuracy where an edge runs over a pole.
    fn clear(&self, round: &Round, piece: &[usize], rounds: &[Round], of: &[Option<usize>]) -> DVec3 {
        let inside: HashSet<usize> = piece.iter().copied().collect();
        let rim: Vec<(DVec3, DVec3, usize)> = piece.iter().flat_map(|f| self.edges(*f)).map(|(a, b)| (self.p(a) - round.at, self.p(b) - round.at, self.beyond(a, b))).filter(|e| !inside.contains(&e.2)).collect();
        let points: Vec<DVec3> = rim.iter().flat_map(|(a, b, _)| [0.0, 0.25, 0.5, 0.75].map(|t| a.lerp(*b, t).normalize_or_zero())).collect();
        let mut ups: Vec<DVec3> = rim.iter().filter_map(|e| of[e.2]).collect::<BTreeSet<_>>().into_iter().filter(|r| !rounds[*r].is_ball()).map(|r| rounds[r].up).collect();
        ups.extend(piece.iter().map(|f| self.normal(*f)).sum::<DVec3>().try_normalize());
        ups.push(round.up);
        for (x, y, z) in [(0, 0, 1), (0, 1, 0), (1, 0, 0), (0, 1, 1), (0, 1, -1), (1, 0, 1), (1, 0, -1), (1, 1, 0), (1, -1, 0), (1, 1, 1), (1, 1, -1), (1, -1, 1), (-1, 1, 1)] {
            ups.push(DVec3::new(x as f64, y as f64, z as f64).normalize());
        }
        let close = |up: &DVec3| points.iter().map(|p| p.dot(*up).abs()).fold(0.0, f64::max);
        let mut best = (f64::INFINITY, round.up);
        for up in ups {
            let c = close(&up);
            if c < best.0 - 1e-3 {
                best = (c, up);
            }
        }
        best.1
    }

    /// Two edges of a face that cross once they are true curves: a hole so
    /// close to an edge that its flat facets still pass.
    fn tangled(&self, surface: &Surface, rings: &[Vec<(u32, u32)>], kinds: &[Option<Round>], now: &impl Fn(u32) -> DVec3) -> Option<((u32, u32), (u32, u32))> {
        struct Bit {
            ends: [DVec2; 2],
            edge: (u32, u32),
            bent: bool,
        }
        let first = now(rings.first()?.first()?.0);
        // The face laid flat; a ball as seen from its pole.
        let (x, y) = match surface {
            Surface::Plane { normal, .. } => normal.any_orthonormal_pair(),
            Surface::Round { round, .. } => round.up.any_orthonormal_pair(),
        };
        let flat = |p: DVec3, near: DVec2| match surface {
            Surface::Plane { at, .. } => DVec2::new((p - *at).dot(x), (p - *at).dot(y)),
            Surface::Round { round, .. } if round.is_ball() => {
                let d = (p - round.at) / round.tube;
                DVec2::new(d.dot(x), d.dot(y)) / (1.0 - d.dot(round.up)).max(1e-9)
            }
            Surface::Round { round, .. } => {
                let angle = near.x + turn(near.x, round.angle(p));
                DVec2::new(angle, if round.tube > 0.0 { near.y + turn(near.y, round.tube_angle(p)) } else { round.height(p) })
            }
        };
        let start = flat(first, DVec2::ZERO);
        let mut bits: Vec<Bit> = Vec::new();
        for ring in rings {
            let mut last = flat(now(ring.first()?.0), start);
            for e in ring {
                let both = [*e, (e.1, e.0)].map(|e| self.left[&e].0);
                let bent = both.iter().any(|f| kinds[*f].is_some_and(|r| !r.along(self.p(e.0), self.p(e.1)))) && !(kinds[both[0]].is_some() && self.bend(both[0], both[1]) < 1e-9);
                let (a, b) = (now(e.0), now(e.1));
                let steps = if bent { 4 } else { 1 };
                let surfaces = both.map(|f| self.surface(f, kinds[f].as_ref()));
                for i in 1..=steps {
                    let p = a.lerp(b, f64::from(i) / f64::from(steps));
                    let p = if i == steps { b } else { meeting(&surfaces, p).unwrap_or(p) };
                    let next = flat(p, last);
                    bits.push(Bit { ends: [last, next], edge: *e, bent });
                    last = next;
                }
            }
        }
        if !bits.iter().any(|b| b.bent) {
            return None;
        }
        bits.sort_by(|a, b| a.ends[0].x.min(a.ends[1].x).total_cmp(&b.ends[0].x.min(b.ends[1].x)));
        let mut open: Vec<usize> = Vec::new();
        for i in 0..bits.len() {
            let [a, b] = bits[i].ends;
            let (left, low, high) = (a.x.min(b.x), a.y.min(b.y), a.y.max(b.y));
            open.retain(|j| bits[*j].ends[0].x.max(bits[*j].ends[1].x) >= left);
            for j in &open {
                let (other, [c, d]) = (&bits[*j], bits[*j].ends);
                if !(other.bent || bits[i].bent) || c.y.max(d.y) < low || c.y.min(d.y) > high || [a, b].iter().any(|p| p.distance(c).min(p.distance(d)) < 1e-9) {
                    continue;
                }
                let sides = |a: DVec2, b: DVec2, c: DVec2, d: DVec2| (b - a).perp_dot(c - a) * (b - a).perp_dot(d - a) < 0.0;
                if sides(a, b, c, d) && sides(c, d, a, b) {
                    return Some(if bits[i].bent { (bits[i].edge, other.edge) } else { (other.edge, bits[i].edge) });
                }
            }
            open.push(i);
        }
        None
    }

    /// Cones on top of each other that are slices of one ring or ball.
    fn rings(&self, rounds: &mut Vec<Round>, of: &mut [Option<usize>]) {
        let members = members(rounds, of);
        // The two ends of a slice, seen along the axis of another.
        let ends = |r: usize, axis: &Round| {
            let mut ends: Vec<DVec2> = Vec::new();
            for (v, _) in members[r].iter().flat_map(|f| self.edges(*f)) {
                let q = axis.profile(self.p(v));
                if !ends.iter().any(|e| e.distance(q) < 2.0 * ON) {
                    ends.push(q);
                    if ends.len() > 2 {
                        return None;
                    }
                }
            }
            <[DVec2; 2]>::try_from(ends).ok()
        };
        for seed in 0..members.len() {
            if rounds[seed].slope == 0.0 || rounds[seed].tube > 0.0 || members[seed].is_empty() || of[members[seed][0]] != Some(seed) {
                continue;
            }
            let axis = rounds[seed];
            let Some([low, high]) = ends(seed, &axis) else { continue };
            let beyond = |last: usize, end: DVec2, own: &[usize]| {
                let here = |v: u32| axis.profile(self.p(v)).distance(end) < 2.0 * ON;
                let next: HashSet<usize> = members[last].iter().flat_map(|f| self.edges(*f)).filter(|(a, b)| here(*a) && here(*b)).filter_map(|(a, b)| of[self.beyond(a, b)]).collect();
                next.into_iter().filter(|r| !own.contains(r) && rounds[*r].tube == 0.0).find_map(|r| {
                    let [p, q] = ends(r, &axis)?;
                    if p.distance(end) < 2.0 * ON { Some((r, q)) } else if q.distance(end) < 2.0 * ON { Some((r, p)) } else { None }
                })
            };
            // A rim is rounded off facet by facet: then it is the middles of
            // the facets that lie on a true circle, a little further in.
            let step = self.edges(members[seed][0]).map(|(a, b)| turn(axis.angle(self.p(a)), axis.angle(self.p(b))).abs()).fold(0.0, f64::max);
            let best = [1.0, (step / 2.0).cos()].into_iter().map(|inner| {
                let fit = |line: &VecDeque<DVec2>| {
                    let points: Vec<DVec2> = line.iter().map(|p| DVec2::new(p.x * inner, p.y)).collect();
                    circle(&points).filter(|(c, r)| {
                        let wide = 2.0 * r * (MOST.to_radians() / 2.0).sin();
                        points.iter().all(|p| (p.distance(*c) - r).abs() < ON) && points.windows(2).all(|w| w[0].distance(w[1]) < wide)
                    })
                };
                // From both ends of the slice on, as long as all fits.
                let (mut line, mut own) = (VecDeque::from([low, high]), vec![seed]);
                let (mut first, mut last) = (seed, seed);
                loop {
                    let before = line.len();
                    if let Some((r, p)) = beyond(last, line[line.len() - 1], &own) {
                        line.push_back(p);
                        if fit(&line).is_some() {
                            own.push(r);
                            last = r;
                        } else {
                            line.pop_back();
                        }
                    }
                    if let Some((r, p)) = beyond(first, line[0], &own) {
                        line.push_front(p);
                        if fit(&line).is_some() {
                            own.push(r);
                            first = r;
                        } else {
                            line.pop_front();
                        }
                    }
                    if line.len() == before {
                        break;
                    }
                }
                let (mut c, tube) = fit(&line).unwrap_or_default();
                let miss = line.iter().map(|p| (DVec2::new(p.x * inner, p.y).distance(c) - tube).abs()).fold(0.0, f64::max);
                // It has to meet the shaft or hole it runs into.
                let side = [line[0], line[line.len() - 1]].into_iter().find(|p| (p.y - c.y).abs() < 2.0 * ON).map_or(0.0, |p| (p.x * inner - c.x).signum());
                c.x = (c.x + side * tube) / inner - side * tube;
                (own, c, tube, miss)
            }).reduce(|a, b| if b.0.len() > a.0.len() || b.0.len() == a.0.len() && b.3 < a.3 { b } else { a });
            let Some((own, c, tube, _)) = best.filter(|b| b.0.len() >= FEW) else { continue };
            let radius = if c.x.abs() < 2.0 * ON { 0.0 } else { c.x };
            if radius != 0.0 && radius < tube + ON {
                continue;
            }
            let round = Round { at: axis.middle(c.y), up: axis.up, radius, slope: 0.0, tube };
            let mut facets: Vec<usize> = own.iter().flat_map(|r| members[*r].iter().copied()).collect();
            self.spread(&mut facets, &round, |f| of[f].is_none());
            facets.iter().for_each(|f| of[*f] = Some(rounds.len()));
            rounds.push(round);
        }
    }
}

pub(crate) struct Solid {
    pub patches: Vec<Patch>,
    pub edges: Vec<Edge>,
    /// Corners that are not where the mesh has them.
    pub moved: HashMap<u32, DVec3>,
}

/// The surfaces of a solid: its flat faces, and the round ones they stand
/// for. None when the faces do not close.
pub(crate) fn patches(m: &TriMesh, flats: &Flats, curved: bool) -> Option<Solid> {
    let net = Net::new(m, std::borrow::Cow::Borrowed(flats))?;
    let mut rounds = Vec::new();
    let mut of = vec![None; flats.faces.len()];
    if curved {
        recognise(&net, &mut rounds, &mut of);
        let (zipped, touched) = zip(&net, &rounds, &of);
        if !touched.is_empty() {
            let (mut rounds, mut all) = (rounds.clone(), of.clone());
            if let Some(net) = Net::new(m, std::borrow::Cow::Owned(zipped)) {
                let moved = settle(&net, &mut rounds, &mut all);
                // What was zipped must stay round to fit.
                if touched.iter().all(|f| all[*f].is_some()) && let Ok(solid) = assemble(&net, &rounds, &all, moved) {
                    return Some(solid);
                }
            }
            touched.iter().for_each(|f| of[*f] = None);
        }
    }
    loop {
        let moved = settle(&net, &mut rounds, &mut of);
        match assemble(&net, &rounds, &of, moved) {
            Ok(solid) => return Some(solid),
            // One surface that does not work out is left as it was.
            Err(Some(r)) => of.iter_mut().filter(|f| **f == Some(r)).for_each(|f| *f = None),
            Err(None) => return None,
        }
    }
}

/// Where the facets of one cylinder above and below a step do not stand in
/// line, the step is a row of slivers: as round as they should be, both sides
/// are the same circle. Both get the same corners there, and edges that run
/// there and back are dropped. Returns the facets that were changed.
fn zip(net: &Net, rounds: &[Round], of: &[Option<usize>]) -> (Flats, HashSet<usize>) {
    let mut flats = net.flats.clone().into_owned();
    let mut touched = HashSet::new();
    for f in (0..of.len()).filter(|f| of[*f].is_none()) {
        // Which cylinders it runs round both ways, and its corners on them.
        let mut ways: HashMap<usize, [bool; 2]> = HashMap::new();
        for (a, b) in net.edges(f) {
            if let Some(r) = of[net.beyond(a, b)].filter(|r| rounds[*r].is_cylinder() && net.normal(f).cross(rounds[*r].up).length() < 1e-3) {
                let on = turn(rounds[r].angle(net.p(a)), rounds[r].angle(net.p(b))) > 0.0;
                ways.entry(r).or_default()[usize::from(on)] = true;
            }
        }
        ways.retain(|_, w| *w == [true; 2]);
        if ways.is_empty() {
            continue;
        }
        let mine = |e: &(u32, u32)| of[net.beyond(e.0, e.1)].filter(|r| ways.contains_key(r));
        let mut rims: HashMap<usize, Vec<u32>> = HashMap::new();
        for e in net.edges(f) {
            if let Some(r) = mine(&e) {
                rims.entry(r).or_default().extend([e.0, e.1]);
            }
        }
        for rim in rims.values_mut() {
            rim.sort_unstable();
            rim.dedup();
        }
        // Each edge with the corners of the other side put in.
        let mut edges: Vec<(u32, u32)> = Vec::new();
        let mut changes: Vec<(usize, (u32, u32), Vec<u32>)> = Vec::new();
        for (a, b) in net.edges(f) {
            let Some(r) = mine(&(a, b)) else {
                edges.push((a, b));
                continue;
            };
            let angle = |v: u32| rounds[r].angle(net.p(v));
            let whole = turn(angle(a), angle(b));
            let mut between: Vec<(f64, u32)> = rims[&r].iter().filter(|v| **v != a && **v != b).map(|v| (turn(angle(a), angle(*v)) / whole, *v)).filter(|t| t.0 > 0.0 && t.0 < 1.0).collect();
            between.sort_by(|a, b| a.0.total_cmp(&b.0));
            let chain: Vec<u32> = [a].into_iter().chain(between.iter().map(|t| t.1)).chain([b]).collect();
            edges.extend(chain.windows(2).map(|w| (w[0], w[1])));
            changes.push((net.beyond(a, b), (b, a), between.into_iter().rev().map(|t| t.1).collect()));
        }
        let all: HashSet<(u32, u32)> = edges.iter().copied().collect();
        let mut left: HashMap<u32, u32> = HashMap::new();
        let keep: Vec<(u32, u32)> = edges.iter().copied().filter(|e| !all.contains(&(e.1, e.0))).collect();
        if keep.len() == edges.len() || all.len() != edges.len() || keep.iter().any(|e| left.insert(e.0, e.1).is_some()) {
            continue;
        }
        let mut loops = Vec::new();
        while let Some(start) = keep.iter().map(|e| e.0).find(|v| left.contains_key(v)) {
            let (mut ring, mut v) = (Vec::new(), start);
            while let Some(next) = left.remove(&v) {
                ring.push(v);
                v = next;
            }
            loops.push(ring);
        }
        let area = |ring: &Vec<u32>| (0..ring.len()).map(|i| net.p(ring[i]).cross(net.p(ring[(i + 1) % ring.len()]))).sum::<DVec3>().dot(net.normal(f));
        loops.sort_by(|a, b| area(b).total_cmp(&area(a)));
        flats.faces[f].2 = loops;
        for (g, (b, a), between) in changes {
            touched.insert(g);
            for ring in &mut flats.faces[g].2 {
                if let Some(i) = (0..ring.len()).find(|i| ring[*i] == b && ring[(i + 1) % ring.len()] == a) {
                    ring.splice(i + 1..i + 1, between.iter().copied());
                }
            }
        }
    }
    (flats, touched)
}

/// The surfaces with their outlines; or else which round one has none.
fn assemble(net: &Net, rounds: &[Round], of: &[Option<usize>], mut moved: HashMap<u32, DVec3>) -> Result<Solid, Option<usize>> {
    let (m, flats) = (net.m, &net.flats);
    let places = moved.clone();
    let now = |v: u32| places.get(&v).copied().unwrap_or_else(|| m.p(v));

    // A surface that goes all the way round is written as two halves, so no
    // face meets itself.
    let mut group: Vec<usize> = (0..flats.faces.len()).collect();
    let mut kinds: Vec<Option<Round>> = vec![None; flats.faces.len()];
    for (round, own) in rounds.iter().zip(members(rounds, of)) {
        if own.is_empty() {
            continue;
        }
        // Where each facet begins and ends about the axis, or round the tube.
        let spans = |angle: &dyn Fn(DVec3) -> f64| own.iter().map(|f| {
            let angles: Vec<f64> = net.edges(*f).map(|e| angle(m.p(e.0))).collect();
            let least = angles.iter().map(|a| turn(angles[0], *a)).fold(0.0, f64::min);
            let most = angles.iter().map(|a| turn(angles[0], *a)).fold(0.0, f64::max);
            ((angles[0] + least).rem_euclid(TAU), most - least)
        }).collect::<Vec<_>>();
        // A ball is one face however much of it there is.
        let about = if round.is_ball() { vec![false; own.len()] } else { in_two(&spans(&|p| round.angle(p))) };
        let along = if round.tube > 0.0 && !round.is_ball() { in_two(&spans(&|p| round.tube_angle(p))) } else { vec![false; own.len()] };
        let halves: Vec<Vec<usize>> = [(false, false), (false, true), (true, false), (true, true)].into_iter().map(|k| (0..own.len()).filter(|i| (about[*i], along[*i]) == k).collect()).collect();
        for half in halves {
            let facets: Vec<usize> = half.iter().map(|i| own[*i]).collect();
            for piece in net.pieces(&facets) {
                let mut round = *round;
                if round.is_ball() {
                    round.up = net.clear(&round, &piece, rounds, of);
                }
                for f in &piece {
                    group[*f] = piece[0];
                    kinds[*f] = Some(round);
                }
            }
        }
    }

    // Edges between two surfaces; a corner where only two of them meet and
    // that lies on an arc is no corner.
    let side = |e: (u32, u32)| net.left[&e].0;
    let mut meet: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
    for e in net.left.keys() {
        if group[side(*e)] != group[side((e.1, e.0))] {
            meet.entry(e.0).or_default().push(*e);
        }
    }
    let bent = |e: (u32, u32)| kinds[side(e)].filter(|r| !r.along(m.p(e.0), m.p(e.1)));
    // What an edge really is, and the surfaces on both sides of it.
    let curve = |e: (u32, u32)| {
        let (here, there) = (side(e), side((e.1, e.0)));
        let Some((round, f, g)) = bent(e).map(|r| (r, here, there)).or_else(|| bent((e.1, e.0)).map(|r| (r, there, here))) else { return Some((Curve::Line, [here, there])) };
        let (a, b) = (m.p(e.0), m.p(e.1));
        let found = if of[f] == of[g] { net.seam(&round, a, b) } else { net.arc(&round, f, (g, kinds[g].as_ref()), a, b) };
        found.map(|c| (c, [f, g]))
    };
    let smooth = |v: u32| {
        let [a, b] = meet[&v][..] else { return false };
        let pair = |e: (u32, u32)| (group[side(e)], group[side((e.1, e.0))]);
        let (x, y) = (pair(a), pair(b));
        x == (y.1, y.0) && match (curve(a), curve(b)) {
            (Some((Curve::Arc { up, middle, .. }, _)), Some((Curve::Arc { up: other, middle: centre, .. }, _))) => up.cross(other).length() < 1e-3 && middle.distance(centre) < 10.0 * ON,
            (Some((Curve::Free(_), _)), Some((Curve::Free(_), _))) => (m.p(a.1) - m.p(v)).normalize().dot((m.p(b.1) - m.p(v)).normalize()) < -0.8,
            _ => false,
        }
    };
    let mut corner: HashSet<u32> = meet.keys().copied().filter(|v| !smooth(*v)).collect();

    let mut starts: Vec<(u32, u32)> = Vec::new();
    for f in 0..flats.faces.len() {
        starts.extend(net.edges(f).filter(|e| group[side(*e)] != group[side((e.1, e.0))]));
    }
    let after = |e: (u32, u32)| {
        // Round the corner inside the surface to its next outer edge.
        let mut next = (e.1, net.left[&e].1);
        while group[side(next)] == group[side((next.1, next.0))] {
            let back = (next.1, next.0);
            next = (back.1, net.left[&back].1);
        }
        next
    };
    let mut outlines: HashMap<usize, Vec<Vec<(u32, u32)>>> = HashMap::new();
    let mut used = HashSet::new();
    for &start in &starts {
        if used.contains(&start) {
            continue;
        }
        let (mut ring, mut e) = (Vec::new(), start);
        while used.insert(e) {
            ring.push(e);
            e = after(e);
        }
        if e != start {
            return Err(of[side(start)]);
        }
        if !ring.iter().any(|e| corner.contains(&e.0)) {
            corner.insert(ring[0].0);
            corner.insert(ring[ring.len() / 2].0);
        }
        outlines.entry(group[side(start)]).or_default().push(ring);
    }

    let mut edges: Vec<Edge> = Vec::new();
    let mut made: HashMap<(u32, u32), usize> = HashMap::new();
    let mut patches = Vec::new();
    for f in 0..flats.faces.len() {
        if group[f] != f || flats.faces[f].2.is_empty() {
            continue;
        }
        if let Some(round) = kinds[f].filter(|r| r.is_ball() && !outlines.contains_key(&f)) {
            // A whole ball has no edge: one is put round its middle.
            let v = u32::MAX - edges.len() as u32;
            let side = round.up.any_orthonormal_vector();
            moved.insert(v, round.at + side * round.tube);
            let out = round.normal(m.p(net.flats.faces[f].2[0][0])).dot(net.normal(f)) > 0.0;
            for upper in [true, false] {
                patches.push(Patch { surface: Surface::Round { round, out }, face: f, loops: vec![vec![(edges.len(), upper == out)]] });
            }
            edges.push(Edge { ends: [v, v], curve: Curve::Arc { middle: round.at, up: round.up, side, long: round.tube, short: round.tube } });
            continue;
        }
        let mut rings = outlines.remove(&f).ok_or(of[f])?;
        let (at, normal, _) = &flats.faces[f];
        let surface = match &kinds[f] {
            None => Surface::Plane { at: *at, normal: *normal },
            Some(round) => {
                let p = net.edges(f).map(|e| m.p(e.0)).sum::<DVec3>() / net.edges(f).count() as f64;
                let outward = round.normal(p).dot(*normal) > 0.0;
                // Unrolled, the outer loop is the one with the surface inside.
                let area = |ring: &Vec<(u32, u32)>| {
                    let (mut angle, mut high, mut sum) = (0.0_f64, 0.0_f64, 0.0);
                    for e in ring {
                        let (a, b) = (m.p(e.0), m.p(e.1));
                        let step = turn(round.angle(a), round.angle(b));
                        if round.tube > 0.0 {
                            let rise = turn(round.tube_angle(a), round.tube_angle(b));
                            sum -= step * (high + rise / 2.0);
                            high += rise;
                        } else {
                            sum -= step * (round.height(a) + round.height(b)) / 2.0;
                        }
                        angle += step;
                    }
                    if round.is_ball() {
                        // No way to lay it flat: the longest goes first.
                        return ring.iter().map(|e| m.p(e.0).distance(m.p(e.1))).sum();
                    }
                    angle = angle.abs().max(high.abs());
                    if angle.abs() > 0.1 { f64::NAN } else if outward { sum } else { -sum }
                };
                let mut sized: Vec<(f64, Vec<(u32, u32)>)> = rings.into_iter().map(|r| (area(&r), r)).collect();
                if sized.iter().any(|s| s.0.is_nan()) || !round.is_ball() && sized.iter().filter(|s| s.0 > 0.0).count() != 1 {
                    return Err(of[f]);
                }
                sized.sort_by(|a, b| b.0.total_cmp(&a.0));
                rings = sized.into_iter().map(|s| s.1).collect();
                Surface::Round { round: *round, out: outward }
            }
        };
        if let Some((a, b)) = net.tangled(&surface, &rings, &kinds, &now) {
            // Corners are in place, but a curve between them runs over another.
            let of = |e: (u32, u32)| of[side((e.1, e.0))].or(of[side(e)]);
            return Err(of(a).or(of(b)));
        }
        let mut loops = Vec::new();
        for mut ring in rings {
            let first = ring.iter().position(|e| corner.contains(&e.0)).ok_or(of[f])?;
            ring.rotate_left(first);
            let mut own = Vec::new();
            let mut i = 0;
            while i < ring.len() {
                let from = i;
                i += 1;
                while i < ring.len() && !corner.contains(&ring[i].0) {
                    i += 1;
                }
                let (start, last) = (ring[from], ring[i - 1]);
                if let Some(e) = made.get(&(last.1, last.0)) {
                    own.push((*e, false));
                    continue;
                }
                let (mut curve, both) = curve(start).ok_or(of[side(start)].or(of[side((start.1, start.0))]))?;
                if matches!(curve, Curve::Free(_)) {
                    let corners: Vec<DVec3> = ring[from..i].iter().map(|e| e.0).chain([last.1]).map(now).collect();
                    curve = net.crossing(both.map(|f| net.surface(f, kinds[f].as_ref())), &corners).ok_or(of[both[0]])?;
                }
                if matches!(curve, Curve::Line) {
                    let middle = (now(start.0) + now(last.1)) / 2.0;
                    if let Some(e) = [start, (start.1, start.0)].into_iter().find(|e| kinds[side(*e)].is_some_and(|r| r.off(middle).abs() > ON)) {
                        return Err(of[side(e)]);
                    }
                }
                if i - from == 1 && (now(last.1) - now(start.0)).dot(m.p(last.1) - m.p(start.0)) <= 0.0 {
                    // Whatever round surface pulled a corner past the other.
                    let pulled = |f: &usize| of[*f].is_some() && net.edges(*f).any(|e| e.0 == start.0 || e.0 == last.1);
                    return Err((0..of.len()).find(pulled).and_then(|f| of[f]));
                }
                made.insert(start, edges.len());
                own.push((edges.len(), true));
                edges.push(Edge { ends: [start.0, last.1], curve });
            }
            loops.push(own);
        }
        patches.push(Patch { surface, face: f, loops });
    }
    Ok(Solid { patches, edges, moved })
}

/// The facets of each round surface.
fn members(rounds: &[Round], of: &[Option<usize>]) -> Vec<Vec<usize>> {
    let mut out = vec![Vec::new(); rounds.len()];
    for (f, r) in of.iter().enumerate() {
        if let Some(r) = r {
            out[*r].push(f);
        }
    }
    out
}

/// Divides what goes all the way round into two halves, and says which is in
/// the second; what has a gap stays in one piece.
fn in_two(spans: &[(f64, f64)]) -> Vec<bool> {
    let mut order = spans.to_vec();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let start = order[0].0;
    let (mut reach, mut gap) = (start, 0.0_f64);
    for s in order.iter().chain([&(start + TAU, 0.0)]) {
        gap = gap.max(s.0 - reach);
        reach = reach.max(s.0 + s.1);
    }
    let other = order.iter().map(|s| s.0 - start).min_by(|a, b| (a - PI).abs().total_cmp(&(b - PI).abs())).unwrap_or(PI);
    spans.iter().map(|s| gap < 0.35 && (s.0 + s.1 / 2.0 - start).rem_euclid(TAU) >= other).collect()
}

/// Finds the round surfaces and says for each facet which it belongs to.
fn recognise(net: &Net, rounds: &mut Vec<Round>, of: &mut [Option<usize>]) {
    for f in 0..of.len() {
        if of[f].is_none() && let Some(ball) = net.ball(f, &|f| of[f].is_none()) {
            ball.own.iter().for_each(|f| of[*f] = Some(rounds.len()));
            rounds.push(ball.round);
        }
    }
    let long = |e: &(u32, u32)| net.p(e.0).distance(net.p(e.1));
    let mut seeds: Vec<(f64, usize, (u32, u32))> = Vec::new();
    for f in 0..of.len() {
        seeds.extend(net.edges(f).filter(|(a, b)| net.smooth(f, net.beyond(*a, *b))).map(|e| (long(&e), f, e)));
    }
    // Long edges tell the direction best.
    seeds.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut found: Vec<Found> = Vec::new();
    let mut done: HashMap<usize, Vec<DVec3>> = HashMap::new();
    let mut tried = HashSet::new();
    for (length, f, (a, b)) in &seeds {
        let way = (net.p(*b) - net.p(*a)).normalize_or(DVec3::Z);
        let known = |ways: &Vec<DVec3>| ways.iter().any(|w| w.cross(way).length() * length < 4.0 * ON);
        if !done.get(f).is_some_and(known) {
            match net.cylinder(*f, way) {
                Some(c) => {
                    c.own.iter().for_each(|f| done.entry(*f).or_default().push(way));
                    found.push(c);
                }
                None => done.entry(*f).or_default().push(way),
            }
        }
        if let Some(k) = net.ring(*f).and_then(|r| r.iter().position(|v| v == a)) {
            net.cones(*f, k, &mut found, &mut tried);
        }
    }
    // Of two as long the slice of a ring, not the strip across its slices.
    found.sort_by_key(|f| (std::cmp::Reverse(f.own.len()), f.round.slope == 0.0));
    for f in found {
        let free: Vec<usize> = f.own.into_iter().filter(|i| of[*i].is_none()).collect();
        for piece in net.pieces(&free).into_iter().filter(|p| p.len() >= FEW) {
            piece.iter().for_each(|i| of[*i] = Some(rounds.len()));
            rounds.push(f.round);
        }
    }
    net.rings(rounds, of);
    for (r, mut own) in members(rounds, of).into_iter().enumerate() {
        let round = rounds[r];
        if round.slope != 0.0 && round.tube == 0.0 && !own.is_empty() {
            net.pieces_of(&mut own, &round, |f| of[f].is_none());
            own.iter().for_each(|f| of[*f] = Some(r));
        }
    }
    // Two that are one surface, above and below each other, get one name.
    let members = members(rounds, of);
    for r in 1..rounds.len() {
        let same = (0..r).find(|o| {
            let (a, b) = (&rounds[*o], &rounds[r]);
            let alike = if a.is_cylinder() { b.is_cylinder() && (a.radius - b.radius).abs() < ON } else { a.tube == 0.0 && b.tube == 0.0 && b.slope != 0.0 };
            alike && !members[*o].is_empty() && a.up.cross(b.up).length() < 1e-4 && members[r].iter().flat_map(|f| net.edges(*f)).all(|e| (a.off(net.p(e.0)) - b.off(net.p(e.0))).abs() < ON)
        });
        if let Some(o) = same {
            members[r].iter().for_each(|f| of[*f] = Some(o));
        }
    }
}

/// What its neighbours do not allow becomes flat again, until all agree.
/// Returns where corners have to go to lie on all their surfaces.
fn settle(net: &Net, rounds: &mut Vec<Round>, of: &mut [Option<usize>]) -> HashMap<u32, DVec3> {
    let mut faces_at: HashMap<u32, Vec<usize>> = HashMap::new();
    for f in 0..of.len() {
        for (a, _) in net.edges(f) {
            faces_at.entry(a).or_default().push(f);
        }
    }
    loop {
        // A flat face that touches just one facet, and goes on smoothly into
        // another flat one, is itself a piece of something curved, such as a
        // thread. A slanted cut crosses several facets.
        let mut chords: HashMap<(usize, usize), usize> = HashMap::new();
        for (f, r) in of.iter().enumerate().filter_map(|(f, r)| Some((f, (*r)?))) {
            for (a, b) in net.edges(f).filter(|(a, b)| !rounds[r].along(net.p(*a), net.p(*b))) {
                *chords.entry((r, net.beyond(a, b))).or_default() += 1;
            }
        }
        let piece = |r: usize, g: usize| of[g].is_none() && chords[&(r, g)] < 2 && net.edges(g).any(|(a, b)| {
            let h = net.beyond(a, b);
            of[h].is_none() && net.near(g, h)
        });
        let mut wrong = Vec::new();
        for f in 0..of.len() {
            let Some(r) = of[f] else { continue };
            let bad = net.edges(f).any(|(a, b)| {
                let g = net.beyond(a, b);
                let (pa, pb) = (net.p(a), net.p(b));
                if of[g] == Some(r) || rounds[r].along(pa, pb) {
                    return false;
                }
                match net.arc(&rounds[r], f, (g, of[g].map(|g| &rounds[g])), pa, pb) {
                    None => true,
                    Some(Curve::Arc { long, short, .. }) => (long != short || rounds[r].tube > 0.0) && piece(r, g),
                    Some(Curve::Free(_)) => piece(r, g),
                    Some(Curve::Line) => false,
                }
            });
            if bad {
                wrong.push(f);
            }
        }
        let mut moved = HashMap::new();
        for (v, faces) in &faces_at {
            let mut here: Vec<Result<usize, usize>> = faces.iter().map(|f| of[*f].ok_or(*f)).collect();
            here.sort_unstable();
            here.dedup();
            if here[0].is_err() {
                continue;
            }
            let surfaces: Vec<Surface> = here.iter().map(|s| match s {
                Ok(r) => net.surface(0, Some(&rounds[*r])),
                Err(f) => net.surface(*f, None),
            }).collect();
            match meeting(&surfaces, net.p(*v)) {
                Some(p) => {
                    moved.insert(*v, p);
                }
                None => wrong.extend(faces.iter().filter(|f| of[**f].is_some_and(|r| rounds[r].off(net.p(*v)).abs() > ON))),
            }
        }
        if wrong.is_empty() {
            return moved;
        }
        let mut hit: Vec<usize> = wrong.iter().filter_map(|f| of[*f].take()).collect();
        hit.sort_unstable();
        hit.dedup();
        let members = members(rounds, of);
        for r in hit {
            let own = &members[r];
            own.iter().for_each(|f| of[*f] = None);
            for piece in net.pieces(own).into_iter().filter(|p| p.len() >= FEW) {
                piece.iter().for_each(|i| of[*i] = Some(rounds.len()));
                rounds.push(rounds[r]);
            }
        }
    }
}
