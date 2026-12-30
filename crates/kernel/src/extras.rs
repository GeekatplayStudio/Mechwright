//! Electronics openings, bars along a path, board outlines from KiCad, an
//! anchor escapement, wall-thickness checks and drawing sheets.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use glam::{DMat4, DVec2, DVec3};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use manifold_rust::manifold::Manifold;

use crate::mechanisms::Piece;
use crate::mesh::{BoolOp, Solid};
use crate::{KernelError, Result, TriMesh, positive};

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

fn pull(cs: &CrossSection, height: f64) -> Manifold {
    Manifold::extrude(&cs.to_polygons(), height, 0, 0.0, Vec2::new(1.0, 1.0))
}

fn ring(cx: f64, cy: f64, r: f64, n: u32) -> Vec<Vec2> {
    (0..n).map(|i| {
        let a = TAU * f64::from(i) / f64::from(n);
        Vec2::new(cx + r * a.cos(), cy + r * a.sin())
    }).collect()
}

/// A frame whose Z runs along `direction` and whose Y is as near to
/// upright as it can be, so an opening in a side wall stands the right
/// way up.
pub fn frame(position: DVec3, direction: DVec3) -> Result<DMat4> {
    let Some(n) = direction.try_normalize() else { return bad("`direction` has no length") };
    let x = if n.z.abs() < 0.99 { DVec3::Z.cross(n).normalize() } else { DVec3::X };
    let y = n.cross(x).normalize();
    let x = y.cross(n);
    Ok(DMat4::from_cols(x.extend(0.0), y.extend(0.0), n.extend(0.0), position.extend(1.0)))
}

/// A round bar that follows a path through the given points: a cable, a
/// pipe, a handle, or the tool to cut a cable channel with.
pub fn sweep(points: &[DVec3], diameter: f64) -> Result<Solid> {
    let r = positive("diameter", diameter)? / 2.0;
    if points.len() < 2 {
        return bad("a path needs at least two points");
    }
    let segs = ((TAU * r / 0.8).ceil() as i32).clamp(12, 48);
    let mut all: Option<Solid> = None;
    let mut add = |s: Solid| -> Result<()> {
        all = Some(match all.take() {
            Some(a) => a.boolean(&s, BoolOp::Add)?,
            None => s,
        });
        Ok(())
    };
    for (i, w) in points.windows(2).enumerate() {
        let d = w[1] - w[0];
        let len = d.length();
        if len < 1e-6 {
            return bad("two points of the path are in the same place");
        }
        let bar = Solid::checked(Manifold::cylinder(len, r, r, segs))?;
        add(bar.transformed(&DMat4::from_rotation_translation(glam::DQuat::from_rotation_arc(DVec3::Z, d / len), w[0])))?;
        if i > 0 {
            // A ball at each bend closes the gap between two bars.
            add(Solid::checked(Manifold::sphere(r, segs))?.translated(w[0]))?;
        }
    }
    all.ok_or(KernelError::Empty)
}

/// Openings for common connectors: (name, width, height, corner radius),
/// mm, as the plug's shell measures. Round ones have width = height.
pub const CONNECTORS: [(&str, f64, f64, f64); 12] = [
    ("usb-c", 8.94, 3.26, 1.6),
    ("micro-usb", 7.5, 2.8, 0.8),
    ("mini-usb", 7.7, 3.9, 0.8),
    ("usb-a", 13.1, 5.7, 0.4),
    ("hdmi", 15.0, 5.6, 0.8),
    ("mini-hdmi", 11.2, 3.3, 0.6),
    ("micro-hdmi", 6.5, 2.9, 0.6),
    ("rj45", 16.0, 13.5, 0.4),
    ("sd", 25.0, 3.0, 0.4),
    ("micro-sd", 12.0, 2.0, 0.4),
    ("audio-3.5", 6.0, 6.0, 3.0),
    ("barrel-5.5", 8.0, 8.0, 4.0),
];

/// The tool that cuts an opening for a connector: `depth` long along
/// `direction`, centred on `position`.
pub fn connector_cutter(kind: &str, clearance: f64, depth: f64, position: DVec3, direction: DVec3) -> Result<Solid> {
    let Some(&(_, w, h, r)) = CONNECTORS.iter().find(|c| c.0 == kind) else {
        let names: Vec<&str> = CONNECTORS.iter().map(|c| c.0).collect();
        return bad(format!("unknown connector `{kind}`; one of: {}", names.join(", ")));
    };
    let depth = positive("depth", depth)?;
    let (w, h, r) = (w + 2.0 * clearance, h + 2.0 * clearance, r + clearance);
    let r = r.min(w / 2.0).min(h / 2.0).max(0.05);
    let mut pts = Vec::new();
    for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
        pts.extend(ring(sx * (w / 2.0 - r), sy * (h / 2.0 - r), r, 16));
    }
    let cs = CrossSection::hull_points(&pts);
    let tool = Solid::checked(pull(&cs, depth).translate(manifold_rust::linalg::Vec3::new(0.0, 0.0, -depth / 2.0)))?;
    Ok(tool.transformed(&frame(position, direction)?))
}

/// Fan frame size, mm → (distance between screw holes, screw hole diameter).
pub const FANS: [(f64, f64, f64); 9] = [(25.0, 20.0, 3.2), (30.0, 24.0, 3.4), (40.0, 32.0, 3.4), (50.0, 40.0, 4.5), (60.0, 50.0, 4.5), (80.0, 71.5, 4.5), (92.0, 82.5, 4.5), (120.0, 105.0, 4.5), (140.0, 125.0, 4.5)];

/// The tool that cuts the air opening and four screw holes for a fan.
pub fn fan_cutter(size: f64, depth: f64, position: DVec3, direction: DVec3, grille: bool) -> Result<Solid> {
    let Some(&(_, spacing, hole)) = FANS.iter().find(|f| (f.0 - size).abs() < 0.01) else {
        return bad("fan sizes are 25, 30, 40, 50, 60, 80, 92, 120 and 140 mm");
    };
    let depth = positive("depth", depth)?;
    let open = size / 2.0 - 1.5;
    let mut cs = CrossSection::new(vec![ring(0.0, 0.0, open, 64)]);
    if grille {
        // Leave three rings and four spokes as a finger guard.
        let bar = (size * 0.035).max(1.6);
        let mut guard = CrossSection::square_vec2(Vec2::new(size, bar), true).union(&CrossSection::square_vec2(Vec2::new(bar, size), true)).rotate(45.0);
        for k in 1..=2 {
            let mid = open * f64::from(k) / 3.0;
            guard = guard.union(&CrossSection::new(vec![ring(0.0, 0.0, mid + bar / 2.0, 64)]).difference(&CrossSection::new(vec![ring(0.0, 0.0, mid - bar / 2.0, 64)])));
        }
        cs = cs.difference(&guard);
    }
    for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
        cs = cs.union(&CrossSection::new(vec![ring(sx * spacing / 2.0, sy * spacing / 2.0, hole / 2.0, 24)]));
    }
    let tool = Solid::checked(pull(&cs, depth).translate(manifold_rust::linalg::Vec3::new(0.0, 0.0, -depth / 2.0)))?;
    Ok(tool.transformed(&frame(position, direction)?))
}

// ---- KiCad board outline ----

enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

fn parse_sexp(text: &str) -> Result<Sexp> {
    let mut stack: Vec<Vec<Sexp>> = vec![Vec::new()];
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '(' => {
                // Lists inside lists without end would use up the stack
                // when the outline is looked for; no board goes this deep.
                if stack.len() > 256 {
                    return bad("the board file is nested too deeply to be a board");
                }
                stack.push(Vec::new());
            }
            ')' => {
                let done = stack.pop().unwrap_or_default();
                match stack.last_mut() {
                    Some(up) => up.push(Sexp::List(done)),
                    None => return bad("the board file has a `)` too many"),
                }
            }
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => s.extend(chars.next()),
                        '"' => break,
                        c => s.push(c),
                    }
                }
                if let Some(top) = stack.last_mut() {
                    top.push(Sexp::Atom(s));
                }
            }
            c if c.is_whitespace() => {}
            c => {
                let mut s = String::from(c);
                while let Some(n) = chars.peek() {
                    if n.is_whitespace() || *n == '(' || *n == ')' {
                        break;
                    }
                    s.push(*n);
                    chars.next();
                }
                if let Some(top) = stack.last_mut() {
                    top.push(Sexp::Atom(s));
                }
            }
        }
    }
    if stack.len() != 1 {
        return bad("the board file ends in the middle of a list");
    }
    Ok(Sexp::List(stack.pop().unwrap_or_default()))
}

impl Sexp {
    fn head(&self) -> &str {
        match self {
            Sexp::List(items) => match items.first() {
                Some(Sexp::Atom(a)) => a,
                _ => "",
            },
            Sexp::Atom(_) => "",
        }
    }

    fn child(&self, name: &str) -> Option<&Sexp> {
        match self {
            Sexp::List(items) => items.iter().find(|i| i.head() == name),
            Sexp::Atom(_) => None,
        }
    }

    fn numbers(&self) -> Vec<f64> {
        match self {
            Sexp::List(items) => items.iter().skip(1).filter_map(|i| if let Sexp::Atom(a) = i { a.parse().ok() } else { None }).collect(),
            Sexp::Atom(_) => Vec::new(),
        }
    }

    fn point(&self, name: &str) -> Option<DVec2> {
        let n = self.child(name)?.numbers();
        (n.len() >= 2).then(|| DVec2::new(n[0], n[1]))
    }

    fn on_layer(&self, layer: &str) -> bool {
        self.child("layer").is_some_and(|l| matches!(l, Sexp::List(items) if items.iter().skip(1).any(|i| matches!(i, Sexp::Atom(a) if a == layer))))
    }

    /// Everything drawn on Edge.Cuts, each with the place and turn of the
    /// footprint it is drawn in, if any.
    fn walk<'a>(&'a self, inside: Option<(DVec2, f64)>, out: &mut Vec<(&'a Sexp, Option<(DVec2, f64)>)>) {
        if let Sexp::List(items) = self {
            let inside = match self.head() {
                "footprint" | "module" => {
                    let n = self.child("at").map(Sexp::numbers).unwrap_or_default();
                    Some(if n.len() >= 2 { (DVec2::new(n[0], n[1]), n.get(2).copied().unwrap_or(0.0)) } else { (DVec2::ZERO, 0.0) })
                }
                _ => inside,
            };
            if self.on_layer("Edge.Cuts") {
                out.push((self, inside));
            }
            for i in items {
                i.walk(inside, out);
            }
        }
    }
}

/// Points along the arc through three points, ends included.
fn arc_points(a: DVec2, m: DVec2, b: DVec2) -> Vec<DVec2> {
    let d = 2.0 * (a.x * (m.y - b.y) + m.x * (b.y - a.y) + b.x * (a.y - m.y));
    if d.abs() < 1e-9 {
        return vec![a, b];
    }
    let (sa, sm, sb) = (a.length_squared(), m.length_squared(), b.length_squared());
    let c = DVec2::new((sa * (m.y - b.y) + sm * (b.y - a.y) + sb * (a.y - m.y)) / d, (sa * (b.x - m.x) + sm * (a.x - b.x) + sb * (m.x - a.x)) / d);
    let r = (a - c).length();
    let ang = |p: DVec2| (p.y - c.y).atan2(p.x - c.x);
    let (a0, am, mut a1) = (ang(a), ang(m), ang(b));
    // Go the way round that passes the middle point.
    let ccw = (am - a0).rem_euclid(TAU) < (a1 - a0).rem_euclid(TAU);
    if ccw {
        a1 = a0 + (a1 - a0).rem_euclid(TAU);
    } else {
        a1 = a0 - (a0 - a1).rem_euclid(TAU);
    }
    let steps = (((a1 - a0).abs() / (PI / 12.0)).ceil() as usize).max(2);
    (0..=steps).map(|i| {
        let t = a0 + (a1 - a0) * i as f64 / steps as f64;
        c + DVec2::new(t.cos(), t.sin()) * r
    }).collect()
}

fn loop_area(l: &[DVec2]) -> f64 {
    (0..l.len()).map(|i| l[i].perp_dot(l[(i + 1) % l.len()])).sum::<f64>() / 2.0
}

pub struct Board {
    pub solid: Solid,
    pub size: [f64; 2],
    pub holes: usize,
    /// Where the board's middle is in the file's own coordinates (Y up).
    pub centre: [f64; 2],
}

/// The outline of a board from a KiCad `.kicad_pcb` file (the Edge.Cuts
/// layer), as a plate of the given thickness centred on the origin.
/// Round and other cut-outs inside the outline become holes.
pub fn board_outline(text: &str, thickness: f64) -> Result<Board> {
    let thickness = positive("thickness", thickness)?;
    let root = parse_sexp(text)?;
    let mut edges = Vec::new();
    root.walk(None, &mut edges);
    let mut loops: Vec<Vec<DVec2>> = Vec::new();
    let mut chains: Vec<Vec<DVec2>> = Vec::new();
    for (e, inside) in edges {
        // From the file's axes (Y down, footprints with their own origin
        // and turn) to the board's, Y up.
        let place = |p: DVec2| {
            let q = match inside {
                Some((at, turn)) => {
                    let (s, c) = turn.to_radians().sin_cos();
                    at + DVec2::new(p.x * c + p.y * s, -p.x * s + p.y * c)
                }
                None => p,
            };
            DVec2::new(q.x, -q.y)
        };
        let head = e.head();
        match head.strip_prefix("gr_").or_else(|| head.strip_prefix("fp_")).unwrap_or("") {
            "line" => {
                if let (Some(a), Some(b)) = (e.point("start"), e.point("end")) {
                    chains.push(vec![place(a), place(b)]);
                }
            }
            "arc" => {
                if let (Some(a), Some(m), Some(b)) = (e.point("start"), e.point("mid"), e.point("end")) {
                    chains.push(arc_points(place(a), place(m), place(b)));
                } else if let (Some(c), Some(from), Some(sweep)) = (e.point("start"), e.point("end"), e.child("angle").and_then(|a| a.numbers().first().copied())) {
                    // KiCad 5: the centre, where the arc begins, and how far it goes round.
                    if !sweep.is_finite() {
                        return bad("an arc on Edge.Cuts has an angle that is not a number");
                    }
                    // Once round is all an arc can be; more only makes points.
                    let sweep = sweep.clamp(-360.0, 360.0);
                    let steps = ((sweep.abs() / 15.0).ceil() as usize).clamp(2, 24);
                    chains.push((0..=steps).map(|i| {
                        let (s, co) = (sweep * i as f64 / steps as f64).to_radians().sin_cos();
                        let d = from - c;
                        place(c + DVec2::new(d.x * co - d.y * s, d.x * s + d.y * co))
                    }).collect());
                }
            }
            "rect" => {
                if let (Some(a), Some(b)) = (e.point("start"), e.point("end")) {
                    loops.push([a, DVec2::new(b.x, a.y), b, DVec2::new(a.x, b.y)].map(place).to_vec());
                }
            }
            "circle" => {
                if let (Some(c), Some(p)) = (e.point("center"), e.point("end")) {
                    let r = (p - c).length();
                    loops.push((0..48).map(|i| place(c + DVec2::from_angle(TAU * f64::from(i) / 48.0) * r)).collect());
                }
            }
            "poly" => {
                if let Some(Sexp::List(items)) = e.child("pts") {
                    let pts: Vec<DVec2> = items.iter().filter(|i| i.head() == "xy").filter_map(|i| {
                        let n = i.numbers();
                        (n.len() >= 2).then(|| place(DVec2::new(n[0], n[1])))
                    }).collect();
                    if pts.len() >= 3 {
                        loops.push(pts);
                    }
                }
            }
            _ => {}
        }
    }
    // Join lines and arcs end to end into closed loops.
    const NEAR: f64 = 0.02;
    while let Some(mut chain) = chains.pop() {
        loop {
            let end = chain[chain.len() - 1];
            if chain.len() > 2 && (end - chain[0]).length() < NEAR {
                chain.pop();
                break;
            }
            let Some(i) = chains.iter().position(|c| (c[0] - end).length() < NEAR || (c[c.len() - 1] - end).length() < NEAR) else {
                return bad("the board outline on Edge.Cuts is not closed: a line or arc ends where no other begins. Curves (splines) are not read; draw the outline with lines and arcs");
            };
            let mut next = chains.swap_remove(i);
            if (next[0] - end).length() >= NEAR {
                next.reverse();
            }
            chain.extend(next.into_iter().skip(1));
        }
        if chain.len() >= 3 {
            loops.push(chain);
        }
    }
    if loops.is_empty() {
        return bad("the file has no board outline on the Edge.Cuts layer");
    }
    let outer = (0..loops.len()).max_by(|a, b| loop_area(&loops[*a]).abs().total_cmp(&loop_area(&loops[*b]).abs())).unwrap_or(0);
    let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
    for p in &loops[outer] {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let centre = (lo + hi) / 2.0;
    let section = |l: &[DVec2]| {
        let mut pts: Vec<Vec2> = l.iter().map(|p| Vec2::new(p.x - centre.x, p.y - centre.y)).collect();
        if loop_area(l) < 0.0 {
            pts.reverse();
        }
        CrossSection::new(vec![pts])
    };
    let mut cs = section(&loops[outer]);
    let inside = |p: DVec2| {
        let o = &loops[outer];
        (0..o.len()).filter(|i| {
            let (a, b) = (o[*i], o[(*i + 1) % o.len()]);
            (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x
        }).count() % 2 == 1
    };
    let mut holes = 0;
    for (i, l) in loops.iter().enumerate() {
        if i != outer && inside(l[0]) {
            cs = cs.difference(&section(l));
            holes += 1;
        }
    }
    let solid = Solid::checked(pull(&cs, thickness))?;
    Ok(Board { solid, size: [hi.x - lo.x, hi.y - lo.y], holes, centre: centre.to_array() })
}

// ---- Escapement ----

/// An anchor escapement: an escape wheel and the anchor that lets it on by
/// one tooth for each swing. The second number is how far the anchor
/// swings to each side, degrees.
pub fn escapement(teeth: u32, diameter: f64, thickness: f64, bore: f64) -> Result<(Vec<Piece>, f64)> {
    if !(8..=60).contains(&teeth) {
        return bad("an escape wheel has 8 to 60 teeth");
    }
    let (big, t) = (positive("diameter", diameter)? / 2.0, positive("thickness", thickness)?);
    let step = TAU / f64::from(teeth);
    let depth = (big * step * 0.9).min(big * 0.35);
    let small = big - depth;
    if small < 2.0 || bore / 2.0 >= small - 1.0 {
        return bad("the wheel is too small for its teeth and bore");
    }
    // Pointed teeth that lean the way the wheel turns.
    let mut pts = Vec::new();
    for i in 0..teeth {
        let a = step * f64::from(i);
        pts.push(Vec2::new(big * a.cos(), big * a.sin()));
        pts.push(Vec2::new(small * (a + step * 0.25).cos(), small * (a + step * 0.25).sin()));
        pts.push(Vec2::new(small * (a + step * 0.8).cos(), small * (a + step * 0.8).sin()));
    }
    let mut wheel_cs = CrossSection::new(vec![pts]);
    if bore > 0.0 {
        wheel_cs = wheel_cs.difference(&CrossSection::new(vec![ring(0.0, 0.0, bore / 2.0, 32)]));
    }
    // The anchor spans a whole number of teeth and a half, so that one
    // pallet is over a tooth when the other is over a gap.
    let span = (f64::from(teeth) / 4.0).floor().max(2.0) + 0.5;
    let half = step * span / 2.0;
    let pivot = DVec2::new(0.0, big / half.cos() + big * 0.08);
    let arm = (big * 0.14).max(2.0);
    let gap = 0.4;
    let reach = big + gap + arm / 2.0;
    let mut anchor = CrossSection::new(vec![ring(pivot.x, pivot.y, arm * 1.2, 32)]);
    for side in [-1.0, 1.0] {
        let a = PI / 2.0 + side * half;
        let pallet = DVec2::new(reach * a.cos(), reach * a.sin());
        let mut hull = ring(pivot.x, pivot.y, arm * 0.8, 24);
        hull.extend(ring(pallet.x, pallet.y, arm / 2.0, 16));
        anchor = anchor.union(&CrossSection::hull_points(&hull));
    }
    anchor = anchor.difference(&CrossSection::new(vec![ring(pivot.x, pivot.y, (arm * 0.5).min(1.6), 24)]));
    let wheel = Piece { name: "Escape wheel".into(), solid: Solid::checked(pull(&wheel_cs, t))?, pos: [0.0; 3], turn_deg: 0.0, joint: Some(([0.0; 3], [0.0, 0.0, 1.0], false)), ratio: None, curve: Vec::new(), parent: None };
    let anchor = Piece { name: "Anchor".into(), solid: Solid::checked(pull(&anchor, t))?, pos: [0.0; 3], turn_deg: 0.0, joint: Some(([pivot.x, pivot.y, 0.0], [0.0, 0.0, 1.0], false)), ratio: Some(0.0), curve: Vec::new(), parent: None };
    // Far enough for a pallet to dip a third of a tooth into the wheel.
    let sway = (depth * 0.33 / (pivot.y * half.sin()).max(1.0)).atan().to_degrees().clamp(1.0, 12.0);
    Ok((vec![wheel, anchor], sway))
}

// ---- Wall thickness ----

pub struct Walls {
    /// Thickness of the thinnest wall worth the name, mm.
    pub thinnest: f64,
    /// Where it is.
    pub at: [f64; 3],
    /// Surface area whose wall is under the limit, mm2; 0 when what there
    /// is is too small to matter.
    pub thin_area: f64,
    /// Middles of some of the thin places, for marking.
    pub spots: Vec<[f64; 3]>,
    /// Area of skins thinner than [`SKIN`], mm2: left over where shapes all
    /// but coincided. A slicer leaves them out.
    pub skins: f64,
}

/// Thinner than this, mm, nothing is printed: it is no wall but a leftover.
pub const SKIN: f64 = 0.05;
/// Thin places of less area than this together, mm2, are of no consequence.
const TOO_SMALL: f64 = 1.0;

/// Measure the wall behind each face: the distance straight in from the
/// face to the opposite side. Edges that thin out to nothing by design, a
/// chamfer among them, are not counted, only walls with two nearly
/// parallel sides.
pub fn walls(solid: &Solid, limit: f64) -> Walls {
    let mesh = solid.mesh();
    let reach = (limit * 4.0).max(2.0);
    // Thickness, area and place.
    let mut thin: Vec<(f64, f64, DVec3)> = Vec::new();
    let mut skins = 0.0;
    let mut nearest = (f64::MAX, DVec3::ZERO);
    let stride = (mesh.tris.len() / 12_000).max(1);
    for t in mesh.tris.iter().step_by(stride) {
        let (a, b, c) = (mesh.p(t[0]), mesh.p(t[1]), mesh.p(t[2]));
        let cross = (b - a).cross(c - a);
        let area = cross.length() / 2.0;
        if area < 1e-9 {
            continue;
        }
        let n = cross / (area * 2.0);
        // A large face is looked at in several places.
        let cuts = ((area / 4.0).sqrt().ceil() as usize).clamp(1, 8);
        let share = area * stride as f64 / (cuts * cuts) as f64;
        let step = 1.0 / cuts as f64;
        for i in 0..cuts {
            for j in 0..2 * (cuts - i) - 1 {
                let odd = if j % 2 == 1 { 2.0 } else { 1.0 };
                let (u, v) = ((i as f64 + odd / 3.0) * step, ((j / 2) as f64 + odd / 3.0) * step);
                let from = a + (b - a) * u + (c - a) * v - n * 1e-4;
                let Some((hit, back)) = solid.ray_cast(from, from - n * reach) else { continue };
                let thick = (hit - from).length() + 1e-4;
                if back.dot(n) > -0.9 {
                    continue;
                }
                if thick < SKIN {
                    skins += share;
                    continue;
                }
                if thick < nearest.0 {
                    nearest = (thick, from);
                }
                if thick < limit {
                    thin.push((thick, share, from));
                }
            }
        }
    }
    let total: f64 = thin.iter().map(|t| t.1).sum();
    let mut out = Walls { thinnest: nearest.0, at: nearest.1.to_array(), thin_area: 0.0, spots: Vec::new(), skins };
    if total < TOO_SMALL {
        out.thinnest = out.thinnest.max(limit);
        return out;
    }
    out.thin_area = total;
    thin.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The thinnest of some size: a single speck says nothing.
    let mut sum = 0.0;
    let worst = thin.iter().find(|t| { sum += t.1; sum >= (total * 0.05).min(TOO_SMALL) }).unwrap_or(&thin[0]);
    (out.thinnest, out.at) = (worst.0, worst.2.to_array());
    let step = (thin.len() / 200).max(1);
    out.spots = thin.iter().step_by(step).take(200).map(|t| t.2.to_array()).collect();
    out
}

// ---- Drawing sheet ----

/// Lines of one view of a drawing: (x1, y1, x2, y2, hidden), in mm on the
/// model's scale, x to the right and y up.
type Lines = Vec<(f64, f64, f64, f64, bool)>;

/// How far toward the viewer the nearest surface is at each point of a
/// view, on a grid: the quick way to tell which edges are hidden.
struct Depth {
    lo: DVec2,
    cell: f64,
    w: usize,
    h: usize,
    far: Vec<f64>,
}

impl Depth {
    fn new(meshes: &[TriMesh], toward: DVec3, right: DVec3, up: DVec3) -> Depth {
        let (mut lo, mut hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
        for m in meshes {
            for p in &m.positions {
                let p = DVec3::from_array(*p);
                let q = DVec2::new(p.dot(right), p.dot(up));
                lo = lo.min(q);
                hi = hi.max(q);
            }
        }
        let span = (hi - lo).max_element().max(1e-6);
        let cell = span / 1400.0;
        let (w, h) = ((((hi.x - lo.x) / cell) as usize + 2).min(1500), (((hi.y - lo.y) / cell) as usize + 2).min(1500));
        let mut depth = Depth { lo, cell, w, h, far: vec![f64::MIN; w * h] };
        for m in meshes {
            for t in &m.tris {
                let v = t.map(|i| {
                    let p = m.p(i);
                    (DVec2::new((p.dot(right) - lo.x) / cell, (p.dot(up) - lo.y) / cell), p.dot(toward))
                });
                let area = (v[1].0 - v[0].0).perp_dot(v[2].0 - v[0].0);
                if area.abs() < 1e-12 {
                    continue;
                }
                let (x0, x1) = (v.iter().map(|p| p.0.x).fold(f64::MAX, f64::min).floor().max(0.0) as usize, v.iter().map(|p| p.0.x).fold(f64::MIN, f64::max).ceil().min(w as f64 - 1.0) as usize);
                let (y0, y1) = (v.iter().map(|p| p.0.y).fold(f64::MAX, f64::min).floor().max(0.0) as usize, v.iter().map(|p| p.0.y).fold(f64::MIN, f64::max).ceil().min(h as f64 - 1.0) as usize);
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let c = DVec2::new(x as f64 + 0.5, y as f64 + 0.5);
                        let a = (v[1].0 - c).perp_dot(v[2].0 - c) / area;
                        let b = (v[2].0 - c).perp_dot(v[0].0 - c) / area;
                        let g = 1.0 - a - b;
                        if a >= 0.0 && b >= 0.0 && g >= 0.0 {
                            let z = a * v[0].1 + b * v[1].1 + g * v[2].1;
                            let slot = &mut depth.far[y * w + x];
                            *slot = slot.max(z);
                        }
                    }
                }
            }
        }
        depth
    }

    /// Is there a surface in front of this point of the view?
    fn hides(&self, at: DVec2, z: f64) -> bool {
        let (x, y) = (((at.x - self.lo.x) / self.cell) as usize, ((at.y - self.lo.y) / self.cell) as usize);
        x < self.w && y < self.h && self.far[y * self.w + x] > z + self.cell * 3.0 + 0.02
    }
}

/// Outline and edge lines of the meshes seen along `-toward`, with `right`
/// and `up` as the paper's axes. Edges behind material come back marked
/// hidden; on busy models they are left out instead.
fn view_lines(meshes: &[TriMesh], toward: DVec3, right: DVec3, up: DVec3) -> Lines {
    let mut lines = Lines::new();
    let total: usize = meshes.iter().map(|m| m.tris.len()).sum();
    // Hidden edges of twenty parts on top of each other say nothing.
    let busy = total > 20_000;
    let depth = Depth::new(meshes, toward, right, up);
    for mesh in meshes {
        let mut seen: HashMap<(u32, u32), DVec3> = HashMap::new();
        let mut edges: Vec<(u32, u32)> = Vec::new();
        for t in &mesh.tris {
            let n = mesh.face_normal(*t);
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let key = (a.min(b), a.max(b));
                match seen.remove(&key) {
                    Some(other) => {
                        let (fa, fb) = (n.dot(toward), other.dot(toward));
                        // A crease, or the rim of a round surface as seen from here.
                        if n.dot(other) < 0.9 || (fa > 1e-6) != (fb > 1e-6) {
                            edges.push(key);
                        }
                    }
                    None => {
                        seen.insert(key, n);
                    }
                }
            }
        }
        edges.extend(seen.keys());
        for (a, b) in edges {
            let (p, q) = (mesh.p(a), mesh.p(b));
            let blocked = [0.25, 0.5, 0.75].iter().filter(|t| {
                let at = p + (q - p) * **t;
                depth.hides(DVec2::new(at.dot(right), at.dot(up)), at.dot(toward))
            }).count();
            let hidden = blocked >= 2;
            if !(hidden && busy) {
                lines.push((p.dot(right), p.dot(up), q.dot(right), q.dot(up), hidden));
            }
        }
    }
    lines
}

/// A drawing sheet as SVG: front, top and right views in third-angle
/// layout with a pictorial view, the overall sizes and a title block, on
/// A4 landscape at a standard scale. Returns the SVG and the scale used
/// (2 means twice full size).
pub fn drawing(solids: &[Solid], title: &str, note: &str) -> Result<(String, f64)> {
    if solids.is_empty() {
        return Err(KernelError::Empty);
    }
    let meshes: Vec<TriMesh> = solids.iter().map(|s| s.mesh().welded(1e-6)).collect();
    let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
    for s in solids {
        let (a, b) = s.bounds();
        lo = lo.min(a);
        hi = hi.max(b);
    }
    let size = hi - lo;
    let iso_toward = DVec3::new(1.0, -1.0, 1.0).normalize();
    let iso_right = DVec3::new(1.0, 1.0, 0.0).normalize();
    let iso_up = iso_toward.cross(iso_right).normalize();
    let views = [
        ("FRONT", view_lines(&meshes, -DVec3::Y, DVec3::X, DVec3::Z)),
        ("TOP", view_lines(&meshes, DVec3::Z, DVec3::X, DVec3::Y)),
        ("RIGHT", view_lines(&meshes, DVec3::X, DVec3::Y, DVec3::Z)),
        ("", view_lines(&meshes, iso_toward, iso_right, iso_up)),
    ];
    let extent = |l: &Lines| {
        let (mut a, mut b) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
        for (x1, y1, x2, y2, _) in l {
            a = a.min(DVec2::new(x1.min(*x2), y1.min(*y2)));
            b = b.max(DVec2::new(x1.max(*x2), y1.max(*y2)));
        }
        (a, b)
    };
    let boxes: Vec<(DVec2, DVec2)> = views.iter().map(|v| extent(&v.1)).collect();
    let iso_size = boxes[3].1 - boxes[3].0;
    // Sheet: A4 landscape, 10 mm border, 22 mm title block at the bottom.
    let (sheet_w, sheet_h, gap) = (297.0, 210.0, 18.0);
    let need_w = size.x + size.y;
    let need_h = size.z + size.y;
    let scale = [50.0, 20.0, 10.0, 5.0, 2.0, 1.0, 0.5, 0.4, 0.25, 0.2, 0.1, 0.05, 0.04, 0.025, 0.02, 0.01]
        .into_iter()
        .find(|s| need_w * s + gap * 2.0 + 40.0 <= sheet_w - 20.0 && need_h * s + gap * 2.0 + 10.0 <= sheet_h - 20.0 - 22.0)
        .unwrap_or(0.01);
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{sheet_w}mm\" height=\"{sheet_h}mm\" viewBox=\"0 0 {sheet_w} {sheet_h}\" font-family=\"Arial, Helvetica, sans-serif\">\n<rect width=\"{sheet_w}\" height=\"{sheet_h}\" fill=\"#ffffff\"/>\n<rect x=\"10\" y=\"10\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#000\" stroke-width=\"0.5\"/>\n",
        sheet_w - 20.0,
        sheet_h - 20.0
    );
    // Front view's lower-left corner on the sheet; the others line up with it.
    let fx = 10.0 + gap;
    let fy = sheet_h - 10.0 - 22.0 - gap;
    let places = [
        (fx, fy, boxes[0].0),
        (fx, fy - size.z * scale - gap, boxes[1].0),
        (fx + size.x * scale + gap, fy, boxes[2].0),
    ];
    let draw = |lines: &Lines, x0: f64, y0: f64, origin: DVec2, k: f64, svg: &mut String| {
        for pass in [true, false] {
            let style = if pass { "stroke=\"#888\" stroke-width=\"0.18\" stroke-dasharray=\"1.2 0.8\"" } else { "stroke=\"#000\" stroke-width=\"0.35\"" };
            // One path for the whole pass keeps the file small.
            svg.push_str(&format!("<path fill=\"none\" stroke-linecap=\"round\" {style} d=\""));
            for (x1, y1, x2, y2, hidden) in lines {
                let (ax, ay, bx, by) = (x0 + (x1 - origin.x) * k, y0 - (y1 - origin.y) * k, x0 + (x2 - origin.x) * k, y0 - (y2 - origin.y) * k);
                // Lines too short to see on paper are left out.
                if *hidden == pass && (ax - bx).abs() + (ay - by).abs() >= 0.03 {
                    svg.push_str(&format!("M{ax:.2} {ay:.2}L{bx:.2} {by:.2}"));
                }
            }
            svg.push_str("\"/>\n");
        }
    };
    for (i, (x0, y0, origin)) in places.iter().enumerate() {
        draw(&views[i].1, *x0, *y0, *origin, scale, &mut svg);
        let top = y0 - (boxes[i].1.y - boxes[i].0.y) * scale;
        svg.push_str(&format!("<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"3\" fill=\"#444\">{}</text>\n", x0, top - 2.0, views[i].0));
    }
    // The pictorial view, top right, smaller if it has to be.
    let room = DVec2::new(sheet_w - 18.0 - places[2].0 - size.y * scale, (places[1].1 - 20.0).max(fy - size.z * scale - 24.0));
    if room.x > 25.0 && room.y > 25.0 && iso_size.x > 0.0 {
        let k = scale.min(room.x / iso_size.x).min(room.y / iso_size.y);
        let x0 = sheet_w - 14.0 - iso_size.x * k;
        draw(&views[3].1, x0, 16.0 + iso_size.y * k, boxes[3].0, k, &mut svg);
    }
    // Overall sizes.
    let fmt = |v: f64| {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let mut dim = |x1: f64, y1: f64, x2: f64, y2: f64, text: String, upright: bool| {
        svg.push_str(&format!("<path d=\"M{x1:.2} {y1:.2}L{x2:.2} {y2:.2}\" stroke=\"#0b5cad\" stroke-width=\"0.2\" fill=\"none\"/>\n"));
        let (ax, ay) = if upright { (0.0, 1.2) } else { (1.2, 0.0) };
        let (tx, ty) = if upright { (1.0, 0.0) } else { (0.0, 1.0) };
        for (x, y, s) in [(x1, y1, 1.0), (x2, y2, -1.0)] {
            svg.push_str(&format!("<path d=\"M{:.2} {:.2}L{:.2} {:.2}L{:.2} {:.2}\" stroke=\"#0b5cad\" stroke-width=\"0.2\" fill=\"none\"/>\n", x + s * ax + tx * 0.6, y + s * ay + ty * 0.6, x, y, x + s * ax - tx * 0.6, y + s * ay - ty * 0.6));
        }
        let (mx, my) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
        if upright {
            svg.push_str(&format!("<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"3.2\" fill=\"#0b5cad\" text-anchor=\"middle\" transform=\"rotate(-90 {:.2} {:.2})\">{text}</text>\n", mx - 1.2, my, mx - 1.2, my));
        } else {
            svg.push_str(&format!("<text x=\"{mx:.2}\" y=\"{:.2}\" font-size=\"3.2\" fill=\"#0b5cad\" text-anchor=\"middle\">{text}</text>\n", my - 1.2));
        }
    };
    dim(fx, fy + 8.0, fx + size.x * scale, fy + 8.0, fmt(size.x), false);
    dim(fx - 8.0, fy, fx - 8.0, fy - size.z * scale, fmt(size.z), true);
    dim(fx - 8.0, places[1].1, fx - 8.0, places[1].1 - size.y * scale, fmt(size.y), true);
    // Title block.
    let ty = sheet_h - 10.0 - 22.0;
    let scale_text = if scale >= 1.0 { format!("{} : 1", fmt(scale)) } else { format!("1 : {}", fmt(1.0 / scale)) };
    let safe = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    svg.push_str(&format!(
        "<path d=\"M10 {ty}H{}M150 {ty}V{}M225 {ty}V{}\" stroke=\"#000\" stroke-width=\"0.35\" fill=\"none\"/>\n<text x=\"14\" y=\"{:.1}\" font-size=\"6\" font-weight=\"bold\">{}</text>\n<text x=\"14\" y=\"{:.1}\" font-size=\"3.2\" fill=\"#333\">{}</text>\n<text x=\"154\" y=\"{:.1}\" font-size=\"3.2\" fill=\"#333\">Overall size, mm</text>\n<text x=\"154\" y=\"{:.1}\" font-size=\"4.5\">{} x {} x {}</text>\n<text x=\"229\" y=\"{:.1}\" font-size=\"3.2\" fill=\"#333\">Scale</text>\n<text x=\"229\" y=\"{:.1}\" font-size=\"4.5\">{scale_text}</text>\n<text x=\"229\" y=\"{:.1}\" font-size=\"2.8\" fill=\"#333\">Sizes in mm. Third-angle views.</text>\n</svg>\n",
        sheet_w - 10.0,
        sheet_h - 10.0,
        sheet_h - 10.0,
        ty + 10.0,
        safe(title),
        ty + 17.0,
        safe(note),
        ty + 6.0,
        ty + 14.0,
        fmt(size.x),
        fmt(size.y),
        fmt(size.z),
        ty + 6.0,
        ty + 13.0,
        ty + 19.0,
    ));
    Ok((svg, scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_follows_its_path() {
        let bar = sweep(&[DVec3::ZERO, DVec3::new(20.0, 0.0, 0.0), DVec3::new(20.0, 15.0, 0.0)], 4.0).unwrap();
        let (lo, hi) = bar.bounds();
        assert!((hi.x - 22.0).abs() < 0.2 && (hi.y - 15.0).abs() < 0.2 && (lo.z + 2.0).abs() < 0.2, "{lo} {hi}");
        // Two bars of 20 and 15 mm, a little less than round because of the facets.
        let ideal = PI * 4.0 * 35.0;
        assert!(bar.volume() > ideal * 0.9 && bar.volume() < ideal * 1.1, "{}", bar.volume());
    }

    #[test]
    fn a_connector_opening_stands_upright_in_a_side_wall() {
        let tool = connector_cutter("usb-c", 0.2, 6.0, DVec3::new(0.0, 10.0, 5.0), DVec3::Y).unwrap();
        let (lo, hi) = tool.bounds();
        let s = hi - lo;
        assert!((s.x - 9.34).abs() < 0.05 && (s.y - 6.0).abs() < 0.01 && (s.z - 3.66).abs() < 0.05, "{s}");
        assert!(connector_cutter("scart", 0.2, 6.0, DVec3::ZERO, DVec3::Y).is_err());
    }

    #[test]
    fn a_fan_opening_has_four_screw_holes() {
        let tool = fan_cutter(40.0, 3.0, DVec3::ZERO, DVec3::Z, false).unwrap();
        assert_eq!(tool.pieces().len(), 5);
        assert!(fan_cutter(45.0, 3.0, DVec3::ZERO, DVec3::Z, false).is_err());
    }

    #[test]
    fn outlines_in_footprints_and_old_arcs_are_read() {
        // A 20 x 10 outline drawn in a footprint that is turned a quarter.
        let file = r#"(kicad_pcb (footprint "Outline" (layer "F.Cu") (at 50 50 90)
            (fp_line (start 0 0) (end 20 0) (layer "Edge.Cuts"))
            (fp_line (start 20 0) (end 20 10) (layer "Edge.Cuts"))
            (fp_line (start 20 10) (end 0 10) (layer "Edge.Cuts"))
            (fp_line (start 0 10) (end 0 0) (layer "Edge.Cuts"))))"#;
        let board = board_outline(file, 1.6).unwrap();
        assert!((board.size[0] - 10.0).abs() < 1e-6 && (board.size[1] - 20.0).abs() < 1e-6, "{:?}", board.size);
        // KiCad 5 writes an arc as its centre, its first point and an angle.
        let old = r#"(kicad_pcb (version 20171130)
            (gr_line (start 0 0) (end 10 0) (layer Edge.Cuts))
            (gr_line (start 10 0) (end 10 5) (layer Edge.Cuts))
            (gr_arc (start 5 5) (end 10 5) (angle 180) (layer Edge.Cuts))
            (gr_line (start 0 5) (end 0 0) (layer Edge.Cuts)))"#;
        let board = board_outline(old, 1.6).unwrap();
        assert!((board.size[0] - 10.0).abs() < 1e-6 && (board.size[1] - 10.0).abs() < 1e-6, "{:?}", board.size);
    }

    #[test]
    fn a_board_file_cannot_ask_for_endless_work() {
        // Lists nested without end are refused, closed or not.
        assert!(parse_sexp(&"(".repeat(100_000)).is_err());
        assert!(board_outline(&format!("{}{}", "(".repeat(300), ")".repeat(300)), 1.6).is_err());
        assert!(parse_sexp(&format!("{}{}", "(".repeat(200), ")".repeat(200))).is_ok());
        let with_angle = |angle: &str| {
            format!(
                "(kicad_pcb (gr_line (start 0 0) (end 10 0) (layer Edge.Cuts))
                (gr_line (start 10 0) (end 10 5) (layer Edge.Cuts))
                (gr_arc (start 5 5) (end 10 5) (angle {angle}) (layer Edge.Cuts))
                (gr_line (start 0 5) (end 0 0) (layer Edge.Cuts)))"
            )
        };
        assert!(board_outline(&with_angle("inf"), 1.6).is_err());
        // An arc of any size is at most once round: this comes back at once.
        let _ = board_outline(&with_angle("1e300"), 1.6);
        assert!(board_outline(&with_angle("180"), 1.6).is_ok());
    }

    #[test]
    fn a_kicad_outline_becomes_a_plate_with_holes() {
        let file = r#"(kicad_pcb (version 20221018)
            (gr_line (start 100 100) (end 150 100) (layer "Edge.Cuts") (width 0.1))
            (gr_line (start 150 100) (end 150 125) (layer "Edge.Cuts"))
            (gr_arc (start 150 125) (mid 148.5355 128.5355) (end 145 130) (layer "Edge.Cuts"))
            (gr_line (start 145 130) (end 100 130) (layer "Edge.Cuts"))
            (gr_line (start 100 130) (end 100 100) (layer "Edge.Cuts"))
            (gr_circle (center 105 105) (end 106.5 105) (layer "Edge.Cuts"))
            (gr_line (start 0 0) (end 5 5) (layer "F.SilkS")))"#;
        let board = board_outline(file, 1.6).unwrap();
        assert!((board.size[0] - 50.0).abs() < 1e-6 && (board.size[1] - 30.0).abs() < 1e-6, "{:?}", board.size);
        assert_eq!(board.holes, 1);
        let area = 50.0 * 30.0 - (25.0 - PI * 25.0 / 4.0) - PI * 1.5 * 1.5;
        assert!((board.solid.volume() / 1.6 - area).abs() < 1.0, "{}", board.solid.volume() / 1.6);
        assert!(board_outline("(kicad_pcb (gr_line (start 0 0) (end 5 0) (layer \"Edge.Cuts\")))", 1.6).is_err());
    }

    #[test]
    fn the_anchor_clears_the_wheel_at_rest() {
        let (pieces, sway) = escapement(30, 40.0, 4.0, 3.0).unwrap();
        assert_eq!(pieces.len(), 2);
        let gap = pieces[0].solid.min_gap(&pieces[1].solid, 5.0);
        assert!(gap > 0.2 && gap < 1.0, "gap {gap}");
        assert!((1.0..=12.0).contains(&sway));
    }

    #[test]
    fn a_thin_wall_is_found_and_a_thick_block_is_not() {
        let block = Solid::checked(Manifold::cube(manifold_rust::linalg::Vec3::new(20.0, 20.0, 20.0), true)).unwrap();
        assert!(walls(&block, 1.0).thin_area == 0.0);
        let sheet = Solid::checked(Manifold::cube(manifold_rust::linalg::Vec3::new(20.0, 0.5, 20.0), true)).unwrap();
        let found = walls(&sheet, 1.0);
        assert!((found.thinnest - 0.5).abs() < 0.01, "{}", found.thinnest);
        assert!((found.thin_area - 800.0).abs() < 1.0, "{}", found.thin_area);
    }

    #[test]
    fn a_drawing_has_three_views_and_the_sizes() {
        let block = Solid::checked(Manifold::cube(manifold_rust::linalg::Vec3::new(60.0, 40.0, 20.0), true)).unwrap();
        let (svg, scale) = drawing(&[block], "Block <A>", "PLA").unwrap();
        assert_eq!(scale, 2.0);
        for word in ["FRONT", "TOP", "RIGHT", ">60<", ">40<", ">20<", "Block &lt;A&gt;", "2 : 1"] {
            assert!(svg.contains(word), "missing {word}");
        }
        // A box seen from the front shows four visible edges and no hidden ones in front of them.
        assert!(svg.matches('M').count() > 20);
    }
}
