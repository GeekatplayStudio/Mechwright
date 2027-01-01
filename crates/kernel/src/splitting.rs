//! Splitting a big part into pieces that fit the printer, with something
//! across every cut that brings and holds the pieces together: loose pins,
//! pegs, clips that snap in, dovetails or magnets.
//!
//! Cuts are flat and square to the axes. Each cut is moved a little from
//! its even place when it finds more material for the joints there.
//!
//! Joints are worked out in a frame of the cut: `w` along the axis that is
//! cut, `u` and `v` the next two axes in turn.

use glam::{DMat4, DVec3, DVec4};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::OpType;

use crate::clash::in_parallel;
use crate::components::{disc, hole_disc, pull};
use crate::mesh::Solid;
use crate::{KernelError, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    None,
    /// Loose printed pins in holes on both sides.
    Pins,
    /// Pegs on the lower piece of a level cut; loose pins elsewhere.
    Pegs,
    /// Loose clips that snap into both sides.
    Clips,
    /// Tongues that slide in from above; loose pins in level cuts.
    Dovetail,
    /// Bought disc magnets in both sides.
    Magnets,
}

impl Join {
    pub const ALL: [&'static str; 6] = ["none", "pins", "pegs", "clips", "dovetail", "magnets"];

    pub fn parse(s: &str) -> Result<Join> {
        Ok(match s {
            "none" => Join::None,
            "pins" => Join::Pins,
            "pegs" => Join::Pegs,
            "clips" => Join::Clips,
            "dovetail" => Join::Dovetail,
            "magnets" => Join::Magnets,
            _ => return Err(KernelError::InvalidDimension(format!("`{s}` is not a joint here; use {}", Join::ALL.join(", ")))),
        })
    }

    pub fn id(self) -> &'static str {
        Join::ALL[self as usize]
    }

    /// What it is in a cut across this axis.
    fn across(self, axis: usize) -> Join {
        match (self, axis) {
            (Join::Pegs, 0 | 1) | (Join::Dovetail, 2) => Join::Pins,
            _ => self,
        }
    }

    /// Sizes to try, the best first, for a part this long.
    fn sizes(self, long: f64) -> Vec<f64> {
        match self {
            Join::Clips => vec![10.0, 8.0, 6.0],
            Join::Dovetail => vec![20.0, 16.0, 12.0, 8.0],
            Join::Magnets => vec![6.0],
            _ => {
                let most = (long / 30.0).max(4.0);
                [8.0, 6.0, 5.0, 4.0, 3.0].into_iter().filter(|d| *d <= most).collect()
            }
        }
    }

    /// From the smallest to the largest it is made.
    pub fn range(self) -> (f64, f64) {
        match self {
            Join::Clips => (6.0, 16.0),
            Join::Dovetail => (6.0, 60.0),
            Join::Magnets => (3.0, 20.0),
            _ => (2.5, 20.0),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Split {
    /// What the printer has room for, mm.
    pub room: [f64; 3],
    /// How many pieces along each axis; 0 for as many as needed.
    pub pieces: [u32; 3],
    pub join: Join,
    /// Of a pin, peg or magnet the diameter, of a clip or tongue the
    /// width; 0 for the largest that suits.
    pub size: f64,
    /// Thickness of a magnet.
    pub magnet: f64,
    /// Around whatever goes into the other piece, mm per side.
    pub gap: f64,
    /// Joints on each face; 0 chooses by its size.
    pub count: u32,
    /// Number every piece on a face that is hidden later.
    pub numbers: bool,
}

/// A piece where it was in the whole.
#[derive(Clone)]
pub struct Bit {
    pub number: usize,
    pub solid: Solid,
    /// The number stands on it. A small face has no room for one.
    pub marked: bool,
    /// How many disc magnets are glued into it.
    pub magnets: usize,
}

/// A loose thing that goes across a cut, in its place, and the turn that
/// lays it down for printing.
#[derive(Clone)]
pub struct Loose {
    pub name: &'static str,
    pub solid: Solid,
    pub lay: DMat4,
}

/// Two pieces that meet.
#[derive(Clone, Debug, PartialEq)]
pub struct Seam {
    pub between: [usize; 2],
    pub axis: usize,
    pub at: f64,
    pub area: f64,
    pub joints: usize,
}

pub struct Made {
    pub bits: Vec<Bit>,
    pub loose: Vec<Loose>,
    pub seams: Vec<Seam>,
    /// Where it was cut, across x, y and z.
    pub cuts: [Vec<f64>; 3],
    /// The joints that were made: what, how large, how many.
    pub used: Vec<(Join, f64, usize)>,
    /// Where the walls are too thin for what was asked, small pins.
    pub instead: bool,
    /// How far a clip is bent when it snaps in, percent.
    pub strain: Option<f64>,
}

/// Material left around a joint.
const AROUND: f64 = 1.2;
/// Never more pieces than this: it would be a mistake in a number.
pub const MOST: u32 = 200;
/// A cut is looked at this far on both sides of it.
const BESIDE: f64 = 0.02;
/// Thickness of the arms of a clip, and how far they catch.
const ARM: f64 = 1.4;
const CATCH: f64 = 0.45;
/// Depth and width of the lines of a number.
const ENGRAVED: f64 = 0.5;
const LINE: f64 = 0.9;

fn bad(s: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(s.into())
}

fn at(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn rect(lo: [f64; 2], hi: [f64; 2]) -> CrossSection {
    if hi[0] <= lo[0] || hi[1] <= lo[1] {
        return CrossSection::default();
    }
    CrossSection::square_vec2(at(hi[0] - lo[0], hi[1] - lo[1]), false).translate(at(lo[0], lo[1]))
}

fn polygon(points: &[[f64; 2]]) -> CrossSection {
    CrossSection::hull_points(&points.iter().map(|p| at(p[0], p[1])).collect::<Vec<_>>())
}

/// From the frame of a cut across `axis` to the world.
fn frame(axis: usize) -> DMat4 {
    let e = |i: usize| DVec4::from((DVec3::AXES[(axis + i) % 3], 0.0));
    DMat4::from_cols(e(1), e(2), e(0), DVec4::W)
}

/// From flat on the table, `x` across the cut, into the frame of a cut.
fn stand() -> DMat4 {
    DMat4::from_cols(DVec4::Z, DVec4::X, DVec4::Y, DVec4::W)
}

/// Whether a point lies in a section.
fn inside(polys: &[Vec<Vec2>], p: Vec2) -> bool {
    let mut odd = false;
    for poly in polys {
        let mut j = poly.len().wrapping_sub(1);
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[j]);
            if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
                odd = !odd;
            }
            j = i;
        }
    }
    odd
}

/// Points of a section: a grid over it, and its corners.
fn points_in(cs: &CrossSection) -> Vec<Vec2> {
    if cs.is_empty() {
        return Vec::new();
    }
    let polys = cs.to_polygons();
    let b = cs.bounds();
    let (w, h) = (b.max.x - b.min.x, b.max.y - b.min.y);
    let step = (w.max(h) / 30.0).max(0.8);
    let (nx, ny) = ((w / step) as usize + 1, (h / step) as usize + 1);
    let mut out: Vec<Vec2> = polys.iter().flatten().copied().collect();
    if out.len() > 400 {
        let every = out.len() / 400 + 1;
        out = out.into_iter().step_by(every).collect();
    }
    for i in 0..=nx {
        for j in 0..=ny {
            let p = at(b.min.x + w * i as f64 / nx as f64, b.min.y + h * j as f64 / ny as f64);
            if inside(&polys, p) {
                out.push(p);
            }
        }
    }
    out
}

/// Up to `count` of these points, as far from each other as can be.
fn spread(points: &[Vec2], count: usize, apart: f64, far: impl Fn(Vec2, Vec2) -> f64) -> Vec<Vec2> {
    let Some(first) = points.first() else { return Vec::new() };
    let n = points.len() as f64;
    let sum = points.iter().fold(at(0.0, 0.0), |s, p| at(s.x + p.x, s.y + p.y));
    let middle = at(sum.x / n, sum.y / n);
    let farthest = |of: &dyn Fn(Vec2) -> f64| points.iter().copied().fold((*first, f64::MIN), |b, p| if of(p) > b.1 + 1e-6 { (p, of(p)) } else { b });
    let mut out = vec![farthest(&|p| far(p, middle)).0];
    while out.len() < count {
        let (p, d) = farthest(&|p| out.iter().map(|o| far(*o, p)).fold(f64::MAX, f64::min));
        if d < apart {
            break;
        }
        out.push(p);
    }
    // One alone is better in the middle.
    if out.len() == 1 { vec![farthest(&|p| -far(p, middle)).0] } else { out }
}

/// Where the middle of a rectangle can be, `half` as wide and high, so that
/// all of it lies in the section.
fn narrowed(cs: &CrossSection, half: [f64; 2]) -> CrossSection {
    let mut out = cs.clone();
    for (axis, h) in half.into_iter().enumerate() {
        let steps = h.ceil().max(1.0) as i32;
        let from = out;
        out = from.translate(if axis == 0 { at(-h, 0.0) } else { at(0.0, -h) });
        for i in 1..=steps {
            let s = -h + 2.0 * h * f64::from(i) / f64::from(steps);
            out = out.intersection(&from.translate(if axis == 0 { at(s, 0.0) } else { at(0.0, s) }));
        }
    }
    out
}

fn away(a: Vec2, b: Vec2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// What a cut finds: the parts of the face that touch, and where joints go.
#[derive(Clone)]
struct Face {
    region: CrossSection,
    places: Vec<Vec2>,
    /// What goes there: where the walls are too thin for what was asked,
    /// small pins.
    join: Join,
    size: f64,
    /// It is not what was asked for.
    instead: bool,
}

impl Face {
    fn poor(&self) -> f64 {
        match (self.join, self.places.len()) {
            (Join::None, _) => 0.0,
            (_, 0) => 10.0,
            (_, n) => (if self.instead { 4.0 } else { 0.0 }) + if n == 1 { 3.0 } else { 0.0 },
        }
    }
}

/// A part turned so that `w` is up, and the sections looked at so far.
struct Seen<'a> {
    of: &'a Manifold,
    /// The direction in the face that is level: a tongue lies across it.
    level: usize,
    /// The longest side of the part.
    long: f64,
}

/// The smallest printer a part is split for, with its edges, mm.
pub const LEAST_ROOM: f64 = 46.0;

impl Split {
    /// What is wrong with the numbers, before any part is looked at.
    pub fn check(&self) -> Result<()> {
        for (axis, room) in ["x", "y", "z"].iter().zip(self.room) {
            if !room.is_finite() || room < 40.0 {
                return Err(bad(format!("`printer` is at least 40 mm in {axis}")));
            }
        }
        let (lo, hi) = self.join.range();
        if self.join != Join::None && self.size != 0.0 && !(lo..=hi).contains(&self.size) {
            return Err(bad(format!("`size` is {lo} to {hi} mm for this joint, or 0")));
        }
        if !(1.0..=10.0).contains(&self.magnet) {
            return Err(bad("`magnet_height` is 1 to 10 mm"));
        }
        if !(0.0..=0.6).contains(&self.gap) {
            return Err(bad("`clearance` is 0 to 0.6 mm"));
        }
        if self.count > 12 {
            return Err(bad("`count` is at most 12"));
        }
        Ok(())
    }

    /// How far a joint goes into each piece.
    fn deep(&self, join: Join, size: f64) -> f64 {
        match join {
            Join::None => 0.0,
            Join::Pins | Join::Pegs => (1.5 * size).clamp(6.0, 14.0),
            Join::Clips => (1.3 * size).clamp(12.0, 16.0),
            Join::Dovetail => 0.5 * size,
            Join::Magnets => self.magnet + 0.2,
        }
    }

    /// How far it reaches from its middle, with the material around it.
    fn wide(&self, join: Join, size: f64) -> f64 {
        AROUND + self.gap + match join {
            Join::None | Join::Dovetail => 0.0,
            Join::Clips => (size / 2.0 + CATCH + self.gap).hypot(thick(size) / 2.0),
            _ => size / 2.0,
        }
    }

    /// How much longer a piece gets by what stands out of it.
    fn longer(&self, axis: usize, size: f64) -> f64 {
        let join = self.join.across(axis);
        if join == self.join && matches!(join, Join::Pegs | Join::Dovetail) { self.deep(join, size) } else { 0.0 }
    }

    /// What to try on a face, the best first.
    fn tries(&self, axis: usize, size: f64, long: f64) -> Vec<(Join, f64)> {
        let join = self.join.across(axis);
        if join == Join::None {
            return vec![(join, 0.0)];
        }
        // The size is that of a tongue: pins in the level cuts have theirs.
        let own = join == self.join || self.join == Join::Pegs;
        let mut out = if own { vec![(join, size)] } else { Vec::new() };
        out.extend(Join::Pins.sizes(long).into_iter().filter(|d| !own || !matches!(join, Join::Pins | Join::Pegs) || *d < size).map(|d| (Join::Pins, d)));
        out
    }

    /// The faces of a cut, and the places for joints on them. `windows`
    /// are the rooms between the other cuts: the whole, and the part of it
    /// where a joint is clear of those in the other cuts.
    fn faces(&self, seen: &Seen, cut: f64, axis: usize, size: f64, windows: &[(CrossSection, CrossSection)]) -> Vec<Vec<Face>> {
        let touch = seen.of.slice(cut - BESIDE).intersection(&seen.of.slice(cut + BESIDE));
        let tries = self.tries(axis, size, seen.long);
        // Where there is material as deep as each of them goes.
        let mut rooms: Vec<Option<CrossSection>> = vec![None; tries.len()];
        let mut out = Vec::new();
        for (whole, clear) in windows {
            let mut faces = Vec::new();
            for region in touch.intersection(whole).decompose().into_iter().filter(|c| c.area() > 1.0) {
                let mut face = Face { region, places: Vec::new(), join: tries[0].0, size: tries[0].1, instead: false };
                for (i, (join, size)) in tries.iter().enumerate().filter(|t| t.1.0 != Join::None) {
                    let deep = self.deep(*join, *size);
                    let room = rooms[i].get_or_insert_with(|| {
                        let end = deep + AROUND;
                        let back = if *join == Join::Dovetail { 1.0 } else { end };
                        [-back, -back / 2.0, deep / 2.0, end].iter().fold(touch.clone(), |a, d| a.intersection(&seen.of.slice(cut + d)))
                    });
                    let room = room.intersection(&face.region).intersection(clear);
                    let places = self.places(seen, cut, *join, *size, &room, &face.region);
                    if !places.is_empty() {
                        (face.places, face.join, face.size) = (places, *join, *size);
                        face.instead = *join != self.join.across(axis) || (self.size > 0.0 && *join == self.join && *size != self.size);
                        break;
                    }
                }
                faces.push(face);
            }
            out.push(faces);
        }
        out
    }

    fn places(&self, seen: &Seen, cut: f64, join: Join, size: f64, room: &CrossSection, region: &CrossSection) -> Vec<Vec2> {
        let (deep, wide) = (self.deep(join, size), self.wide(join, size));
        let b = region.bounds();
        let long = (b.max.x - b.min.x).max(b.max.y - b.min.y);
        let count = if self.count > 0 { self.count as usize } else { (2 + (long / 100.0) as usize).min(8) };
        let mut free = room.offset(-wide);
        if join != Join::Dovetail {
            return spread(&points_in(&free), count, 2.0 * wide, away);
        }
        // A tongue needs its whole width, somewhere along the way it slides.
        let half = size / 2.0 + self.gap + AROUND;
        let to = |s: f64| if seen.level == 0 { at(s, 0.0) } else { at(0.0, s) };
        let steps = (2.0 * half / 2.0).ceil() as i32;
        for i in 0..=steps {
            free = free.intersection(&room.translate(to(-half + 2.0 * half * f64::from(i) / f64::from(steps))));
        }
        let along = |p: Vec2| if seen.level == 0 { p.x } else { p.y };
        let points: Vec<Vec2> = points_in(&free);
        // And no material above or below that hangs on the other piece only.
        let mut good: Vec<(i64, bool)> = Vec::new();
        let points: Vec<Vec2> = points
            .into_iter()
            .filter(|p| {
                let key = (along(*p) * 2.0).round() as i64;
                if let Some(k) = good.iter().find(|g| g.0 == key) {
                    return k.1;
                }
                let tongue = self.tongue(seen.level, size, deep, *p, 0.0, None).translate(Vec3::new(0.0, 0.0, cut)).intersection(seen.of);
                let fine = tongue.decompose().iter().all(|c| c.is_empty() || c.volume() < 0.01 || c.slice(cut + 0.05).area() > 0.5);
                good.push((key, fine));
                fine
            })
            .collect();
        spread(&points, count, 2.0 * half + 2.0, |a, b| (along(a) - along(b)).abs())
    }

    /// A tongue of a dovetail in the frame of its cut, or, with `g`, the
    /// groove for it. It goes through the whole height, or between two.
    fn tongue(&self, level: usize, size: f64, deep: f64, p: Vec2, g: f64, ends: Option<[f64; 2]>) -> Manifold {
        let (tip, neck) = (size / 2.0, size / 2.0 - 0.35 * deep);
        let c = if level == 0 { p.x } else { p.y };
        let shape = polygon(&[[c - neck, 0.0], [c + neck, 0.0], [c + tip, deep], [c - tip, deep]]);
        // Rooted a little in its own piece, so that the two become one.
        let shape = if g > 0.0 { shape.offset(g).intersection(&rect([-1e5, -0.001], [1e5, 1e5])) } else { shape.union(&rect([c - neck, -0.5], [c + neck, 0.01])) };
        let [a, b] = ends.unwrap_or([-1e4, 1e4]);
        // Drawn with the level direction and `w`, pulled along the height.
        let solid = Solid(pull(&shape, a, b));
        let turn = if level == 0 {
            // x to u, y to w, z to -v
            DMat4::from_cols(DVec4::X, DVec4::Z, -DVec4::Y, DVec4::W)
        } else {
            // x to v, y to w, z to u
            DMat4::from_cols(DVec4::Y, DVec4::Z, DVec4::X, DVec4::W)
        };
        solid.transformed(&turn).0
    }

    /// Where to cut one axis.
    fn choose(&self, seen: &Seen, lo: f64, hi: f64, axis: usize, size: f64) -> Result<Vec<f64>> {
        let long = hi - lo;
        let n = if self.pieces[axis] > 0 {
            self.pieces[axis]
        } else if long <= self.room[axis] + 1e-6 {
            1
        } else {
            let room = self.room[axis] - self.longer(axis, size);
            (long / room - 1e-9).ceil().min(1e4) as u32
        };
        if n > MOST {
            return Err(bad(format!("that would be more than {MOST} pieces: use a larger printer or a smaller part")));
        }
        let even = long / f64::from(n);
        let room = (self.room[axis] - self.longer(axis, size)).max(even * 1.1);
        let mut cuts: Vec<f64> = Vec::new();
        for i in 1..n {
            let before = cuts.last().copied().unwrap_or(lo);
            let left = f64::from(n - i);
            let (from, to) = ((hi - left * room).max(before + 0.4 * even), (before + room).min(hi - left * 0.4 * even));
            let wish = lo + even * f64::from(i);
            let (from, to) = (from.max(wish - 0.35 * even), to.min(wish + 0.35 * even));
            let mut tries: Vec<f64> = vec![wish.clamp(from.min(to), to.max(from))];
            if to - from > 1.0 {
                tries.extend((0..=10).map(|k| from + (to - from) * f64::from(k) / 10.0));
            }
            let window = [(rect([-1e4; 2], [1e4; 2]), rect([-1e4; 2], [1e4; 2]))];
            let scores = in_parallel(tries.len(), |k| {
                let faces = self.faces(seen, tries[k], axis, size, &window).pop().unwrap_or_default();
                let poor: f64 = faces.iter().map(Face::poor).sum();
                poor + 0.5 * faces.len() as f64 + (tries[k] - wish).abs() / even
            });
            let best = (0..tries.len()).min_by(|a, b| scores[*a].total_cmp(&scores[*b])).unwrap_or(0);
            cuts.push((tries[best] * 100.0).round() / 100.0);
        }
        Ok(cuts)
    }

    pub fn build(&self, solid: &Solid) -> Result<Made> {
        self.check()?;
        crate::guarded(|| self.work(solid))
    }

    fn work(&self, solid: &Solid) -> Result<Made> {
        let (lo, hi) = solid.bounds();
        let turned: Vec<Manifold> = (0..3).map(|a| solid.transformed(&frame(a).inverse()).0).collect();
        // The level direction in the frame of a cut across x is u, across y
        // it is v.
        let seen: Vec<Seen> = turned.iter().enumerate().map(|(a, of)| Seen { of, level: usize::from(a == 1), long: (hi - lo).max_element() }).collect();
        let sizes = if self.size > 0.0 { vec![self.size] } else { self.join.sizes((hi - lo).max_element()) };
        let mut best: Option<(f64, f64, [Vec<f64>; 3], Vec<Vec<Vec<Face>>>)> = None;
        for size in sizes {
            let mut cuts: [Vec<f64>; 3] = Default::default();
            for a in 0..3 {
                cuts[a] = self.choose(&seen[a], lo[a], hi[a], a, size)?;
            }
            let all: usize = cuts.iter().map(|c| c.len() + 1).product();
            if all > MOST as usize {
                return Err(bad(format!("that would be {all} pieces, more than {MOST}: use a larger printer or a smaller part")));
            }
            if all == 1 {
                return Err(bad("the part fits the printer as it is: say how many pieces you want in `pieces_x`, `pieces_y` or `pieces_z`"));
            }
            // Every cut, and its faces between the other cuts.
            let mut jobs = Vec::new();
            for a in 0..3 {
                jobs.extend(cuts[a].iter().map(|c| (a, *c)));
            }
            let found = in_parallel(jobs.len(), |i| {
                let (a, c) = jobs[i];
                self.faces(&seen[a], c, a, size, &self.windows(&cuts, a, size))
            });
            let poor: f64 = found.iter().flatten().flatten().map(Face::poor).sum();
            let done = poor == 0.0 || self.join == Join::None;
            if best.as_ref().is_none_or(|b| poor < b.0 - 1e-9) {
                best = Some((poor, size, cuts, found));
            }
            if done {
                break;
            }
        }
        let Some((_, _, cuts, found)) = best else { return Err(KernelError::Empty) };
        self.cut(solid, &seen, cuts, &found)
    }

    /// The rooms between the cuts across the other two axes, `u` first.
    fn windows(&self, cuts: &[Vec<f64>; 3], a: usize, size: f64) -> Vec<(CrossSection, CrossSection)> {
        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
        let ends = |b: usize| -> Vec<([f64; 2], [f64; 2])> {
            let mut all = vec![-1e4];
            all.extend(&cuts[b]);
            all.push(1e4);
            // Clear of the joints in the other cut, once for each pair.
            let other = self.join.across(b);
            let keep = if a < b || other == Join::Dovetail { self.deep(other, size).max(self.deep(self.join.across(a), size)).min(14.0).max(if other == Join::Dovetail { self.deep(other, size) } else { 0.0 }) + 0.5 } else { 0.5 };
            all.windows(2).map(|w| ([w[0], w[1]], [w[0] + keep, w[1] - keep])).collect()
        };
        let mut out = Vec::new();
        for y in ends(v) {
            for x in ends(u) {
                out.push((rect([x.0[0], y.0[0]], [x.0[1], y.0[1]]), rect([x.1[0], y.1[0]], [x.1[1], y.1[1]])));
            }
        }
        out
    }

    fn cut(&self, solid: &Solid, seen: &[Seen], cuts: [Vec<f64>; 3], found: &[Vec<Vec<Face>>]) -> Result<Made> {
        let n: [usize; 3] = std::array::from_fn(|a| cuts[a].len() + 1);
        let place = |c: [usize; 3]| c[0] + n[0] * (c[1] + n[1] * c[2]);
        // The rooms between the cuts, one axis after the other.
        let mut rooms: Vec<Option<Solid>> = vec![Some(solid.clone())];
        for a in [2, 1, 0] {
            let parts = in_parallel(rooms.len(), |i| {
                let mut out = Vec::new();
                let mut rest = rooms[i].clone();
                for c in &cuts[a] {
                    let (above, below) = rest.as_ref().map_or((None, None), |s| s.split(DVec3::AXES[a], *c));
                    out.push(below);
                    rest = above;
                }
                out.push(rest);
                out
            });
            rooms = parts.into_iter().flatten().collect();
        }

        let mut plus: Vec<Vec<Manifold>> = vec![Vec::new(); rooms.len()];
        let mut minus: Vec<Vec<Manifold>> = vec![Vec::new(); rooms.len()];
        let (mut loose, mut magnets, mut strain) = (Vec::new(), vec![0; rooms.len()], None);
        // Which cut, the two rooms it parts, and the faces there.
        let mut meets: Vec<(usize, f64, usize, usize, &Vec<Face>)> = Vec::new();
        let mut used: Vec<(Join, f64, usize)> = Vec::new();
        let mut count = |join: Join, size: f64| match used.iter_mut().find(|u| u.0 == join && u.1 == size) {
            Some(u) => u.2 += 1,
            None => used.push((join, size, 1)),
        };
        let mut job = 0;
        for a in 0..3 {
            let (u, v) = ((a + 1) % 3, (a + 2) % 3);
            for (i, c) in cuts[a].iter().enumerate() {
                for (w, faces) in found[job].iter().enumerate() {
                    let mut low = [0; 3];
                    (low[a], low[u], low[v]) = (i, w % n[u], w / n[u]);
                    let mut high = low;
                    high[a] += 1;
                    let (low, high) = (place(low), place(high));
                    meets.push((a, *c, low, high, faces));
                    let to_world = frame(a);
                    let put = |m: Manifold, p: Vec2| Solid(m).transformed(&(to_world * DMat4::from_translation(DVec3::new(p.x, p.y, *c)))).0;
                    for (p, join, size) in faces.iter().flat_map(|f| f.places.iter().map(|p| (p, f.join, f.size))) {
                        let deep = self.deep(join, size);
                        count(join, size);
                        match join {
                            Join::None => {}
                            Join::Pins => {
                                let hole = put(self.hole(size, deep, [true, true]), *p);
                                minus[low].push(hole.clone());
                                minus[high].push(hole);
                                loose.push(Loose { name: "Pin", solid: Solid(put(pin(size, deep - 0.5), *p)), lay: frame(0) * (to_world.inverse()) });
                            }
                            Join::Pegs => {
                                plus[low].push(put(peg(size, deep - 0.5), *p));
                                minus[high].push(put(self.hole(size, deep, [false, true]), *p));
                            }
                            Join::Clips => {
                                let (clip, hole, bend) = self.clip(size, deep);
                                let hole = put(Solid(hole).transformed(&stand()).0, *p);
                                minus[low].push(hole.clone());
                                minus[high].push(hole);
                                loose.push(Loose { name: "Clip", solid: Solid(put(Solid(clip).transformed(&stand()).0, *p)), lay: stand().inverse() * to_world.inverse() });
                                strain = Some(bend);
                            }
                            Join::Magnets => {
                                let hole = put(pull(&hole_disc(size + 2.0 * self.gap), -deep, deep), *p);
                                minus[low].push(hole.clone());
                                minus[high].push(hole);
                                magnets[low] += 1;
                                magnets[high] += 1;
                            }
                            Join::Dovetail => {
                                // Between the level cuts above and below.
                                let (z, whole) = (if a == 0 { w / n[u] } else { w % n[u] }, &cuts[2]);
                                let ends = [if z == 0 { -1e4 } else { whole[z - 1] }, whole.get(z).copied().unwrap_or(1e4)];
                                // Pulled along the height, which is -v or u.
                                let ends = if a == 0 { [-ends[1], -ends[0]] } else { ends };
                                let at_cut = |m: Manifold| m.translate(Vec3::new(0.0, 0.0, *c));
                                let tongue = at_cut(self.tongue(seen[a].level, size, deep, *p, 0.0, Some(ends))).intersection(seen[a].of);
                                plus[low].push(Solid(tongue).transformed(&to_world).0);
                                minus[high].push(Solid(at_cut(self.tongue(seen[a].level, size, deep, *p, self.gap.max(1e-3), None))).transformed(&to_world).0);
                            }
                        }
                    }
                }
                job += 1;
            }
        }

        let made = in_parallel(rooms.len(), |i| {
            let Some(room) = &rooms[i] else { return Vec::new() };
            let mut m = room.0.clone();
            if !plus[i].is_empty() {
                let mut all = vec![m];
                all.extend(plus[i].iter().cloned());
                m = Manifold::batch_boolean(&all, OpType::Add);
            }
            if !minus[i].is_empty() {
                m = m.difference(&Manifold::batch_boolean(&minus[i], OpType::Add));
            }
            // What is left of a sliver is no piece.
            Solid(m).pieces().into_iter().filter(|p| p.volume() > 1.0).collect::<Vec<_>>()
        });

        // Numbered from the bottom up, front to back, left to right.
        let mut bits: Vec<Bit> = Vec::new();
        let mut of_room: Vec<Vec<usize>> = Vec::new();
        for (pieces, magnets) in made.into_iter().zip(magnets) {
            of_room.push((bits.len()..bits.len() + pieces.len()).collect());
            for (i, solid) in pieces.into_iter().enumerate() {
                bits.push(Bit { number: bits.len() + 1, solid, marked: false, magnets: if i == 0 { magnets } else { 0 } });
            }
        }
        // Who touches whom, and with how many joints.
        let pairs = in_parallel(meets.len(), |i| {
            let (a, c, low, high, faces) = &meets[i];
            let side = |b: usize, z: f64| (b, Solid(bits[b].solid.transformed(&frame(*a).inverse()).0.clone()).0.slice(z));
            let below: Vec<_> = of_room[*low].iter().map(|b| side(*b, c - BESIDE)).collect();
            let above: Vec<_> = of_room[*high].iter().map(|b| side(*b, c + BESIDE)).collect();
            let mut out = Vec::new();
            for (b, lower) in &below {
                for (t, upper) in &above {
                    let both = lower.intersection(upper);
                    let area = both.area();
                    if area > 0.5 {
                        let joints = faces.iter().filter(|f| f.region.intersection(&both).area() > 0.5).map(|f| f.places.len()).sum();
                        out.push(Seam { between: [bits[*b].number, bits[*t].number], axis: *a, at: *c, area, joints });
                    }
                }
            }
            (out, below, above)
        });
        let seams: Vec<Seam> = pairs.iter().flat_map(|p| p.0.clone()).collect();
        if self.numbers {
            let marks = in_parallel(bits.len(), |b| {
                // The largest number that finds room on one of its faces.
                for high in [8.0, 6.0, 5.0, 4.0, 3.0] {
                    for turned in [false, true] {
                        let mut text = number(b + 1, high);
                        if turned {
                            text = text.rotate(90.0);
                        }
                        let size = text.bounds();
                        let half = [size.max.x + 0.4, size.max.y + 0.4];
                        for (i, (_, below, above)) in pairs.iter().enumerate() {
                            let (a, c) = (meets[i].0, meets[i].1);
                            for (list, up) in [(below, true), (above, false)] {
                                let Some((_, face)) = list.iter().find(|f| f.0 == b) else { continue };
                                let points = points_in(&narrowed(face, half));
                                let Some(p) = spread(&points, 1, 0.0, away).first().copied() else { continue };
                                // Read from outside: seen from below it is turned over.
                                let shape = if up { text.clone() } else { text.mirror(at(1.0, 0.0)) };
                                let (from, to) = if up { (-ENGRAVED, 1.0) } else { (-1.0, ENGRAVED) };
                                let m = pull(&shape, from, to).translate(Vec3::new(p.x, p.y, c));
                                return Some(Solid(m).transformed(&frame(a)));
                            }
                        }
                    }
                }
                None
            });
            for (bit, mark) in bits.iter_mut().zip(marks) {
                if let Some(cut) = mark.and_then(|m| Solid::checked(bit.solid.0.difference(&m.0)).ok()).filter(|s| s.pieces().len() == 1) {
                    (bit.solid, bit.marked) = (cut, true);
                }
            }
        }
        Ok(Made { bits, loose, seams, cuts, used, instead: meets.iter().flat_map(|m| m.4).any(|f| f.instead && !f.places.is_empty()), strain })
    }

    /// A round hole across the cut, wider at its mouth so that no burr
    /// keeps the pieces apart. `sides`: into the lower piece, the upper.
    fn hole(&self, d: f64, deep: f64, sides: [bool; 2]) -> Manifold {
        let wide = d + 2.0 * self.gap;
        let (a, b) = (if sides[0] { -deep } else { -0.01 }, if sides[1] { deep } else { 0.01 });
        let mut m = pull(&hole_disc(wide), a, b);
        for (on, s) in sides.into_iter().zip([-1.0, 1.0]) {
            if on {
                let cone = Manifold::extrude(&hole_disc(wide + 1.0).to_polygons(), 0.5, 0, 0.0, at(wide / (wide + 1.0), wide / (wide + 1.0)));
                m = m.union(&if s > 0.0 { cone } else { cone.mirror(Vec3::new(0.0, 0.0, 1.0)) });
            }
        }
        m
    }

    /// A clip lying flat, `x` across the cut; the hole for it; and how far
    /// its arms are stretched, percent.
    fn clip(&self, size: f64, deep: f64) -> (Manifold, Manifold, f64) {
        let (long, h) = (deep - 0.5, size / 2.0);
        let catch = CATCH + self.gap;
        let x = long - 1.5 - 2.0 * catch;
        let mut whole = polygon(&[[-long, -h + 1.0], [-long, h - 1.0], [1.0 - long, h], [long - 1.0, h], [long, h - 1.0], [long, 1.0 - h], [long - 1.0, -h], [1.0 - long, -h]]);
        for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            whole = whole.union(&polygon(&[[sx * (x - 1.0), sy * (h - 0.5)], [sx * (x - 1.0), sy * h], [sx * (x - 1.0 + catch), sy * (h + catch)], [sx * (x + catch), sy * (h + catch)], [sx * (x + 2.0 * catch), sy * h], [sx * (x + 2.0 * catch), sy * (h - 0.5)]]));
        }
        let slit = |s: f64| polygon(&[[s * 3.0, ARM - h + 0.8], [s * 3.0, h - ARM - 0.8], [s * 3.8, h - ARM], [s * (long + 1.0), h - ARM], [s * (long + 1.0), ARM - h], [s * 3.8, ARM - h]]);
        let t = thick(size) / 2.0;
        let clip = pull(&whole.difference(&slit(1.0)).difference(&slit(-1.0)), -t, t);
        let grown = whole.offset(self.gap.max(0.01)).union(&rect([-deep, -h - self.gap], [deep, h + self.gap]));
        let hole = pull(&grown, -t - self.gap, t + self.gap);
        let arm = x - 3.0;
        (clip, hole, 1.5 * ARM * catch / (arm * arm) * 100.0)
    }
}

/// Of a clip, over its flat side.
fn thick(size: f64) -> f64 {
    (0.45 * size).clamp(3.0, 5.0)
}

/// A pin across the cut with bevelled ends, flat on two sides so that it
/// prints lying down.
fn pin(d: f64, half: f64) -> Manifold {
    let flat = disc(d).intersection(&rect([-d, -0.42 * d], [d, 0.42 * d]));
    rounded_off(&flat, d, half).union(&rounded_off(&flat, d, half).mirror(Vec3::new(0.0, 0.0, 1.0)))
}

/// From the cut up, with a bevel at the end.
fn rounded_off(section: &CrossSection, d: f64, to: f64) -> Manifold {
    let c = (0.12 * d).clamp(0.4, 1.0);
    let s = 1.0 - 2.0 * c / d;
    pull(section, 0.0, to - c).union(&Manifold::extrude(&section.to_polygons(), c, 0, 0.0, at(s, s)).translate(Vec3::new(0.0, 0.0, to - c)))
}

/// A peg that stands on the lower piece.
fn peg(d: f64, high: f64) -> Manifold {
    pull(&disc(d), -0.5, 0.01).union(&rounded_off(&disc(d), d, high))
}

/// A number in straight lines with a bar under it, so that 6 and 9 are
/// told apart. Its middle is at the origin.
fn number(n: usize, high: f64) -> CrossSection {
    // Top, upper left, upper right, middle, lower left, lower right, bottom.
    const DIGITS: [u8; 10] = [0b1110111, 0b0010010, 0b1011101, 0b1011011, 0b0111010, 0b1101011, 0b1101111, 0b1010010, 0b1111111, 0b1111011];
    let thin = LINE.min(0.2 * high);
    let text = n.to_string();
    let (w, h, next) = (high * 0.5, high / 2.0, high * 0.5 + 2.0 * thin);
    let count = text.len() as f64;
    let line = |a: [f64; 2], b: [f64; 2]| {
        let l = thin / 2.0;
        polygon(&[[a[0].min(b[0]) - l, a[1].min(b[1]) - l], [a[0].max(b[0]) + l, a[1].min(b[1]) - l], [a[0].max(b[0]) + l, a[1].max(b[1]) + l], [a[0].min(b[0]) - l, a[1].max(b[1]) + l]])
    };
    let mut out = CrossSection::default();
    for (i, digit) in text.bytes().enumerate() {
        let x = (i as f64 - (count - 1.0) / 2.0) * next - w / 2.0;
        let on = DIGITS[usize::from(digit - b'0')];
        let ends = [([x, h], [x + w, h]), ([x, 0.0], [x, h]), ([x + w, 0.0], [x + w, h]), ([x, 0.0], [x + w, 0.0]), ([x, -h], [x, 0.0]), ([x + w, -h], [x + w, 0.0]), ([x, -h], [x + w, -h])];
        for (k, (a, b)) in ends.into_iter().enumerate() {
            if on & (0b1000000 >> k) != 0 {
                out = out.union(&line(a, b));
            }
        }
    }
    let half = (count * next - 2.0 * thin) / 2.0;
    out = out.union(&line([-half, -h - 2.0 * thin], [half, -h - 2.0 * thin]));
    let b = out.bounds();
    out.translate(at(-(b.min.x + b.max.x) / 2.0, -(b.min.y + b.max.y) / 2.0))
}

/// A small block with one cut through its middle, for trying a joint, and
/// how to split it.
pub fn test_block(how: &Split) -> Result<(Solid, Split)> {
    how.check()?;
    if how.join == Join::None {
        return Err(bad("choose a joint to try"));
    }
    let size = if how.size > 0.0 { how.size } else { match how.join { Join::Clips => 10.0, Join::Dovetail => 16.0, _ => 6.0 } };
    let axis = if how.join == Join::Pegs { 2 } else { 0 };
    let across = (2.0 * how.wide(how.join, size)).max(if how.join == Join::Dovetail { size + 2.0 * (how.gap + AROUND) } else { 0.0 }) + 4.0;
    let along = 2.0 * (how.deep(how.join, size) + AROUND + 2.0);
    let mut sides = DVec3::splat(across.max(16.0));
    if how.join == Join::Dovetail {
        sides.z = 8.0;
    }
    sides[axis] = along.max(24.0);
    let block = pull(&crate::components::boxy(sides.x, sides.y), 0.0, sides.z);
    let mut pieces = [1; 3];
    pieces[axis] = 2;
    Ok((Solid::checked(block)?, Split { room: [500.0; 3], pieces, size, count: 1, numbers: false, ..how.clone() }))
}
