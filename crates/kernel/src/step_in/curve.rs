//! Curves and surfaces of a STEP file: where they are at a parameter, and the
//! parameter of a point on them.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use glam::{DVec2, DVec3, DVec4};

/// A rational spline through one direction.
#[derive(Clone, Debug)]
pub struct Basis {
    pub degree: usize,
    pub knots: Vec<f64>,
}

impl Basis {
    pub fn new(degree: usize, knots: Vec<f64>, poles: usize) -> Option<Basis> {
        let good = (1..=25).contains(&degree) && poles > degree && knots.len() == poles + degree + 1 && knots.windows(2).all(|k| k[0] <= k[1]) && knots[degree] < knots[poles];
        good.then_some(Basis { degree, knots })
    }
    fn poles(&self) -> usize {
        self.knots.len() - self.degree - 1
    }
    pub fn range(&self) -> (f64, f64) {
        (self.knots[self.degree], self.knots[self.poles()])
    }
    /// The first pole that counts at `t`.
    fn span(&self, t: f64) -> usize {
        let k = self.knots.partition_point(|k| *k <= t);
        k.clamp(self.degree + 1, self.poles()) - 1 - self.degree
    }
    fn at(&self, t: f64, first: usize, pole: impl Fn(usize) -> DVec4) -> DVec4 {
        let (p, k) = (self.degree, first + self.degree);
        let mut d = [DVec4::ZERO; 26];
        for (j, d) in d.iter_mut().enumerate().take(p + 1) {
            *d = pole(first + j);
        }
        for r in 1..=p {
            for j in (r..=p).rev() {
                let (a, b) = (self.knots[j + k - p], self.knots[j + 1 + k - r]);
                let s = if b > a { (t - a) / (b - a) } else { 0.0 };
                d[j] = d[j - 1] * (1.0 - s) + d[j] * s;
            }
        }
        d[p]
    }
    /// Where the pieces begin and end.
    pub fn breaks(&self) -> Vec<f64> {
        let mut all = self.knots[self.degree..=self.poles()].to_vec();
        all.dedup();
        all
    }
    /// Values to look at: some in every piece, but no more than is useful.
    fn samples(&self) -> Vec<f64> {
        let breaks = self.breaks();
        let each = (self.degree + 2).min((600 / breaks.len()).max(1));
        let mut all: Vec<f64> = breaks.windows(2).flat_map(|w| (0..each).map(move |i| w[0] + (w[1] - w[0]) * i as f64 / each as f64)).collect();
        all.extend(breaks.last());
        all
    }
}

fn flat(p: DVec4) -> DVec3 {
    p.truncate() / p.w
}

#[derive(Clone, Debug)]
pub enum Curve {
    Line { at: DVec3, way: DVec3 },
    /// Circle and ellipse.
    Round { at: DVec3, x: DVec3, y: DVec3 },
    Hyperbola { at: DVec3, x: DVec3, y: DVec3 },
    Parabola { at: DVec3, x: DVec3, y: DVec3 },
    /// Poles carry their weight in `w`, multiplied in.
    Spline { basis: Basis, poles: Vec<DVec4>, closed: bool },
    Path(Vec<DVec3>),
}

impl Curve {
    pub fn at(&self, t: f64) -> DVec3 {
        match self {
            Curve::Line { at, way } => *at + *way * t,
            Curve::Round { at, x, y } => *at + *x * t.cos() + *y * t.sin(),
            Curve::Hyperbola { at, x, y } => *at + *x * t.cosh() + *y * t.sinh(),
            Curve::Parabola { at, x, y } => *at + *x * (t * t) + *y * (2.0 * t),
            Curve::Spline { basis, poles, closed } => {
                let (a, b) = basis.range();
                let t = if *closed && !(a..=b).contains(&t) { a + (t - a).rem_euclid(b - a) } else { t.clamp(a, b) };
                flat(basis.at(t, basis.span(t), |i| poles[i]))
            }
            Curve::Path(p) => {
                let i = (t.max(0.0) as usize).min(p.len() - 2);
                p[i].lerp(p[i + 1], (t - i as f64).clamp(0.0, 1.0))
            }
        }
    }
    /// After how much it comes round again.
    pub fn period(&self) -> Option<f64> {
        match self {
            Curve::Round { .. } => Some(TAU),
            Curve::Spline { basis, closed: true, .. } => Some(basis.range().1 - basis.range().0),
            Curve::Path(p) if p[0].distance(p[p.len() - 1]) < 1e-9 => Some((p.len() - 1) as f64),
            _ => None,
        }
    }
    /// From where to where it goes, when it has ends.
    pub fn range(&self) -> Option<(f64, f64)> {
        match self {
            Curve::Spline { basis, .. } => Some(basis.range()),
            Curve::Path(p) => Some((0.0, (p.len() - 1) as f64)),
            Curve::Round { .. } => Some((0.0, TAU)),
            _ => None,
        }
    }
    /// Places where its course may change.
    pub fn breaks(&self, from: f64, to: f64) -> Vec<f64> {
        let inside = |t: &f64| *t > from && *t < to;
        match self {
            Curve::Line { .. } => Vec::new(),
            Curve::Spline { basis, closed, .. } => {
                let by = basis.range().1 - basis.range().0;
                let one = basis.breaks();
                let one: Vec<f64> = one.windows(2).flat_map(|w| (0..4).map(move |i| w[0] + (w[1] - w[0]) * f64::from(i) / 4.0)).collect();
                let turns = if *closed { -1..=1 } else { 0..=0 };
                let mut all: Vec<f64> = turns.flat_map(|k| one.iter().map(move |t| t + by * f64::from(k))).filter(inside).collect();
                all.dedup();
                all
            }
            Curve::Path(_) => (from.floor() as i64..=to.ceil() as i64).map(|i| i as f64).filter(inside).collect(),
            Curve::Round { .. } => (1..12).map(|i| from + (to - from) * f64::from(i) / 12.0).collect(),
            _ => (1..8).map(|i| from + (to - from) * f64::from(i) / 8.0).collect(),
        }
    }

    /// The parameter where `miss`, a measure of what is wrong at a point of
    /// the curve, is smallest. `near` is a first guess.
    pub fn nearest(&self, miss: &dyn Fn(DVec3) -> DVec3, near: Option<f64>) -> f64 {
        let guesses: Vec<f64> = match self {
            Curve::Line { .. } => vec![0.0],
            Curve::Round { .. } => (0..24).map(|i| TAU * f64::from(i) / 24.0).collect(),
            Curve::Spline { basis, .. } => basis.samples(),
            Curve::Path(p) => (0..p.len()).map(|i| i as f64).collect(),
            Curve::Hyperbola { .. } | Curve::Parabola { .. } => (-20..=20).map(|i| f64::from(i) / 4.0).collect(),
        };
        let off = |t: f64| miss(self.at(t)).length_squared();
        let fine = |mut t: f64| {
            let h = self.range().map_or(1.0, |r| r.1 - r.0) * 1e-6;
            let mut best = (off(t), t);
            for _ in 0..40 {
                let (r, d) = (miss(self.at(t)), (miss(self.at(t + h)) - miss(self.at(t - h))) / (2.0 * h));
                // At the end of a spline one side stands still.
                let d = if self.period().is_none() && self.range().is_some_and(|(a, b)| t - h < a || t + h > b) { d * 2.0 } else { d };
                let by = r.dot(d) / d.length_squared();
                if !by.is_finite() {
                    break;
                }
                t -= by;
                if self.period().is_none() && let Some((a, b)) = self.range() {
                    t = t.clamp(a, b);
                }
                let now = off(t);
                if now < best.0 {
                    best = (now, t);
                }
                if by.abs() < 1e-13 * (1.0 + t.abs()) || now > 1e3 * best.0 + 1.0 {
                    break;
                }
            }
            best
        };
        if let Some(t) = near {
            let f = fine(t);
            if f.0 < 1e-12 {
                return f.1;
            }
        }
        let mut first: Vec<(f64, f64)> = guesses.into_iter().map(|t| (off(t), t)).collect();
        first.sort_by(|a, b| a.0.total_cmp(&b.0));
        first.truncate(3);
        first.extend(near.map(|t| (0.0, t)));
        first.into_iter().map(|g| fine(g.1)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |b| b.1)
    }

    /// The parameter of a point on it.
    pub fn param(&self, p: DVec3) -> f64 {
        match self {
            Curve::Line { at, way } => (p - *at).dot(*way) / way.length_squared(),
            Curve::Round { at, x, y } => ((p - *at).dot(*y) / y.length_squared()).atan2((p - *at).dot(*x) / x.length_squared()),
            Curve::Hyperbola { at, y, .. } => ((p - *at).dot(*y) / y.length_squared()).asinh(),
            Curve::Parabola { at, y, .. } => (p - *at).dot(*y) / y.length_squared() / 2.0,
            Curve::Spline { .. } => self.nearest(&|q| q - p, None),
            Curve::Path(points) => {
                let on = |i: usize| {
                    let d = points[i + 1] - points[i];
                    let s = ((p - points[i]).dot(d) / d.length_squared().max(1e-300)).clamp(0.0, 1.0);
                    (points[i].lerp(points[i + 1], s).distance_squared(p), i as f64 + s)
                };
                (0..points.len() - 1).map(on).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |b| b.1)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum Surface {
    Plane { at: DVec3, x: DVec3, y: DVec3 },
    /// Cylinder and cone: the angle, and the height along the axis.
    Cone { at: DVec3, x: DVec3, y: DVec3, up: DVec3, radius: f64, slope: f64 },
    Ball { at: DVec3, x: DVec3, y: DVec3, up: DVec3, radius: f64 },
    Ring { at: DVec3, x: DVec3, y: DVec3, up: DVec3, radius: f64, tube: f64 },
    /// A curve pulled along a direction.
    Sweep { curve: Curve, way: DVec3 },
    /// A curve turned about an axis: the angle, and the curve's parameter.
    Turn { curve: Curve, at: DVec3, up: DVec3 },
    Spline(Box<Patch>),
    Offset { base: Box<Surface>, by: f64 },
}

#[derive(Clone, Debug)]
pub struct Patch {
    pub u: Basis,
    pub v: Basis,
    /// Row by row along `v`.
    pub poles: Vec<DVec4>,
    pub closed: [bool; 2],
    /// Sides where all points are one: low and high `u`, low and high `v`.
    pub tips: [bool; 4],
    grid: Vec<(DVec2, DVec3)>,
}

impl Patch {
    pub fn new(u: Basis, v: Basis, poles: Vec<DVec4>) -> Option<Patch> {
        if poles.len() != u.poles() * v.poles() || poles.iter().any(|p| !p.is_finite() || p.w <= 0.0) {
            return None;
        }
        let mut patch = Patch { u, v, poles, closed: [false; 2], tips: [false; 4], grid: Vec::new() };
        let ((u0, u1), (v0, v1)) = (patch.u.range(), patch.v.range());
        let (us, vs) = (patch.u.samples(), patch.v.samples());
        let size = patch.poles.iter().map(|p| flat(*p).distance(flat(patch.poles[0]))).fold(0.0, f64::max);
        let same = |a: DVec3, b: DVec3| a.distance(b) < 1e-6 * size + 1e-9;
        let p = |u: f64, v: f64| patch.at(DVec2::new(u, v));
        let tips = [
            vs.iter().all(|v| same(p(u0, *v), p(u0, v0))),
            vs.iter().all(|v| same(p(u1, *v), p(u1, v0))),
            us.iter().all(|u| same(p(*u, v0), p(u0, v0))),
            us.iter().all(|u| same(p(*u, v1), p(u0, v1))),
        ];
        let closed = [vs.iter().all(|v| same(p(u0, *v), p(u1, *v))), us.iter().all(|u| same(p(*u, v0), p(*u, v1)))];
        // Enough to start from anywhere, and few enough to look through.
        let thin = |all: Vec<f64>| all.iter().copied().step_by(all.len().div_ceil(80)).collect::<Vec<f64>>();
        let (us, vs) = (thin(us), thin(vs));
        let grid = us.iter().flat_map(|u| vs.iter().map(move |v| DVec2::new(*u, *v))).map(|q| (q, patch.at(q))).collect();
        (patch.tips, patch.closed, patch.grid) = (tips, closed, grid);
        Some(patch)
    }
    fn at(&self, q: DVec2) -> DVec3 {
        let n = self.v.poles();
        let (first, other) = (self.u.span(q.x), self.v.span(q.y));
        flat(self.u.at(q.x, first, |i| self.v.at(q.y, other, |j| self.poles[i * n + j])))
    }
}

impl Surface {
    pub fn at(&self, q: DVec2) -> DVec3 {
        let (u, v) = (q.x, q.y);
        match self {
            Surface::Plane { at, x, y } => *at + *x * u + *y * v,
            Surface::Cone { at, x, y, up, radius, slope } => *at + (*x * u.cos() + *y * u.sin()) * (radius + slope * v) + *up * v,
            Surface::Ball { at, x, y, up, radius } => *at + ((*x * u.cos() + *y * u.sin()) * v.cos() + *up * v.sin()) * *radius,
            Surface::Ring { at, x, y, up, radius, tube } => *at + (*x * u.cos() + *y * u.sin()) * (radius + tube * v.cos()) + *up * (tube * v.sin()),
            Surface::Sweep { curve, way } => curve.at(u) + *way * v,
            Surface::Turn { curve, at, up } => {
                let d = curve.at(v) - *at;
                let along = *up * d.dot(*up);
                *at + along + (d - along) * u.cos() + up.cross(d) * u.sin()
            }
            Surface::Spline(p) => {
                let clamp = |t: f64, b: &Basis, closed: bool| {
                    let (lo, hi) = b.range();
                    if closed && !(lo..=hi).contains(&t) { lo + (t - lo).rem_euclid(hi - lo) } else { t.clamp(lo, hi) }
                };
                p.at(DVec2::new(clamp(u, &p.u, p.closed[0]), clamp(v, &p.v, p.closed[1])))
            }
            Surface::Offset { base, by } => base.at(q) + base.normal(q) * *by,
        }
    }

    /// How it runs at a place, along both of its parameters.
    pub fn ways(&self, q: DVec2) -> [DVec3; 2] {
        let h = self.reach() * 1e-5;
        [DVec2::X * h.x, DVec2::Y * h.y].map(|d| {
            // Beyond the edge of a patch there is nothing.
            let (a, b) = (self.at(q - d), self.at(q + d));
            let size = d.length() * 2.0;
            if self.period()[usize::from(d.x == 0.0)].is_none() && self.range().is_some_and(|(lo, hi)| (q - d).cmplt(lo).any() || (q + d).cmpgt(hi).any()) { (b - a) * 2.0 / size } else { (b - a) / size }
        })
    }

    /// Square to it, as the file means it: the first way turned to the second.
    pub fn normal(&self, q: DVec2) -> DVec3 {
        let [a, b] = self.ways(q);
        let n = a.cross(b);
        if n.length_squared() > 1e-18 * a.length_squared() * b.length_squared() + 1e-300 {
            return n.normalize();
        }
        // At a tip look a little beside it.
        let reach = self.reach();
        let [a, b] = [DVec2::new(1e-3, 1e-3), DVec2::new(1e-3, -1e-3), DVec2::new(-1e-3, 1e-3), DVec2::new(-1e-3, -1e-3)].map(|d| self.ways(q + d * reach)).into_iter().max_by(|a, b| a[0].cross(a[1]).length().total_cmp(&b[0].cross(b[1]).length())).unwrap_or([a, b]);
        a.cross(b).normalize_or_zero()
    }

    /// How far its parameters go, roughly.
    fn reach(&self) -> DVec2 {
        match self {
            Surface::Spline(_) => self.range().map_or(DVec2::ONE, |(a, b)| b - a),
            Surface::Sweep { curve, .. } => DVec2::new(curve.range().map_or(1.0, |r| r.1 - r.0), 1.0),
            Surface::Turn { curve, .. } => DVec2::new(1.0, curve.range().map_or(1.0, |r| r.1 - r.0)),
            Surface::Offset { base, .. } => base.reach(),
            _ => DVec2::ONE,
        }
    }
    fn range(&self) -> Option<(DVec2, DVec2)> {
        match self {
            Surface::Spline(p) => Some((DVec2::new(p.u.range().0, p.v.range().0), DVec2::new(p.u.range().1, p.v.range().1))),
            Surface::Offset { base, .. } => base.range(),
            _ => None,
        }
    }

    /// After how much each parameter comes round again.
    pub fn period(&self) -> [Option<f64>; 2] {
        match self {
            Surface::Plane { .. } => [None, None],
            Surface::Cone { .. } | Surface::Ball { .. } => [Some(TAU), None],
            Surface::Ring { .. } => [Some(TAU), Some(TAU)],
            Surface::Sweep { curve, .. } => [curve.period(), None],
            Surface::Turn { curve, .. } => [Some(TAU), curve.period()],
            Surface::Spline(p) => [(p.closed[0], p.u.range()), (p.closed[1], p.v.range())].map(|(c, (a, b))| c.then_some(b - a)),
            Surface::Offset { base, .. } => base.period(),
        }
    }

    /// At a tip one parameter says nothing: which.
    pub fn tip(&self, q: DVec2) -> Option<usize> {
        match self {
            Surface::Cone { radius, slope, .. } => ((radius + slope * q.y).abs() < 1e-5 && *slope != 0.0).then_some(0),
            Surface::Ball { radius, .. } => (radius * q.y.cos().abs() < 1e-5).then_some(0),
            Surface::Turn { curve, at, up } => {
                let d = curve.at(q.y) - *at;
                (d.cross(*up).length() < 1e-5).then_some(0)
            }
            Surface::Spline(p) => {
                let (a, b) = (self.range()?, self.reach() * 1e-6);
                let ends = [q.x - a.0.x, a.1.x - q.x].map(|d| d.abs() < b.x);
                let other = [q.y - a.0.y, a.1.y - q.y].map(|d| d.abs() < b.y);
                if (0..2).any(|i| ends[i] && p.tips[i]) { Some(1) } else { (0..2).any(|i| other[i] && p.tips[2 + i]).then_some(0) }
            }
            Surface::Offset { base, .. } => base.tip(q),
            _ => None,
        }
    }

    /// The tip that closes it beyond `from` along the other parameter than
    /// `axis`, in the direction `way`.
    pub fn beyond(&self, axis: usize, from: f64, way: f64) -> Option<f64> {
        match self {
            Surface::Cone { radius, slope, .. } => Some(-radius / slope).filter(|t| t.is_finite() && (t - from) * way > 0.0),
            Surface::Ball { .. } => Some(FRAC_PI_2 * way),
            Surface::Turn { curve, at, up } => {
                let wide = |t: f64| (curve.at(t) - *at).cross(*up).length();
                let to = match (curve.period(), curve.range()) {
                    (Some(p), _) => from + p * way,
                    (None, Some((a, b))) => if way > 0.0 { b } else { a },
                    _ => from + way * 2.0 * wide(from) / curve.at(1.0).distance(curve.at(0.0)).max(1e-9) * 50.0,
                };
                let n = 2000;
                let t = |i: f64| from + (to - from) * i / f64::from(n);
                (1..=n).map(f64::from).find_map(|i| {
                    let (mut lo, mut hi) = (t(i - 1.0), if i < f64::from(n) { t(i + 1.0) } else { t(i) });
                    if wide(t(i)) > wide(lo) || wide(t(i)) > wide(hi) {
                        return None;
                    }
                    for _ in 0..80 {
                        let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                        if wide(a) < wide(b) { hi = b } else { lo = a }
                    }
                    [(lo + hi) / 2.0, lo, hi].into_iter().find(|t| wide(*t) < 1e-5)
                })
            }
            Surface::Spline(p) => {
                let (lo, hi) = self.range()?;
                let side = usize::from(way > 0.0) + if axis == 0 { 2 } else { 0 };
                let t = [lo, hi][usize::from(way > 0.0)];
                p.tips[side].then_some(if axis == 0 { t.y } else { t.x })
            }
            Surface::Offset { base, .. } => base.beyond(axis, from, way),
            _ => None,
        }
    }

    /// The parameters of a point on it, near to `near` where there is a choice.
    pub fn uv(&self, p: DVec3, near: Option<DVec2>) -> DVec2 {
        let angle = |at: &DVec3, x: &DVec3, y: &DVec3| (p - *at).dot(*y).atan2((p - *at).dot(*x));
        let mut q = match self {
            Surface::Plane { at, x, y } => DVec2::new((p - *at).dot(*x), (p - *at).dot(*y)),
            Surface::Cone { at, x, y, up, .. } => DVec2::new(angle(at, x, y), (p - *at).dot(*up)),
            Surface::Ball { at, x, y, up, .. } => DVec2::new(angle(at, x, y), (p - *at).dot(*up).atan2((p - *at).dot(*x).hypot((p - *at).dot(*y)))),
            Surface::Ring { at, x, y, up, radius, .. } => DVec2::new(angle(at, x, y), (p - *at).dot(*up).atan2((p - *at).dot(*x).hypot((p - *at).dot(*y)) - radius)),
            Surface::Sweep { curve, way } => {
                let w = way.normalize();
                let t = curve.nearest(&|q| (q - p).reject_from_normalized(w), near.map(|n| n.x));
                DVec2::new(t, (p - curve.at(t)).dot(*way) / way.length_squared())
            }
            Surface::Turn { curve, at, up } => {
                let seen = |q: DVec3| DVec3::new((q - *at).cross(*up).length(), (q - *at).dot(*up), 0.0);
                let goal = seen(p);
                let t = curve.nearest(&|q| seen(q) - goal, near.map(|n| n.y));
                let (from, to) = ((curve.at(t) - *at).reject_from_normalized(*up), (p - *at).reject_from_normalized(*up));
                DVec2::new(from.cross(to).dot(*up).atan2(from.dot(to)), t)
            }
            Surface::Spline(patch) => self.find(patch, p, near),
            Surface::Offset { base, .. } => base.uv(p, near),
        };
        if let Some(n) = near {
            for (k, by) in self.period().into_iter().enumerate() {
                if let Some(by) = by {
                    q[k] += ((n[k] - q[k]) / by).round() * by;
                }
            }
        }
        q
    }

    fn find(&self, patch: &Patch, p: DVec3, near: Option<DVec2>) -> DVec2 {
        let (lo, hi) = (DVec2::new(patch.u.range().0, patch.v.range().0), DVec2::new(patch.u.range().1, patch.v.range().1));
        let keep = |q: DVec2| {
            let mut out = q.clamp(lo, hi);
            for k in 0..2 {
                if patch.closed[k] {
                    out[k] = lo[k] + (q[k] - lo[k]).rem_euclid(hi[k] - lo[k]);
                }
            }
            out
        };
        let fine = |q: DVec2| {
            let mut q = keep(q);
            let mut best = (self.at(q).distance_squared(p), q);
            for _ in 0..30 {
                let (r, [a, b]) = (p - self.at(q), self.ways(q));
                let (aa, bb, ab) = (a.length_squared(), b.length_squared(), a.dot(b));
                let (ra, rb) = (r.dot(a), r.dot(b));
                let det = aa * bb - ab * ab;
                let by = if det > 1e-14 * aa * bb { DVec2::new(ra * bb - rb * ab, rb * aa - ra * ab) / det } else if aa > bb { DVec2::new(ra / aa, 0.0) } else { DVec2::new(0.0, rb / bb.max(1e-300)) };
                let mut step = 1.0;
                let was = best.0;
                // Half the way when the whole way makes it worse.
                for _ in 0..6 {
                    let next = keep(q + by * step);
                    let off = self.at(next).distance_squared(p);
                    if off < best.0 {
                        best = (off, next);
                        break;
                    }
                    step /= 2.0;
                }
                if best.0 >= was {
                    break;
                }
                q = best.1;
            }
            best
        };
        if let Some(n) = near {
            let f = fine(n);
            if f.0 < 1e-12 {
                return f.1;
            }
        }
        let mut first: Vec<(f64, DVec2)> = patch.grid.iter().map(|g| (g.1.distance_squared(p), g.0)).collect();
        let few = 4.min(first.len());
        if few < first.len() {
            first.select_nth_unstable_by(few, |a, b| a.0.total_cmp(&b.0));
            first.truncate(few);
        }
        first.extend(near.map(|n| (0.0, n)));
        first.into_iter().map(|g| fine(g.1)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(lo, |b| b.1)
    }
}

/// From one angle to another the short way.
pub fn turn(a: f64, b: f64) -> f64 {
    (b - a + PI).rem_euclid(TAU) - PI
}
