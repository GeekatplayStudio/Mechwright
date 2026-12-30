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

/// What a four-bar linkage does.
pub struct FourBar {
    pub pieces: Vec<Piece>,
    /// How far the rocker swings, degrees. 360 when it goes all the way round.
    pub rocker_swing: f64,
}

/// A four-bar linkage lying flat: a ground bar, a crank that turns all the
/// way round, a coupler and a rocker, with pin holes at the pivots. The
/// lengths are between pin centres. The crank's pivot is at the origin and
/// the rocker's at (ground, 0).
pub fn four_bar(crank: f64, coupler: f64, rocker: f64, ground: f64, width: f64, thickness: f64, pin: f64) -> Result<FourBar> {
    let (a, b, c, d) = (positive("crank", crank)?, positive("coupler", coupler)?, positive("rocker", rocker)?, positive("ground", ground)?);
    let (w, t, hole_d) = sizes(width, thickness, pin)?;
    let dv = DVec2::new(d, 0.0);
    let (mut rocker_at, mut coupler_at) = (Vec::with_capacity(STEPS + 1), Vec::with_capacity(STEPS + 1));
    let mut nearest_post = f64::MAX;
    for i in 0..=STEPS {
        let th = TAU * i as f64 / STEPS as f64;
        let bp = DVec2::new(a * th.cos(), a * th.sin());
        let f = (dv - bp).length();
        if f > b + c - 1e-9 || f < (b - c).abs() + 1e-9 || f < 1e-9 {
            return bad("with these lengths the crank cannot turn all the way round: the shortest and longest bars together must be shorter than the other two together, and the crank must be the shortest");
        }
        let u = (dv - bp) / f;
        let along = (b * b + f * f - c * c) / (2.0 * f);
        let up = (b * b - along * along).max(0.0).sqrt();
        let cp = bp + u * along + u.perp() * up;
        rocker_at.push((cp - dv).to_angle().to_degrees());
        coupler_at.push((cp - bp).to_angle().to_degrees());
        // How close the coupler comes to the rocker's pivot.
        let s = ((dv - bp).dot(cp - bp) / (b * b)).clamp(0.0, 1.0);
        nearest_post = nearest_post.min((bp + (cp - bp) * s - dv).length());
    }
    let (rocker_turns, rocker_curve) = repeating(&rocker_at);
    let (coupler_turns, coupler_curve) = repeating(&coupler_at);
    let layer = t + GAP;
    // The rocker shares the crank's level when the two can never meet;
    // otherwise it rides above the coupler on a post of the ground bar.
    let level = a + c + w + 0.5 < d;
    if !level && (a + w + 0.5 > d || nearest_post < w + 0.5) {
        return bad("with these lengths the bars would pass through each other's pivots: make the ground bar longer, or the bars narrower");
    }
    let rocker_z = if level { layer } else { 3.0 * layer };
    let mut ground_solid = pull(&bar(d, w, hole_d), t);
    if !level {
        let post = CrossSection::new(vec![ring(d, 0.0, w / 2.0)]).difference(&hole(d, hole_d));
        ground_solid = ground_solid.union(&pull(&post, rocker_z - GAP));
    }
    let z_axis = [0.0, 0.0, 1.0];
    let mut crank_piece = piece("Crank", pull(&bar(a, w, hole_d), t), [0.0, 0.0, layer], 0.0)?;
    crank_piece.joint = Some(([0.0; 3], z_axis, false));
    let mut coupler_piece = piece("Coupler", pull(&bar(b, w, hole_d), t), [a, 0.0, 2.0 * layer], coupler_at[0])?;
    coupler_piece.joint = Some(([a, 0.0, 0.0], z_axis, false));
    // It is carried by the crank, so the crank's own turn comes off.
    coupler_piece.ratio = Some(coupler_turns - 1.0);
    coupler_piece.curve = coupler_curve;
    coupler_piece.parent = Some(0);
    let mut rocker_piece = piece("Rocker", pull(&bar(c, w, hole_d), t), [d, 0.0, rocker_z], rocker_at[0])?;
    rocker_piece.joint = Some(([d, 0.0, 0.0], z_axis, false));
    rocker_piece.ratio = Some(rocker_turns);
    let swing = if rocker_turns == 0.0 { rocker_curve.iter().copied().fold(f64::MIN, f64::max) - rocker_curve.iter().copied().fold(f64::MAX, f64::min) } else { 360.0 };
    rocker_piece.curve = rocker_curve;
    let ground_piece = piece("Ground bar", ground_solid, [0.0; 3], 0.0)?;
    Ok(FourBar { pieces: vec![crank_piece, coupler_piece, rocker_piece, ground_piece], rocker_swing: swing })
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

/// A flat-faced follower for a cam.
pub struct Follower {
    pub solid: Solid,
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
/// the line it turns about. The bar is `width` wide where it touches and
/// `length` long, and as thick as the cam.
pub fn cam_follower(cam: &TriMesh, origin: DVec3, axis: DVec3, direction: DVec3, width: f64, length: f64) -> Result<Follower> {
    let (width, length) = (positive("width", width)?, positive("length", length)?);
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
    let half = width / 2.0;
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
                best = best.max(at(t0)).max(at(t1));
            }
        }
        if best <= 0.0 {
            return bad("the cam does not reach the follower on that side of its shaft");
        }
        reach.push(best);
    }
    let rest = reach[0];
    let lift = reach.iter().copied().fold(f64::MIN, f64::max) - reach.iter().copied().fold(f64::MAX, f64::min);
    let bar = Manifold::cube(Vec3::new(length, width, hi - lo), false).translate(Vec3::new(rest + 0.05, -half, lo));
    let place = DMat4::from_cols(e1.extend(0.0), e2.extend(0.0), k.extend(0.0), origin.extend(1.0));
    Ok(Follower { solid: Solid::checked(bar)?.transformed(&place), direction: e1, curve: reach.iter().map(|r| r - rest).collect(), lift })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crank_rocker_closes_at_every_angle() {
        let fb = four_bar(20.0, 60.0, 45.0, 65.0, 8.0, 4.0, 3.0).unwrap();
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
        assert!(four_bar(50.0, 30.0, 30.0, 40.0, 8.0, 4.0, 3.0).is_err(), "a crank that cannot go round is refused");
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
        let f = cam_follower(&cam, DVec3::ZERO, DVec3::Z, DVec3::X, 4.0, 30.0).unwrap();
        // A disc of radius 13 set 3 off centre: the face moves as 3 cos.
        assert!((f.lift - 6.0).abs() < 0.05, "lift {}", f.lift);
        assert!((f.curve[180] + 6.0).abs() < 0.05 && (f.curve[90] + 3.0).abs() < 0.2);
        assert!(cam_follower(&cam, DVec3::ZERO, DVec3::Z, DVec3::Z, 4.0, 30.0).is_err());
    }
}
