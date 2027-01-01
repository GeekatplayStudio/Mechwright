//! Reading STEP (ISO 10303-21: AP203, AP214, AP242) from other CAD programs.
//!
//! A STEP file describes solids by their true faces: planes, cylinders,
//! splines. Solids here are triangles, so every face is turned into triangles
//! that lie within a few hundredths of a millimetre on it. Parts come in
//! where the assembly puts them, in millimetres, with names and colours.
//! Files that hold triangles instead of true faces are read as well.

mod curve;
mod face;
mod text;
mod triangles;

use std::collections::{HashMap, HashSet};

use glam::{DMat4, DVec3, DVec4};

use crate::{KernelError, Result, TriMesh, guarded};
use curve::{Basis, Curve, Patch, Surface};
use text::{Arg, File};

/// A solid of a STEP file.
#[derive(Clone, Debug, Default)]
pub struct Body {
    pub name: String,
    pub mesh: TriMesh,
    pub color: Option<[u8; 3]>,
    /// Faces that could not be understood; there are holes in their place.
    pub lost: usize,
}

const SOLIDS: [&str; 6] = ["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS", "FACETED_BREP", "SHELL_BASED_SURFACE_MODEL", triangles::KINDS[0], triangles::KINDS[1]];
/// Assemblies deeper than this, or with more parts, are not followed.
const DEEP: usize = 60;
const MANY: usize = 20_000;

/// Lengths and angles as the file counts them.
#[derive(Clone, Copy, PartialEq)]
struct Units {
    length: f64,
    angle: f64,
}

struct Reader<'a> {
    file: &'a File,
    units: Units,
    points: Vec<DVec3>,
    corners: HashMap<u64, u32>,
    edges: HashMap<u64, Option<Vec<u32>>>,
}

/// Three directions square to each other from a main one and a hint.
fn frame(z: Option<DVec3>, x: Option<DVec3>) -> [DVec3; 3] {
    let z = z.and_then(DVec3::try_normalize).unwrap_or(DVec3::Z);
    let x = x.and_then(|x| x.reject_from_normalized(z).try_normalize()).unwrap_or_else(|| {
        let x = if z.cross(DVec3::X).length() > 1e-6 { DVec3::X } else { DVec3::Y };
        x.reject_from_normalized(z).normalize()
    });
    [x, z.cross(x), z]
}

impl Reader<'_> {
    fn point(&self, id: u64) -> Option<DVec3> {
        self.file.get(id, "CARTESIAN_POINT")?;
        Some(self.file.xyz(id)? * self.units.length)
    }
    fn way(&self, arg: Option<&Arg>) -> Option<DVec3> {
        self.file.xyz(arg?.id()?)
    }
    fn long(&self, arg: Option<&Arg>) -> Option<f64> {
        Some(arg?.num()? * self.units.length)
    }

    /// A place with its directions: AXIS2_PLACEMENT_3D and its like.
    fn place(&self, id: u64) -> Option<(DVec3, [DVec3; 3])> {
        let (_, args) = self.file.kind(id);
        Some((self.point(args.get(1)?.id()?)?, frame(self.way(args.get(2)), self.way(args.get(3)))))
    }

    /// The arguments of a spline that are spread over several kinds when it
    /// has weights: without the name, the spline's own, then its knots.
    fn spline<'b>(&'b self, id: u64, base: &str) -> Option<(&'b [Arg], &'b [Arg], &'b str, Option<&'b [Arg]>)> {
        let with = format!("{base}_WITH_KNOTS");
        let (kind, args) = self.file.kind(id);
        let own = if base == "B_SPLINE_CURVE" { 5 } else { 7 };
        if !kind.is_empty() {
            return Some((args.get(1..1 + own)?, args.get(1 + own..)?, kind, None));
        }
        let records = self.file.records(id);
        let kind = records.iter().map(|r| r.0.as_str()).find(|k| *k == with || ["UNIFORM", "QUASI_UNIFORM", "BEZIER"].iter().any(|p| k.starts_with(p))).unwrap_or("BEZIER");
        let weights = self.file.get(id, &format!("RATIONAL_{base}")).and_then(|a| a.first()?.list());
        Some((self.file.get(id, base)?, self.file.get(id, &with).unwrap_or(&[]), kind, weights))
    }

    /// The knots of one direction, as written or as the kind says.
    fn basis(degree: f64, poles: usize, kind: &str, times: Option<&Arg>, knots: Option<&Arg>) -> Option<Basis> {
        let d = (1.0..=25.0).contains(&degree).then_some(degree as usize)?;
        if poles <= d {
            return None;
        }
        let all: Vec<f64> = if let (Some(times), Some(knots)) = (times.and_then(Arg::nums), knots.and_then(Arg::nums)) {
            times.iter().zip(knots).flat_map(|(n, k)| std::iter::repeat_n(k, (*n as usize).min(d + 1))).collect()
        } else if kind.starts_with("UNIFORM") {
            (0..poles + d + 1).map(|i| i as f64).collect()
        } else {
            let each = if kind.starts_with("BEZIER") { d } else { 1 };
            let spans = (poles - 1) / each - if each == 1 { d - 1 } else { 0 };
            let inner = (1..spans).flat_map(|i| std::iter::repeat_n(i as f64, each));
            std::iter::repeat_n(0.0, d + 1).chain(inner).chain(std::iter::repeat_n(spans as f64, d + 1)).collect()
        };
        Basis::new(d, all, poles)
    }

    /// A curve, and whether it is meant the other way round.
    fn curve(&self, id: u64, deep: usize) -> Option<(Curve, bool)> {
        if deep > 8 {
            return None;
        }
        let (kind, args) = self.file.kind(id);
        let straight = |c: Curve| Some((c, false));
        match kind {
            "LINE" => {
                let (_, v) = self.file.kind(args.get(2)?.id()?);
                let way = self.way(v.get(1))?.try_normalize()?;
                straight(Curve::Line { at: self.point(args.get(1)?.id()?)?, way })
            }
            "CIRCLE" | "ELLIPSE" => {
                let (at, [x, y, _]) = self.place(args.get(1)?.id()?)?;
                let (a, b) = (self.long(args.get(2))?, self.long(args.get(if kind == "CIRCLE" { 2 } else { 3 }))?);
                (a > 0.0 && b > 0.0).then_some((Curve::Round { at, x: x * a, y: y * b }, false))
            }
            "HYPERBOLA" => {
                let (at, [x, y, _]) = self.place(args.get(1)?.id()?)?;
                straight(Curve::Hyperbola { at, x: x * self.long(args.get(2))?, y: y * self.long(args.get(3))? })
            }
            "PARABOLA" => {
                let (at, [x, y, _]) = self.place(args.get(1)?.id()?)?;
                let f = self.long(args.get(2))?;
                straight(Curve::Parabola { at, x: x * f, y: y * f })
            }
            "POLYLINE" => {
                let mut points: Vec<DVec3> = args.get(1)?.ids().into_iter().map(|p| self.point(p)).collect::<Option<_>>()?;
                points.dedup();
                (points.len() > 1).then_some((Curve::Path(points), false))
            }
            "TRIMMED_CURVE" => {
                let (c, back) = self.curve(args.get(1)?.id()?, deep + 1)?;
                Some((c, back != args.get(4).is_some_and(|a| a.is("F"))))
            }
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" => self.curve(args.get(1)?.id()?, deep + 1),
            _ => {
                let (own, knots, kind, weights) = self.spline(id, "B_SPLINE_CURVE")?;
                let ids = own.get(1)?.ids();
                let weights: Vec<f64> = match weights {
                    Some(w) => w.iter().map(Arg::num).collect::<Option<_>>()?,
                    None => vec![1.0; ids.len()],
                };
                if weights.len() != ids.len() || weights.iter().any(|w| *w <= 0.0) {
                    return None;
                }
                let poles: Vec<DVec4> = ids.iter().zip(&weights).map(|(p, w)| Some((self.point(*p)? * *w).extend(*w))).collect::<Option<_>>()?;
                let basis = Self::basis(own.first()?.num()?, poles.len(), kind, knots.first(), knots.get(1))?;
                let mut curve = Curve::Spline { basis, poles, closed: false };
                let (a, b) = curve.range()?;
                let meets = curve.at(a).distance(curve.at(b)) < 1e-6;
                if let Curve::Spline { closed, .. } = &mut curve {
                    *closed = meets;
                }
                straight(curve)
            }
        }
    }

    /// A surface, and whether it is meant the other way round.
    fn surface(&self, id: u64, deep: usize) -> Option<(Surface, bool)> {
        if deep > 8 {
            return None;
        }
        let (kind, args) = self.file.kind(id);
        let place = || self.place(args.get(1)?.id()?);
        let straight = |s: Surface| Some((s, false));
        match kind {
            "PLANE" => {
                let (at, [x, y, _]) = place()?;
                straight(Surface::Plane { at, x, y })
            }
            "CYLINDRICAL_SURFACE" | "CONICAL_SURFACE" => {
                let (at, [x, y, up]) = place()?;
                let slope = if kind == "CONICAL_SURFACE" { (args.get(3)?.num()? * self.units.angle).tan() } else { 0.0 };
                straight(Surface::Cone { at, x, y, up, radius: self.long(args.get(2))?, slope })
            }
            "SPHERICAL_SURFACE" => {
                let (at, [x, y, up]) = place()?;
                straight(Surface::Ball { at, x, y, up, radius: self.long(args.get(2)).filter(|r| *r > 0.0)? })
            }
            "TOROIDAL_SURFACE" | "DEGENERATE_TOROIDAL_SURFACE" => {
                let (at, [x, y, up]) = place()?;
                straight(Surface::Ring { at, x, y, up, radius: self.long(args.get(2))?, tube: self.long(args.get(3)).filter(|r| *r > 0.0)? })
            }
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                let (curve, _) = self.curve(args.get(1)?.id()?, 0)?;
                let (_, v) = self.file.kind(args.get(2)?.id()?);
                straight(Surface::Sweep { curve, way: self.way(v.get(1))?.try_normalize()? })
            }
            "SURFACE_OF_REVOLUTION" => {
                let (curve, _) = self.curve(args.get(1)?.id()?, 0)?;
                let (at, [_, _, up]) = self.place(args.get(2)?.id()?)?;
                straight(Surface::Turn { curve, at, up })
            }
            "RECTANGULAR_TRIMMED_SURFACE" => {
                let (s, back) = self.surface(args.get(1)?.id()?, deep + 1)?;
                Some((s, back != (args.get(6)?.is("F") != args.get(7)?.is("F"))))
            }
            "CURVE_BOUNDED_SURFACE" => self.surface(args.get(1)?.id()?, deep + 1),
            "OFFSET_SURFACE" => {
                let (base, back) = self.surface(args.get(1)?.id()?, deep + 1)?;
                let by = self.long(args.get(2))? * if back { -1.0 } else { 1.0 };
                Some((Surface::Offset { base: Box::new(base), by }, back))
            }
            _ => {
                let (own, knots, kind, weights) = self.spline(id, "B_SPLINE_SURFACE")?;
                let rows: Vec<Vec<u64>> = own.get(2)?.list()?.iter().map(Arg::ids).collect();
                let n = rows.first()?.len();
                if rows.iter().any(|r| r.len() != n) {
                    return None;
                }
                let weights: Vec<f64> = match weights {
                    Some(w) => w.iter().map(Arg::nums).collect::<Option<Vec<_>>>()?.concat(),
                    None => vec![1.0; rows.len() * n],
                };
                let ids = rows.concat();
                if weights.len() != ids.len() {
                    return None;
                }
                let poles: Vec<DVec4> = ids.iter().zip(&weights).map(|(p, w)| Some((self.point(*p)? * *w).extend(*w))).collect::<Option<_>>()?;
                let u = Self::basis(own.first()?.num()?, rows.len(), kind, knots.first(), knots.get(2))?;
                let v = Self::basis(own.get(1)?.num()?, n, kind, knots.get(1), knots.get(3))?;
                straight(Surface::Spline(Box::new(Patch::new(u, v, poles)?)))
            }
        }
    }

    fn corner(&mut self, id: u64) -> Option<u32> {
        if let Some(v) = self.corners.get(&id) {
            return Some(*v);
        }
        let p = match self.file.kind(id) {
            ("VERTEX_POINT", args) => self.point(args.get(1)?.id()?)?,
            _ => self.point(id)?,
        };
        self.points.push(p);
        let v = self.points.len() as u32 - 1;
        self.corners.insert(id, v);
        Some(v)
    }

    /// The points along an edge, from its start to its end.
    fn edge(&mut self, id: u64) -> Option<Vec<u32>> {
        if let Some(e) = self.edges.get(&id) {
            return e.clone();
        }
        let made = self.trace(id);
        self.edges.insert(id, made.clone());
        made
    }

    fn trace(&mut self, id: u64) -> Option<Vec<u32>> {
        let args = self.file.get(id, "EDGE_CURVE")?;
        let (start, end) = (self.corner(args.get(1)?.id()?)?, self.corner(args.get(2)?.id()?)?);
        let Some((curve, back)) = args.get(3)?.id().and_then(|c| self.curve(c, 0)) else { return Some(vec![start, end]) };
        let with = args.get(4)?.is("F") == back;
        let (first, last) = if with { (start, end) } else { (end, start) };
        let (a, b) = (self.points[first as usize], self.points[last as usize]);
        let (from, mut to) = (curve.param(a), curve.param(b));
        if let Some(by) = curve.period() {
            let small = by * 1e-9;
            if start == end || to <= from + small {
                to = from + (to - from).rem_euclid(by);
                if to <= from + small {
                    to = from + by;
                }
            }
            // Two corners at one place that are not one corner.
            if start != end && to - from > by * (1.0 - 1e-6) && a.distance(b) < 1e-7 {
                to = from;
            }
        }
        let times = match &curve {
            Curve::Round { x, y, .. } if (x.length() - y.length()).abs() < 1e-9 * x.length() => face::round(*x, *y, from, to),
            _ => {
                let (low, high) = (from.min(to), from.max(to));
                let mut stops = vec![low];
                stops.extend(curve.breaks(low, high));
                stops.push(high);
                let mut out = Vec::new();
                for w in stops.windows(2) {
                    let first = out.is_empty();
                    if !first || w[0] > low {
                        out.push(w[0]);
                    }
                    between(&curve, w[0], w[1], 0, &mut out);
                }
                thin(&curve, low, high, out, to < from)
            }
        };
        let mut all = vec![first];
        for t in times {
            self.points.push(curve.at(t));
            all.push(self.points.len() as u32 - 1);
        }
        all.push(last);
        if !with {
            all.reverse();
        }
        Some(all)
    }

    /// The outlines of a face as points, its surface on their left.
    fn rings(&mut self, bounds: &[u64], whole: bool, back: bool) -> Option<Vec<Vec<u32>>> {
        let mut loops: Vec<Vec<(u64, bool)>> = Vec::new();
        let mut plain: Vec<Vec<u32>> = Vec::new();
        for b in bounds {
            let (_, args) = self.file.kind(*b);
            let with = !args.get(2)?.is("F") != back;
            let ring = args.get(1)?.id()?;
            match self.file.kind(ring) {
                ("EDGE_LOOP", a) => {
                    let mut edges: Vec<(u64, bool)> = a.get(1)?.ids().into_iter().map(|o| {
                        let (_, a) = self.file.kind(o);
                        Some((a.get(3)?.id()?, !a.get(4)?.is("F")))
                    }).collect::<Option<_>>()?;
                    if !with {
                        edges.reverse();
                        edges.iter_mut().for_each(|e| e.1 = !e.1);
                    }
                    loops.push(edges);
                }
                ("POLY_LOOP", a) => {
                    let mut ring: Vec<u32> = a.get(1)?.ids().into_iter().map(|p| self.corner(p)).collect::<Option<_>>()?;
                    if !with {
                        ring.reverse();
                    }
                    plain.push(ring);
                }
                // A tip, where there is nothing to cut.
                ("VERTEX_LOOP", _) => {}
                _ => return None,
            }
        }
        let mut traced: HashMap<u64, Vec<u32>> = HashMap::new();
        for (e, _) in loops.iter().flatten() {
            traced.insert(*e, self.edge(*e)?);
        }
        // An edge without length is a tip as well.
        let size = |l: &[u32]| l.windows(2).map(|w| self.points[w[0] as usize].distance(self.points[w[1] as usize])).sum::<f64>();
        loops.iter_mut().for_each(|l| l.retain(|e| size(&traced[&e.0]) > 1e-9));
        if whole {
            loops = face::unseamed(loops, |e, with| {
                let l = &traced[&e];
                if with { [l[0], l[l.len() - 1]] } else { [l[l.len() - 1], l[0]] }
            });
        }
        for l in loops {
            let mut ring: Vec<u32> = Vec::new();
            for (e, with) in l {
                let own = &traced[&e];
                let n = own.len() - 1;
                ring.extend((0..n).map(|i| own[if with { i } else { n - i }]));
            }
            plain.push(ring);
        }
        for ring in &mut plain {
            ring.dedup_by(|a, b| self.points[*a as usize].distance(self.points[*b as usize]) < 1e-9);
            while ring.len() > 1 && self.points[ring[0] as usize].distance(self.points[ring[ring.len() - 1] as usize]) < 1e-9 {
                ring.pop();
            }
        }
        plain.retain(|r| r.len() > 1);
        Some(plain)
    }

    /// The edges of a face and which way it uses them, without those that
    /// are only where it was cut open.
    fn borders(&self, face: u64) -> Vec<(u64, bool)> {
        let (kind, args) = self.file.kind(face);
        if kind == "ORIENTED_FACE" {
            let back = args.get(3).is_some_and(|a| a.is("F"));
            return args.get(2).and_then(Arg::id).map(|f| self.borders(f)).unwrap_or_default().into_iter().map(|e| (e.0, e.1 != back)).collect();
        }
        let mut all: Vec<(u64, bool)> = Vec::new();
        for b in args.get(1).map(Arg::ids).unwrap_or_default() {
            let (_, a) = self.file.kind(b);
            let back = a.get(2).is_some_and(|a| a.is("F"));
            let Some(("EDGE_LOOP", l)) = a.get(1).and_then(Arg::id).map(|l| self.file.kind(l)) else { continue };
            for o in l.get(1).map(Arg::ids).unwrap_or_default() {
                let (_, a) = self.file.kind(o);
                if let Some(e) = a.get(3).and_then(Arg::id) {
                    all.push((e, a.get(4).is_some_and(|a| a.is("F")) == back));
                }
            }
        }
        let used: HashSet<(u64, bool)> = all.iter().copied().collect();
        all.retain(|e| !used.contains(&(e.0, !e.1)));
        all
    }

    /// Two faces use the edge between them in opposite ways. Not every
    /// program keeps to that: these faces are to be turned.
    fn turned(&self, faces: &[u64]) -> Vec<bool> {
        let borders: Vec<Vec<(u64, bool)>> = faces.iter().map(|f| self.borders(*f)).collect();
        let mut at: HashMap<u64, Vec<(usize, bool)>> = HashMap::new();
        for (i, own) in borders.iter().enumerate() {
            own.iter().for_each(|(e, with)| at.entry(*e).or_default().push((i, *with)));
        }
        let mut turn: Vec<Option<bool>> = vec![None; faces.len()];
        for start in 0..faces.len() {
            if turn[start].is_some() {
                continue;
            }
            turn[start] = Some(false);
            let mut group = vec![start];
            let mut i = 0;
            while i < group.len() {
                let f = group[i];
                i += 1;
                for (e, with) in &borders[f] {
                    let Some([a, b]) = at.get(e).and_then(|l| <[(usize, bool); 2]>::try_from(l.as_slice()).ok()) else { continue };
                    let (g, other) = if a.0 == f { b } else { a };
                    if turn[g].is_none() {
                        turn[g] = Some(turn[f].unwrap_or(false) != (other == *with));
                        group.push(g);
                    }
                }
            }
            // The fewer are the wrong ones.
            if group.iter().filter(|g| turn[**g] == Some(true)).count() * 2 > group.len() {
                group.iter().for_each(|g| turn[*g] = turn[*g].map(|t| !t));
            }
        }
        turn.into_iter().map(|t| t.unwrap_or(false)).collect()
    }

    /// A face so narrow that it is hardly more than a line, closed from one
    /// side to the other. Only its outline matters: others are beside it.
    fn sliver(&self, rings: &[Vec<u32>]) -> Option<Vec<[u32; 3]>> {
        let [ring] = rings else { return None };
        let n = ring.len();
        let p = |i: u32| self.points[i as usize];
        // From both ends of the longest way through it, along both sides.
        let far = |i: usize| (0..n).max_by(|a, b| p(ring[*a]).distance(p(ring[i])).total_cmp(&p(ring[*b]).distance(p(ring[i]))));
        let a = far(0)?;
        let across = (far(a)? + n - a) % n;
        let one: Vec<u32> = (0..=across).map(|i| ring[(a + i) % n]).collect();
        let two: Vec<u32> = (across..=n).rev().map(|i| ring[(a + i) % n]).collect();
        let along = |v: u32| p(v).distance(p(ring[a]));
        let (mut i, mut k) = (0, 0);
        let mut out = Vec::new();
        while i + 1 < one.len() || k + 1 < two.len() {
            if k + 1 == two.len() || i + 1 < one.len() && along(one[i + 1]) < along(two[k + 1]) {
                out.push([one[i], one[i + 1], two[k]]);
                i += 1;
            } else {
                out.push([one[i], two[k + 1], two[k]]);
                k += 1;
            }
        }
        out.retain(|t| t[0] != t[1] && t[1] != t[2] && t[2] != t[0]);
        let long: f64 = (0..n).map(|i| p(ring[i]).distance(p(ring[(i + 1) % n]))).sum();
        let size: f64 = out.iter().map(|t| (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).length() / 2.0).sum();
        (size < 0.05 * long).then_some(out)
    }

    fn face(&mut self, id: u64, turn: bool) -> Option<Vec<[u32; 3]>> {
        let (kind, args) = self.file.kind(id);
        if kind == "ORIENTED_FACE" {
            let mut tris = self.face(args.get(2)?.id()?, turn)?;
            if args.get(3)?.is("F") {
                tris.iter_mut().for_each(|t| t.swap(1, 2));
            }
            return Some(tris);
        }
        let bounds = args.get(1)?.ids();
        let out = !args.get(3).is_some_and(|a| a.is("F"));
        let Some((surface, back)) = args.get(2).and_then(Arg::id).and_then(|s| self.surface(s, 0)) else { return None };
        let same = out != back;
        let whole = surface.period().iter().any(Option::is_some);
        let mut rings = self.rings(&bounds, whole, same == turn)?;
        // Between two lines that are one there is nothing.
        let any = !rings.is_empty();
        rings.retain(|r| r.len() > 2);
        if rings.is_empty() && (any || !whole) {
            return Some(Vec::new());
        }
        let points = &mut self.points;
        let mut mesh = |rings: &[Vec<u32>]| guarded(|| Ok(face::mesh(&surface, rings, points))).ok().flatten();
        let mut made = mesh(&rings);
        if turn && whole {
            // Either its outline runs the wrong way or all of it is inside
            // out. Of what these leave of a ball the smaller piece is meant.
            rings.iter_mut().for_each(|r| r.reverse());
            let mut other = mesh(&rings);
            other.iter_mut().flatten().for_each(|t| t.swap(1, 2));
            let size = |m: &Option<Vec<[u32; 3]>>| m.as_ref().map_or(f64::INFINITY, |m| m.iter().map(|t| {
                let [a, b, c] = t.map(|v| self.points[v as usize]);
                (b - a).cross(c - a).length()
            }).sum());
            if size(&other) < size(&made) * 0.999 {
                made = other;
            }
        }
        let mut tris = made.or_else(|| self.sliver(&rings))?;
        if !same {
            tris.iter_mut().for_each(|t| t.swap(1, 2));
        }
        Some(tris)
    }

    /// The faces of a shell, and whether all of it is inside out.
    fn shell(&self, id: u64) -> (Vec<u64>, bool) {
        let (kind, args) = self.file.kind(id);
        if kind.starts_with("ORIENTED_") {
            let (faces, back) = args.get(2).and_then(Arg::id).map_or((Vec::new(), false), |s| self.shell(s));
            return (faces, back != args.get(3).is_some_and(|a| a.is("F")));
        }
        (args.get(1).map(Arg::ids).unwrap_or_default(), false)
    }

    fn shells(&self, solid: u64) -> Vec<u64> {
        let (kind, args) = self.file.kind(solid);
        match kind {
            "SHELL_BASED_SURFACE_MODEL" => args.get(1).map(Arg::ids).unwrap_or_default(),
            _ => args.get(1).and_then(Arg::id).into_iter().chain(args.get(2).map(Arg::ids).unwrap_or_default()).collect(),
        }
    }

    fn solid(&mut self, id: u64) -> (TriMesh, usize) {
        // Each solid has points of its own: two may share corners in a file.
        self.points.clear();
        self.corners.clear();
        self.edges.clear();
        let (mut tris, mut lost) = (Vec::new(), 0);
        let solid = self.file.kind(id).0 != "SHELL_BASED_SURFACE_MODEL";
        for (i, shell) in self.shells(id).into_iter().enumerate() {
            let (faces, mut back) = self.shell(shell);
            let mut own: Vec<[u32; 3]> = Vec::new();
            let turn = self.turned(&faces);
            for (f, turn) in faces.into_iter().zip(turn) {
                match self.face(f, turn) {
                    Some(t) => own.extend(t),
                    None => lost += 1,
                }
            }
            if solid {
                // Programs do not agree on which way a hollow is written, but
                // the first is always the outside.
                let volume: f64 = own.iter().map(|t| t.map(|v| self.points[v as usize])).map(|[a, b, c]| a.dot(b.cross(c))).sum();
                back = (volume < 0.0) == (i == 0);
            }
            if back {
                own.iter_mut().for_each(|t| t.swap(1, 2));
            }
            tris.extend(own);
        }
        let mut names: HashMap<u32, u32> = HashMap::new();
        let mut mesh = TriMesh::default();
        for t in tris {
            mesh.tris.push(t.map(|v| *names.entry(v).or_insert_with(|| {
                mesh.positions.push(self.points[v as usize].to_array());
                mesh.positions.len() as u32 - 1
            })));
        }
        (mesh, lost)
    }
}

/// Values between two along a curve, so many that it does not show.
fn between(curve: &Curve, a: f64, b: f64, deep: u32, out: &mut Vec<f64>) {
    let m = (a + b) / 2.0;
    let (p, q) = (curve.at(a), curve.at(b));
    let off = [0.25, 0.5, 0.75].map(|s| {
        let r = curve.at(a + (b - a) * s);
        let way = q - p;
        let t = if way.length_squared() > 0.0 { ((r - p).dot(way) / way.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
        r.distance(p + way * t)
    }).into_iter().fold(0.0, f64::max);
    if deep < 14 && face::coarse(p.distance(q), off) {
        between(curve, a, m, deep + 1, out);
        out.push(m);
        between(curve, m, b, deep + 1, out);
    }
}

/// Without the values that are not needed to follow the curve.
fn thin(curve: &Curve, low: f64, high: f64, all: Vec<f64>, back: bool) -> Vec<f64> {
    let mut stops = vec![low];
    stops.extend(all);
    stops.push(high);
    let points: Vec<DVec3> = stops.iter().map(|t| curve.at(*t)).collect();
    let mut out = Vec::new();
    let mut last = 0;
    for i in 1..stops.len() - 1 {
        // Leave it out when the next one can still be seen from the last.
        let (a, b) = (points[last], points[i + 1]);
        let way = (b - a).normalize_or_zero();
        let off = points[last + 1..=i].iter().map(|p| (*p - a).reject_from(if way == DVec3::ZERO { DVec3::X } else { way }).length()).fold(0.0, f64::max);
        if way == DVec3::ZERO || face::coarse(a.distance(b), off * 1.5) {
            out.push(stops[i]);
            last = i;
        }
    }
    if back {
        out.reverse();
    }
    out
}

/// What belongs together in the file: representations, and where they are.
struct Tree<'a> {
    file: &'a File,
    /// The group each representation is in: several describe one part.
    group: HashMap<u64, u64>,
    /// For each group what is in it: another group, where, and its name.
    inside: HashMap<u64, Vec<(u64, DMat4, Option<String>)>>,
    names: HashMap<u64, String>,
}

fn units(file: &File, context: Option<u64>) -> Units {
    let mut out = Units { length: 1.0, angle: 1.0 };
    let Some(all) = context.and_then(|c| file.get(c, "GLOBAL_UNIT_ASSIGNED_CONTEXT")).and_then(|a| a.first()) else { return out };
    for id in all.ids() {
        let length = file.get(id, "LENGTH_UNIT").is_some();
        let angle = file.get(id, "PLANE_ANGLE_UNIT").is_some();
        if !length && !angle {
            continue;
        }
        let size = unit(file, id, 0).filter(|s| s.is_finite() && *s > 0.0).unwrap_or(if length { 1e-3 } else { 1.0 });
        if length {
            out.length = size * 1000.0;
        } else {
            out.angle = size;
        }
    }
    out
}

/// A unit in metres or radians.
fn unit(file: &File, id: u64, deep: usize) -> Option<f64> {
    if let Some(si) = file.get(id, "SI_UNIT") {
        let Some(Arg::Word(prefix)) = si.first() else { return Some(1.0) };
        let n = ["NANO", "MICRO", "MILLI", "CENTI", "DECI", "DECA", "HECTO", "KILO"].iter().position(|p| p == prefix)?;
        return Some([1e-9, 1e-6, 1e-3, 1e-2, 1e-1, 1e1, 1e2, 1e3][n]);
    }
    let by = file.get(id, "CONVERSION_BASED_UNIT")?.get(1)?.id().filter(|_| deep < 5)?;
    let measure = file.records(by).iter().find(|r| r.1.len() == 2 && r.1[0].num().is_some())?;
    Some(measure.1[0].num()? * unit(file, measure.1[1].id()?, deep + 1)?)
}

fn is_shape(file: &File, id: u64) -> bool {
    file.records(id).iter().any(|r| r.0.ends_with("SHAPE_REPRESENTATION") && r.1.len() >= 3 && r.0 != "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION")
}

fn parts_of(file: &File, rep: u64) -> (Vec<u64>, Option<u64>) {
    let found = file.records(rep).iter().find(|r| r.1.len() >= 3 && r.1[1].list().is_some());
    found.map_or((Vec::new(), None), |r| (r.1[1].ids(), r.1[2].id()))
}

/// From a place's own directions to the whole, in the file's own lengths.
fn pose(file: &File, id: u64) -> DMat4 {
    let (kind, a) = file.kind(id);
    let way = |i: usize| a.get(i).and_then(Arg::id).and_then(|d| file.xyz(d));
    if kind.starts_with("CARTESIAN_TRANSFORMATION_OPERATOR") {
        // Name, (description,) three directions, a point, and a scale.
        let at = (1..a.len()).find(|i| a[*i].id().is_some_and(|d| file.get(d, "CARTESIAN_POINT").is_some()));
        let origin = at.and_then(way).unwrap_or(DVec3::ZERO);
        let first = at.map_or(1, |i| i.saturating_sub(2));
        let z = at.and_then(|i| way(i + 2));
        let [x, y, z] = frame(z, way(first));
        let y = way(first + 1).filter(|w| w.dot(y) < 0.0).map_or(y, |_| -y);
        let size = at.and_then(|i| a.get(i + 1)).and_then(Arg::num).unwrap_or(1.0);
        return DMat4::from_cols((x * size).extend(0.0), (y * size).extend(0.0), (z * size).extend(0.0), origin.extend(1.0));
    }
    let [x, y, z] = frame(way(2), way(3));
    DMat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), way(1).unwrap_or(DVec3::ZERO).extend(1.0))
}

/// The same with the move in millimetres.
fn in_mm(m: DMat4, length: f64) -> DMat4 {
    let mut m = m;
    m.w_axis = (m.w_axis.truncate() * length).extend(1.0);
    m
}

impl<'a> Tree<'a> {
    fn new(file: &'a File) -> Tree<'a> {
        let reps: Vec<u64> = file.of(&["SHAPE_REPRESENTATION", "ADVANCED_BREP_SHAPE_REPRESENTATION", "FACETED_BREP_SHAPE_REPRESENTATION", "MANIFOLD_SURFACE_SHAPE_REPRESENTATION", "GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION", "TESSELLATED_SHAPE_REPRESENTATION"]).filter(|r| is_shape(file, *r)).collect();
        let mut group: HashMap<u64, u64> = reps.iter().map(|r| (*r, *r)).collect();
        let pair = |id: u64| file.get(id, "SHAPE_REPRESENTATION_RELATIONSHIP").filter(|a| a.len() >= 4).or_else(|| file.get(id, "REPRESENTATION_RELATIONSHIP")).and_then(|a| Some((a.get(2)?.id()?, a.get(3)?.id()?)));
        let moved: Vec<u64> = file.of(&["REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION"]).collect();
        // Representations that are one without a move.
        for r in file.of(&["SHAPE_REPRESENTATION_RELATIONSHIP", "REPRESENTATION_RELATIONSHIP"]).filter(|r| !moved.contains(r)) {
            if let Some((a, b)) = pair(r) && let (Some(a), Some(b)) = (group.get(&a).copied(), group.get(&b).copied()) && a != b {
                group.values_mut().filter(|g| **g == b).for_each(|g| *g = a);
            }
        }
        let mut tree = Tree { file, group, inside: HashMap::new(), names: HashMap::new() };
        // The product each group is, and its name.
        let id = |kind: &str, of: u64, i: usize| file.get(of, kind).and_then(|a| a.get(i)).and_then(Arg::id);
        let any = |of: u64, i: usize| file.records(of).first().and_then(|r| r.1.get(i)).and_then(Arg::id);
        let named = |definition: u64| {
            let product = any(any(definition, 2)?, 2)?;
            let (_, a) = file.kind(product);
            [a.get(1), a.first()].into_iter().flatten().filter_map(Arg::text).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).find(|t| !t.is_empty())
        };
        let mut shape_of: HashMap<u64, u64> = HashMap::new();
        for s in file.of(&["SHAPE_DEFINITION_REPRESENTATION"]) {
            let (Some(what), Some(rep)) = (id("SHAPE_DEFINITION_REPRESENTATION", s, 0), id("SHAPE_DEFINITION_REPRESENTATION", s, 1)) else { continue };
            // Not what only tells about a side of a part, to check it by.
            let Some(definition) = any(what, 2).filter(|d| file.records(*d).iter().any(|r| r.0.starts_with("PRODUCT_DEFINITION"))) else { continue };
            let Some(g) = tree.group.get(&rep).copied() else { continue };
            shape_of.insert(definition, g);
            if let Some(n) = named(definition) {
                tree.names.entry(g).or_insert(n);
            }
        }
        // One part in another, by a move between both.
        let mut used = HashSet::new();
        for c in file.of(&["CONTEXT_DEPENDENT_SHAPE_REPRESENTATION"]) {
            let (_, a) = file.kind(c);
            let (Some(link), Some(what)) = (a.first().and_then(Arg::id), a.get(1).and_then(Arg::id)) else { continue };
            let usage = any(what, 2).unwrap_or(0);
            let (into, from) = (any(usage, 3), any(usage, 4));
            used.insert(link);
            tree.join(link, into.and_then(|d| shape_of.get(&d)).copied(), from.and_then(|d| shape_of.get(&d)).copied(), from.and_then(named));
        }
        for link in moved.iter().filter(|l| !used.contains(l)) {
            tree.join(*link, None, None, None);
        }
        for rep in &reps {
            for item in parts_of(file, *rep).0 {
                if let Some(a) = file.get(item, "MAPPED_ITEM") && let (Some(map), Some(to)) = (a.get(1).and_then(Arg::id), a.get(2).and_then(Arg::id)) {
                    let (_, m) = file.kind(map);
                    if let (Some(origin), Some(rep2)) = (m.first().and_then(Arg::id), m.get(1).and_then(Arg::id)) && let Some(g) = tree.group.get(&rep2) {
                        let (g, here) = (*g, tree.group[rep]);
                        let length = units(file, parts_of(file, *rep).1).length;
                        let m = in_mm(pose(file, to), length) * in_mm(pose(file, origin), units(file, parts_of(file, rep2).1).length).inverse();
                        tree.inside.entry(here).or_default().push((g, m, None));
                    }
                }
            }
        }
        tree
    }

    fn join(&mut self, link: u64, into: Option<u64>, from: Option<u64>, name: Option<String>) {
        let file = self.file;
        let Some(a) = file.get(link, "REPRESENTATION_RELATIONSHIP") else { return };
        let (Some(one), Some(two)) = (a.get(2).and_then(Arg::id), a.get(3).and_then(Arg::id)) else { return };
        let Some(t) = file.get(link, "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION").and_then(|a| a.first()).and_then(Arg::id) else { return };
        let (Some(g1), Some(g2)) = (self.group.get(&one).copied(), self.group.get(&two).copied()) else { return };
        let (_, a) = file.kind(t);
        let (Some(i1), Some(i2)) = (a.get(2).and_then(Arg::id), a.get(3).and_then(Arg::id)) else { return };
        let place = |rep: u64, item: u64| in_mm(pose(file, item), units(file, parts_of(file, rep).1).length);
        let (m1, m2) = (place(one, i1), place(two, i2));
        // Usually the first is the part and the second what it is in; some
        // programs write it the other way.
        let back = into == Some(g1) && from != Some(g1);
        let (child, parent, m) = if back { (g2, g1, m1 * m2.inverse()) } else { (g1, g2, m2 * m1.inverse()) };
        if child != parent && m.is_finite() {
            self.inside.entry(parent).or_default().push((child, m, name));
        }
    }
}

/// The colour given to an entity: the first one its styles lead to, before
/// those of its lines.
fn colors(file: &File) -> HashMap<u64, [u8; 3]> {
    fn dig(file: &File, id: u64, deep: usize) -> Option<[u8; 3]> {
        if deep > 9 {
            return None;
        }
        let (kind, a) = file.kind(id);
        match kind {
            "COLOUR_RGB" => {
                let c = [1, 2, 3].map(|i| a.get(i).and_then(Arg::num).unwrap_or(0.5));
                // Some count to 255.
                let top = if c.iter().any(|c| *c > 1.0) { 1.0 } else { 255.0 };
                return Some(c.map(|c| (c * top).round().clamp(0.0, 255.0) as u8));
            }
            "DRAUGHTING_PRE_DEFINED_COLOUR" => {
                return Some(match a.first()?.text()? {
                    "red" => [255, 0, 0],
                    "green" => [0, 255, 0],
                    "blue" => [0, 0, 255],
                    "yellow" => [255, 255, 0],
                    "magenta" => [255, 0, 255],
                    "cyan" => [0, 255, 255],
                    "black" => [0, 0, 0],
                    "white" => [255, 255, 255],
                    _ => return None,
                });
            }
            "CURVE_STYLE" | "POINT_STYLE" | "TEXT_STYLE" => return None,
            _ => {}
        }
        fn refs(a: &Arg, out: &mut Vec<u64>) {
            match a {
                Arg::Ref(n) => out.push(*n),
                Arg::List(l) | Arg::Typed(_, l) => l.iter().for_each(|a| refs(a, out)),
                _ => {}
            }
        }
        let mut next = Vec::new();
        file.records(id).iter().flat_map(|r| &r.1).for_each(|a| refs(a, &mut next));
        next.into_iter().find_map(|n| dig(file, n, deep + 1))
    }
    let mut out = HashMap::new();
    for s in file.of(&["STYLED_ITEM", "OVER_RIDING_STYLED_ITEM"]) {
        let args = file.get(s, "STYLED_ITEM").or_else(|| file.get(s, "OVER_RIDING_STYLED_ITEM")).unwrap_or(&[]);
        if let (Some(styles), Some(item)) = (args.get(1), args.get(2).and_then(Arg::id)) && let Some(c) = styles.ids().into_iter().find_map(|s| dig(file, s, 0)) {
            out.entry(item).or_insert(c);
        }
    }
    out
}

/// The solids of a STEP file, each where the file puts it, in millimetres.
pub fn read(bytes: &[u8], stem: &str) -> Result<Vec<Body>> {
    let file = File::read(bytes)?;
    let tree = Tree::new(&file);
    let colors = colors(&file);
    // What is to be made: a solid, where, and what it is called.
    let mut jobs: Vec<(u64, Units, DMat4, String)> = Vec::new();
    let all: HashSet<u64> = file.of(&SOLIDS).collect();
    let mut holds: HashMap<u64, Vec<(u64, Units)>> = HashMap::new();
    let mut groups: Vec<u64> = Vec::new();
    for id in file.order() {
        if let Some(g) = tree.group.get(&id) {
            if !groups.contains(g) {
                groups.push(*g);
            }
            let (items, context) = parts_of(&file, id);
            let u = units(&file, context);
            let own = holds.entry(*g).or_default();
            for i in items.into_iter().filter(|i| all.contains(i)) {
                if !own.iter().any(|o| o.0 == i) {
                    own.push((i, u));
                }
            }
        }
    }
    // Triangles beside the true faces are the same part once more, to show it.
    // They may be listed once more in a representation of their own.
    let twins: HashSet<u64> = holds.values().filter(|own| own.iter().any(|s| !triangles::is(&file, s.0))).flatten().map(|s| s.0).chain(all.iter().copied().filter(|s| triangles::stands_for(&file, *s).is_some_and(|o| all.contains(&o)))).filter(|s| triangles::is(&file, *s)).collect();
    holds.values_mut().for_each(|own| own.retain(|s| !twins.contains(&s.0)));
    let children: HashSet<u64> = tree.inside.values().flatten().map(|c| c.0).collect();
    // The solids of a part may be listed again, under no name, to check them by.
    let twice = |g: &u64| !tree.names.contains_key(g) && !tree.inside.contains_key(g) && holds.get(g).is_some_and(|own| own.iter().all(|s| groups.iter().any(|o| o != g && tree.names.contains_key(o) && holds[o].iter().any(|t| t.0 == s.0))));
    let mut stack: Vec<(u64, DMat4, Option<String>, usize)> = groups.iter().rev().filter(|g| !children.contains(g) && !twice(g)).map(|g| (*g, DMat4::IDENTITY, None, 0)).collect();
    while let Some((g, at, name, deep)) = stack.pop() {
        if jobs.len() > MANY || stack.len() > MANY {
            return Err(KernelError::Io(format!("this STEP file holds more than {MANY} parts")));
        }
        let name = tree.names.get(&g).cloned().or(name);
        if let Some(own) = holds.get(&g) {
            for (i, (s, u)) in own.iter().enumerate() {
                let own_name = file.kind(*s).1.first().and_then(Arg::text).map(str::trim).filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("none"));
                let name = match (&name, own_name) {
                    (Some(n), _) if own.len() == 1 => n.clone(),
                    (Some(n), Some(o)) if o != n => format!("{n}: {o}"),
                    (Some(n), _) => format!("{n} {}", i + 1),
                    (None, Some(o)) => o.to_owned(),
                    (None, None) => stem.to_owned(),
                };
                jobs.push((*s, *u, at, name));
            }
        }
        if deep < DEEP {
            for (c, m, n) in tree.inside.get(&g).into_iter().flatten().rev() {
                stack.push((*c, at * *m, n.clone(), deep + 1));
            }
        }
    }
    // Solids that belong to nothing are where they are.
    if jobs.is_empty() {
        let context = file.of(&["GLOBAL_UNIT_ASSIGNED_CONTEXT"]).next();
        jobs = file.of(&SOLIDS).filter(|s| !twins.contains(s)).map(|s| (s, units(&file, context), DMat4::IDENTITY, stem.to_owned())).collect();
    }
    if jobs.is_empty() {
        return Err(KernelError::Io("this STEP file holds no solids, only lines or loose surfaces".into()));
    }
    let mut once: Vec<(u64, Units)> = Vec::new();
    for (s, u, _, _) in &jobs {
        if !once.iter().any(|o| o.0 == *s && o.1 == *u) {
            once.push((*s, *u));
        }
    }
    let made = crate::clash::in_parallel(once.len(), |i| {
        let (s, units) = once[i];
        let mut reader = Reader { file: &file, units, points: Vec::new(), corners: HashMap::new(), edges: HashMap::new() };
        let flat = triangles::is(&file, s);
        let (mesh, lost) = if flat { triangles::solid(&file, s, units.length) } else { reader.solid(s) };
        let shells = if flat { Vec::new() } else { reader.shells(s) };
        // Its own colour, or what most of its faces have.
        let faces: Vec<u64> = if flat { triangles::faces(&file, s) } else { shells.iter().flat_map(|h| reader.shell(*h).0).collect() };
        let most = || {
            let mut count: HashMap<[u8; 3], usize> = HashMap::new();
            faces.iter().filter_map(|f| colors.get(f)).for_each(|c| *count.entry(*c).or_default() += 1);
            count.into_iter().max_by_key(|c| (c.1, c.0)).map(|c| c.0)
        };
        let color = colors.get(&s).copied().or_else(|| shells.iter().find_map(|h| colors.get(h).copied())).or_else(most);
        (mesh, lost, color)
    });
    let mut out = Vec::new();
    for (s, u, at, name) in jobs {
        let Some(i) = once.iter().position(|o| o.0 == s && o.1 == u) else { continue };
        let (mesh, lost, color) = &made[i];
        let mut mesh = mesh.clone();
        mesh.positions.iter_mut().for_each(|p| *p = at.transform_point3(DVec3::from_array(*p)).to_array());
        if at.determinant() < 0.0 {
            mesh.tris.iter_mut().for_each(|t| t.swap(1, 2));
        }
        out.push(Body { name, mesh, color: *color, lost: *lost });
    }
    Ok(out)
}
