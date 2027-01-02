//! Shapes that carry loads: beam sections, gussets in corners, truss plates
//! and hollowing patterns that keep a plate stiff for its weight.
//!
//! Strength is not worked out here: `materials` measures the sections and
//! has the formulas.

use glam::{DMat4, DVec3};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use manifold_rust::manifold::Manifold;

use crate::components::{boxy, disc, pull};
use crate::mesh::{BoolOp, Solid};
use crate::profile::{Profile, offset};
use crate::shape::Shape;
use crate::{KernelError, Result, guarded, positive};

pub const SECTIONS: [&str; 7] = ["i", "l", "t", "u", "round_tube", "box", "solid"];

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

fn r(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A beam standing on its end: the section in X (its width) and Y (its
/// height, from 0 up), `length` along Z. Sections without a hollow stay
/// drawn outlines, so that the length can be typed later.
pub fn beam(section: &str, height: f64, width: f64, wall: f64, length: f64) -> Result<Shape> {
    let (h, w, l) = (positive("height", height)?, positive("width", width)?, positive("length", length)?);
    let t = if section == "solid" { 0.0 } else { positive("wall", wall)? };
    let need = |across: f64, name: &str| {
        if 2.0 * t >= across - 0.2 { bad(format!("the wall is too thick: with a {name} of {} mm it can be at most {} mm", r(across), r(((across - 0.2) / 2.0 * 10.0).floor() / 10.0))) } else { Ok(()) }
    };
    if section != "solid" {
        if section != "round_tube" {
            need(h, "height")?;
        }
        need(w, "width")?;
    }
    let (x, i) = (w / 2.0, t / 2.0);
    let points = match section {
        "solid" => vec![[-x, 0.0], [x, 0.0], [x, h], [-x, h]],
        "i" => vec![[-x, 0.0], [x, 0.0], [x, t], [i, t], [i, h - t], [x, h - t], [x, h], [-x, h], [-x, h - t], [-i, h - t], [-i, t], [-x, t]],
        "t" => vec![[-i, 0.0], [i, 0.0], [i, h - t], [x, h - t], [x, h], [-x, h], [-x, h - t], [-i, h - t]],
        "l" => vec![[-x, 0.0], [x, 0.0], [x, t], [t - x, t], [t - x, h], [-x, h]],
        "u" => vec![[-x, 0.0], [x, 0.0], [x, h], [x - t, h], [x - t, t], [t - x, t], [t - x, h], [-x, h]],
        "box" | "round_tube" => {
            let face = if section == "box" {
                boxy(w, h).difference(&boxy(w - 2.0 * t, h - 2.0 * t)).translate(Vec2::new(0.0, h / 2.0))
            } else {
                disc(w).difference(&disc(w - 2.0 * t)).translate(Vec2::new(0.0, w / 2.0))
            };
            let solid = guarded(|| Solid::checked(pull(&face, 0.0, l)))?;
            return Ok(Shape::Fixed(solid.mesh().into()));
        }
        other => return bad(format!("`{other}` is not a beam section; use {}", SECTIONS.join(", "))),
    };
    Ok(Shape::Extrude { profile: Profile::Polygon { points }, height: l, top_scale: 1.0, twist_deg: 0.0, segments: 4 })
}

/// Lays a beam along X with its height up, its middle over the origin.
pub fn lying(length: f64) -> DMat4 {
    DMat4::from_cols(DVec3::Y.extend(0.0), DVec3::Z.extend(0.0), DVec3::X.extend(0.0), DVec3::new(-length / 2.0, 0.0, 0.0).extend(1.0))
}

pub struct Gusset {
    /// A point on each of the two faces, and the way each face looks.
    pub first: DVec3,
    pub first_way: DVec3,
    pub second: DVec3,
    pub second_way: DVec3,
    /// How far it reaches along the first face, and along the second.
    pub length: f64,
    pub height: f64,
    pub thickness: f64,
    pub count: u32,
    /// Between the middles of two gussets.
    pub spacing: f64,
    /// Hollowed towards the corner instead of straight.
    pub curved: bool,
}

/// Larger ones cannot be printed, and not be worked out exactly.
fn sized(sizes: &[f64]) -> Result<()> {
    if sizes.iter().any(|s| *s > 5000.0) { bad("at most 5000 mm") } else { Ok(()) }
}

/// Gussets in the inner corner where two faces meet. With `sink` they reach
/// that far into the faces, so that they join a part they are added to.
pub fn gusset(g: &Gusset, sink: f64) -> Result<Solid> {
    let (a, b) = (positive("length", g.length)?, positive("height", g.height)?);
    let t = positive("thickness", g.thickness)?;
    sized(&[a, b, t])?;
    if !(1..=50).contains(&g.count) {
        return bad("`count` is 1 to 50");
    }
    if g.count > 1 && g.spacing < t + 0.5 {
        return bad(format!("the gussets would run into each other; space them at least {} mm apart", r(t + 0.5)));
    }
    let (Some(n1), Some(n2)) = (g.first_way.try_normalize(), g.second_way.try_normalize()) else { return bad("a face needs a direction") };
    let along = n1.cross(n2);
    if along.length() < 0.17 {
        return bad("the two faces look the same way or face each other; click two faces that meet in a corner");
    }
    let along = along.normalize();
    // Where both faces and the plane through the middle of the two clicks
    // meet.
    let mid = (g.first + g.second).dot(along) / 2.0;
    let m = glam::DMat3::from_cols(n1, n2, along).transpose();
    let corner = m.inverse() * DVec3::new(n1.dot(g.first), n2.dot(g.second), mid);
    let d1 = (n2 - n1 * n1.dot(n2)).normalize();
    let d2 = (n1 - n2 * n1.dot(n2)).normalize();
    // Both clicks have to be on the open side of the other face.
    if (g.first - corner).dot(d1) < -1e-6 || (g.second - corner).dot(d2) < -1e-6 {
        return bad("the two faces form an outer corner; a gusset goes into an inner one");
    }
    let (p1, p2) = (d1 * a, d2 * b);
    // In the plane of the gusset: U along the first face, V upright to it.
    let flat = |p: DVec3| Vec2::new(p.dot(d1), p.dot(n1));
    let deep = -(n1 + n2) * (sink / (1.0 + n1.dot(n2)));
    let mut pts = vec![flat(deep), flat(p1 - n1 * sink), flat(p1)];
    if g.curved {
        // A quarter of an ellipse, hollow side out.
        for k in 1..16 {
            let q = f64::from(k) / 16.0 * std::f64::consts::FRAC_PI_2;
            pts.push(flat(p1 * (1.0 - q.sin()) + p2 * (1.0 - q.cos())));
        }
    }
    pts.push(flat(p2));
    pts.push(flat(p2 - n2 * sink));
    pts.dedup_by(|x, y| (x.x - y.x).abs() < 1e-9 && (x.y - y.y).abs() < 1e-9);
    let face = CrossSection::new(vec![pts]);
    guarded(|| {
        let mut all: Option<Manifold> = None;
        for i in 0..g.count {
            let at = (f64::from(i) - f64::from(g.count - 1) / 2.0) * g.spacing;
            let one = pull(&face, at - t / 2.0, at + t / 2.0);
            all = Some(match all {
                Some(x) => x.union(&one),
                None => one,
            });
        }
        let body = Solid::checked(all.unwrap_or_default())?;
        let w = d1.cross(n1);
        Ok(body.transformed(&DMat4::from_cols(d1.extend(0.0), n1.extend(0.0), w.extend(0.0), corner.extend(1.0))))
    })
}

/// A flat frame filled with triangles, lying on Z = 0 with its middle over
/// the origin. Its inner corners are rounded.
pub fn truss(length: f64, height: f64, thickness: f64, bar: f64, bays: u32) -> Result<Solid> {
    let (l, h, t, b) = (positive("length", length)?, positive("height", height)?, positive("thickness", thickness)?, positive("bar", bar)?);
    sized(&[l, h, t])?;
    if !(1..=60).contains(&bays) {
        return bad("`bays` is 1 to 60");
    }
    let step = (l - b) / f64::from(bays);
    if h < 4.0 * b || step < 3.0 * b {
        return bad(format!("the bars fill the plate: make them thinner than {} mm, or take fewer bays", r((h / 4.0).min((l / (3.0 * f64::from(bays) + 1.0)).max(0.0)))));
    }
    guarded(|| {
        let mut face = boxy(l, h).difference(&boxy(l - 2.0 * b, h - 2.0 * b));
        let (x0, y) = (-(l - b) / 2.0, (h - b) / 2.0);
        for i in 0..bays {
            let (a, m, c) = (x0 + step * f64::from(i), x0 + step * (f64::from(i) + 0.5), x0 + step * f64::from(i + 1));
            let zig = Profile::Path { points: vec![[a, -y], [m, y], [c, -y]], width: b, closed: false }.section(4)?;
            face = face.union(&zig);
        }
        // Closing the outline rounds the inner corners, where it would tear.
        let round = b * 0.5;
        let face = face.offset_with_params(round, 1, 2.0, 24).offset_with_params(-round, 1, 2.0, 24).intersection(&boxy(l, h));
        Solid::checked(pull(&face, 0.0, t))
    })
}

pub struct Pattern {
    /// Triangles (an isogrid) instead of hexagons.
    pub triangles: bool,
    /// Width of a cell across.
    pub cell: f64,
    /// Material between two cells.
    pub rib: f64,
    /// Material left along every edge and around every hole.
    pub edge: f64,
}

/// Hollow a flat plate out with a pattern of openings through its thinnest
/// side. Edges, holes and anything that stands on the plate stay whole.
/// Returns the plate and the number of cells.
pub fn pattern(plate: &Solid, p: &Pattern) -> Result<(Solid, usize)> {
    let (cell, rib, edge) = (positive("cell", p.cell)?, positive("rib", p.rib)?, positive("edge", p.edge)?);
    if cell < 1.0 || rib < 0.4 {
        return bad("the smallest cell is 1 mm and the thinnest rib 0.4 mm");
    }
    let (lo, hi) = plate.bounds();
    let size = hi - lo;
    // Turn the thinnest side to Z.
    let turn = if size.z <= size.x && size.z <= size.y {
        DMat4::IDENTITY
    } else if size.x <= size.y {
        DMat4::from_rotation_y(-std::f64::consts::FRAC_PI_2)
    } else {
        DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2)
    };
    guarded(|| {
        let flat = plate.transformed(&turn);
        let (lo, hi) = flat.bounds();
        let size = hi - lo;
        if size.x * size.y > 4_000_000.0 || size.x * size.y / (cell * cell) > 40_000.0 {
            return bad("that would be tens of thousands of openings; take larger cells");
        }
        let cuts: Vec<CrossSection> = (0..24).map(|i| CrossSection::new(flat.0.slice(lo.z + size.z * (f64::from(i) + 0.5) / 24.0).to_polygons())).collect();
        let most = cuts.iter().map(CrossSection::area).fold(0.0, f64::max);
        // The plate is where the most material is; anything less at another
        // height is a post or a wall on it.
        let full: Vec<&CrossSection> = cuts.iter().filter(|c| c.area() >= 0.98 * most).collect();
        let (Some(first), true) = (full.first(), full.len() >= 2) else { return bad("this part is not a flat plate") };
        let common = full.iter().skip(1).fold((*first).clone(), |a, c| a.intersection(c));
        let mut free = offset(&common, -edge);
        for c in cuts.iter().filter(|c| c.area() < 0.98 * most && c.area() > 1e-6) {
            free = free.difference(&offset(c, edge));
        }
        if free.is_empty() || free.area() < 1.0 {
            return bad("the plate is too small for this edge; nothing is left to hollow out");
        }
        let (cx, cy) = ((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0);
        let mut found = Vec::new();
        let whole;
        let mut keep = |shape: &CrossSection, x: f64, y: f64, full: f64| {
            let open = shape.translate(Vec2::new(x, y)).intersection(&free);
            if open.area() < 0.35 * full {
                return;
            }
            // Drop slivers a printer could not make: they vanish when the
            // opening is made narrower and wide again.
            let open = open.offset_with_params(-0.4, 1, 2.0, 12).offset_with_params(0.4, 1, 2.0, 12).intersection(&open);
            if open.area() > 0.25 * full {
                found.push(open);
            }
        };
        if p.triangles {
            // Equal triangles in rows, every other one on its head.
            let h = cell + 1.5 * rib;
            let side = h / 0.75_f64.sqrt();
            let inner = side - rib * 3f64.sqrt();
            let radius = inner / 3f64.sqrt();
            if inner <= 0.5 {
                return bad("the ribs leave no openings; take a larger cell");
            }
            let up = CrossSection::circle(radius, 3).rotate(90.0);
            let down = up.rotate(180.0);
            whole = up.area();
            let (rows, cols) = ((size.y / h / 2.0).ceil() as i32 + 1, (size.x / side).ceil() as i32 + 2);
            for j in -rows..=rows {
                for i in -cols..=cols {
                    let x = cx + f64::from(i) * side / 2.0;
                    let y0 = cy + (f64::from(j) - 0.5) * h;
                    if (i + j).rem_euclid(2) == 0 { keep(&up, x, y0 + h / 3.0, whole) } else { keep(&down, x, y0 + 2.0 * h / 3.0, whole) }
                }
            }
        } else {
            let pitch = cell + rib;
            let hex = CrossSection::circle(cell / 3f64.sqrt(), 6).rotate(30.0);
            whole = hex.area();
            let step = pitch * 0.75_f64.sqrt();
            let (rows, cols) = ((size.y / step / 2.0).ceil() as i32 + 1, (size.x / pitch / 2.0).ceil() as i32 + 1);
            for j in -rows..=rows {
                for i in -cols..=cols {
                    let shift = if j.rem_euclid(2) == 1 { 0.5 } else { 0.0 };
                    keep(&hex, cx + (f64::from(i) + shift) * pitch, cy + f64::from(j) * step, whole);
                }
            }
        }
        if found.is_empty() {
            return bad("no opening of this size fits on the plate; take smaller cells or a narrower edge");
        }
        let loops = found.iter().flat_map(CrossSection::to_polygons).collect();
        let tool = Solid::checked(pull(&CrossSection::new(loops), lo.z - 1.0, hi.z + 1.0))?;
        let after = flat.boolean(&tool, BoolOp::Subtract)?;
        if after.pieces().len() > flat.pieces().len() {
            return bad("the openings would cut the plate apart; take thicker ribs or a wider edge");
        }
        Ok((after.transformed(&turn.inverse()), found.len()))
    })
}
