//! Linkages whose motion is not a plain ratio: the four-bar linkage, the
//! crank and slider, and followers that ride on a cam. Each works out where
//! the driven joints stand for every degree of the driver, as a table.

use std::f64::consts::TAU;

use glam::{DMat4, DVec2, DVec3};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::mechanisms::Piece;
use crate::mesh::Solid;
use crate::{KernelError, Result, TriMesh, positive};

/// Table entries for one turn of the driver: one per degree.
pub const STEPS: usize = 360;
/// Space between bars stacked on a pin, mm.
const GAP: f64 = 0.2;

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

fn ring(cx: f64, cy: f64, r: f64) -> Vec<Vec2> {
    (0..32).map(|i| {
        let a = TAU * f64::from(i) / 32.0;
        Vec2::new(cx + r * a.cos(), cy + r * a.sin())
    }).collect()
}

fn pull(cs: &CrossSection, height: f64) -> Manifold {
    Manifold::extrude(&cs.to_polygons(), height, 0, 0.0, Vec2::new(1.0, 1.0))
}

fn hole(x: f64, d: f64) -> CrossSection {
    CrossSection::new(vec![ring(x, 0.0, d / 2.0)])
}

/// A flat bar with round ends and a pin hole at each: from the origin
/// along +X.
fn bar(length: f64, width: f64, hole_d: f64) -> CrossSection {
    let mut pts = ring(0.0, 0.0, width / 2.0);
    pts.extend(ring(length, 0.0, width / 2.0));
    CrossSection::hull_points(&pts).difference(&hole(0.0, hole_d)).difference(&hole(length, hole_d))
}

fn piece(name: &str, solid: Manifold, pos: [f64; 3], turn_deg: f64) -> Result<Piece> {
    Ok(Piece { name: name.into(), solid: Solid::checked(solid)?, pos, turn_deg, joint: None, ratio: None, curve: Vec::new(), parent: None })
}

/// Angles in degrees, one per step and one more for the full turn, split
/// into whole turns per turn of the driver and the part that repeats.
fn repeating(raw: &[f64]) -> (f64, Vec<f64>) {
    let mut smooth = vec![0.0; raw.len()];
    for i in 1..raw.len() {
        let step = (raw[i] - raw[i - 1] + 180.0).rem_euclid(360.0) - 180.0;
        smooth[i] = smooth[i - 1] + step;
    }
    let turns = (smooth[raw.len() - 1] / 360.0).round();
    let per_step = 360.0 / (raw.len() - 1) as f64;
    (turns, smooth[..raw.len() - 1].iter().enumerate().map(|(i, v)| v - turns * per_step * i as f64).collect())
}

fn sizes(width: f64, thickness: f64, pin: f64) -> Result<(f64, f64, f64)> {
    let (w, t, pin) = (positive("width", width)?, positive("thickness", thickness)?, positive("pin_diameter", pin)?);
    if pin + 0.4 > w - 2.4 {
        return bad("the bars are too narrow for the pin: make `width` at least the pin diameter plus 3 mm");
    }
    Ok((w, t, pin + 0.4))
}

/// The sizes of a four-bar linkage, between pin centres, and of its bars.
#[derive(Clone, Copy, Debug)]
pub struct Bars {
    pub crank: f64,
    pub coupler: f64,
    pub rocker: f64,
    pub ground: f64,
    pub width: f64,
    pub thickness: f64,
    pub pin: f64,
    /// A point on the coupler, with a hole for a pen: how far along from the
    /// crank's pin, and how far to the left of that line.
    pub pen: Option<[f64; 2]>,
}

/// What a four-bar linkage does.
pub struct FourBar {
    pub pieces: Vec<Piece>,
    /// How far the rocker swings, degrees. 360 when it goes all the way round.
    pub rocker_swing: f64,
    /// Where the pen goes, one point per degree of the crank, seen from the
    /// crank's pivot.
    pub path: Vec<[f64; 2]>,
    /// The bars are held from below and from above, by a frame around them.
    pub framed: bool,
}

/// Where the crank's pin, the rocker's pin and the pen stand when the crank
/// is at `degrees`. `None` when the bars do not reach.
pub fn four_bar_at(bars: &Bars, degrees: f64) -> Option<[DVec2; 3]> {
    let (b, c) = (bars.coupler, bars.rocker);
    let post = DVec2::new(bars.ground, 0.0);
    let bp = DVec2::from_angle(degrees.to_radians()) * bars.crank;
    let f = (post - bp).length();
    if f > b + c - 1e-9 || f < (b - c).abs() + 1e-9 || f < 1e-9 {
        return None;
    }
    let u = (post - bp) / f;
    let along = (b * b + f * f - c * c) / (2.0 * f);
    let cp = bp + u * along + u.perp() * (b * b - along * along).max(0.0).sqrt();
    let way = (cp - bp) / b;
    let pen = bars.pen.map_or(bp, |[x, y]| bp + way * x + way.perp() * y);
    Some([bp, cp, pen])
}

/// How near a stretch from `a` to `b` comes to a point.
fn nearest(a: DVec2, b: DVec2, p: DVec2) -> f64 {
    let d = b - a;
    let s = if d.length_squared() < 1e-12 { 0.0 } else { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) };
    (a + d * s - p).length()
}

/// The coupler: a bar, with an arm to the pen from both pins.
fn coupler_shape(b: f64, w: f64, hole_d: f64, pen: Option<[f64; 2]>) -> CrossSection {
    let plain = bar(b, w, hole_d);
    let Some([x, y]) = pen else { return plain };
    let end = |x: f64, y: f64| ring(x, y, w / 2.0);
    let arm = |from: f64| {
        let mut pts = end(from, 0.0);
        pts.extend(end(x, y));
        CrossSection::hull_points(&pts)
    };
    let holes = [hole(0.0, hole_d), hole(b, hole_d), CrossSection::new(vec![ring(x, y, hole_d / 2.0)])];
    holes.iter().fold(plain.union(&arm(0.0)).union(&arm(b)), |s, h| s.difference(h))
}

/// A four-bar linkage lying flat: a ground bar, a crank that turns all the
/// way round, a coupler and a rocker, with pin holes at the pivots. The
/// crank's pivot is at the origin and the rocker's at (ground, 0).
///
/// With the ground bar the shortest of the four, both cranks go all the way
/// round. Then, and whenever a bar would run through a pivot, the crank is
/// held from below and the rocker from above, by two arms that are joined
/// outside the reach of the bars.
pub fn four_bar(bars: &Bars) -> Result<FourBar> {
    let (a, b, c, d) = (positive("crank", bars.crank)?, positive("coupler", bars.coupler)?, positive("rocker", bars.rocker)?, positive("ground", bars.ground)?);
    let (w, t, hole_d) = sizes(bars.width, bars.thickness, bars.pin)?;
    if let Some([x, y]) = bars.pen {
        let p = DVec2::new(x, y);
        if !p.is_finite() || p.length() > 5000.0 {
            return bad("the point on the coupler is too far away");
        }
        if p.length().min(p.distance(DVec2::new(b, 0.0))) < hole_d + 2.0 {
            return bad(format!("the point on the coupler is too close to one of its pins: keep {:.1} mm from both", hole_d + 2.0));
        }
    }
    let post = DVec2::new(d, 0.0);
    let (mut rocker_at, mut coupler_at, mut path) = (Vec::with_capacity(STEPS + 1), Vec::with_capacity(STEPS + 1), Vec::new());
    let (mut nearest_post, mut left, mut right) = (f64::MAX, 0.0f64, d);
    for i in 0..=STEPS {
        let Some([bp, cp, pen]) = four_bar_at(bars, 360.0 * i as f64 / STEPS as f64) else {
            return bad("with these lengths the crank cannot turn all the way round: the shortest and the longest bar together must be shorter than the other two together, and the shortest must be the crank, or the ground bar when both are to go round");
        };
        rocker_at.push((cp - post).to_angle().to_degrees());
        coupler_at.push((cp - bp).to_angle().to_degrees());
        nearest_post = nearest_post.min(nearest(bp, cp, post));
        if bars.pen.is_some() {
            nearest_post = nearest_post.min(nearest(bp, pen, post)).min(nearest(cp, pen, post));
            if i < STEPS {
                path.push(pen.to_array());
            }
        }
        for p in [bp, cp, pen] {
            (left, right) = (left.min(p.x), right.max(p.x));
        }
    }
    let (rocker_turns, rocker_curve) = repeating(&rocker_at);
    let (coupler_turns, coupler_curve) = repeating(&coupler_at);
    let layer = t + GAP;
    // The rocker shares the crank's level when the two can never meet;
    // otherwise it rides above the coupler, on a post of the ground bar, or
    // under an arm of the frame when something sweeps over the post.
    let level = a + c + w + 0.5 < d;
    let framed = !level && (a + w + 0.5 > d || nearest_post < w + 0.5);
    let rocker_z = if level { layer } else { 3.0 * layer };
    let disc = |x: f64| ring(x, 0.0, w / 2.0);
    let strip = |from: f64, to: f64| CrossSection::hull_points(&[disc(from), disc(to)].concat());
    let mut pieces = Vec::new();
    let mut upper = None;
    let ground_solid = if framed {
        // The column stands beyond the nearer end of what the bars reach.
        let (near, far) = if -left <= right - d { (left - w - 1.0, left - 2.0 * w - 1.0) } else { (right + w + 1.0, right + 2.0 * w + 1.0) };
        let screws = hole(near, hole_d).union(&hole(far, hole_d));
        let arm = |to: f64| strip(far, to).difference(&screws).difference(&hole(to, hole_d));
        upper = Some(piece("Upper arm", pull(&arm(d), t), [0.0, 0.0, rocker_z + layer], 0.0)?);
        pull(&arm(0.0), t).union(&pull(&strip(near, far).difference(&screws), rocker_z + layer))
    } else {
        let base = pull(&bar(d, w, hole_d), t);
        if level { base } else { base.union(&pull(&CrossSection::new(vec![disc(d)]).difference(&hole(d, hole_d)), rocker_z - GAP)) }
    };
    let z_axis = [0.0, 0.0, 1.0];
    let mut crank_piece = piece("Crank", pull(&bar(a, w, hole_d), t), [0.0, 0.0, layer], 0.0)?;
    crank_piece.joint = Some(([0.0; 3], z_axis, false));
    let mut coupler_piece = piece("Coupler", pull(&coupler_shape(b, w, hole_d, bars.pen), t), [a, 0.0, 2.0 * layer], coupler_at[0])?;
    coupler_piece.joint = Some(([a, 0.0, 0.0], z_axis, false));
    // It is carried by the crank, so the crank's own turn comes off.
    coupler_piece.ratio = Some(coupler_turns - 1.0);
    coupler_piece.curve = coupler_curve;
    coupler_piece.parent = Some(0);
    let round = rocker_turns != 0.0;
    let mut rocker_piece = piece(if round { "Second crank" } else { "Rocker" }, pull(&bar(c, w, hole_d), t), [d, 0.0, rocker_z], rocker_at[0])?;
    rocker_piece.joint = Some(([d, 0.0, 0.0], z_axis, false));
    rocker_piece.ratio = Some(rocker_turns);
    let swing = if round { 360.0 } else { rocker_curve.iter().copied().fold(f64::MIN, f64::max) - rocker_curve.iter().copied().fold(f64::MAX, f64::min) };
    rocker_piece.curve = rocker_curve;
    pieces.extend([crank_piece, coupler_piece, rocker_piece, piece("Ground bar", ground_solid, [0.0; 3], 0.0)?]);
    pieces.extend(upper);
    Ok(FourBar { pieces, rocker_swing: swing, path, framed })
}

/// A crank and slider lying flat: a crank at the origin, a connecting rod
/// and a block that slides along X between two rails of the base. The
/// block travels twice the crank length.
pub fn crank_slider(crank: f64, rod: f64, width: f64, thickness: f64, pin: f64) -> Result<Vec<Piece>> {
    let (a, l) = (positive("crank", crank)?, positive("rod", rod)?);
    let (w, t, hole_d) = sizes(width, thickness, pin)?;
    let block = 2.0 * w;
    if l < 2.0 * a + 1.5 * w + 1.0 {
        return bad(format!("the rod is too short: the block would run into the crank. Make it at least {:.1} mm", 2.0 * a + 1.5 * w + 1.0));
    }
    let reach = |th: f64| a * th.cos() + (l * l - (a * th.sin()).powi(2)).sqrt();
    let (mut rod_at, mut travel) = (Vec::with_capacity(STEPS + 1), Vec::with_capacity(STEPS));
    for i in 0..=STEPS {
        let th = TAU * i as f64 / STEPS as f64;
        rod_at.push((-a * th.sin()).atan2(reach(th) - a * th.cos()).to_degrees());
        if i < STEPS {
            travel.push(reach(th) - (a + l));
        }
    }
    let (rod_turns, rod_curve) = repeating(&rod_at);
    let layer = t + GAP;
    let z_axis = [0.0, 0.0, 1.0];
    let mut crank_piece = piece("Crank", pull(&bar(a, w, hole_d), t), [0.0, 0.0, layer], 0.0)?;
    crank_piece.joint = Some(([0.0; 3], z_axis, false));
    let mut rod_piece = piece("Connecting rod", pull(&bar(l, w, hole_d), t), [a, 0.0, 2.0 * layer], 0.0)?;
    rod_piece.joint = Some(([a, 0.0, 0.0], z_axis, false));
    rod_piece.ratio = Some(rod_turns - 1.0);
    rod_piece.curve = rod_curve;
    rod_piece.parent = Some(0);
    let block_cs = CrossSection::square_vec2(Vec2::new(block, w), true).difference(&hole(0.0, hole_d));
    let mut block_piece = piece("Slider block", pull(&block_cs, t), [a + l, 0.0, layer], 0.0)?;
    block_piece.joint = Some(([a + l, 0.0, 0.0], [1.0, 0.0, 0.0], true));
    block_piece.ratio = Some(0.0);
    block_piece.curve = travel;
    // The base: a plate with the crank's pivot and two rails for the block.
    let (rail, clear) = (2.0, 0.3);
    let wide = w + 2.0 * (rail + clear);
    let (from, to) = (-wide / 2.0, l + a + block / 2.0 + 2.0);
    let plate = CrossSection::square_vec2(Vec2::new(to - from, wide), true).translate(Vec2::new((from + to) / 2.0, 0.0)).difference(&hole(0.0, hole_d));
    let rails_from = l - a - block / 2.0 - 1.0;
    let mut base = pull(&plate, t);
    for side in [-1.0, 1.0] {
        let strip = CrossSection::square_vec2(Vec2::new(to - rails_from, rail), true).translate(Vec2::new((rails_from + to) / 2.0, side * (w / 2.0 + clear + rail / 2.0)));
        base = base.union(&pull(&strip, layer + t));
    }
    Ok(vec![crank_piece, rod_piece, block_piece, piece("Base", base, [0.0; 3], 0.0)?])
}

/// What a follower touches its cam with.
#[derive(Clone, Copy, Debug)]
pub enum Touch {
    /// A flat face of this width, mm.
    Face(f64),
    /// A roller of this diameter, with this much room round its pin, mm.
    Roller(f64, f64),
}

/// A follower for a cam.
pub struct Follower {
    pub solid: Solid,
    /// The roller, and where its middle stands.
    pub roller: Option<(Solid, DVec3)>,
    /// How far from straight ahead the cam pushes the roller at worst: when
    /// it turns forward, and when it turns backward.
    pub push_deg: Option<[f64; 2]>,
    /// The slide direction, a unit vector square to the cam's axis.
    pub direction: DVec3,
    /// Movement of the follower for each degree the cam turns, mm.
    pub curve: Vec<f64>,
    /// Furthest minus nearest position, mm.
    pub lift: f64,
}

/// A motion that repeats every turn, from a few points of it: degrees and
/// the value there. `between` says how it gets from one to the next: `stop`
/// comes to rest at each, `through` does not, `straight` moves evenly.
/// Returns the value at every half degree.
pub fn motion_curve(points: &[[f64; 2]], between: &str) -> Result<Vec<f64>> {
    let bad = |s: &str| Err(crate::KernelError::InvalidDimension(s.into()));
    if points.len() < 2 {
        return bad("`points` needs at least two points of the curve, as [[angle, value], …]");
    }
    if points.iter().flatten().any(|v| !v.is_finite() || v.abs() > 1e6) || points.iter().any(|p| !(0.0..=360.0).contains(&p[0])) {
        return bad("the angles in `points` are 0 to 360 degrees");
    }
    let mut p = points.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]));
    // 0 and 360 are the same place.
    if p.len() > 1 && p[0][0] == 0.0 && p[p.len() - 1][0] == 360.0 {
        let last = p.pop().unwrap_or_default();
        if (last[1] - p[0][1]).abs() > 1e-9 {
            return bad("the values in `points` at 0 and 360 degrees must be the same: the curve repeats every turn");
        }
    }
    if p.windows(2).any(|w| w[1][0] - w[0][0] < 0.01) {
        return bad("two of the `points` have the same angle");
    }
    let n = p.len();
    if n < 2 {
        return Ok(vec![p[0][1]; 720]);
    }
    let gap = |i: usize| (p[(i + 1) % n][0] - p[i][0]).rem_euclid(360.0);
    let slope = |i: usize| (p[(i + 1) % n][1] - p[i][1]) / gap(i);
    // Slopes that never overshoot a point: none at a top, a foot or a dwell.
    let tangent: Vec<f64> = (0..n)
        .map(|i| {
            let (before, after) = (slope((i + n - 1) % n), slope(i));
            let (h, k) = (gap((i + n - 1) % n), gap(i));
            if before * after <= 0.0 { 0.0 } else { 3.0 * (h + k) / ((2.0 * k + h) / before + (k + 2.0 * h) / after) }
        })
        .collect();
    let mut out = Vec::with_capacity(720);
    for step in 0..720 {
        let x = f64::from(step) * 0.5;
        // The last point at or before x, going round.
        let i = p.iter().rposition(|q| q[0] <= x).unwrap_or(n - 1);
        let (len, t) = (gap(i), (x - p[i][0]).rem_euclid(360.0) / gap(i));
        let (a, b) = (p[i][1], p[(i + 1) % n][1]);
        let v = match between {
            "straight" => a + (b - a) * t,
            // Speed and push both start and end at nothing.
            "stop" => a + (b - a) * (t - (std::f64::consts::TAU * t).sin() / std::f64::consts::TAU),
            "through" => {
                let (t2, t3) = (t * t, t * t * t);
                (2.0 * t3 - 3.0 * t2 + 1.0) * a + (t3 - 2.0 * t2 + t) * len * tangent[i] + (3.0 * t2 - 2.0 * t3) * b + (t3 - t2) * len * tangent[(i + 1) % n]
            }
            other => return bad(&format!("`between` is stop, through or straight, not `{other}`")),
        };
        out.push((v * 1e6).round() / 1e6);
    }
    Ok(out)
}

/// A bar that rides on a cam and slides along `direction`. `cam` is the
/// cam's mesh in the world with its joint at zero; `origin` and `axis` are
/// the line it turns about. The bar is `length` long. Where it touches it has
/// a flat face, as thick as the cam, or a roller on a pin.
pub fn cam_follower(cam: &TriMesh, origin: DVec3, axis: DVec3, direction: DVec3, touch: Touch, length: f64) -> Result<Follower> {
    let length = positive("length", length)?;
    let half = match touch {
        Touch::Face(width) => positive("width", width)? / 2.0,
        Touch::Roller(wide, clearance) => {
            if !(6.0..=100.0).contains(&wide) || !(0.0..=1.0).contains(&clearance) {
                return bad("the roller is 6 to 100 mm wide, and its `clearance` 0 to 1 mm");
            }
            wide / 2.0
        }
    };
    let k = axis.try_normalize().ok_or_else(|| KernelError::InvalidDimension("the cam's joint has no axis".into()))?;
    let Some(e1) = (direction - k * direction.dot(k)).try_normalize() else {
        return bad("`direction` runs along the cam's shaft; the follower has to push from the side");
    };
    let e2 = k.cross(e1);
    let flat: Vec<(f64, f64)> = cam.positions.iter().map(|p| {
        let v = DVec3::from_array(*p) - origin;
        (v.dot(e1), v.dot(e2))
    }).collect();
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for p in &cam.positions {
        let h = (DVec3::from_array(*p) - origin).dot(k);
        lo = lo.min(h);
        hi = hi.max(h);
    }
    if flat.is_empty() || hi - lo < 1e-6 {
        return bad("the cam has no thickness along its shaft");
    }
    let mut reach = Vec::with_capacity(STEPS);
    let mut turned = vec![(0.0, 0.0); flat.len()];
    for step in 0..STEPS {
        let (sin, cos) = (TAU * step as f64 / STEPS as f64).sin_cos();
        for (to, from) in turned.iter_mut().zip(&flat) {
            *to = (from.0 * cos - from.1 * sin, from.0 * sin + from.1 * cos);
        }
        let mut best = f64::MIN;
        for tri in &cam.tris {
            for e in 0..3 {
                let (p, q) = (turned[tri[e] as usize], turned[tri[(e + 1) % 3] as usize]);
                // The stretch of this edge that lies under the follower's face.
                let (mut t0, mut t1) = (0.0f64, 1.0f64);
                let ds = q.1 - p.1;
                if ds.abs() < 1e-12 {
                    if p.1.abs() > half {
                        continue;
                    }
                } else {
                    let (x, y) = ((-half - p.1) / ds, (half - p.1) / ds);
                    t0 = t0.max(x.min(y));
                    t1 = t1.min(x.max(y));
                    if t0 > t1 {
                        continue;
                    }
                }
                let at = |t: f64| p.0 + (q.0 - p.0) * t;
                let Touch::Roller(..) = touch else {
                    best = best.max(at(t0)).max(at(t1));
                    continue;
                };
                // Where the middle of the roller stands when it touches this
                // edge: at one of its ends, or flat along it.
                for end in [p, q] {
                    if end.1.abs() <= half {
                        best = best.max(end.0 + (half * half - end.1 * end.1).sqrt());
                    }
                }
                let long = (q.0 - p.0).hypot(ds);
                if ds.abs() > 1e-9 * long {
                    let (sin, cos) = ((q.0 - p.0) / long, ds.abs() / long);
                    let t = (half * sin * ds.signum() - p.1) / ds;
                    if (0.0..=1.0).contains(&t) {
                        best = best.max(at(t) + half * cos);
                    }
                }
            }
        }
        if best <= 0.0 {
            return bad("the cam does not reach the follower on that side of its shaft");
        }
        reach.push(best);
    }
    let rest = reach[0];
    let lift = reach.iter().copied().fold(f64::MIN, f64::max) - reach.iter().copied().fold(f64::MAX, f64::min);
    let place = DMat4::from_cols(e1.extend(0.0), e2.extend(0.0), k.extend(0.0), (origin + k * lo).extend(1.0));
    let curve = reach.iter().map(|r| r - rest).collect();
    let (front, thick) = (rest + 0.05, hi - lo);
    let solid = |m: Manifold| Ok::<_, KernelError>(Solid::checked(m)?.transformed(&place));
    Ok(match touch {
        Touch::Face(_) => {
            let bar = Manifold::cube(Vec3::new(length, 2.0 * half, thick), false).translate(Vec3::new(front, -half, 0.0));
            Follower { solid: solid(bar)?, roller: None, direction: e1, curve, lift, push_deg: None }
        }
        Touch::Roller(wide, clearance) => {
            let (bar, ring) = crate::cams::roller_on_bar(front, wide, thick, length, clearance);
            let ring = solid(ring.translate(Vec3::new(front, 0.0, 0.0)))?;
            // It pushes only while the follower rises.
            let steep = |way: f64| (0..STEPS).map(|i| {
                let rise = (reach[(i + 2) % STEPS] - reach[(i + STEPS - 2) % STEPS]) / 4f64.to_radians();
                (way * rise / reach[i]).atan().to_degrees()
            }).fold(0.0, f64::max);
            let push = [steep(1.0), steep(-1.0)];
            Follower { solid: solid(bar)?, roller: Some((ring, origin + e1 * front)), direction: e1, curve, lift, push_deg: Some(push) }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crank_rocker_closes_at_every_angle() {
        let fb = four_bar(&lengths(20.0, 60.0, 45.0, 65.0)).unwrap();
        assert_eq!(fb.pieces.len(), 4);
        let (coupler, rocker) = (&fb.pieces[1], &fb.pieces[2]);
        assert_eq!(coupler.ratio, Some(-1.0), "the coupler rocks, so the crank's turn comes off whole");
        assert_eq!(rocker.ratio, Some(0.0));
        assert!(fb.rocker_swing > 20.0 && fb.rocker_swing < 120.0, "swing {}", fb.rocker_swing);
        // The loop closes: crank end + coupler = rocker pivot + rocker.
        for i in [0usize, 45, 123, 200, 359] {
            let th = (i as f64).to_radians();
            let b = DVec2::new(20.0 * th.cos(), 20.0 * th.sin());
            let c = b + DVec2::from_angle((coupler.turn_deg + coupler.curve[i]).to_radians()) * 60.0;
            let c2 = DVec2::new(65.0, 0.0) + DVec2::from_angle((rocker.turn_deg + rocker.curve[i]).to_radians()) * 45.0;
            assert!((c - c2).length() < 1e-6, "open by {} at {i}", (c - c2).length());
        }
        assert!(four_bar(&lengths(50.0, 30.0, 30.0, 40.0)).is_err(), "a crank that cannot go round is refused");
    }

    fn lengths(crank: f64, coupler: f64, rocker: f64, ground: f64) -> Bars {
        Bars { crank, coupler, rocker, ground, width: 8.0, thickness: 4.0, pin: 3.0, pen: None }
    }

    #[test]
    fn a_short_ground_bar_makes_two_cranks_that_go_round() {
        let fb = four_bar(&lengths(50.0, 45.0, 55.0, 20.0)).unwrap();
        assert!(fb.framed && fb.pieces.len() == 5 && fb.rocker_swing == 360.0);
        assert_eq!((fb.pieces[1].ratio, fb.pieces[2].ratio), (Some(0.0), Some(1.0)), "all go round with the crank");
        assert_eq!(fb.pieces[2].name, "Second crank");
        // The frame stands clear of everything that turns.
        let ground = fb.pieces[3].solid.mesh().report();
        assert!(ground.is_printable() && ground.size[0] > 50.0 + 8.0);
    }

    /// The pen of this linkage draws a line that is straight for a good part
    /// of the turn: crank 1, coupler and rocker 2.5, ground 2, pen at 5.
    #[test]
    fn the_pen_draws_the_straight_line_of_hoecken() {
        let fb = four_bar(&Bars { pen: Some([100.0, 0.0]), ..lengths(20.0, 50.0, 50.0, 40.0) }).unwrap();
        assert_eq!(fb.path.len(), STEPS);
        let flat: Vec<[f64; 2]> = (0..STEPS).filter(|i| (100..=260).contains(i)).map(|i| fb.path[i]).collect();
        let (lo, hi) = flat.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
        let long = flat.iter().map(|p| p[0]).fold(f64::MIN, f64::max) - flat.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
        assert!(hi - lo < 0.01 * long && long > 50.0, "{} over {long}", hi - lo);
        assert!(four_bar(&Bars { pen: Some([1.0, 1.0]), ..lengths(20.0, 50.0, 50.0, 40.0) }).is_err());
    }

    #[test]
    fn a_slider_travels_twice_the_crank() {
        let pieces = crank_slider(10.0, 45.0, 8.0, 4.0, 3.0).unwrap();
        let travel = &pieces[2].curve;
        assert_eq!(travel.len(), STEPS);
        assert!(travel[0].abs() < 1e-9 && (travel[180] + 20.0).abs() < 1e-9, "at half a turn the block is back by the stroke");
        assert!(crank_slider(10.0, 20.0, 8.0, 4.0, 3.0).is_err());
    }

    #[test]
    fn a_follower_rides_an_eccentric_disc() {
        let cam = crate::mechanisms::cam("eccentric", 10.0, 6.0, 1, 5.0, 3.0).unwrap().mesh();
        let f = cam_follower(&cam, DVec3::ZERO, DVec3::Z, DVec3::X, Touch::Face(4.0), 30.0).unwrap();
        // A disc of radius 13 set 3 off centre: the face moves as 3 cos.
        assert!((f.lift - 6.0).abs() < 0.05, "lift {}", f.lift);
        assert!((f.curve[180] + 6.0).abs() < 0.05 && (f.curve[90] + 3.0).abs() < 0.2);
        assert!(cam_follower(&cam, DVec3::ZERO, DVec3::Z, DVec3::Z, Touch::Face(4.0), 30.0).is_err());
    }
}
