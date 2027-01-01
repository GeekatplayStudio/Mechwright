//! A cross-section carried along a path: bars, handles, rails, frames and
//! seals, and the tool to cut channels with.

use glam::{DMat4, DQuat, DVec3};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use manifold_rust::manifold::Manifold;

use crate::mesh::{BoolOp, Solid, TriMesh};
use crate::profile::Profile;
use crate::shape::Shape;
use crate::{KernelError, Result};

fn bad<T>(why: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(why.into()))
}

/// A path through points, in world axes. A closed one goes on from the last
/// to the first.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub points: Vec<DVec3>,
    pub closed: bool,
}

/// Segments in a full turn of a bend.
const TURN: f64 = 64.0;

impl Path {
    /// Without points in the same place or in the middle of a straight line.
    fn tidy(mut self) -> Result<Path> {
        self.points.dedup_by(|a, b| a.distance(*b) < 1e-6);
        while self.closed && self.points.len() > 1 && self.points[0].distance(self.points[self.points.len() - 1]) < 1e-6 {
            self.points.pop();
        }
        if self.points.len() < 2 {
            return bad("a path needs at least two points");
        }
        if self.closed && self.points.len() < 3 {
            return bad("a closed path needs at least three points");
        }
        let n = self.points.len();
        let straight = |i: usize| {
            let (a, b) = (self.points[i] - self.points[(i + n - 1) % n], self.points[(i + 1) % n] - self.points[i]);
            (self.closed || i > 0 && i + 1 < n) && a.normalize().dot(b.normalize()) > 1.0 - 1e-12
        };
        let keep: Vec<DVec3> = (0..n).filter(|i| !straight(*i)).map(|i| self.points[i]).collect();
        if keep.len() >= 2 {
            self.points = keep;
        }
        Ok(self)
    }

    /// From each point to the next.
    fn ways(&self) -> Vec<DVec3> {
        let n = self.points.len();
        (0..if self.closed { n } else { n - 1 }).map(|i| self.points[(i + 1) % n] - self.points[i]).collect()
    }

    pub fn length(&self) -> f64 {
        self.ways().iter().map(|w| w.length()).sum()
    }

    /// Its corners as bends of this radius.
    pub fn bent(self, radius: f64) -> Result<Path> {
        let path = self.tidy()?;
        if radius <= 0.0 {
            return Ok(path);
        }
        let (n, ways) = (path.points.len(), path.ways());
        let corner = |i: usize| path.closed || i > 0 && i + 1 < n;
        let turn = |i: usize| {
            let (a, b) = (ways[(i + ways.len() - 1) % ways.len()], ways[i % ways.len()]);
            (a.normalize(), b.normalize(), a.angle_between(b))
        };
        // What the bend takes of the lines beside it, for a radius of 1.
        let takes: Vec<f64> = (0..n).map(|i| if corner(i) { (turn(i).2 / 2.0).tan() } else { 0.0 }).collect();
        let most = ways.iter().enumerate().map(|(i, w)| w.length() / (takes[i] + takes[(i + 1) % n]).max(1e-12)).fold(f64::MAX, f64::min);
        if takes.iter().any(|t| *t > 200.0) {
            return bad("the path turns back on itself");
        }
        if radius > most + 1e-9 {
            return bad(format!("`bend` is at most {} mm for these points", (most * 100.0).floor() / 100.0));
        }
        let mut points = Vec::new();
        for i in 0..n {
            let at = path.points[i];
            if !corner(i) {
                points.push(at);
                continue;
            }
            let (a, b, angle) = turn(i);
            let axis = a.cross(b).normalize_or(a.any_orthonormal_vector());
            let from = at - a * (takes[i] * radius);
            let middle = from + axis.cross(a) * radius;
            let steps = (angle / std::f64::consts::TAU * TURN).ceil().max(1.0) as usize;
            points.extend((0..=steps).map(|k| middle + DQuat::from_axis_angle(axis, angle * k as f64 / steps as f64) * (from - middle)));
        }
        Path { points, closed: path.closed }.tidy()
    }
}

/// What was drawn to make a part, and where it lies.
pub struct Drawn {
    pub profile: Profile,
    /// Pieces of a full circle.
    segments: u32,
    place: DMat4,
}

/// What a part was drawn as; of a combined one, the piece the others were
/// put on or cut out of.
pub fn drawn(shape: &Shape, place: DMat4) -> Option<Drawn> {
    match shape {
        Shape::Extrude { profile, segments, .. } => Some(Drawn { profile: profile.clone(), segments: *segments, place }),
        Shape::Group { children, .. } => children.first().and_then(|c| drawn(&c.shape, place * c.transform.matrix())),
        _ => None,
    }
}

impl Drawn {
    /// The line of a wall, or what goes round something filled.
    pub fn path(&self, raise: f64) -> Result<Path> {
        let size = |l: &Vec<[f64; 2]>| l.iter().zip(l.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>();
        let (mut points, closed) = match &self.profile {
            Profile::Path { points, closed, .. } => (points.clone(), *closed && points.len() > 2),
            Profile::Sketch { sketch, width } if *width > 0.0 => (sketch.drawn(self.segments)?, sketch.closed),
            filled => {
                let round = filled.outline(self.segments).into_iter().max_by(|a, b| size(a).total_cmp(&size(b)));
                (round.ok_or(KernelError::Empty)?, true)
            }
        };
        // Round an outline it always goes the same way.
        if closed && size(&points) < 0.0 {
            points.reverse();
        }
        Ok(Path { points: points.iter().map(|p| self.place.transform_point3(DVec3::new(p[0], p[1], raise))).collect(), closed })
    }
}

/// A profile as a section with its middle where the path goes, turned by so
/// many degrees. Looking along the path it is seen as it was drawn.
pub fn middled(profile: &Profile, turn: f64) -> Result<CrossSection> {
    let section = profile.section(48)?;
    let polygons = section.to_polygons();
    let all = || polygons.iter().flatten();
    let middle = |of: fn(&Vec2) -> f64| (all().map(of).fold(f64::MAX, f64::min) + all().map(of).fold(f64::MIN, f64::max)) / 2.0;
    let (x, y) = (middle(|p| p.x), middle(|p| p.y));
    let (sin, cos) = turn.to_radians().sin_cos();
    // `along` has it as it is seen from ahead.
    Ok(CrossSection::new(polygons.iter().map(|l| l.iter().rev().map(|p| {
        let (a, b) = (p.x - x, p.y - y);
        Vec2::new(b * sin - a * cos, a * sin + b * cos)
    }).collect()).collect()))
}

/// The loops of a section with the triangles that fill it.
struct Face {
    points: Vec<[f64; 2]>,
    /// Each loop as the places of its points, with the filled side left.
    loops: Vec<Vec<u32>>,
    fill: Vec<[u32; 3]>,
}

fn face(section: &CrossSection) -> Result<Face> {
    let polygons = section.to_polygons();
    let mut points: Vec<[f64; 2]> = Vec::new();
    let mut loops = Vec::new();
    for polygon in &polygons {
        loops.push((0..polygon.len() as u32).map(|i| points.len() as u32 + i).collect());
        points.extend(polygon.iter().map(|p| [p.x, p.y]));
    }
    // The underside of a slab is the section, filled.
    let slab = Solid::checked(Manifold::extrude(&polygons, 1.0, 0, 0.0, Vec2::new(1.0, 1.0)))?.mesh();
    let place = |i: u32| {
        let p = slab.p(i);
        let (at, off) = points.iter().enumerate().map(|(k, q)| (k as u32, (q[0] - p.x).hypot(q[1] - p.y))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, f64::MAX));
        if off < 1e-6 { Ok(at) } else { bad("this cross-section cannot be filled") }
    };
    let mut fill = Vec::new();
    for t in slab.tris.iter().filter(|t| t.iter().all(|i| slab.p(*i).z < 0.5)) {
        fill.push([place(t[0])?, place(t[1])?, place(t[2])?]);
    }
    Ok(Face { points, loops, fill })
}

/// Carry a section along a path. Its Y goes up and its X to the left, looking
/// along the path; where the path begins straight up, Y goes to the back.
pub fn along(section: &CrossSection, path: &Path) -> Result<Solid> {
    let path = path.clone().tidy()?;
    let face = face(section)?;
    let reach = face.points.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
    let ways: Vec<DVec3> = path.ways().iter().map(|w| w.normalize()).collect();
    let n = path.points.len();
    // Each way with what is up on it, turned no more than the path turns.
    let start = if ways[0].z.abs() < 0.999 { DVec3::Z } else { DVec3::Y };
    let mut up = vec![(start - ways[0] * start.dot(ways[0])).normalize()];
    for w in ways.windows(2) {
        up.push((DQuat::from_rotation_arc(w[0], w[1]) * up[up.len() - 1]).normalize());
    }
    if path.closed {
        // In space it may come round turned: that is shared out on the way.
        let last = ways.len() - 1;
        let back = DQuat::from_rotation_arc(ways[last], ways[0]) * up[last];
        let off = back.cross(up[0]).dot(ways[0]).atan2(back.dot(up[0]));
        for (i, (u, w)) in up.iter_mut().zip(&ways).enumerate() {
            *u = DQuat::from_axis_angle(*w, off * i as f64 / ways.len() as f64) * *u;
        }
    }
    // At each point of the path the section lies in the plane that halves
    // the corner.
    let ring = |i: usize| -> Result<Vec<DVec3>> {
        let m = ways.len();
        let (before, after) = match (path.closed, i) {
            (true, _) => (ways[(i + m - 1) % m], ways[i % m]),
            (false, 0) => (ways[0], ways[0]),
            (false, _) => (ways[i - 1], ways[i.min(m - 1)]),
        };
        let plane = (before + after).normalize_or_zero();
        let (way, high) = if !path.closed && i > 0 { (before, up[i - 1]) } else { (after, up[i % m]) };
        if plane.dot(way) < 0.02 {
            return bad("the path turns back on itself");
        }
        let side = high.cross(way);
        Ok(face.points.iter().map(|p| {
            let off = side * p[0] + high * p[1];
            path.points[i % n] + off - way * (off.dot(plane) / way.dot(plane))
        }).collect())
    };
    let rings = (0..n).map(ring).collect::<Result<Vec<_>>>()?;
    let pieces = ways.len();
    for i in 0..pieces {
        let (a, b) = (&rings[i], &rings[(i + 1) % n]);
        if a.iter().zip(b).any(|(a, b)| (*b - *a).dot(ways[i]) < 1e-6) {
            return bad("the cross-section is too wide for a bend of the path: make it narrower, or the bends wider");
        }
    }
    // Where the path comes near an earlier piece of itself the solid would
    // go into itself: there it is made in several pieces, and joined.
    let near = |i: usize, j: usize| {
        let (a, b) = (path.points[i], path.points[(i + 1) % n]);
        let (c, d) = (path.points[j], path.points[(j + 1) % n]);
        between(a, b, c, d) < 2.0 * reach
    };
    let apart = |i: usize, j: usize| -> f64 {
        // How far it is along the path from one piece to a later one.
        let long = |from: usize, to: usize| (from..to).map(|k| path.points[(k + 1) % n].distance(path.points[k % n])).sum::<f64>();
        let on = long(i + 1, j);
        if path.closed { on.min(long(j + 1, i + pieces)) } else { on }
    };
    let crosses = |i: usize, j: usize| j > i + 1 && !(path.closed && i == 0 && j == pieces - 1) && near(i, j) && apart(i, j) > 4.0 * reach;
    let mut cuts = vec![0];
    for j in 0..pieces {
        let from = cuts[cuts.len() - 1];
        if (from..j).any(|i| crosses(i, j)) {
            cuts.push(j);
        }
    }
    let whole = cuts.len() == 1;
    // A ring that is closed by the last piece must not meet the first one.
    cuts.push(pieces);
    let mut solid: Option<Solid> = None;
    for c in cuts.windows(2) {
        let piece = build(&face, &rings, c[0], c[1], whole && path.closed)?;
        solid = Some(match solid {
            Some(s) => s.boolean(&piece, BoolOp::Add)?,
            None => piece,
        });
    }
    solid.ok_or(KernelError::Empty)
}

/// The piece of the solid between two rings, or all of it as a ring.
fn build(face: &Face, rings: &[Vec<DVec3>], from: usize, to: usize, round: bool) -> Result<Solid> {
    let wide = face.points.len() as u32;
    let mut mesh = TriMesh::default();
    let count = if round { to - from } else { to - from + 1 };
    for r in 0..count {
        mesh.positions.extend(rings[(from + r) % rings.len()].iter().map(|p| p.to_array()));
    }
    let at = |ring: usize, i: u32| (ring % count) as u32 * wide + i;
    for r in 0..to - from {
        for l in &face.loops {
            for (k, a) in l.iter().enumerate() {
                let b = l[(k + 1) % l.len()];
                let (p, q, s, t) = (at(r, *a), at(r, b), at(r + 1, b), at(r + 1, *a));
                mesh.tris.extend([[p, q, s], [p, s, t]]);
            }
        }
    }
    if !round {
        for t in &face.fill {
            mesh.tris.push(t.map(|i| at(0, i)));
            mesh.tris.push([at(to - from, t[0]), at(to - from, t[2]), at(to - from, t[1])]);
        }
    }
    Solid::from_mesh(&mesh)
}

/// The distance between two lines with ends.
fn between(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> f64 {
    let (u, v, w) = (b - a, d - c, a - c);
    let (uu, uv, vv, uw, vw) = (u.dot(u), u.dot(v), v.dot(v), u.dot(w), v.dot(w));
    let det = uu * vv - uv * uv;
    let s = if det > 1e-12 * uu * vv { ((uv * vw - vv * uw) / det).clamp(0.0, 1.0) } else { 0.0 };
    let t = ((uv * s + vw) / vv).clamp(0.0, 1.0);
    let s = ((uv * t - uw) / uu).clamp(0.0, 1.0);
    (a + u * s).distance(c + v * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(points: &[[f64; 3]], closed: bool) -> Path {
        Path { points: points.iter().map(|p| DVec3::from_array(*p)).collect(), closed }
    }

    fn rect(w: f64, h: f64) -> CrossSection {
        Profile::rect(w, h).section(32).unwrap()
    }

    fn sound(s: &Solid) {
        let report = s.mesh().report();
        assert!(report.is_printable(), "{report:?}");
    }

    #[test]
    fn a_section_keeps_its_size_round_corners_and_bends() {
        // Mitred corners: the volume is the area times the middle line.
        for (p, closed) in [(path(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [40.0, 30.0, 0.0], [40.0, 30.0, 25.0]], false), false), (path(&[[0.0, 0.0, 5.0], [50.0, 0.0, 5.0], [50.0, 40.0, 5.0], [0.0, 40.0, 5.0]], true), true)] {
            let s = along(&rect(6.0, 2.0), &p).unwrap();
            sound(&s);
            assert!((s.volume() - 12.0 * p.length()).abs() < 1e-6, "{closed}: {}", s.volume());
            let bent = p.clone().bent(8.0).unwrap();
            let b = along(&rect(6.0, 2.0), &bent).unwrap();
            sound(&b);
            assert!(bent.length() < p.length() && (b.volume() - 12.0 * bent.length()).abs() < 1e-6, "{}", b.volume());
        }
        // Lying on its side: 6 wide and 2 high all the way.
        let (lo, hi) = along(&rect(6.0, 2.0), &path(&[[0.0, 0.0, 5.0], [50.0, 0.0, 5.0], [50.0, 40.0, 5.0], [0.0, 40.0, 5.0]], true)).unwrap().bounds();
        assert!((lo - DVec3::new(-3.0, -3.0, 4.0)).length() < 1e-9 && (hi - DVec3::new(53.0, 43.0, 6.0)).length() < 1e-9, "{lo} {hi}");
    }

    #[test]
    fn a_hollow_section_and_a_closed_path_in_space() {
        let pipe = Profile::circle(4.0).section(32).unwrap().difference(&Profile::circle(2.5).section(32).unwrap());
        let p = path(&[[0.0, 0.0, 0.0], [60.0, 0.0, 10.0], [60.0, 50.0, 40.0], [-10.0, 40.0, 0.0]], true).bent(10.0).unwrap();
        let s = along(&pipe, &p).unwrap();
        sound(&s);
        assert!((s.volume() / (pipe.area() * p.length()) - 1.0).abs() < 0.01);
        let flat = along(&rect(5.0, 1.0), &p).unwrap();
        sound(&flat);
        assert!((flat.volume() / (5.0 * p.length()) - 1.0).abs() < 0.01);
    }

    #[test]
    fn a_path_may_cross_itself() {
        let eight = path(&[[0.0, 0.0, 0.0], [60.0, 40.0, 0.0], [60.0, 0.0, 0.0], [0.0, 40.0, 0.0]], false);
        let s = along(&rect(4.0, 4.0), &eight).unwrap();
        sound(&s);
        // The crossing counts once.
        let whole = 16.0 * eight.length();
        assert!(s.volume() < whole - 40.0 && s.volume() > whole - 120.0, "{} of {whole}", s.volume());
        let round = along(&rect(4.0, 4.0), &Path { closed: true, ..eight }).unwrap();
        sound(&round);
        assert!(round.volume() > s.volume() + 400.0);
    }

    #[test]
    fn what_cannot_be_made_is_said() {
        let why = |p: Path, bend: f64, w: f64| p.bent(bend).and_then(|p| along(&rect(w, 2.0), &p)).err().map(|e| e.to_string()).unwrap_or_default();
        let hook = path(&[[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 10.0, 0.0], [0.0, 10.0, 0.0]], false);
        assert!(why(hook.clone(), 20.0, 3.0).contains("at most 5 mm"), "{}", why(hook.clone(), 20.0, 3.0));
        assert!(why(hook.clone(), 3.0, 8.0).contains("too wide for a bend"), "{}", why(hook, 3.0, 8.0));
        assert!(why(path(&[[0.0; 3], [30.0, 0.0, 0.0], [0.0; 3]], false), 0.0, 3.0).contains("turns back"));
        assert!(why(path(&[[0.0; 3], [0.0; 3]], false), 0.0, 3.0).contains("two points"));
    }
}
