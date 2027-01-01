//! Plate cams worked out from the motion they have to make: a height of the
//! follower for every angle, and from it the outline that a roller or a
//! flat face rides on. The outline is checked by riding round it.

use std::f64::consts::TAU;

use glam::DVec2;
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::linkage::motion_curve;
use crate::mechanisms::Piece;
use crate::mesh::Solid;
use crate::{KernelError, Result, positive};

/// What rides on the cam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rides {
    /// A roller of this diameter on a pin, mm.
    Roller(f64),
    /// A flat face, square to its way.
    Flat,
}

/// What is asked for.
#[derive(Clone, Debug)]
pub struct Wanted {
    /// Angle of the cam and height of the follower there, degrees and mm.
    pub points: Vec<[f64; 2]>,
    /// How it gets from one point to the next: see `motion_curve`.
    pub between: String,
    /// From the shaft to the edge where the follower is lowest, mm.
    pub base_radius: f64,
    pub rides: Rides,
    pub thickness: f64,
    pub bore: f64,
    /// Length of the follower, mm.
    pub length: f64,
    /// Room round the pin of the roller, mm a side.
    pub clearance: f64,
}

/// A cam with its outline and what is worth knowing about it.
#[derive(Clone, Debug)]
pub struct Cam {
    /// Seen from above, the shaft at the origin.
    pub outline: Vec<DVec2>,
    /// Height of the follower over its lowest place at each half degree, as
    /// the outline really gives it.
    pub heights: Vec<f64>,
    pub lift: f64,
    /// How far from straight ahead the cam pushes a roller, at worst,
    /// degrees. 0 for a flat face.
    pub push_deg: f64,
    /// Where that is, degrees of the cam.
    pub push_at: f64,
    /// How wide a flat face must be, mm.
    pub face: f64,
    pub widest: f64,
}

/// A wider deviation from the wanted motion than this is refused, mm.
const TRUE_TO: f64 = 0.05;
/// A roller that is pushed more sideways than this jams in its guide.
pub const STEEP_DEG: f64 = 30.0;
/// Between the cam and what rides on it, so that the two parts do not
/// overlap where they touch, mm.
const TOUCH: f64 = 0.02;
/// Between the cam and the bar that runs over it, mm.
const OVER: f64 = 0.5;

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

fn to_section(points: &[DVec2]) -> CrossSection {
    CrossSection::new(vec![points.iter().map(|p| Vec2::new(p.x, p.y)).collect()])
}

fn round(radius: f64) -> CrossSection {
    CrossSection::circle(radius, ((radius * 6.0) as i32).clamp(48, 180))
}

fn box_at(x0: f64, x1: f64, half: f64) -> CrossSection {
    CrossSection::square_vec2(Vec2::new(x1 - x0, 2.0 * half), false).translate(Vec2::new(x0, -half))
}

fn pull(cs: &CrossSection, from: f64, to: f64) -> Manifold {
    Manifold::extrude(&cs.to_polygons(), to - from, 0, 0.0, Vec2::new(1.0, 1.0)).translate(Vec3::new(0.0, 0.0, from))
}

/// The outline for a roller: the way of its middle round the cam, and then
/// its radius further in.
fn under_roller(way: &[f64], roller: f64) -> Option<Vec<DVec2>> {
    let n = way.len() as f64;
    // When the cam has turned by `a`, the follower sees it from `-a`.
    let middle: Vec<DVec2> = way.iter().enumerate().rev().map(|(i, r)| DVec2::from_angle(-TAU * i as f64 / n) * (r + roller)).collect();
    let inner = to_section(&middle).offset(-roller);
    // The piece round the shaft; a wild curve can leave others.
    let polygons = inner.to_polygons();
    let largest = polygons.into_iter().max_by(|a, b| area(a).total_cmp(&area(b)))?;
    Some(largest.iter().map(|p| DVec2::new(p.x, p.y)).collect())
}

fn area(p: &[Vec2]) -> f64 {
    (0..p.len()).map(|i| {
        let q = p[(i + 1) % p.len()];
        p[i].x * q.y - q.x * p[i].y
    }).sum::<f64>() / 2.0
}

/// The outline for a flat face: what is left when the face has cut away
/// everything in front of it, all the way round.
fn under_face(way: &[f64]) -> Option<Vec<DVec2>> {
    let far = way.iter().copied().fold(0.0, f64::max) * 2.0;
    let mut left = vec![DVec2::new(-far, -far), DVec2::new(far, -far), DVec2::new(far, far), DVec2::new(-far, far)];
    for (i, r) in way.iter().enumerate() {
        let d = DVec2::from_angle(-TAU * i as f64 / way.len() as f64);
        let mut next = Vec::with_capacity(left.len() + 1);
        for k in 0..left.len() {
            let (p, q) = (left[k], left[(k + 1) % left.len()]);
            let (a, b) = (p.dot(d) - r, q.dot(d) - r);
            if a <= 0.0 {
                next.push(p);
            }
            if (a < 0.0 && b > 0.0) || (a > 0.0 && b < 0.0) {
                next.push(p + (q - p) * (a / (a - b)));
            }
        }
        left = next;
        if left.len() < 3 {
            return None;
        }
    }
    left.dedup_by(|a, b| a.distance(*b) < 1e-7);
    Some(left)
}

/// How far from the shaft the follower stands at each step, when it rides
/// on this outline; and for a flat face how far to the side it is touched.
fn ride(outline: &[DVec2], rides: Rides, steps: usize) -> (Vec<f64>, f64) {
    // Long straight edges are seen as rows of points.
    let mut points = Vec::with_capacity(outline.len() * 2);
    for (i, p) in outline.iter().enumerate() {
        let q = outline[(i + 1) % outline.len()];
        let n = (p.distance(q) / 0.1).ceil().clamp(1.0, 2000.0) as usize;
        points.extend((0..n).map(|k| p.lerp(q, k as f64 / n as f64)));
    }
    let mut side = 0.0f64;
    let stands = (0..steps).map(|i| {
        let turn = DVec2::from_angle(TAU * i as f64 / steps as f64);
        match rides {
            Rides::Roller(d) => {
                let r = d / 2.0;
                points.iter().filter_map(|p| {
                    let p = turn.rotate(*p);
                    (p.y.abs() < r && p.x > 0.0).then(|| p.x + (r * r - p.y * p.y).sqrt() - r)
                }).fold(0.0, f64::max)
            }
            Rides::Flat => {
                let (x, y) = points.iter().map(|p| turn.rotate(*p)).fold((0.0, 0.0), |best, p| if p.x > best.0 { (p.x, p.y) } else { best });
                side = side.max(y.abs());
                x
            }
        }
    }).collect();
    (stands, side)
}

/// The heights of the follower over its lowest place.
fn heights(w: &Wanted) -> Result<Vec<f64>> {
    let curve = motion_curve(&w.points, &w.between)?;
    let low = curve.iter().copied().fold(f64::MAX, f64::min);
    Ok(curve.iter().map(|v| v - low).collect())
}

/// Work out the outline, without asking whether it does what it should.
/// Also says how far the follower is from where it should be, at worst.
fn outline(w: &Wanted, high: &[f64], base: f64) -> Option<(Cam, f64)> {
    let way: Vec<f64> = high.iter().map(|h| base + h).collect();
    let outline = match w.rides {
        Rides::Roller(d) => under_roller(&way, d / 2.0),
        Rides::Flat => under_face(&way),
    }?;
    let (stands, side) = ride(&outline, w.rides, way.len());
    let off = stands.iter().zip(&way).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    let n = high.len();
    let per_radian = n as f64 / TAU;
    let (push_deg, push_at) = match w.rides {
        Rides::Flat => (0.0, 0.0),
        Rides::Roller(d) => (0..n).map(|i| {
            let rises = (high[(i + 1) % n] - high[(i + n - 1) % n]) / 2.0 * per_radian;
            ((rises / (way[i] + d / 2.0)).atan().to_degrees().abs(), i as f64 * 360.0 / n as f64)
        }).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default(),
    };
    let lowest = stands.iter().copied().fold(f64::MAX, f64::min);
    let cam = Cam {
        heights: stands.iter().map(|s| s - lowest).collect(),
        lift: high.iter().copied().fold(0.0, f64::max),
        push_deg,
        push_at,
        face: (2.0 * side + 2.0).max(6.0),
        widest: outline.iter().map(|p| p.length()).fold(0.0, f64::max),
        outline,
    };
    Some((cam, off))
}

/// The smallest base radius, in steps of half a millimetre, for which
/// `works` holds.
fn least(w: &Wanted, high: &[f64], works: impl Fn(&Cam, f64) -> bool) -> Option<f64> {
    let fits = |base: f64| outline(w, high, base).is_some_and(|(c, off)| works(&c, off));
    let (mut lo, mut hi) = (0.5f64, 1000.0f64);
    if !fits(hi) {
        return None;
    }
    while hi - lo > 0.25 {
        let mid = (lo + hi) / 2.0;
        if fits(mid) { hi = mid } else { lo = mid }
    }
    Some((hi * 2.0).ceil() / 2.0)
}

/// The smallest base radius that makes this motion at all.
pub fn least_base(w: &Wanted) -> Result<Option<f64>> {
    Ok(least(w, &heights(w)?, |_, off| off <= TRUE_TO))
}

/// The smallest one that pushes a roller well.
pub fn gentle_base(w: &Wanted) -> Result<Option<f64>> {
    Ok(least(w, &heights(w)?, |c, off| off <= TRUE_TO && c.push_deg <= STEEP_DEG))
}

/// Work out a cam that moves its follower along the curve.
pub fn plan(w: &Wanted) -> Result<Cam> {
    let base = positive("base_radius", w.base_radius)?;
    if let Rides::Roller(d) = w.rides {
        if !(6.0..=100.0).contains(&d) {
            return bad("the roller is 6 to 100 mm wide");
        }
    }
    if !(0.0..=1.0).contains(&w.clearance) {
        return bad("the room round the pin is 0 to 1 mm");
    }
    if !(0.0..).contains(&w.bore) || base > 1000.0 {
        return bad("the base radius is at most 1000 mm, and the shaft hole cannot be negative");
    }
    const AT_ONCE: &str = "no cam can make this curve with a flat face: it changes its speed at once. Let it stop or pass smoothly at each point, or use a roller";
    if w.between == "straight" && w.rides == Rides::Flat {
        return bad(AT_ONCE);
    }
    let high = heights(w)?;
    let lift = high.iter().copied().fold(0.0, f64::max);
    if lift < 0.05 {
        return bad("the curve is level: the follower would not move");
    }
    if lift > 500.0 {
        return bad("the follower would move more than 500 mm: too far for a cam here");
    }
    match outline(w, &high, base) {
        Some((cam, off)) if off <= TRUE_TO => {
            let inside = (0..cam.outline.len()).map(|i| {
                let (p, q) = (cam.outline[i], cam.outline[(i + 1) % cam.outline.len()]);
                let t = (-p.dot(q - p) / (q - p).length_squared().max(1e-12)).clamp(0.0, 1.0);
                p.lerp(q, t).length()
            }).fold(f64::MAX, f64::min);
            if w.bore / 2.0 + 1.2 > inside {
                return bad(format!("the shaft hole leaves no cam around it: at most {:.1} mm", ((inside - 1.2) * 20.0).floor() / 10.0));
            }
            Ok(cam)
        }
        _ => match least(w, &high, |_, off| off <= TRUE_TO) {
            Some(least) => bad(format!("the curve is too sharp for this cam: the base radius must be at least {least:.1} mm")),
            None => bad(AT_ONCE),
        },
    }
}

fn piece(name: &str, solid: Manifold) -> Result<Piece> {
    Ok(Piece { name: name.into(), solid: Solid::checked(solid)?, pos: [0.0; 3], turn_deg: 0.0, joint: None, ratio: None, curve: Vec::new(), parent: None })
}

/// The bar that carries a roller, with the pin for it, and the roller round
/// the origin. The bar lies over the cam, which is `thick`, and runs along X
/// from the roller's middle, `at`.
pub(crate) fn roller_on_bar(at: f64, wide: f64, thick: f64, long: f64, clearance: f64) -> (Manifold, Manifold) {
    let r = wide / 2.0;
    let pin = r / 2.0;
    let level = thick + OVER;
    let plate = round(r).translate(Vec2::new(at, 0.0)).union(&box_at(at, at + long, r));
    let plate = pull(&plate, level, level + (thick * 0.8).clamp(3.0, 12.0));
    let bar = plate.union(&pull(&round(pin).translate(Vec2::new(at, 0.0)), 0.0, level + 0.01));
    (bar, pull(&round(r).difference(&round(pin + clearance)), 0.0, thick))
}

/// The cam on its shaft with the follower on it: the cam, the follower, and
/// the roller when there is one. The follower slides along X.
pub fn build(w: &Wanted) -> Result<(Vec<Piece>, Cam)> {
    let cam = plan(w)?;
    let (thick, long) = (positive("thickness", w.thickness)?, positive("length", w.length)?);
    let mut section = to_section(&cam.outline);
    if w.bore > 0.0 {
        section = section.difference(&round(w.bore / 2.0));
    }
    let mut disc = piece("Cam", pull(&section, 0.0, thick))?;
    disc.joint = Some(([0.0; 3], [0.0, 0.0, 1.0], false));
    let front = w.base_radius + cam.heights[0] + TOUCH;
    let curve: Vec<f64> = cam.heights.iter().map(|h| h - cam.heights[0]).collect();
    let mut parts = vec![disc];
    let bar = match w.rides {
        Rides::Flat => {
            // A head as wide as the cam needs, and a narrower stem.
            let (half, head) = (cam.face / 2.0, 4.0f64.min(long / 2.0));
            let stem = half.min((thick * 0.8).max(4.0));
            pull(&box_at(front, front + head, half).union(&box_at(front, front + long, stem)), 0.0, thick)
        }
        Rides::Roller(d) => {
            let at = front + d / 2.0;
            let (bar, ring) = roller_on_bar(at, d, thick, long, w.clearance);
            let mut roller = piece("Roller", ring)?;
            roller.pos = [at, 0.0, 0.0];
            roller.joint = Some(([at, 0.0, 0.0], [0.0, 0.0, 1.0], false));
            roller.parent = Some(1);
            parts.push(roller);
            bar
        }
    };
    let mut follower = piece("Follower", bar)?;
    follower.joint = Some(([0.0; 3], [1.0, 0.0, 0.0], true));
    follower.ratio = Some(0.0);
    follower.curve = curve;
    parts.insert(1, follower);
    Ok((parts, cam))
}

/// The same parts beside each other as they print: the bar on its back with
/// the pin up.
pub fn laid_out(w: &Wanted) -> Result<(Vec<Piece>, Cam)> {
    let (parts, cam) = build(w)?;
    let mut x = 0.0;
    let mut out = Vec::new();
    for (i, p) in parts.into_iter().enumerate() {
        let flip = i == 1 && matches!(w.rides, Rides::Roller(_));
        let turn = if flip { glam::DMat4::from_rotation_x(std::f64::consts::PI) } else { glam::DMat4::IDENTITY };
        let solid = p.solid.transformed(&turn);
        let (lo, hi) = solid.bounds();
        let solid = solid.transformed(&glam::DMat4::from_translation(glam::DVec3::new(-lo.x, -(lo.y + hi.y) / 2.0, -lo.z)));
        out.push(Piece { name: p.name, solid, pos: [x, 0.0, 0.0], turn_deg: 0.0, joint: None, ratio: None, curve: Vec::new(), parent: None });
        x += hi.x - lo.x + 6.0;
    }
    Ok((out, cam))
}
