//! Writing STEP (ISO 10303-21, schema AP214) for other CAD programs.
//!
//! Solids here are triangles. Flat neighbours are joined into one plane face
//! with its holes; holes, shafts, countersinks, balls and rounded edges are
//! found again as the cylinders, cones, balls and rings they stand for
//! (`step_round`), and what curves otherwise stays the narrow flat faces it is
//! made of. A part that is
//! still a plain cylinder, cone or ball is written from its own sizes.
//! Each part is a product of its own in one assembly, with its name, colour
//! and material, in millimetres.

use std::collections::HashMap;
use std::fmt::Write as _;

use glam::{DMat4, DVec3};

use crate::export::Finish;
use crate::mesh::TriMesh;
use crate::scene::Part;
use crate::shape::{Fill, Shape};
use crate::step_round::{Curve, Edge, Surface, patches};
use crate::{KernelError, Result};

/// Points this close to a plane lie in it, mm. Export meshes are rounded.
const FLAT: f64 = 2e-4;
/// A corner this close to the line between its neighbours is no corner.
const STRAIGHT: f64 = 2e-5;
/// With fewer sides the corners are meant: a hexagon is not a cylinder.
pub const ROUND_FROM: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Round {
    /// Also a cone; `top` may be 0.
    Cylinder { radius: f64, top: f64, height: f64 },
    Ball { radius: f64 },
}

/// A part that can be written with true round faces, and where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exact {
    pub round: Round,
    pub pose: DMat4,
}

/// What a part can be written as exactly. Boxes and other flat shapes are
/// exact in any case.
pub fn exact(part: &Part, pose: DMat4) -> Option<Exact> {
    // Scaled, bent or twisted it is no longer round.
    if part.fill != Fill::Solid || !part.form.is_plain() {
        return None;
    }
    let round = match part.shape {
        Shape::Cylinder { radius, top_radius, height, segments } if segments >= ROUND_FROM => Round::Cylinder { radius, top: top_radius, height },
        Shape::Sphere { radius, segments } if segments >= ROUND_FROM => Round::Ball { radius },
        _ => return None,
    };
    Some(Exact { round, pose })
}

/// A number as STEP wants it: always with a point.
fn real(v: f64, digits: usize) -> String {
    let text = format!("{v:.digits$}");
    let text = text.trim_end_matches('0');
    if text == "-0." { "0.".into() } else { text.to_owned() }
}

/// Text in quotes; letters outside plain English are written by number.
fn quoted(text: &str) -> String {
    let mut out = String::from("'");
    let mut wide = false;
    for c in text.chars() {
        let plain = (' '..='~').contains(&c);
        if plain == wide {
            out.push_str(if wide { "\\X0\\" } else { "\\X2\\" });
            wide = !wide;
        }
        match c {
            '\'' => out.push_str("''"),
            '\\' => out.push_str("\\\\"),
            c if plain => out.push(c),
            c => {
                let mut two = [0; 2];
                for u in c.encode_utf16(&mut two) {
                    let _ = write!(out, "{u:04X}");
                }
            }
        }
    }
    if wide {
        out.push_str("\\X0\\");
    }
    out + "'"
}

fn list(ids: &[usize]) -> String {
    ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")
}

/// The lines of the file, each with its number.
#[derive(Default)]
struct Lines {
    text: String,
    count: usize,
    ways: HashMap<[i64; 3], usize>,
}

impl Lines {
    fn put(&mut self, line: std::fmt::Arguments) -> usize {
        self.count += 1;
        let _ = writeln!(self.text, "#{}={line};", self.count);
        self.count
    }

    fn point(&mut self, p: DVec3) -> usize {
        self.put(format_args!("CARTESIAN_POINT('',({},{},{}))", real(p.x, 9), real(p.y, 9), real(p.z, 9)))
    }

    fn way(&mut self, d: DVec3) -> usize {
        let key = (d * 1e11).round().to_array().map(|v| v as i64);
        if let Some(id) = self.ways.get(&key) {
            return *id;
        }
        let id = self.put(format_args!("DIRECTION('',({},{},{}))", real(d.x, 11), real(d.y, 11), real(d.z, 11)));
        self.ways.insert(key, id);
        id
    }

    fn frame(&mut self, at: DVec3, up: DVec3, side: DVec3) -> usize {
        let (p, z, x) = (self.point(at), self.way(up), self.way(side));
        self.put(format_args!("AXIS2_PLACEMENT_3D('',#{p},#{z},#{x})"))
    }

    fn vertex(&mut self, p: DVec3) -> usize {
        let p = self.point(p);
        self.put(format_args!("VERTEX_POINT('',#{p})"))
    }

    fn line(&mut self, a: (DVec3, usize), b: (DVec3, usize)) -> usize {
        let (p, d) = (self.point(a.0), self.way((b.0 - a.0).normalize_or(DVec3::X)));
        let v = self.put(format_args!("VECTOR('',#{d},1.)"));
        let l = self.put(format_args!("LINE('',#{p},#{v})"));
        self.put(format_args!("EDGE_CURVE('',#{},#{},#{l},.T.)", a.1, b.1))
    }

    /// A whole circle that starts and ends at one point.
    fn circle(&mut self, middle: DVec3, up: DVec3, side: DVec3, radius: f64) -> (usize, usize) {
        let frame = self.frame(middle, up, side);
        let c = self.put(format_args!("CIRCLE('',#{frame},{})", real(radius, 9)));
        let v = self.vertex(middle + side * radius);
        (self.put(format_args!("EDGE_CURVE('',#{v},#{v},#{c},.T.)")), v)
    }

    fn edge(&mut self, a: (DVec3, usize), b: (DVec3, usize), curve: &Curve) -> usize {
        let c = match curve {
            Curve::Line => return self.line(a, b),
            Curve::Arc { middle, up, side, long, short } => {
                let frame = self.frame(*middle, *up, *side);
                if long == short {
                    self.put(format_args!("CIRCLE('',#{frame},{})", real(*long, 9)))
                } else {
                    self.put(format_args!("ELLIPSE('',#{frame},{},{})", real(*long, 9), real(*short, 9)))
                }
            }
            Curve::Free(points) => self.spline(points),
        };
        self.put(format_args!("EDGE_CURVE('',#{},#{},#{c},.T.)", a.1, b.1))
    }

    /// A smooth curve of third degree through points, with its direction
    /// given at each of them.
    fn spline(&mut self, points: &[(DVec3, DVec3)]) -> usize {
        let mut poles = vec![points[0].0];
        let mut knots = vec![0.0];
        for w in points.windows(2) {
            let length = w[0].0.distance(w[1].0);
            poles.extend([w[0].0 + w[0].1 * length / 3.0, w[1].0 - w[1].1 * length / 3.0]);
            knots.push(knots[knots.len() - 1] + length);
        }
        poles.push(points[points.len() - 1].0);
        let poles: Vec<usize> = poles.into_iter().map(|p| self.point(p)).collect();
        let times: Vec<&str> = (0..knots.len()).map(|i| if i == 0 || i + 1 == knots.len() { "4" } else { "2" }).collect();
        let knots: Vec<String> = knots.into_iter().map(|k| real(k, 9)).collect();
        self.put(format_args!("B_SPLINE_CURVE_WITH_KNOTS('',3,({}),.UNSPECIFIED.,.F.,.F.,({}),({}),.UNSPECIFIED.)", list(&poles), times.join(","), knots.join(",")))
    }

    /// A face inside loops of edges; the first loop is the outer one. An
    /// edge is true when it is followed the way it was made. `out` is false
    /// when the solid lies on the side the surface itself faces.
    fn face(&mut self, loops: &[Vec<(usize, bool)>], surface: usize, out: bool) -> usize {
        let mut bounds = Vec::new();
        for (i, own) in loops.iter().enumerate() {
            let edges: Vec<usize> = own.iter().map(|(e, with)| self.put(format_args!("ORIENTED_EDGE('',*,*,#{e},{})", if *with { ".T." } else { ".F." }))).collect();
            let ring = self.put(format_args!("EDGE_LOOP('',({}))", list(&edges)));
            bounds.push(self.put(format_args!("{}('',#{ring},.T.)", if i == 0 { "FACE_OUTER_BOUND" } else { "FACE_BOUND" })));
        }
        self.put(format_args!("ADVANCED_FACE('',({}),#{surface},{})", list(&bounds), if out { ".T." } else { ".F." }))
    }

    fn plane(&mut self, at: DVec3, normal: DVec3) -> usize {
        let frame = self.frame(at, normal, normal.any_orthonormal_vector());
        self.put(format_args!("PLANE('',#{frame})"))
    }

    fn surface(&mut self, surface: &Surface) -> (usize, bool) {
        match surface {
            Surface::Plane { at, normal } => (self.plane(*at, *normal), true),
            Surface::Round { round, out } => {
                let frame = self.frame(round.at, round.up, round.up.any_orthonormal_vector());
                let radius = real(round.radius, 9);
                let s = if round.is_ball() {
                    self.put(format_args!("SPHERICAL_SURFACE('',#{frame},{})", real(round.tube, 9)))
                } else if round.tube > 0.0 {
                    self.put(format_args!("TOROIDAL_SURFACE('',#{frame},{radius},{})", real(round.tube, 9)))
                } else if round.slope == 0.0 {
                    self.put(format_args!("CYLINDRICAL_SURFACE('',#{frame},{radius})"))
                } else {
                    self.put(format_args!("CONICAL_SURFACE('',#{frame},{radius},{})", real(round.slope.atan(), 12)))
                };
                (s, *out)
            }
        }
    }

    fn shell(&mut self, faces: &[usize]) -> usize {
        self.put(format_args!("CLOSED_SHELL('',({}))", list(faces)))
    }
}

fn round_solid(l: &mut Lines, e: &Exact) -> Vec<usize> {
    let at = |z: f64| e.pose.transform_point3(DVec3::Z * z);
    let (up, side) = (e.pose.transform_vector3(DVec3::Z), e.pose.transform_vector3(DVec3::X));
    let faces = match e.round {
        Round::Ball { radius } => {
            let (ring, _) = l.circle(at(radius), up, side, radius);
            let mut half = |upper: bool| {
                let frame = l.frame(at(radius), up, side);
                let s = l.put(format_args!("SPHERICAL_SURFACE('',#{frame},{})", real(radius, 9)));
                l.face(&[vec![(ring, upper)]], s, true)
            };
            vec![half(true), half(false)]
        }
        Round::Cylinder { radius, top, height } => {
            let (base, v0) = l.circle(at(0.0), up, side, radius);
            let end = if top > 0.0 { Some(l.circle(at(height), up, side, top)) } else { None };
            let tip = at(height) + side * top;
            let v1 = end.map_or_else(|| l.vertex(tip), |e| e.1);
            let seam = l.line((at(0.0) + side * radius, v0), (tip, v1));
            let surface = if top == radius {
                let frame = l.frame(at(0.0), up, side);
                l.put(format_args!("CYLINDRICAL_SURFACE('',#{frame},{})", real(radius, 9)))
            } else {
                // A cone is measured from its narrow end.
                let (frame, narrow) = if top < radius { (l.frame(at(height), -up, side), top) } else { (l.frame(at(0.0), up, side), radius) };
                l.put(format_args!("CONICAL_SURFACE('',#{frame},{},{})", real(narrow, 9), real(((radius - top).abs() / height).atan(), 12)))
            };
            let mut ring = vec![(base, true), (seam, true)];
            ring.extend(end.map(|e| (e.0, false)));
            ring.push((seam, false));
            let mut faces = vec![l.face(&[ring], surface, true)];
            let floor = l.plane(at(0.0), -up);
            faces.push(l.face(&[vec![(base, false)]], floor, true));
            if let Some((edge, _)) = end {
                let lid = l.plane(at(height), up);
                faces.push(l.face(&[vec![(edge, true)]], lid, true));
            }
            faces
        }
    };
    let shell = l.shell(&faces);
    vec![l.put(format_args!("MANIFOLD_SOLID_BREP('',#{shell})"))]
}

/// Flat faces of a mesh: for each triangle its face, and the loops of each
/// face as points, the outer one first.
#[derive(Clone)]
pub(crate) struct Flats {
    pub face_of: Vec<usize>,
    pub faces: Vec<(DVec3, DVec3, Vec<Vec<u32>>)>,
}

fn flats(m: &TriMesh) -> Option<Flats> {
    let mut beside: HashMap<(u32, u32), usize> = HashMap::with_capacity(m.tris.len() * 3);
    for (i, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            if beside.insert((t[k], t[(k + 1) % 3]), i).is_some() {
                return None;
            }
        }
    }
    if beside.keys().any(|(a, b)| !beside.contains_key(&(*b, *a))) {
        return None;
    }
    let size = |i: usize| {
        let [a, b, c] = m.tris[i].map(|v| m.p(v));
        (b - a).cross(c - a).length()
    };
    // From the largest triangle on: its plane is the surest.
    let mut order: Vec<usize> = (0..m.tris.len()).collect();
    order.sort_by(|a, b| size(*b).total_cmp(&size(*a)));
    let mut alone = vec![false; m.tris.len()];
    // A face that touches itself at a corner may fall into several outlines;
    // its triangles are then written one by one, and all is tried again.
    'again: loop {
        let mut face_of = vec![usize::MAX; m.tris.len()];
        let mut planes = Vec::new();
        let mut members: Vec<Vec<usize>> = Vec::new();
        for &first in &order {
            if face_of[first] != usize::MAX {
                continue;
            }
            let id = planes.len();
            let (at, normal) = (m.p(m.tris[first][0]), m.face_normal(m.tris[first]));
            planes.push((at, normal));
            face_of[first] = id;
            let mut own = vec![first];
            let mut next = 0;
            while next < own.len() && !alone[first] {
                let t = m.tris[own[next]];
                next += 1;
                for k in 0..3 {
                    let other = beside[&(t[(k + 1) % 3], t[k])];
                    let flat = || m.tris[other].iter().all(|v| (m.p(*v) - at).dot(normal).abs() < FLAT);
                    let along = || m.face_normal(m.tris[other]).dot(normal) > 0.999 || size(other) < 1e-6;
                    if face_of[other] == usize::MAX && !alone[other] && flat() && along() {
                        face_of[other] = id;
                        own.push(other);
                    }
                }
            }
            members.push(own);
        }
        let mut faces = Vec::with_capacity(planes.len());
        for (id, own) in members.iter().enumerate() {
            let (at, normal) = planes[id];
            let rim = |a: u32, b: u32| face_of[beside[&(b, a)]] != id;
            let mut used: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
            let mut loops: Vec<(f64, Vec<u32>)> = Vec::new();
            for &i in own {
                for k in 0..3 {
                    let start = (m.tris[i][k], m.tris[i][(k + 1) % 3]);
                    if !rim(start.0, start.1) || used.contains(&start) {
                        continue;
                    }
                    let (mut points, mut edge) = (Vec::new(), start);
                    // Round the inside of the corner to the next edge of the face.
                    while used.insert(edge) {
                        points.push(edge.0);
                        let mut turn = edge;
                        loop {
                            let t = m.tris[beside[&turn]];
                            let k = t.iter().position(|v| *v == turn.1).unwrap_or(0);
                            let out = (t[k], t[(k + 1) % 3]);
                            if rim(out.0, out.1) {
                                edge = out;
                                break;
                            }
                            turn = (out.1, out.0);
                        }
                    }
                    let origin = m.p(points[0]);
                    let area = (0..points.len()).map(|i| (m.p(points[i]) - origin).cross(m.p(points[(i + 1) % points.len()]) - origin)).sum::<DVec3>().dot(normal);
                    loops.push((area, points));
                }
            }
            if own.len() > 1 && loops.iter().filter(|l| l.0 > 0.0).count() != 1 {
                own.iter().for_each(|i| alone[*i] = true);
                continue 'again;
            }
            loops.sort_by(|a, b| b.0.total_cmp(&a.0));
            faces.push((at, normal, loops.into_iter().map(|l| l.1).collect::<Vec<_>>()));
        }
        return Some(Flats { face_of, faces });
    }
}

/// Corners that are only points along a straight edge are left out.
fn straighten(m: &TriMesh, flats: &mut Flats) {
    let mut around: HashMap<u32, Vec<u32>> = HashMap::new();
    for ring in flats.faces.iter().flat_map(|f| &f.2) {
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            for (a, b) in [(a, b), (b, a)] {
                let own = around.entry(a).or_default();
                if !own.contains(&b) {
                    own.push(b);
                }
            }
        }
    }
    let between = |v: u32| {
        let [a, b] = around[&v][..] else { return false };
        let (a, b, p) = (m.p(a), m.p(b), m.p(v));
        let way = (b - a).normalize_or_zero();
        (p - a).dot(way) > 0.0 && (b - p).dot(way) > 0.0 && (p - a).cross(way).length() < STRAIGHT
    };
    let keep = |v: &u32| !between(*v);
    if flats.faces.iter().flat_map(|f| &f.2).all(|r| r.iter().filter(|v| keep(v)).count() >= 3) {
        flats.faces.iter_mut().flat_map(|f| &mut f.2).for_each(|r| r.retain(keep));
    }
}

/// Whether a point is inside a closed surface, by the angle it is seen under.
fn inside(m: &TriMesh, tris: &[usize], p: DVec3) -> bool {
    let sum: f64 = tris.iter().map(|i| {
        let [a, b, c] = m.tris[*i].map(|v| m.p(v) - p);
        let (la, lb, lc) = (a.length(), b.length(), c.length());
        2.0 * a.dot(b.cross(c)).atan2(la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb)
    }).sum();
    sum.abs() > std::f64::consts::TAU
}

/// A surface of a solid, for those who only want to know what is there.
pub(crate) enum Shown {
    /// Square to `normal`, with so much area.
    Flat { at: DVec3, normal: DVec3, area: f64 },
    /// A cylinder, or a cone with `slope`; `hole` when the solid is outside
    /// of it. The points lie along its edges, no more than 15 degrees apart.
    Round { at: DVec3, up: DVec3, radius: f64, slope: f64, hole: bool, points: Vec<DVec3> },
}

/// The flat faces, cylinders and cones of a closed mesh. None when it cannot
/// be made out.
pub(crate) fn surfaces(m: &TriMesh) -> Option<Vec<Shown>> {
    let mut flat = flats(m)?;
    straighten(m, &mut flat);
    let solid = patches(m, &flat, true)?;
    let mut area = vec![0.0; flat.faces.len()];
    for (i, t) in m.tris.iter().enumerate() {
        let [a, b, c] = t.map(|v| m.p(v));
        area[flat.face_of[i]] += (b - a).cross(c - a).length() / 2.0;
    }
    let p = |v: u32| solid.moved.get(&v).copied().unwrap_or_else(|| m.p(v));
    Some(solid.patches.iter().filter_map(|patch| match &patch.surface {
        Surface::Plane { at, normal } => Some(Shown::Flat { at: *at, normal: *normal, area: area[patch.face] }),
        Surface::Round { round, .. } if round.tube > 0.0 => None,
        Surface::Round { round, out } => {
            let mut points = Vec::new();
            for (e, _) in patch.loops.iter().flatten() {
                let edge = &solid.edges[*e];
                let [a, b] = edge.ends.map(p);
                points.extend([a, b]);
                match &edge.curve {
                    Curve::Line => {}
                    Curve::Free(through) => points.extend(through.iter().map(|q| q.0)),
                    Curve::Arc { middle, up, side, long, short } => {
                        let other = up.cross(*side);
                        let angle = |q: DVec3| ((q - *middle).dot(other) / short).atan2((q - *middle).dot(*side) / long);
                        let (from, mut to) = (angle(a), angle(b));
                        if to <= from + 1e-9 {
                            to += std::f64::consts::TAU;
                        }
                        let steps = ((to - from) / 0.26).ceil() as usize;
                        points.extend((1..steps).map(|i| {
                            let t = from + (to - from) * i as f64 / steps as f64;
                            *middle + *side * (long * t.cos()) + other * (short * t.sin())
                        }));
                    }
                }
            }
            Some(Shown::Round { at: round.at, up: round.up, radius: round.radius, slope: round.slope, hole: !out, points })
        }
    }).collect())
}

/// Whether a point is inside a closed mesh.
pub(crate) fn within(m: &TriMesh, p: DVec3) -> bool {
    inside(m, &(0..m.tris.len()).collect::<Vec<_>>(), p)
}

fn mesh_solids(l: &mut Lines, m: &TriMesh) -> Option<Vec<usize>> {
    let mut flat = flats(m)?;
    straighten(m, &mut flat);
    let solid = patches(m, &flat, true).or_else(|| patches(m, &flat, false))?;
    // Which faces hang together: a part can be several pieces, or have a
    // closed hollow inside.
    let mut root: Vec<usize> = (0..flat.faces.len()).collect();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    let mut owner: HashMap<(u32, u32), usize> = HashMap::new();
    for (i, t) in m.tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
            if let Some(other) = owner.insert((a, b), flat.face_of[i]) {
                let (x, y) = (find(&mut root, other), find(&mut root, flat.face_of[i]));
                root[x] = y;
            }
        }
    }
    let mut pieces: Vec<(usize, Vec<usize>)> = Vec::new();
    for i in 0..m.tris.len() {
        let r = find(&mut root, flat.face_of[i]);
        match pieces.iter_mut().find(|p| p.0 == r) {
            Some(p) => p.1.push(i),
            None => pieces.push((r, vec![i])),
        }
    }
    let now = |v: u32| solid.moved.get(&v).copied().unwrap_or_else(|| m.p(v));
    let mut corners: HashMap<u32, usize> = HashMap::new();
    let mut edges: HashMap<usize, usize> = HashMap::new();
    let (mut solids, mut hollows) = (Vec::new(), Vec::new());
    for (r, tris) in pieces {
        let volume: f64 = tris.iter().map(|i| { let [a, b, c] = m.tris[*i].map(|v| m.p(v)); a.dot(b.cross(c)) / 6.0 }).sum();
        let mut faces = Vec::new();
        for patch in &solid.patches {
            if find(&mut root, patch.face) != r {
                continue;
            }
            let mut loops: Vec<Vec<(usize, bool)>> = patch.loops.iter().map(|ring| ring.iter().map(|(e, with)| {
                let id = *edges.entry(*e).or_insert_with(|| {
                    let Edge { ends, curve } = &solid.edges[*e];
                    let [a, b] = ends.map(|v| (now(v), *corners.entry(v).or_insert_with(|| l.vertex(now(v)))));
                    l.edge(a, b, curve)
                });
                (id, *with)
            }).collect()).collect();
            let (surface, mut out) = l.surface(&patch.surface);
            // A hollow is written as the solid that would fill it, and then
            // as turned inside out.
            if volume <= 0.0 {
                out = !out;
                for ring in &mut loops {
                    ring.reverse();
                    ring.iter_mut().for_each(|e| e.1 = !e.1);
                }
            }
            faces.push(l.face(&loops, surface, out));
        }
        let shell = l.shell(&faces);
        if volume > 0.0 { solids.push((shell, volume, tris, Vec::new())) } else { hollows.push((shell, m.p(m.tris[tris[0]][0]))) }
    }
    for (shell, at) in hollows {
        // It belongs to the smallest piece around it.
        let around = solids.iter_mut().filter(|s| inside(m, &s.2, at)).min_by(|a, b| a.1.total_cmp(&b.1))?;
        around.3.push(l.put(format_args!("ORIENTED_CLOSED_SHELL('',*,#{shell},.F.)")));
    }
    Some(solids.into_iter().map(|(shell, _, _, hollows)| if hollows.is_empty() {
        l.put(format_args!("MANIFOLD_SOLID_BREP('',#{shell})"))
    } else {
        l.put(format_args!("BREP_WITH_VOIDS('',#{shell},({}))", list(&hollows)))
    }).collect())
}

/// Now, as the header wants it, in universal time.
fn time() -> String {
    moment(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

/// A moment, in seconds since 1970, as 2026-12-31T10:20:30.
pub fn moment(seconds: u64) -> String {
    let s = seconds as i64;
    let (days, rest) = (s / 86400, s % 86400);
    // Days to a date, with years that begin in March.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}", doy - (153 * mp + 2) / 5 + 1, rest / 3600, rest / 60 % 60, rest % 60)
}

/// The parts as a STEP file. `exacts`, one a part, says which can be written
/// with true round faces; it may be shorter than `parts`.
pub fn bytes(parts: &[(String, &TriMesh)], finishes: &[Finish], exacts: &[Option<Exact>]) -> Result<Vec<u8>> {
    let mut l = Lines::default();
    let context = l.put(format_args!("APPLICATION_CONTEXT('core data for automotive mechanical design processes')"));
    l.put(format_args!("APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#{context})"));
    let product_context = l.put(format_args!("PRODUCT_CONTEXT('',#{context},'mechanical')"));
    let design = l.put(format_args!("PRODUCT_DEFINITION_CONTEXT('part definition',#{context},'design')"));
    let mm = l.put(format_args!("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))"));
    let rad = l.put(format_args!("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))"));
    let sr = l.put(format_args!("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())"));
    let exactness = l.put(format_args!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#{mm},'distance_accuracy_value','')", real(FLAT, 6)));
    let space = l.put(format_args!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{exactness}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{rad},#{sr}))REPRESENTATION_CONTEXT('','3D'))"));
    let origin = l.frame(DVec3::ZERO, DVec3::Z, DVec3::X);

    // A product with the shape that stands for it.
    let product = |l: &mut Lines, name: &str, about: &str, shape: &dyn Fn(&mut Lines) -> usize| {
        let name = quoted(name);
        let p = l.put(format_args!("PRODUCT({name},{name},{},(#{product_context}))", quoted(about)));
        l.put(format_args!("PRODUCT_RELATED_PRODUCT_CATEGORY('part','',(#{p}))"));
        let version = l.put(format_args!("PRODUCT_DEFINITION_FORMATION('','',#{p})"));
        let definition = l.put(format_args!("PRODUCT_DEFINITION('design','',#{version},#{design})"));
        let of = l.put(format_args!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
        let shape = shape(l);
        l.put(format_args!("SHAPE_DEFINITION_REPRESENTATION(#{of},#{shape})"));
        (definition, shape)
    };
    let mut made = Vec::new();
    for (i, (name, mesh)) in parts.iter().enumerate() {
        if mesh.tris.is_empty() {
            continue;
        }
        let solids = match exacts.get(i).copied().flatten() {
            Some(e) => round_solid(&mut l, &e),
            None => mesh_solids(&mut l, mesh).filter(|s| !s.is_empty()).ok_or_else(|| KernelError::InvalidDimension(format!("{name} is not a closed solid, so it cannot be written as STEP")))?,
        };
        let finish = finishes.get(i);
        let c = finish.map_or(Finish::GREY, |f| f.color).map(|v| real(f64::from(v) / 255.0, 6));
        let colour = l.put(format_args!("COLOUR_RGB('',{},{},{})", c[0], c[1], c[2]));
        let fill = l.put(format_args!("FILL_AREA_STYLE_COLOUR('',#{colour})"));
        let fill = l.put(format_args!("FILL_AREA_STYLE('',(#{fill}))"));
        let fill = l.put(format_args!("SURFACE_STYLE_FILL_AREA(#{fill})"));
        let side = l.put(format_args!("SURFACE_SIDE_STYLE('',(#{fill}))"));
        let usage = l.put(format_args!("SURFACE_STYLE_USAGE(.BOTH.,#{side})"));
        let style = l.put(format_args!("PRESENTATION_STYLE_ASSIGNMENT((#{usage}))"));
        let styled: Vec<usize> = solids.iter().map(|s| l.put(format_args!("STYLED_ITEM('',(#{style}),#{s})"))).collect();
        l.put(format_args!("MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',({}),#{space})", list(&styled)));
        let about = finish.and_then(|f| f.material.as_deref()).unwrap_or("");
        let quoted_name = quoted(name);
        made.push((name, product(&mut l, name, about, &|l| l.put(format_args!("ADVANCED_BREP_SHAPE_REPRESENTATION({quoted_name},(#{origin},{}),#{space})", list(&solids))))));
    }
    if made.is_empty() {
        return Err(KernelError::Empty);
    }
    if made.len() > 1 {
        let (whole, frame) = product(&mut l, "Assembly", "", &|l| l.put(format_args!("SHAPE_REPRESENTATION('',(#{origin}),#{space})")));
        for (i, (name, (part, shape))) in made.iter().enumerate() {
            let (n, name) = (i + 1, quoted(name));
            let use_of = l.put(format_args!("NEXT_ASSEMBLY_USAGE_OCCURRENCE('{n}',{name},'',#{whole},#{part},$)"));
            let place = l.put(format_args!("PRODUCT_DEFINITION_SHAPE('','',#{use_of})"));
            let same = l.put(format_args!("ITEM_DEFINED_TRANSFORMATION('','',#{origin},#{origin})"));
            let tie = l.put(format_args!("(REPRESENTATION_RELATIONSHIP('','',#{shape},#{frame})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{same})SHAPE_REPRESENTATION_RELATIONSHIP())"));
            l.put(format_args!("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{tie},#{place})"));
        }
    }
    let title = quoted(if made.len() == 1 { made[0].0 } else { "Assembly" });
    let mut out = format!("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Solids with flat, cylindrical, conical, spherical and toroidal faces; other curved surfaces are many small flat ones','{}'),'2;1');\nFILE_NAME({title},'{}',(''),(''),'Mechwright Studio','Mechwright Studio','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\nENDSEC;\nDATA;\n", crate::licence::line(), time());
    out.push_str(&l.text);
    out.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    Ok(out.into_bytes())
}
