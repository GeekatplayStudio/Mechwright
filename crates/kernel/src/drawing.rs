//! Drawing sheets: three views of a part with its sizes, for somebody who
//! has to make or to check it.
//!
//! Beside the overall sizes a sheet says where the steps and the holes of a
//! part are, counted from the lower left corner of each view, and a list
//! gives every hole, round stub and rounding with its diameter and depth. The
//! round surfaces are found in the triangles, as for STEP files.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use glam::{DVec2, DVec3};
use serde::Serialize;

use crate::mesh::{Solid, TriMesh};
use crate::step::{Shown, surfaces};
use crate::{KernelError, Result};

/// With more parts than this their features would only cover each other.
const FEW: usize = 4;
/// So many rows of the list fit beside the views.
const ROWS: usize = 12;
/// Room for a row of positions beside a view, and for one overall size, mm
/// on paper.
const RULER: f64 = 15.0;
const OVERALL: f64 = 9.0;
/// Two numbers of a row stay this far apart.
const APART: f64 = 3.6;
/// The list of holes.
const LIST: f64 = 56.0;

/// The directions of the three views: towards the viewer, right, up.
const VIEWS: [[DVec3; 3]; 3] = [[DVec3::NEG_Y, DVec3::X, DVec3::Z], [DVec3::Z, DVec3::X, DVec3::Y], [DVec3::X, DVec3::Y, DVec3::Z]];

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

    /// Is there a surface in front of this point of the view? At the rim of
    /// what is in front there is none on one side: a rim is seen.
    fn hides(&self, at: DVec2, z: f64) -> bool {
        let (x, y) = (((at.x - self.lo.x) / self.cell) as i64, ((at.y - self.lo.y) / self.cell) as i64);
        let covered = |x: i64, y: i64| x >= 0 && y >= 0 && x < self.w as i64 && y < self.h as i64 && self.far[y as usize * self.w + x as usize] > z + self.cell * 3.0 + 0.02;
        (-2..=2).all(|k| covered(x + k, y) && covered(x, y + k))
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

/// Something round that is looked at along its axis.
struct Ring {
    solid: usize,
    view: usize,
    /// Where its axis is in the view, and from where to where it goes along
    /// it, towards the viewer.
    at: DVec2,
    low: f64,
    high: f64,
    radius: f64,
    /// Its widest and its narrowest, for a cone.
    cone: Option<(f64, f64)>,
    hole: bool,
    /// Where its edges are, as directions from the axis.
    angles: Vec<f64>,
}

impl Ring {
    /// How much of the circle is there, and the middle of that.
    fn span(&self) -> (f64, f64) {
        let mut a: Vec<f64> = self.angles.iter().map(|a| a.rem_euclid(TAU)).collect();
        a.sort_by(f64::total_cmp);
        let Some((first, last)) = a.first().copied().zip(a.last().copied()) else { return (0.0, 0.0) };
        let (mut gap, mut from) = (first + TAU - last, first);
        for w in a.windows(2) {
            if w[1] - w[0] > gap {
                (gap, from) = (w[1] - w[0], w[1]);
            }
        }
        (TAU - gap, from + (TAU - gap) / 2.0)
    }

    fn full(&self) -> bool {
        self.span().0 > TAU - 0.55
    }

    fn same_axis(&self, other: &Ring) -> bool {
        self.solid == other.solid && self.view == other.view && self.hole == other.hole && self.at.distance(other.at) < 0.01
    }
}

/// One line of the list: what it is, how often and where.
#[derive(Clone, Debug, Serialize)]
pub struct Row {
    /// The letter it has in the views.
    pub tag: String,
    pub text: String,
    /// front, top or right: the view it is round in.
    pub view: &'static str,
    /// Where the middles are, from the lower left corner of that view, mm.
    pub at: Vec<[f64; 2]>,
    #[serde(skip)]
    order: (u8, i64),
    /// How large each is drawn, and where its letter goes.
    #[serde(skip)]
    marks: Vec<(DVec2, f64, f64)>,
    #[serde(skip)]
    centred: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub russian: bool,
    /// Only the overall sizes.
    pub plain: bool,
}

pub struct Sheet {
    pub svg: String,
    /// 2 means twice full size.
    pub scale: f64,
    pub list: Vec<Row>,
    /// Features and positions there was no room for.
    pub left_out: usize,
}

fn number(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_owned() }
}

fn rings(meshes: &[TriMesh]) -> Vec<Ring> {
    let mut all: Vec<Ring> = Vec::new();
    for (solid, m) in meshes.iter().enumerate() {
        for s in surfaces(m).unwrap_or_default() {
            let Shown::Round { at, up, radius, slope, hole, points } = s else { continue };
            let Some(view) = VIEWS.iter().position(|v| v[0].cross(up).length() < 1e-3) else { continue };
            let [toward, right, over] = VIEWS[view];
            let middle = DVec2::new(at.dot(right), at.dot(over));
            let along: Vec<f64> = points.iter().map(|p| p.dot(toward)).collect();
            let (low, high) = (along.iter().copied().fold(f64::MAX, f64::min), along.iter().copied().fold(f64::MIN, f64::max));
            let wide = points.iter().map(|p| radius + slope * (*p - at).dot(up));
            let cone = (slope != 0.0).then(|| (wide.clone().fold(0.0, f64::max), wide.fold(f64::MAX, f64::min)));
            let angles = points.iter().map(|p| {
                let d = DVec2::new(p.dot(right), p.dot(over)) - middle;
                d.y.atan2(d.x)
            });
            let new = Ring { solid, view, at: middle, low, high, radius, cone, hole, angles: angles.collect() };
            // One hole through two walls, or the two halves of one.
            match all.iter_mut().find(|r| r.same_axis(&new) && r.cone.is_none() && new.cone.is_none() && (r.radius - new.radius).abs() < 0.005) {
                Some(r) => {
                    (r.low, r.high) = (r.low.min(new.low), r.high.max(new.high));
                    r.angles.extend(new.angles);
                }
                None => match all.iter_mut().find(|r| r.same_axis(&new) && r.cone.is_some() && new.cone.is_some() && (r.low - new.low).abs() + (r.high - new.high).abs() < 0.01) {
                    Some(r) => r.angles.extend(new.angles),
                    None => all.push(new),
                },
            }
        }
    }
    all
}

/// The list of everything round, with equal ones in one row.
fn rows(meshes: &[TriMesh], lows: &[DVec2; 3], russian: bool) -> Vec<Row> {
    let say = |en: &'static str, ru: &'static str| if russian { ru } else { en };
    let all = rings(meshes);
    let mut out: Vec<Row> = Vec::new();
    let mut used = vec![false; all.len()];
    for i in 0..all.len() {
        let r = &all[i];
        if used[i] || r.cone.is_some() {
            continue;
        }
        let (share, middle) = r.span();
        let (text, order, mark) = if !r.full() {
            if share < 0.35 || r.radius < 0.3 {
                continue;
            }
            (format!("R{}", number(r.radius)), (2, r.radius), middle)
        } else if r.hole {
            // All of one drilled hole: the bore, the seat of the head, and
            // the slope that leads to it.
            let mut steps: Vec<usize> = (i..all.len()).filter(|j| !used[*j] && all[*j].same_axis(r) && all[*j].full()).collect();
            steps.iter().for_each(|j| used[*j] = true);
            steps.sort_by(|a, b| all[*a].radius.total_cmp(&all[*b].radius));
            let (low, high) = steps.iter().fold((f64::MAX, f64::MIN), |(l, h), j| (l.min(all[*j].low), h.max(all[*j].high)));
            let [toward, right, up] = VIEWS[r.view];
            let open = [low - 0.05, high + 0.05].map(|h| !crate::step::within(&meshes[r.solid], toward * h + right * r.at.x + up * r.at.y));
            let through = open == [true, true];
            let mut words: Vec<String> = Vec::new();
            for j in steps.iter().filter(|j| all[**j].cone.is_none()) {
                let s = &all[*j];
                let size = format!("Ø{}", number(s.radius * 2.0));
                words.push(if through && words.is_empty() {
                    format!("{size} {}", say("through", "насквозь"))
                } else {
                    let deep = number(s.high - s.low);
                    if russian { format!("{size} × {deep} вглубь") } else { format!("{size} × {deep} deep") }
                });
            }
            for (wide, _) in steps.iter().filter_map(|j| all[*j].cone) {
                if wide > r.radius + 0.05 {
                    words.push(format!("{} Ø{}", say("countersink", "зенковка"), number(wide * 2.0)));
                }
            }
            (words.join(", "), (0, r.radius), PI / 4.0)
        } else {
            (format!("Ø{} {}", number(r.radius * 2.0), say("outside", "снаружи")), (1, r.radius), PI / 4.0)
        };
        let order = (order.0, (order.1 * 1000.0) as i64);
        let wide = all.iter().filter(|s| s.same_axis(r) && s.full()).map(|s| s.radius).fold(r.radius, |a, b| if r.hole { a.max(b) } else { a });
        let at = (r.at - lows[r.view]).to_array().map(|v| (v * 1000.0).round() / 1000.0);
        let view = ["front", "top", "right"][r.view];
        match out.iter_mut().find(|o| o.text == text && o.view == view) {
            // Two parts of a rounding one above the other are one.
            Some(o) => if !o.at.iter().any(|p| DVec2::from_array(*p).distance(at.into()) < 0.01) {
                o.at.push(at);
                o.marks.push((r.at, wide, mark));
            },
            None => out.push(Row { tag: String::new(), text, view, at: vec![at], order, marks: vec![(r.at, wide, mark)], centred: order.0 < 2 }),
        }
    }
    out.sort_by(|a, b| a.order.cmp(&b.order).then(a.view.cmp(b.view)));
    for (i, o) in out.iter_mut().enumerate() {
        o.tag = if i < 26 { char::from(b'A' + i as u8).to_string() } else { format!("{}", i + 1) };
    }
    out
}

/// A place along the edge of a view.
#[derive(Clone, Copy)]
struct Mark {
    at: f64,
    /// The more, the sooner it is shown.
    weight: f64,
    /// For the middle of a hole: how far into the view it is.
    deep: Option<f64>,
}

/// Steps of the part along an axis: large flat faces square to it.
fn levels(meshes: &[TriMesh], axis: DVec3, low: f64, high: f64, least: f64) -> Vec<Mark> {
    let mut out: Vec<Mark> = Vec::new();
    for s in meshes.iter().filter_map(surfaces).flatten() {
        let Shown::Flat { at, normal, area } = s else { continue };
        let h = at.dot(axis);
        if normal.cross(axis).length() > 1e-4 || h - low < 0.05 || high - h < 0.05 {
            continue;
        }
        match out.iter_mut().find(|m| (m.at - h).abs() < 0.01) {
            Some(m) => m.weight += area,
            None => out.push(Mark { at: h, weight: area, deep: None }),
        }
    }
    out.retain(|m| m.weight >= least);
    out
}

/// One row of positions: those of holes first. As many as have room, and how
/// many had none. Of steps that are one line on the paper only the largest gets
/// a number.
fn ruler(mut marks: Vec<Mark>, long: f64, scale: f64) -> (Vec<Mark>, usize) {
    marks.sort_by(|a, b| b.deep.is_some().cmp(&a.deep.is_some()).then(b.weight.total_cmp(&a.weight)));
    let mut out: Vec<Mark> = Vec::new();
    for m in marks {
        match out.iter_mut().find(|o| (o.at - m.at).abs() < 0.01) {
            Some(o) => if let (Some(a), Some(b)) = (o.deep, m.deep) {
                o.deep = Some(a.min(b));
            },
            None => out.push(m),
        }
    }
    let all = out.len();
    let mut kept: Vec<Mark> = Vec::new();
    for m in out {
        if m.deep.is_some() || kept.iter().all(|o| o.deep.is_some() || (o.at - m.at).abs() * scale > 0.4) {
            kept.push(m);
        }
    }
    let mut out = kept;
    let most = ((long * scale + 8.0) / APART).max(2.0) as usize;
    let over = all - out.len().min(most);
    out.truncate(most);
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    (out, over)
}

/// Where the numbers go so that none covers another: each as near to its
/// place as it can be.
fn spread(at: &[f64]) -> Vec<f64> {
    // Blocks of numbers that touch, each with its middle where it likes best.
    let mut blocks: Vec<(f64, usize)> = Vec::new();
    for (i, a) in at.iter().enumerate() {
        blocks.push((a - APART * i as f64, 1));
        while let [.., (a, n), (b, k)] = blocks[..] && b < a {
            blocks.truncate(blocks.len() - 2);
            blocks.push(((a * n as f64 + b * k as f64) / (n + k) as f64, n + k));
        }
    }
    blocks.iter().flat_map(|(a, n)| std::iter::repeat_n(*a, *n)).enumerate().map(|(i, a)| a + APART * i as f64).collect()
}

const INK: &str = "#0b5cad";

struct Paper(String);

impl Paper {
    fn line(&mut self, points: &[(f64, f64)], wide: f64, dash: &str) {
        let d: Vec<String> = points.iter().enumerate().map(|(i, (x, y))| format!("{}{x:.2} {y:.2}", if i == 0 { 'M' } else { 'L' })).collect();
        let dash = if dash.is_empty() { String::new() } else { format!(" stroke-dasharray=\"{dash}\"") };
        self.0.push_str(&format!("<path d=\"{}\" stroke=\"{INK}\" stroke-width=\"{wide}\" fill=\"none\"{dash}/>\n", d.concat()));
    }

    fn text(&mut self, x: f64, y: f64, size: f64, more: &str, text: &str) {
        self.0.push_str(&format!("<text x=\"{x:.2}\" y=\"{y:.2}\" font-size=\"{size}\" {more}>{}</text>\n", safe(text)));
    }

    /// The lines of a view: what is hidden first, then what is seen.
    fn view(&mut self, lines: &Lines, x0: f64, y0: f64, origin: DVec2, k: f64) {
        for pass in [true, false] {
            let style = if pass { "stroke=\"#888\" stroke-width=\"0.18\" stroke-dasharray=\"1.2 0.8\"" } else { "stroke=\"#000\" stroke-width=\"0.35\"" };
            // One path for the whole pass keeps the file small.
            self.0.push_str(&format!("<path fill=\"none\" stroke-linecap=\"round\" {style} d=\""));
            for (x1, y1, x2, y2, hidden) in lines {
                let (ax, ay, bx, by) = (x0 + (x1 - origin.x) * k, y0 - (y1 - origin.y) * k, x0 + (x2 - origin.x) * k, y0 - (y2 - origin.y) * k);
                // Lines too short to see on paper are left out.
                if *hidden == pass && (ax - bx).abs() + (ay - by).abs() >= 0.03 {
                    self.0.push_str(&format!("M{ax:.2} {ay:.2}L{bx:.2} {by:.2}"));
                }
            }
            self.0.push_str("\"/>\n");
        }
    }

    /// An overall size between two points, one beside or below the other.
    fn size(&mut self, a: (f64, f64), b: (f64, f64), text: &str) {
        let upright = (a.0 - b.0).abs() < 1e-9;
        self.line(&[a, b], 0.2, "");
        let (ax, ay) = if upright { (0.0, -1.2) } else { (1.2, 0.0) };
        let (tx, ty) = if upright { (0.6, 0.0) } else { (0.0, 0.6) };
        for ((x, y), s) in [(a, 1.0), (b, -1.0)] {
            self.line(&[(x + s * ax + tx, y + s * ay + ty), (x, y), (x + s * ax - tx, y + s * ay - ty)], 0.2, "");
        }
        let (x, y) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        if upright {
            self.text(x - 1.2, y, 3.2, &format!("fill=\"{INK}\" text-anchor=\"middle\" transform=\"rotate(-90 {:.2} {y:.2})\"", x - 1.2), text);
        } else {
            self.text(x, y - 1.2, 3.2, &format!("fill=\"{INK}\" text-anchor=\"middle\""), text);
        }
    }

    /// Positions along one side of a view. `start` is the zero corner on
    /// paper, `way` runs along the side and `out` away from the view.
    fn positions(&mut self, marks: &[Mark], zero: f64, start: (f64, f64), way: (f64, f64), out: (f64, f64), k: f64) {
        let along = |t: f64, o: f64| (start.0 + way.0 * t + out.0 * o, start.1 + way.1 * t + out.1 * o);
        let places: Vec<f64> = std::iter::once(0.0).chain(marks.iter().map(|m| (m.at - zero) * k)).collect();
        let values = std::iter::once(0.0).chain(marks.iter().map(|m| m.at - zero));
        for (i, ((place, shown), value)) in places.iter().zip(spread(&places)).zip(values).enumerate() {
            if let Some(deep) = i.checked_sub(1).and_then(|i| marks[i].deep) {
                self.line(&[along(*place, -deep * k), along(*place, 0.8)], 0.1, "3 0.8 0.6 0.8");
            }
            self.line(&[along(*place, 0.8), along(*place, 2.2), along(shown, 4.4), along(shown, 5.4)], 0.15, "");
            let (x, y) = along(shown, 6.0);
            if out.1 == 0.0 {
                let anchor = if out.0 < 0.0 { "end" } else { "start" };
                self.text(x, y + 1.0, 2.8, &format!("fill=\"{INK}\" text-anchor=\"{anchor}\""), &number(value));
            } else {
                let anchor = if out.1 > 0.0 { "end" } else { "start" };
                self.text(x + 1.0, y, 2.8, &format!("fill=\"{INK}\" text-anchor=\"{anchor}\" transform=\"rotate(-90 {:.2} {y:.2})\"", x + 1.0), &number(value));
            }
        }
    }
}

fn safe(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// A drawing sheet as SVG: front, top and right views in third-angle layout
/// with a pictorial view, the sizes and a title block, on A4 landscape at a
/// standard scale.
pub fn sheet(solids: &[Solid], title: &str, note: &str, options: Options) -> Result<Sheet> {
    if solids.is_empty() {
        return Err(KernelError::Empty);
    }
    let say = |en: &'static str, ru: &'static str| if options.russian { ru } else { en };
    let meshes: Vec<TriMesh> = solids.iter().map(|s| s.mesh().welded(1e-6)).collect();
    let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
    for s in solids {
        let (a, b) = s.bounds();
        lo = lo.min(a);
        hi = hi.max(b);
    }
    let size = hi - lo;
    let corner = VIEWS.map(|v| DVec2::new(lo.dot(v[1]), lo.dot(v[2])));
    let over = VIEWS.map(|v| DVec2::new(size.dot(v[1]), size.dot(v[2])));
    let iso_toward = DVec3::new(1.0, -1.0, 1.0).normalize();
    let iso_right = DVec3::new(1.0, 1.0, 0.0).normalize();
    let iso_up = iso_toward.cross(iso_right).normalize();
    let views = VIEWS.map(|[toward, right, up]| view_lines(&meshes, toward, right, up));
    let iso = view_lines(&meshes, iso_toward, iso_right, iso_up);
    let (mut iso_lo, mut iso_hi) = (DVec2::splat(f64::MAX), DVec2::splat(f64::MIN));
    for (x1, y1, x2, y2, _) in &iso {
        iso_lo = iso_lo.min(DVec2::new(x1.min(*x2), y1.min(*y2)));
        iso_hi = iso_hi.max(DVec2::new(x1.max(*x2), y1.max(*y2)));
    }
    let iso_size = iso_hi - iso_lo;

    // What there is to say about the part.
    let features = !options.plain && solids.len() <= FEW;
    let mut list = if features { rows(&meshes, &corner, options.russian) } else { Vec::new() };
    let mut left_out = list.iter().skip(ROWS).map(|r| r.at.len()).sum::<usize>();
    list.truncate(ROWS);
    // Positions: under and left of the front view, over and left of the top
    // view, under and right of the right view.
    let mut marks: [[Vec<Mark>; 2]; 3] = Default::default();
    if features {
        let least = |a: f64, b: f64| (a * b * 0.01).max(1.0);
        marks[0][0] = levels(&meshes, DVec3::X, lo.x, hi.x, least(size.y, size.z));
        marks[0][1] = levels(&meshes, DVec3::Z, lo.z, hi.z, least(size.x, size.y));
        marks[1][1] = levels(&meshes, DVec3::Y, lo.y, hi.y, least(size.x, size.z));
        for row in list.iter().filter(|r| r.centred) {
            let v = ["front", "top", "right"].iter().position(|n| *n == row.view).unwrap_or(0);
            for (at, radius, _) in &row.marks {
                // The middle of something as large as the view says nothing.
                if (2.0 * radius - over[v].x).abs() < 0.02 && (2.0 * radius - over[v].y).abs() < 0.02 {
                    continue;
                }
                let inner = *at - corner[v];
                let side = if v == 1 { over[v].y - inner.y } else { inner.y };
                let edge = if v == 2 { over[v].x - inner.x } else { inner.x };
                marks[v][0].push(Mark { at: at.x, weight: *radius, deep: Some(side) });
                marks[v][1].push(Mark { at: at.y, weight: *radius, deep: Some(edge) });
            }
        }
    }
    let any = |v: usize, side: usize| if marks[v][side].is_empty() { 0.0 } else { RULER };

    // Sheet: A4 landscape, 10 mm border, 22 mm title block at the bottom.
    let (sheet_w, sheet_h, gap) = (297.0, 210.0, 16.0);
    let left = 10.0 + 4.0 + OVERALL + any(0, 1).max(any(1, 1));
    let above = 10.0 + 8.0 + any(1, 0);
    let below = OVERALL + 2.0 + any(0, 0).max(any(2, 0));
    let beside = any(2, 1) + if list.is_empty() { 32.0 } else { LIST + 8.0 };
    let scale = [50.0, 20.0, 10.0, 5.0, 2.0, 1.0, 0.5, 0.4, 0.25, 0.2, 0.1, 0.05, 0.04, 0.025, 0.02, 0.01]
        .into_iter()
        .find(|s| left + (size.x + size.y) * s + gap + beside <= sheet_w - 10.0 && above + (size.z + size.y) * s + gap + below <= sheet_h - 32.0)
        .unwrap_or(0.01);
    let mut paper = Paper(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{sheet_w}mm\" height=\"{sheet_h}mm\" viewBox=\"0 0 {sheet_w} {sheet_h}\" font-family=\"Arial, Helvetica, sans-serif\">\n<rect width=\"{sheet_w}\" height=\"{sheet_h}\" fill=\"#ffffff\"/>\n<rect x=\"10\" y=\"10\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#000\" stroke-width=\"0.5\"/>\n",
        sheet_w - 20.0,
        sheet_h - 20.0
    ));
    // The lower left corner of each view on the sheet: they line up.
    let fy = sheet_h - 32.0 - below;
    let places = [(left, fy), (left, fy - size.z * scale - gap), (left + size.x * scale + gap, fy)];
    let names = [say("FRONT", "СПЕРЕДИ"), say("TOP", "СВЕРХУ"), say("RIGHT", "СПРАВА")];
    for (v, (x0, y0)) in places.iter().copied().enumerate() {
        paper.view(&views[v], x0, y0, corner[v], scale);
        let top = y0 - over[v].y * scale - 2.0 - if v == 1 { any(1, 0) } else { 0.0 };
        paper.text(x0, top, 3.0, "fill=\"#444\"", names[v]);
        for side in 0..2 {
            if marks[v][side].is_empty() {
                continue;
            }
            let long = if side == 0 { over[v].x } else { over[v].y };
            let (shown, gone) = ruler(marks[v][side].clone(), long, scale);
            left_out += gone;
            let (start, way, out) = match (v, side) {
                (1, 0) => ((x0, y0 - over[v].y * scale), (1.0, 0.0), (0.0, -1.0)),
                (_, 0) => ((x0, y0), (1.0, 0.0), (0.0, 1.0)),
                (2, _) => ((x0 + over[v].x * scale, y0), (0.0, -1.0), (1.0, 0.0)),
                _ => ((x0, y0), (0.0, -1.0), (-1.0, 0.0)),
            };
            paper.positions(&shown, if side == 0 { corner[v].x } else { corner[v].y }, start, way, out, scale);
        }
        // The middles of holes, and the letter of each.
        let mut taken: Vec<DVec2> = Vec::new();
        for row in list.iter().filter(|r| r.view == ["front", "top", "right"][v]) {
            let mut lettered: Vec<DVec2> = Vec::new();
            for (at, radius, angle) in &row.marks {
                let (x, y) = (x0 + (at.x - corner[v].x) * scale, y0 - (at.y - corner[v].y) * scale);
                let r = radius * scale;
                // Circles around one middle share the mark of the largest.
                let widest = list
                    .iter()
                    .filter(|o| o.centred && o.view == row.view)
                    .flat_map(|o| &o.marks)
                    .all(|(o, wide, _)| o.distance(*at) > 0.02 || *wide <= *radius);
                if row.centred && widest {
                    let arm = (r + 1.2).min(r * 1.5 + 0.6);
                    paper.line(&[(x - arm, y), (x + arm, y)], 0.12, "");
                    paper.line(&[(x, y - arm), (x, y + arm)], 0.12, "");
                }
                // Inside the circle where there is room, beside it where not.
                let far = match (row.centred, r > 3.6) {
                    (true, true) => r - 2.2,
                    (true, false) => r + 2.6,
                    (false, big) => if big { r - 2.0 } else { r + 2.0 },
                };
                let mut spot = DVec2::new(x + angle.cos() * far, y - angle.sin() * far);
                // Beside the letter of another circle, not on it.
                while taken.iter().any(|o| (o.x - spot.x).abs() < 2.2 && (o.y - spot.y).abs() < 2.2) {
                    spot.x += 2.3;
                }
                // In a grille of small holes one letter in many will do.
                if lettered.iter().all(|o| o.distance(spot) > 5.0) {
                    paper.text(spot.x, spot.y + 1.0, 2.8, "fill=\"#b3261e\" font-weight=\"bold\" text-anchor=\"middle\" stroke=\"#fff\" stroke-width=\"0.7\" paint-order=\"stroke\"", &row.tag);
                    lettered.push(spot);
                    taken.push(spot);
                }
            }
        }
    }
    // The overall sizes, outside of the positions.
    let down = fy + below - 3.0;
    paper.size((left, down), (left + size.x * scale, down), &number(size.x));
    let side = left - OVERALL - any(0, 1).max(any(1, 1)) + 4.0;
    paper.size((side, fy), (side, fy - size.z * scale), &number(size.z));
    paper.size((side, places[1].1), (side, places[1].1 - size.y * scale), &number(size.y));

    let more = |n: usize| if options.russian { format!("и ещё {n}, не поместились") } else { format!("and {n} more without room") };
    // The list of what is round, above the title block at the right.
    let ty = sheet_h - 32.0;
    let mut roof = ty;
    if list.is_empty() && left_out > 0 {
        paper.text(sheet_w - 10.0 - LIST, ty - 4.0, 2.7, "fill=\"#555\"", &more(left_out));
    }
    if !list.is_empty() {
        let high = 4.4;
        let extra = usize::from(left_out > 0);
        roof = ty - 5.0 - high * (list.len() + 1 + extra) as f64;
        let x = sheet_w - 10.0 - LIST;
        paper.text(x, roof + 3.2, 3.0, "font-weight=\"bold\"", say("Holes and roundings", "Отверстия и скругления"));
        for (i, row) in list.iter().enumerate() {
            let y = roof + 3.4 + high * (i + 1) as f64;
            paper.text(x, y, 2.9, "fill=\"#b3261e\" font-weight=\"bold\"", &row.tag);
            let count = if row.at.len() > 1 { format!("{} × ", row.at.len()) } else { String::new() };
            let text = format!("{count}{}", row.text);
            // Long ones are written closer rather than over the border.
            let wide = LIST - 7.0;
            let squeeze = if text.chars().count() as f64 * 1.55 > wide { format!("textLength=\"{wide}\" lengthAdjust=\"spacingAndGlyphs\"") } else { String::new() };
            paper.text(x + 5.0, y, 2.9, &format!("fill=\"#222\" {squeeze}"), &text);
        }
        if extra > 0 {
            paper.text(x, ty - 4.0, 2.7, "fill=\"#555\"", &more(left_out));
        }
    }
    // The pictorial view, top right, smaller if it has to be.
    let from = (left + size.x * scale + 8.0).max(sheet_w - 110.0);
    let floor = (fy - size.z * scale - 8.0).min(roof - 4.0);
    let room = [(from, floor), (places[2].0 + size.y * scale + any(2, 1) + 6.0, roof - 4.0)].map(|(x, y)| (DVec2::new(sheet_w - 14.0 - x, y - 15.0), x));
    let fits = |r: DVec2| scale.min(r.x / iso_size.x.max(1e-9)).min(r.y / iso_size.y.max(1e-9));
    let (best, _) = if fits(room[0].0) >= fits(room[1].0) { room[0] } else { room[1] };
    let k = fits(best);
    if best.x > 20.0 && best.y > 15.0 && iso_size.x > 0.0 {
        paper.view(&iso, sheet_w - 14.0 - iso_size.x * k, 15.0 + iso_size.y * k, iso_lo, k);
    }

    // Title block.
    let scale_text = if scale >= 1.0 { format!("{} : 1", number(scale)) } else { format!("1 : {}", number(1.0 / scale)) };
    paper.0.push_str(&format!("<path d=\"M10 {ty}H{}M150 {ty}V{}M225 {ty}V{}\" stroke=\"#000\" stroke-width=\"0.35\" fill=\"none\"/>\n", sheet_w - 10.0, sheet_h - 10.0, sheet_h - 10.0));
    let squeeze = if title.chars().count() as f64 * 3.5 > 132.0 { " textLength=\"132\" lengthAdjust=\"spacingAndGlyphs\"" } else { "" };
    paper.text(14.0, ty + 10.0, 6.0, &format!("font-weight=\"bold\"{squeeze}"), title);
    paper.text(14.0, ty + 17.0, 3.2, "fill=\"#333\"", note);
    paper.text(154.0, ty + 6.0, 3.2, "fill=\"#333\"", say("Overall size, mm", "Габариты, мм"));
    paper.text(154.0, ty + 14.0, 4.5, "", &format!("{} x {} x {}", number(size.x), number(size.y), number(size.z)));
    if features {
        paper.text(154.0, ty + 19.0, 2.8, "fill=\"#333\"", say("Positions from the lower left corner of a view", "Положения от левого нижнего угла вида"));
    }
    paper.text(229.0, ty + 6.0, 3.2, "fill=\"#333\"", say("Scale", "Масштаб"));
    paper.text(229.0, ty + 13.0, 4.5, "", &scale_text);
    paper.text(229.0, ty + 19.0, 2.8, "fill=\"#333\"", say("Sizes in mm. Third-angle views.", "Размеры в мм. Вид сверху над передним."));
    paper.0.push_str("</svg>\n");
    Ok(Sheet { svg: paper.0, scale, list, left_out })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::BoolOp;
    use manifold_rust::manifold::Manifold;
    use manifold_rust::linalg::Vec3;

    fn drawn(block: &Solid, options: Options) -> Sheet {
        sheet(std::slice::from_ref(block), "Block <A>", "PETG", options).expect("sheet")
    }

    /// The rows of the list, counted: "4 Ø4.5 through".
    fn said(s: &Sheet) -> Vec<String> {
        s.list.iter().map(|r| format!("{} {}", r.at.len(), r.text)).collect()
    }

    /// A box that stands on the plate, its middle over the origin.
    fn block(size: [f64; 3]) -> Solid {
        let cube = Manifold::cube(Vec3::new(size[0], size[1], size[2]), true);
        Solid::checked(cube.translate(Vec3::new(0.0, 0.0, size[2] / 2.0))).expect("block")
    }

    /// Cut a round hole around `at`.
    fn bore(doc: &mut Solid, diameter: f64, at: [f64; 3], height: f64) {
        let tool = Manifold::cylinder(height, diameter / 2.0, diameter / 2.0, 64).translate(Vec3::new(at[0], at[1], at[2] - height / 2.0));
        *doc = doc.boolean(&Solid::checked(tool).expect("tool"), BoolOp::Subtract).expect("cut");
    }

    #[test]
    fn three_views_the_overall_size_and_the_title() {
        let s = drawn(&block([60.0, 40.0, 20.0]), Options::default());
        for part in ["FRONT", "TOP", "RIGHT", ">60<", ">40<", ">20<", "Block &lt;A&gt;", "60 x 40 x 20"] {
            assert!(s.svg.contains(part), "{part} is missing");
        }
        assert!(s.list.is_empty() && s.left_out == 0);
        assert!(!s.svg.contains("NaN"));
    }

    #[test]
    fn holes_are_listed_with_size_depth_and_place() {
        let mut doc = block([60.0, 40.0, 20.0]);
        bore(&mut doc, 5.0, [-20.0, 10.0, 10.0], 40.0);
        bore(&mut doc, 5.0, [20.0, 10.0, 10.0], 40.0);
        bore(&mut doc, 9.0, [0.0, -5.0, 20.0], 12.0);
        let s = drawn(&doc, Options::default());
        let list = said(&s);
        assert!(list.contains(&"2 Ø5 through".to_string()), "{list:?}");
        assert!(list.contains(&"1 Ø9 × 6 deep".to_string()), "{list:?}");
        // From the lower left corner of the view from above.
        for place in [">10<", ">50<", ">30<", ">15<"] {
            assert!(s.svg.contains(place), "{place} is missing");
        }
    }

    #[test]
    fn a_hole_in_steps_is_one_row() {
        let mut doc = block([60.0, 40.0, 20.0]);
        bore(&mut doc, 5.0, [0.0, 0.0, 10.0], 40.0);
        bore(&mut doc, 10.0, [0.0, 0.0, 20.0], 8.0);
        let s = drawn(&doc, Options { russian: true, ..Default::default() });
        assert_eq!(said(&s), ["1 Ø5 насквозь, Ø10 × 4 вглубь"]);
        assert!(s.svg.contains("СВЕРХУ") && !s.svg.contains("FRONT"));
    }

    #[test]
    fn only_the_overall_size_when_that_is_asked_for() {
        let mut doc = block([60.0, 40.0, 20.0]);
        bore(&mut doc, 5.0, [-20.0, 10.0, 10.0], 40.0);
        let s = drawn(&doc, Options { plain: true, ..Default::default() });
        assert!(s.list.is_empty() && !s.svg.contains("through") && !s.svg.contains(">10<"));
    }

    #[test]
    fn sheets_stay_inside_the_paper_at_every_size() {
        for size in [[2.0, 1.0, 0.5], [300.0, 12.0, 8.0], [8.0, 300.0, 12.0], [12.0, 8.0, 300.0], [3000.0, 2000.0, 900.0]] {
            let s = drawn(&block(size), Options::default());
            for d in s.svg.split(" d=\"").skip(1).filter_map(|p| p.split('"').next()) {
                for point in d.split(['M', 'L']).filter(|p| p.contains(' ') && !p.contains(['H', 'V'])) {
                    let n: Vec<f64> = point.split(' ').filter_map(|n| n.parse().ok()).collect();
                    if let [x, y] = n[..] {
                        assert!((9.9..=287.1).contains(&x) && (9.9..=200.1).contains(&y), "{size:?}: {x} {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn steps_that_are_one_line_on_the_paper_share_a_number() {
        let m = |at: f64, weight: f64| Mark { at, weight, deep: None };
        let (shown, gone) = ruler(vec![m(0.0, 9.0), m(58.8, 1.0), m(59.0, 5.0), m(20.0, 2.0)], 60.0, 0.5);
        assert_eq!(shown.iter().map(|m| m.at).collect::<Vec<_>>(), [0.0, 20.0, 59.0]);
        assert_eq!(gone, 1);
    }
}
