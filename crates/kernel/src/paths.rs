//! Paths: a line of corners and curves, drawn with the pen, that is given a
//! shape. The shape may change on the way: each slice has a size, a turn, a
//! place and, if wanted, a shape of its own. All of it stays as it was
//! drawn, so that any of it can be changed at any time.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::profile::Pt;
use crate::scene::Part;
use crate::shape::{Fill, Shape};
use crate::text::FontProvider;
use crate::{KernelError, Result};

#[path = "path_body.rs"]
mod body;
pub use body::Frame;

/// Across a path that has no shape yet, mm: only so that it can be seen and
/// picked.
pub const LINE: f64 = 0.6;
/// The most corners a shape along a path has.
pub const MOST_CORNERS: u32 = 64;
/// The most points and slices of one path.
pub const MOST_POINTS: usize = 500;
const MOST_SLICES: usize = 100;

fn bad<T>(why: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(why.into()))
}

fn none(v: &[f64; 3]) -> bool {
    *v == [0.0; 3]
}

/// A point of a path. Its handles are seen from the point; a handle of
/// nothing makes the line leave straight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Knot {
    pub at: [f64; 3],
    /// Towards the point before.
    #[serde(default, skip_serializing_if = "none")]
    pub back: [f64; 3],
    /// Towards the next point.
    #[serde(default, skip_serializing_if = "none")]
    pub ahead: [f64; 3],
    /// The handles do not turn together.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub free: bool,
}

impl Knot {
    pub fn corner(at: DVec3) -> Knot {
        Knot { at: at.to_array(), ..Knot::default() }
    }

    /// A curve through the point, with both handles alike.
    pub fn smooth(at: DVec3, ahead: DVec3) -> Knot {
        Knot { at: at.to_array(), back: (-ahead).to_array(), ahead: ahead.to_array(), free: false }
    }

    pub fn place(&self) -> DVec3 {
        DVec3::from_array(self.at)
    }

    pub fn is_corner(&self) -> bool {
        none(&self.back) && none(&self.ahead)
    }

    /// Where a handle ends.
    pub fn tip(&self, ahead: bool) -> DVec3 {
        self.place() + DVec3::from_array(if ahead { self.ahead } else { self.back })
    }

    /// Pull one handle to a place. The other one turns with it and keeps its
    /// length, unless they were parted, or `alone` parts them now.
    pub fn pull(&mut self, ahead: bool, to: DVec3, alone: bool) {
        let hand = to - self.place();
        let other = DVec3::from_array(if ahead { self.back } else { self.ahead });
        self.free |= alone;
        let other = if self.free || other == DVec3::ZERO { other } else { -hand.normalize_or_zero() * other.length() };
        (self.ahead, self.back) = if ahead { (hand.to_array(), other.to_array()) } else { (other.to_array(), hand.to_array()) };
    }
}

/// What goes along a path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Section {
    /// Nothing yet: the path itself. It is not printed.
    Line,
    Round,
    Rectangle,
    /// As many corners as wanted, all alike. Its size is that of the circle
    /// through them.
    Polygon { corners: u32 },
    /// `inner` is how far in the inner corners are, 1 being as far out as
    /// the points.
    Star { points: u32, inner: f64 },
    /// A wall standing on the path.
    Wall,
    /// What the path runs around, pulled up. Only for a closed one.
    Filled,
    /// An outline that was drawn, one unit to each side of its middle.
    Own { points: Vec<Pt> },
}

impl Section {
    pub fn key(&self) -> &'static str {
        match self {
            Section::Line => "line",
            Section::Round => "round",
            Section::Rectangle => "rectangle",
            Section::Polygon { .. } => "polygon",
            Section::Star { .. } => "star",
            Section::Wall => "wall",
            Section::Filled => "filled",
            Section::Own { .. } => "outline",
        }
    }

    /// Whether a slice can have it.
    pub fn for_slices(&self) -> bool {
        !matches!(self, Section::Line | Section::Wall | Section::Filled)
    }

    fn check(&self) -> Result<()> {
        match self {
            Section::Polygon { corners } if !(3..=MOST_CORNERS).contains(corners) => bad(format!("a shape has 3 to {MOST_CORNERS} corners")),
            Section::Star { points, .. } if !(3..=MOST_CORNERS / 2).contains(points) => bad(format!("a star has 3 to {} points", MOST_CORNERS / 2)),
            Section::Star { inner, .. } if !(0.1..=0.95).contains(inner) => bad("the inner corners of a star are at 10 to 95 percent"),
            Section::Own { points } if points.len() < 3 || points.len() > 2000 || points.iter().flatten().any(|c| !c.is_finite()) => bad("an outline needs at least 3 points"),
            _ => Ok(()),
        }
    }
}

fn nil(v: &f64) -> bool {
    *v == 0.0
}

/// How the shape is at one place on the way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slice {
    /// Share of the whole length, 0 to 1.
    pub at: f64,
    pub width: f64,
    pub height: f64,
    /// Degrees more than the whole shape is turned.
    #[serde(default, skip_serializing_if = "nil")]
    pub turn: f64,
    /// To the left and up, looking along the path, mm.
    #[serde(default)]
    pub shift: Pt,
    /// None: that of the whole path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<Section>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathShape {
    pub knots: Vec<Knot>,
    pub closed: bool,
    pub section: Section,
    /// Across, mm; how thick a wall is.
    pub width: f64,
    /// Up, mm; how tall a wall is or what is filled.
    pub height: f64,
    #[serde(default, skip_serializing_if = "nil")]
    pub turn: f64,
    /// Radius of the corners of the shape, mm.
    #[serde(default, skip_serializing_if = "nil")]
    pub round: f64,
    /// It swells and narrows softly between the slices, not straight.
    #[serde(default)]
    pub smooth: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slices: Vec<Slice>,
    /// Pieces of a full turn of a curve.
    #[serde(default = "usual_segments")]
    pub segments: u32,
}

fn usual_segments() -> u32 {
    48
}

/// A point of the line as it is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub at: DVec3,
    /// Millimetres from the beginning.
    pub far: f64,
    /// Between which point and the next one, and how far in between.
    pub span: usize,
    pub t: f64,
}

/// The outline of a drawn part as a shape for paths: the largest one it has,
/// without the holes in it. With its width and height.
pub fn outline_of(shape: &Shape) -> Result<(Section, [f64; 2])> {
    let area = |l: &[Pt]| l.iter().zip(l.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>();
    let Shape::Extrude { profile, segments, .. } = shape else { return bad("only the outline of a part that was drawn and pulled up can go along a path") };
    let points = profile.outline(*segments).into_iter().max_by(|a, b| area(a).total_cmp(&area(b))).ok_or(KernelError::Empty)?;
    let side = |axis: usize| points.iter().map(|p| p[axis]).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let (x, y) = (side(0), side(1));
    let one = |v: f64, (lo, hi): (f64, f64)| (v - (lo + hi) / 2.0) / ((hi - lo) / 2.0).max(1e-9);
    // Seen from behind it is as it was drawn.
    let section = Section::Own { points: points.iter().map(|p| [-one(p[0], x), one(p[1], y)]).collect() };
    section.check()?;
    Ok((section, [x.1 - x.0, y.1 - y.0]))
}

/// A part with another path in it. What stood on the plate stands on it
/// again, however thick the shape has become.
pub fn changed(part: &Part, path: PathShape, fill: Fill, fonts: &dyn FontProvider) -> Result<Part> {
    path.check()?;
    // A line stands where it runs, not half its thickness lower.
    let stands = |p: &Part| -> Result<f64> {
        let low = p.solid(fonts)?.transformed(&p.transform.matrix()).bounds().0.z;
        Ok(if p.shape.is_line() { low + LINE / 2.0 } else { low })
    };
    let mut next = Part { shape: Shape::Path(path), fill, ..part.clone() };
    let low = stands(&next)?;
    if part.parent.is_none() && low.abs() > 1e-9 && stands(part).is_ok_and(|was| was.abs() < 1e-6) {
        next.transform.pos[2] -= low;
    }
    Ok(next)
}

fn mix(a: DVec3, b: DVec3, t: f64) -> DVec3 {
    a + (b - a) * t
}

impl PathShape {
    pub fn new(knots: Vec<Knot>, closed: bool) -> PathShape {
        PathShape { knots, closed, section: Section::Line, width: 10.0, height: 10.0, turn: 0.0, round: 0.0, smooth: true, slices: Vec::new(), segments: usual_segments() }
    }

    pub fn is_line(&self) -> bool {
        self.section == Section::Line
    }

    /// Pieces from one point to the next.
    pub fn spans(&self) -> usize {
        if self.closed { self.knots.len() } else { self.knots.len().saturating_sub(1) }
    }

    /// The four points of the curve of a span, or none when it is straight.
    fn curve(&self, span: usize) -> ([DVec3; 4], bool) {
        let (a, b) = (&self.knots[span], &self.knots[(span + 1) % self.knots.len()]);
        ([a.place(), a.tip(true), b.tip(false), b.place()], none(&a.ahead) && none(&b.back))
    }

    fn on(c: &[DVec3; 4], t: f64) -> DVec3 {
        let (p, q, r) = (mix(c[0], c[1], t), mix(c[1], c[2], t), mix(c[2], c[3], t));
        mix(mix(p, q, t), mix(q, r, t), t)
    }

    /// The line in short straight pieces. The first point of a closed one
    /// comes again at the end.
    pub fn line(&self) -> Vec<Spot> {
        let mut out: Vec<Spot> = Vec::new();
        let add = |out: &mut Vec<Spot>, at: DVec3, span: usize, t: f64| {
            let far = out.last().map_or(0.0, |l| l.far + l.at.distance(at));
            if out.last().is_none_or(|l| l.at.distance(at) > 1e-6) {
                out.push(Spot { at, far, span, t });
            }
        };
        for span in 0..self.spans() {
            let (c, straight) = self.curve(span);
            add(&mut out, c[0], span, 0.0);
            if !straight {
                // As many pieces as it turns.
                let tries: Vec<DVec3> = (0..=24).map(|k| Self::on(&c, f64::from(k) / 24.0)).collect();
                let ways: Vec<DVec3> = tries.windows(2).map(|w| w[1] - w[0]).filter(|w| w.length() > 1e-9).collect();
                let turned: f64 = ways.windows(2).map(|w| w[0].angle_between(w[1])).sum();
                let pieces = (turned / std::f64::consts::TAU * f64::from(self.segments.clamp(8, 360)) * 1.3).ceil().clamp(2.0, 240.0) as usize;
                for k in 1..pieces {
                    let t = k as f64 / pieces as f64;
                    add(&mut out, Self::on(&c, t), span, t);
                }
            }
            add(&mut out, c[3], span, 1.0);
        }
        out
    }

    pub fn length(&self) -> f64 {
        self.line().last().map_or(0.0, |s| s.far)
    }

    /// Whether all of it lies level in its own axes.
    pub fn is_flat(&self) -> bool {
        let z = self.knots.first().map_or(0.0, |k| k.at[2]);
        self.knots.iter().all(|k| (k.at[2] - z).abs() < 1e-6 && k.back[2].abs() < 1e-6 && k.ahead[2].abs() < 1e-6)
    }

    /// The middle of the box around its points.
    pub fn middle(&self) -> DVec3 {
        let (lo, hi) = self.line().iter().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), s| (lo.min(s.at), hi.max(s.at)));
        if lo.x > hi.x { self.knots.first().map_or(DVec3::ZERO, Knot::place) } else { (lo + hi) / 2.0 }
    }

    /// The same path somewhere else in its own axes.
    pub fn moved(mut self, by: DVec3) -> PathShape {
        self.knots.iter_mut().for_each(|k| k.at = (k.place() + by).to_array());
        self
    }

    /// So many times as large along each axis; the shape on it grows with a
    /// change that is the same for all of them.
    pub fn scaled(&self, by: [f64; 3]) -> PathShape {
        let by = DVec3::from_array(by);
        let mut to = self.clone();
        for k in &mut to.knots {
            (k.at, k.back, k.ahead) = ((k.place() * by).to_array(), (DVec3::from_array(k.back) * by).to_array(), (DVec3::from_array(k.ahead) * by).to_array());
        }
        if matches!(self.section, Section::Wall | Section::Filled) {
            to.height *= by.z;
            to.slices.iter_mut().for_each(|s| s.height *= by.z);
        } else if (by.x - by.y).abs() < 1e-9 && (by.x - by.z).abs() < 1e-9 {
            (to.width, to.height, to.round) = (to.width * by.x, to.height * by.x, to.round * by.x);
            for s in &mut to.slices {
                (s.width, s.height, s.shift) = (s.width * by.x, s.height * by.x, s.shift.map(|v| v * by.x));
            }
        }
        to
    }

    pub fn check(&self) -> Result<()> {
        let numbers = self.knots.iter().flat_map(|k| k.at.iter().chain(&k.back).chain(&k.ahead));
        if numbers.copied().any(|v| !v.is_finite() || v.abs() > 1e5) {
            return bad("a point of the path is not a place");
        }
        if self.knots.len() > MOST_POINTS || self.slices.len() > MOST_SLICES {
            return bad(format!("a path has at most {MOST_POINTS} points and {MOST_SLICES} slices"));
        }
        if self.knots.len() < if self.closed { 3 } else { 2 } && !(self.closed && self.knots.len() == 2 && self.knots.iter().any(|k| !k.is_corner())) {
            return bad(if self.closed { "a closed path needs at least three points" } else { "a path needs at least two points" });
        }
        self.section.check()?;
        for (name, v) in [("width", self.width), ("height", self.height)] {
            crate::positive(name, v)?;
        }
        if !(self.turn.is_finite() && self.round.is_finite() && self.round >= 0.0) {
            return bad("the corners cannot be rounded by less than nothing");
        }
        if self.section == Section::Filled && !self.closed {
            return bad("close the loop first: only a closed path can be filled");
        }
        if self.section == Section::Filled && !self.is_flat() {
            return bad("only a path that lies flat can be filled");
        }
        for s in &self.slices {
            if !(0.0..=1.0).contains(&s.at) {
                return bad("a slice is somewhere between the beginning and the end: 0 to 1");
            }
            crate::positive("width", s.width)?;
            crate::positive("height", s.height)?;
            if !s.turn.is_finite() || s.turn.abs() > 3600.0 || s.shift.iter().any(|v| !v.is_finite() || v.abs() > 1e4) {
                return bad("a slice is turned by at most 3600 degrees");
            }
            if let Some(own) = &s.section {
                own.check()?;
                if !own.for_slices() {
                    return bad("a slice is round, a rectangle, a polygon, a star or an outline");
                }
            }
        }
        Ok(())
    }

    // ---- points ----------------------------------------------------------

    /// One more point on the line, which stays as it is. Returns its place
    /// in the list.
    pub fn insert(&mut self, span: usize, t: f64) -> Option<usize> {
        if span >= self.spans() || !(1e-4..=1.0 - 1e-4).contains(&t) {
            return None;
        }
        let n = self.knots.len();
        let (c, straight) = self.curve(span);
        let new = if straight {
            Knot::corner(mix(c[0], c[3], t))
        } else {
            let (p, q, r) = (mix(c[0], c[1], t), mix(c[1], c[2], t), mix(c[2], c[3], t));
            let (a, b) = (mix(p, q, t), mix(q, r, t));
            let at = mix(a, b, t);
            self.knots[span].ahead = (p - c[0]).to_array();
            self.knots[(span + 1) % n].back = (r - c[3]).to_array();
            Knot { at: at.to_array(), back: (a - at).to_array(), ahead: (b - at).to_array(), free: false }
        };
        self.knots.insert(span + 1, new);
        Some(span + 1)
    }

    /// Whether so many points can go.
    pub fn can_lose(&self, count: usize) -> bool {
        self.knots.len() >= count + if self.closed { 3 } else { 2 }
    }

    /// A corner becomes a curve through its neighbours, a curve a corner.
    pub fn bend_or_sharpen(&mut self, i: usize) {
        if !self.knots[i].is_corner() {
            self.knots[i] = Knot::corner(self.knots[i].place());
            return;
        }
        let n = self.knots.len();
        let at = self.knots[i].place();
        let beside = |ok: bool, k: usize| ok.then(|| self.knots[k % n].place());
        let (before, after) = (beside(self.closed || i > 0, i + n - 1), beside(self.closed || i + 1 < n, i + 1));
        let way = (after.unwrap_or(at) - before.unwrap_or(at)).normalize_or_zero();
        let long = |to: Option<DVec3>| to.map_or(0.0, |p| p.distance(at) / 3.0);
        self.knots[i] = Knot { at: at.to_array(), back: (-way * long(before)).to_array(), ahead: (way * long(after)).to_array(), free: false };
    }

    /// The other way round.
    pub fn reverse(&mut self) {
        self.knots.reverse();
        self.knots.iter_mut().for_each(|k| std::mem::swap(&mut k.back, &mut k.ahead));
        // A closed one still begins at the same point.
        if self.closed {
            self.knots.rotate_right(1);
        }
        for s in &mut self.slices {
            (s.at, s.turn, s.shift[0]) = (1.0 - s.at, -s.turn, -s.shift[0]);
        }
        self.slices.reverse();
        self.turn = -self.turn;
    }

    // ---- shape -----------------------------------------------------------

    /// Another shape, with sizes that suit it when it is another kind: a
    /// wall is thin and tall, a bar as wide as high.
    pub fn give(&mut self, section: Section) {
        let upright = |s: &Section| matches!(s, Section::Wall | Section::Filled);
        if upright(&section) && !upright(&self.section) {
            (self.width, self.height) = (2.0, 20.0);
        } else if !upright(&section) && upright(&self.section) {
            (self.width, self.height) = (10.0, 10.0);
        }
        // Slices were made for bars as for walls of other sizes.
        if upright(&section) != upright(&self.section) {
            self.slices.clear();
        }
        self.section = section;
    }

    /// Whether slices mean anything with the shape it has.
    pub fn takes_slices(&self) -> Result<()> {
        match self.section {
            Section::Line => bad("give the path a shape first: a line has nothing to slice"),
            Section::Filled => bad("what is filled is the same all the way up: slices are for shapes that go along the path"),
            _ => Ok(()),
        }
    }

    // ---- slices ----------------------------------------------------------

    /// How the shape is at a place on the way, as a slice.
    pub fn slice_at(&self, at: f64) -> Slice {
        let at = at.clamp(0.0, 1.0);
        let near = self.stops().into_iter().min_by(|a, b| (a.at - at).abs().total_cmp(&(b.at - at).abs()));
        let v = self.sizes_at(at);
        Slice { at, width: v[0], height: v[1], turn: v[2], shift: [v[3], v[4]], section: near.and_then(|s| s.section) }
    }

    /// Put a slice in its place on the way. Returns where it is in the list.
    pub fn add_slice(&mut self, slice: Slice) -> usize {
        let i = self.slices.iter().position(|s| s.at > slice.at).unwrap_or(self.slices.len());
        self.slices.insert(i, slice);
        i
    }

    /// Move a slice along the path; it does not pass its neighbours.
    pub fn slide(&mut self, i: usize, to: f64) {
        const APART: f64 = 1e-3;
        let lo = if i > 0 { self.slices[i - 1].at + APART } else { 0.0 };
        let hi = self.slices.get(i + 1).map_or(1.0, |s| s.at - APART);
        self.slices[i].at = to.clamp(lo, hi.max(lo));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bow() -> PathShape {
        PathShape::new(vec![Knot::corner(DVec3::ZERO), Knot::smooth(DVec3::new(40.0, 20.0, 0.0), DVec3::new(15.0, 0.0, 0.0)), Knot::corner(DVec3::new(80.0, 0.0, 0.0))], false)
    }

    #[test]
    fn a_point_more_leaves_the_line_as_it_is() {
        let before = bow();
        for (span, t) in [(0, 0.3), (1, 0.7)] {
            let mut after = before.clone();
            assert_eq!(after.insert(span, t), Some(span + 1));
            assert_eq!(after.knots.len(), 4);
            assert!((after.length() - before.length()).abs() < 0.02, "{} {}", after.length(), before.length());
        }
        let mut straight = PathShape::new(vec![Knot::corner(DVec3::ZERO), Knot::corner(DVec3::X * 10.0)], false);
        straight.insert(0, 0.25);
        assert!(straight.knots[1].is_corner() && straight.knots[1].at == [2.5, 0.0, 0.0]);
        assert_eq!(straight.insert(5, 0.5), None);
    }

    #[test]
    fn handles_turn_together_until_they_are_parted() {
        let mut k = Knot::smooth(DVec3::ZERO, DVec3::X * 10.0);
        k.pull(true, DVec3::Y * 4.0, false);
        assert_eq!((k.ahead, k.back), ([0.0, 4.0, 0.0], [0.0, -10.0, 0.0]));
        k.pull(false, DVec3::X * -3.0, true);
        assert_eq!((k.ahead, k.back, k.free), ([0.0, 4.0, 0.0], [-3.0, 0.0, 0.0], true));
        k.pull(true, DVec3::Z, false);
        assert_eq!(k.back, [-3.0, 0.0, 0.0]);
    }

    #[test]
    fn a_corner_bends_and_a_bend_sharpens() {
        let mut p = bow();
        p.bend_or_sharpen(1);
        assert!(p.knots[1].is_corner());
        p.bend_or_sharpen(1);
        assert!(!p.knots[1].is_corner() && p.knots[1].ahead[1].abs() < 1e-9 && p.knots[1].ahead[0] > 10.0);
        p.bend_or_sharpen(0);
        assert!(none(&p.knots[0].back) && !none(&p.knots[0].ahead));
        let long = p.length();
        p.reverse();
        assert!((p.length() - long).abs() < 1e-9 && p.knots[0].at == [80.0, 0.0, 0.0]);
    }

    #[test]
    fn slices_keep_their_order() {
        let mut p = bow();
        for at in [0.8, 0.2, 0.5] {
            let s = p.slice_at(at);
            p.add_slice(s);
        }
        assert_eq!(p.slices.iter().map(|s| s.at).collect::<Vec<_>>(), [0.2, 0.5, 0.8]);
        p.slide(1, 0.95);
        assert!(p.slices[1].at < 0.8);
        p.slide(2, 2.0);
        assert_eq!(p.slices[2].at, 1.0);
    }
}
