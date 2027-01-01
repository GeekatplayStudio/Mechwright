//! Drawn outlines with rules: this line is level, those two are equal, that
//! corner has 60 degrees. Whatever is changed, the rest gives way as little
//! as it can so that all rules still hold.

use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;

use crate::profile::{Profile, Pt};
use crate::scene::Id;
use crate::shape::Shape;
use crate::{KernelError, Result};

#[path = "sketch_ties.rs"]
mod ties;
pub use ties::{Other, Whole, seen_through};

/// A rule holds when it is off by less than this, mm.
const HOLDS: f64 = 1e-7;
/// Lines shorter than this have no direction to speak of, mm.
const SHORT: f64 = 1e-3;
/// More corners than this are not worked out while one waits.
pub const MOST: usize = 200;

/// What has to be so. Lines and corners count from 0; line `i` goes from
/// corner `i` to the next one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "rule")]
pub enum Rule {
    /// Along X.
    Level { line: usize },
    /// Along Y.
    Upright { line: usize },
    Parallel { line: usize, to: usize },
    Square { line: usize, to: usize },
    Equal { line: usize, to: usize },
    Length { line: usize, mm: f64 },
    /// Between two lines. For neighbours it is the corner they make.
    Angle { line: usize, to: usize, degrees: f64 },
    /// A corner that stays where it is.
    Place { corner: usize, at: Pt },
    /// From one corner to another.
    Distance { corner: usize, to: usize, mm: f64 },
    /// From a corner to a line, square to it.
    Offset { corner: usize, line: usize, mm: f64 },
    /// Of a line that is bent.
    Radius { line: usize, mm: f64 },
    /// Two neighbours run into each other without a corner.
    Smooth { line: usize, to: usize },
    /// Two corners are each other's mirror image. With `to` the same corner,
    /// it is on the middle line itself.
    Mirror { corner: usize, to: usize, across: Axis },
    /// A corner that stays over a corner of the outline of another part, or
    /// so far outside it that its lines run `mm` beside those.
    Over { corner: usize, part: Id, of: usize, #[serde(default)] mm: f64 },
    /// A line that runs `mm` outside a line of another part.
    Along { line: usize, part: Id, of: usize, #[serde(default)] mm: f64 },
}

/// Which way the line runs that corners are mirrored at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    /// Level: above and below are alike.
    X,
    /// Upright: left and right are alike.
    Y,
}

/// A line is bent by no more than this, degrees: at a full circle both its
/// ends would be in one place.
pub const MOST_BENT: f64 = 340.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sketch {
    /// The corners of the outline, then those of the cutouts, then the
    /// middles of the round holes. Rules speak of all of them as corners.
    pub points: Vec<Pt>,
    /// The last corner is joined to the first.
    pub closed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    /// Corners that are rounded: which, and the radius in mm.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<(usize, f64)>,
    /// Lines that are arcs: which, and by how many degrees they turn from
    /// one end to the other. More than 0 turns to the left.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bends: Vec<(usize, f64)>,
    /// Where the middle lines are that corners are mirrored at: X of the
    /// upright one, Y of the level one.
    #[serde(default, skip_serializing_if = "at_zero")]
    pub middle: Pt,
    /// The first corner of each cutout: an outline of its own that is left
    /// out of the filled one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cutouts: Vec<usize>,
    /// How wide the round holes are, mm.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<f64>,
    /// Which of its numbers follow variables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub follows: Vec<Follow>,
    /// The outlines of other parts that this one goes along with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Other>,
}

/// A number of an outline, as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
    /// Of a rule that has one.
    Rule(Rule),
    /// How wide the round hole is whose middle this corner is.
    Hole { corner: usize, wide: f64 },
    Round { corner: usize, radius: f64 },
}

/// A number that follows variables. It does so as long as it is what came
/// out last: another one was set by hand.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Follow {
    pub of: Measure,
    /// The sum with names in it.
    pub text: String,
}

impl Measure {
    pub fn number(&self) -> f64 {
        match self {
            Measure::Rule(r) => r.number().unwrap_or_default(),
            Measure::Hole { wide, .. } => *wide,
            Measure::Round { radius, .. } => *radius,
        }
    }

    fn with(self, v: f64) -> Measure {
        match self {
            Measure::Rule(r) => Measure::Rule(r.with(v)),
            Measure::Hole { corner, .. } => Measure::Hole { corner, wide: v },
            Measure::Round { corner, .. } => Measure::Round { corner, radius: v },
        }
    }

    /// Whether both are the same number with maybe another value.
    fn is_same(&self, other: &Measure) -> bool {
        match (self, other) {
            (Measure::Rule(a), Measure::Rule(b)) => a.replaces(b),
            (Measure::Hole { corner: a, .. }, Measure::Hole { corner: b, .. }) | (Measure::Round { corner: a, .. }, Measure::Round { corner: b, .. }) => a == b,
            _ => false,
        }
    }

    fn about(&self) -> (Vec<usize>, Vec<usize>) {
        match self {
            Measure::Rule(r) => r.about(),
            Measure::Hole { corner, .. } | Measure::Round { corner, .. } => (vec![], vec![*corner]),
        }
    }
}

fn at_zero(p: &Pt) -> bool {
    *p == [0.0; 2]
}

fn bad(text: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(text.into())
}

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: Pt, b: Pt) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn long(a: Pt) -> f64 {
    a[0].hypot(a[1])
}

impl Rule {
    /// The lines and corners it speaks of.
    pub fn about(&self) -> (Vec<usize>, Vec<usize>) {
        use Rule::*;
        match *self {
            Level { line } | Upright { line } | Length { line, .. } | Radius { line, .. } | Along { line, .. } => (vec![line], vec![]),
            Parallel { line, to } | Square { line, to } | Equal { line, to } | Angle { line, to, .. } | Smooth { line, to } => (vec![line, to], vec![]),
            Mirror { corner, to, .. } if corner == to => (vec![], vec![corner]),
            Mirror { corner, to, .. } => (vec![], vec![corner, to]),
            Place { corner, .. } | Over { corner, .. } => (vec![], vec![corner]),
            Distance { corner, to, .. } => (vec![], vec![corner, to]),
            Offset { corner, line, .. } => (vec![line], vec![corner]),
        }
    }

    /// Whether both say something of the same kind about the same things, so
    /// that the newer one takes the place of the older.
    fn replaces(&self, old: &Rule) -> bool {
        use Rule::*;
        let way = |r: &Rule| matches!(r, Level { .. } | Upright { .. });
        let between = |r: &Rule| matches!(r, Parallel { .. } | Square { .. } | Angle { .. });
        let same = |a: &Rule, b: &Rule| {
            let ((mut l1, mut c1), (mut l2, mut c2)) = (a.about(), b.about());
            [&mut l1, &mut c1, &mut l2, &mut c2].into_iter().for_each(|l| l.sort_unstable());
            l1 == l2 && c1 == c2
        };
        // A corner has one mirror image in each middle line.
        if let (Mirror { corner, to, across }, Mirror { corner: c, to: t, across: a }) = (*self, *old) {
            return across == a && [c, t].iter().any(|o| *o == corner || *o == to);
        }
        same(self, old) && (way(self) && way(old) || between(self) && between(old) || std::mem::discriminant(self) == std::mem::discriminant(old))
    }

    fn with(mut self, v: f64) -> Rule {
        match &mut self {
            Rule::Length { mm, .. } | Rule::Distance { mm, .. } | Rule::Offset { mm, .. } | Rule::Radius { mm, .. } | Rule::Over { mm, .. } | Rule::Along { mm, .. } => *mm = v,
            Rule::Angle { degrees, .. } => *degrees = v,
            _ => {}
        }
        self
    }

    /// The number it asks for.
    pub fn number(&self) -> Option<f64> {
        match self {
            Rule::Length { mm, .. } | Rule::Distance { mm, .. } | Rule::Offset { mm, .. } | Rule::Radius { mm, .. } | Rule::Over { mm, .. } | Rule::Along { mm, .. } => Some(*mm),
            Rule::Angle { degrees, .. } => Some(*degrees),
            _ => None,
        }
    }
}

impl Sketch {
    /// The corners between lines. What follows them are middles of holes.
    pub fn corners(&self) -> usize {
        self.points.len().saturating_sub(self.holes.len())
    }

    pub fn lines(&self) -> usize {
        let n = self.corners();
        if self.closed { n } else { n.saturating_sub(1) }
    }

    /// The corners of the outline, then those of each cutout.
    pub fn rings(&self) -> Vec<std::ops::Range<usize>> {
        let ends = self.cutouts.iter().copied().chain([self.corners()]);
        [0].into_iter().chain(self.cutouts.iter().copied()).zip(ends).map(|(a, b)| a..b).collect()
    }

    /// The corners that a corner or line goes round with.
    fn ring(&self, c: usize) -> std::ops::Range<usize> {
        let start = self.cutouts.iter().copied().rfind(|s| *s <= c).unwrap_or(0);
        start..self.cutouts.iter().copied().find(|s| *s > c).unwrap_or(self.corners())
    }

    /// The cutout that a corner or line belongs to.
    pub fn cutout(&self, c: usize) -> Option<usize> {
        if c < self.corners() { self.cutouts.iter().rposition(|s| *s <= c) } else { None }
    }

    /// The hole that a corner is the middle of.
    pub fn hole(&self, c: usize) -> Option<usize> {
        c.checked_sub(self.corners()).filter(|h| *h < self.holes.len())
    }

    fn next(&self, c: usize) -> usize {
        let ring = self.ring(c);
        if c + 1 >= ring.end { ring.start } else { c + 1 }
    }

    /// The corner before this one, and the line that ends here.
    pub fn before(&self, c: usize) -> usize {
        let ring = self.ring(c);
        if c == ring.start { ring.end - 1 } else { c - 1 }
    }

    /// The two corners of a line.
    pub fn ends(&self, line: usize) -> [usize; 2] {
        [line, self.next(line)]
    }

    fn way(&self, line: usize) -> Pt {
        let [a, b] = self.ends(line);
        sub(self.points[b], self.points[a])
    }

    pub fn length(&self, line: usize) -> f64 {
        long(self.way(line))
    }

    /// By how many degrees a line is bent; 0 when it is straight.
    pub fn bend(&self, line: usize) -> f64 {
        self.bends.iter().find(|b| b.0 == line).map_or(0.0, |b| b.1)
    }

    /// The radius of a bent line.
    pub fn bow(&self, line: usize) -> Option<f64> {
        let turn = self.bend(line);
        (turn != 0.0).then(|| self.length(line) / (2.0 * (turn.to_radians() / 2.0).sin().abs()).max(1e-12))
    }

    /// Where a line is half way, also when it is bent.
    pub fn half(&self, line: usize) -> Pt {
        let [a, b] = self.ends(line).map(|c| self.points[c]);
        // To the right of a line that turns to the left.
        let high = (self.bend(line).to_radians() / 4.0).tan() / 2.0;
        let d = sub(b, a);
        [(a[0] + b[0]) / 2.0 + d[1] * high, (a[1] + b[1]) / 2.0 - d[0] * high]
    }

    /// By how many degrees a line is bent that goes through this point on
    /// its way.
    pub fn bend_through(&self, line: usize, p: Pt) -> f64 {
        let [a, b] = self.ends(line).map(|c| self.points[c]);
        let (d, half) = (sub(b, a), [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
        let high = -cross(d, sub(p, half)) / dot(d, d).max(1e-12);
        (4.0 * (2.0 * high).atan()).to_degrees()
    }

    /// The direction of a line, 0 to 360 degrees from X.
    pub fn direction(&self, line: usize) -> f64 {
        let d = self.way(line);
        d[1].atan2(d[0]).to_degrees().rem_euclid(360.0)
    }

    /// The corner that two lines share, if they are neighbours.
    pub fn shared(&self, a: usize, b: usize) -> Option<usize> {
        let (a, b) = (self.ends(a), self.ends(b));
        if a[1] == b[0] { Some(a[1]) } else if b[1] == a[0] { Some(b[1]) } else { None }
    }

    /// The angle between two lines, 0 to 180 degrees: of the corner they
    /// make, or for others between their directions.
    pub fn angle(&self, a: usize, b: usize) -> f64 {
        let (p, q) = (self.way(a), self.way(b));
        let turn = cross(p, q).atan2(dot(p, q)).to_degrees().abs();
        if self.shared(a, b).is_some() { 180.0 - turn } else { turn }
    }

    /// From a corner to a line, square to it.
    pub fn offset(&self, corner: usize, line: usize) -> f64 {
        let d = self.way(line);
        (cross(d, sub(self.points[corner], self.points[line])) / long(d).max(1e-12)).abs()
    }

    /// What a rule with a number measures now.
    fn now(&self, rule: &Rule) -> Option<f64> {
        match *rule {
            Rule::Length { line, .. } => Some(self.length(line)),
            Rule::Angle { line, to, .. } => Some(self.angle(line, to)),
            Rule::Distance { corner, to, .. } => Some(long(sub(self.points[to], self.points[corner]))),
            Rule::Offset { corner, line, .. } => Some(self.offset(corner, line)),
            Rule::Radius { line, .. } => self.bow(line),
            _ => None,
        }
    }

    fn size(&self) -> f64 {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in &self.points {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        (b[2] - b[0]).max(b[3] - b[1]).max(SHORT)
    }

    /// How many numbers say whether a rule is kept.
    fn numbers(&self, rule: &Rule) -> usize {
        match *rule {
            Rule::Place { .. } | Rule::Over { .. } => 2,
            Rule::Mirror { corner, to, .. } if corner != to => 2,
            Rule::Along { line, .. } => if self.bend(line) == 0.0 { 2 } else { 3 },
            _ => 1,
        }
    }

    /// How far a rule is from being kept, in mm: one number, or more for a
    /// place.
    fn off(&self, rule: &Rule) -> [f64; 3] {
        let pair = |a: usize, b: usize| {
            let (p, q) = (self.way(a), self.way(b));
            let (l, m) = (long(p).max(1e-9), long(q).max(1e-9));
            (cross(p, q) / (l * m), dot(p, q) / (l * m), l.min(m))
        };
        let one = match *rule {
            Rule::Level { line } => self.way(line)[1],
            Rule::Upright { line } => self.way(line)[0],
            Rule::Parallel { line, to } => {
                let (c, _, l) = pair(line, to);
                c * l
            }
            Rule::Square { line, to } => {
                let (_, d, l) = pair(line, to);
                d * l
            }
            // Arcs are alike when their radii are.
            Rule::Equal { line, to } if self.bend(line) != 0.0 && self.bend(to) != 0.0 => {
                let [s, t] = [line, to].map(|l| (self.bend(l).to_radians() / 2.0).sin().abs());
                self.length(line) * t - self.length(to) * s
            }
            Rule::Equal { line, to } => self.length(line) - self.length(to),
            Rule::Radius { line, mm } => self.length(line) - 2.0 * mm * (self.bend(line).to_radians() / 2.0).sin().abs(),
            Rule::Smooth { line, to } => {
                let (a, b) = if self.ends(line)[1] == self.ends(to)[0] { (line, to) } else { (to, line) };
                let (c, d, l) = pair(a, b);
                let off = c.atan2(d) - (self.bend(a) + self.bend(b)).to_radians() / 2.0;
                ((off + PI).rem_euclid(TAU) - PI) * l
            }
            Rule::Mirror { corner, to, across } => {
                let (p, q) = (self.points[corner], self.points[to]);
                let (k, m) = match across {
                    Axis::Y => (0, 1),
                    Axis::X => (1, 0),
                };
                return if corner == to { [p[k] - self.middle[k], 0.0, 0.0] } else { [p[k] + q[k] - 2.0 * self.middle[k], p[m] - q[m], 0.0] };
            }
            Rule::Length { line, mm } => self.length(line) - mm,
            Rule::Angle { line, to, degrees } => {
                let (c, d, l) = pair(line, to);
                let turn = if self.shared(line, to).is_some() { 180.0 - degrees } else { degrees }.to_radians();
                // To the side it turns to already.
                let off = c.atan2(d) - if c < 0.0 { -turn } else { turn };
                ((off + PI).rem_euclid(TAU) - PI) * l
            }
            Rule::Place { corner, at } => {
                let d = sub(self.points[corner], at);
                return [d[0], d[1], 0.0];
            }
            Rule::Over { .. } | Rule::Along { .. } => return self.off_tie(rule),
            Rule::Distance { corner, to, mm } => long(sub(self.points[to], self.points[corner])) - mm,
            Rule::Offset { corner, line, mm } => self.offset(corner, line) - mm,
        };
        [one, 0.0, 0.0]
    }

    /// Everything that gives way: X and Y of the corners, then how far each
    /// line is bent, then the two middle lines. An angle counts as the way
    /// it makes at the end of an arm of `arm` mm.
    fn value(&self, v: usize, arm: f64) -> f64 {
        let (n, b) = (2 * self.points.len(), self.bends.len());
        if v < n { self.points[v / 2][v % 2] } else if v < n + b { self.bends[v - n].1.to_radians() * arm } else { self.middle[v - n - b] }
    }

    fn give(&mut self, v: usize, arm: f64, x: f64) {
        let (n, b) = (2 * self.points.len(), self.bends.len());
        if v < n {
            self.points[v / 2][v % 2] = x;
        } else if v < n + b {
            self.bends[v - n].1 = (x / arm).to_degrees();
        } else {
            self.middle[v - n - b] = x;
        }
    }

    fn values(&self) -> usize {
        2 * self.points.len() + self.bends.len() + 2
    }

    fn arm(&self) -> f64 {
        self.size() / 4.0
    }

    /// How each rule changes when something gives way: one row for each
    /// number.
    fn slopes(&self) -> Vec<(f64, Vec<(usize, f64)>)> {
        let h = self.size() * 1e-6;
        let arm = self.arm();
        let n = 2 * self.points.len();
        let mut rows = Vec::new();
        let mut moved = self.clone();
        for rule in &self.rules {
            let (lines, mut corners) = rule.about();
            corners.extend(lines.iter().flat_map(|l| self.ends(*l)));
            corners.sort_unstable();
            corners.dedup();
            let mut of: Vec<usize> = corners.into_iter().flat_map(|c| [2 * c, 2 * c + 1]).collect();
            of.extend((0..self.bends.len()).filter(|b| lines.contains(&self.bends[*b].0)).map(|b| n + b));
            if let Rule::Mirror { across, .. } = rule {
                of.push(n + self.bends.len() + usize::from(*across == Axis::X));
            }
            let now = self.off(rule);
            let mut row = [Vec::new(), Vec::new(), Vec::new()];
            for v in of {
                let was = moved.value(v, arm);
                moved.give(v, arm, was + h);
                let more = moved.off(rule);
                moved.give(v, arm, was - h);
                let less = moved.off(rule);
                moved.give(v, arm, was);
                for (i, row) in row.iter_mut().enumerate() {
                    let d = (more[i] - less[i]) / (2.0 * h);
                    // An angle that jumps over the half turn says nothing.
                    if d.abs() > 1e-9 && d.abs() < 1e6 {
                        row.push((v, d));
                    }
                }
            }
            rows.extend(now.into_iter().zip(row).take(self.numbers(rule)));
        }
        rows
    }

    fn worst(&self) -> f64 {
        self.rules.iter().flat_map(|r| self.off(r)).map(f64::abs).fold(0.0, f64::max)
    }

    /// Move the corners as little as it takes for every rule to hold.
    /// `stay` are those, by the number of the value, that should give way
    /// least; the middle lines stay before the corners do.
    fn settle(&mut self, stay: &[usize]) -> Result<()> {
        let middle = self.values() - 2;
        let weight = |v: usize| if stay.contains(&v) { 1e-4 } else if v >= middle { 1e-2 } else { 1.0 };
        for _ in 0..80 {
            let worst = self.worst();
            if worst < HOLDS {
                return Ok(());
            }
            let rows = self.slopes();
            let m = rows.len();
            // J W Jᵀ, with a little added so that saying a thing twice is no harm.
            let mut a = vec![vec![0.0; m + 1]; m];
            for i in 0..m {
                for j in 0..m {
                    a[i][j] = rows[i].1.iter().map(|(v, d)| rows[j].1.iter().filter(|o| o.0 == *v).map(|o| o.1).sum::<f64>() * d * weight(*v)).sum();
                }
                a[i][i] += 1e-9 * (a[i][i] + 1e-3);
                a[i][m] = -rows[i].0;
            }
            let Some(k) = solve(a) else { break };
            let arm = self.arm();
            let mut step = vec![0.0; self.values()];
            for (row, k) in rows.iter().zip(&k) {
                for (v, d) in &row.1 {
                    step[*v] += weight(*v) * d * k;
                }
            }
            let most = step.iter().fold(0.0_f64, |m, s| m.max(s.abs()));
            if !most.is_finite() {
                break;
            }
            // Not further than a part of its size at once, and not uphill.
            let mut part = (0.5 * self.size() / most.max(1e-12)).min(1.0);
            let from = self.clone();
            let mut better = false;
            for _ in 0..12 {
                for (v, s) in step.iter().enumerate().filter(|s| *s.1 != 0.0) {
                    self.give(v, arm, from.value(v, arm) + part * s);
                }
                // A line does not wind up, and does not turn inside out.
                let whole = self.bends.iter().zip(&from.bends).all(|(b, was)| b.1.abs() <= MOST_BENT && b.1 * was.1 > 0.0);
                if whole && self.worst() < worst {
                    better = true;
                    break;
                }
                part *= 0.5;
            }
            if !better {
                *self = from;
                break;
            }
        }
        if self.worst() < 1e-5 { Ok(()) } else { Err(bad("these rules cannot all be kept at once")) }
    }

    /// Check what is drawn and make every rule hold.
    pub fn solved(mut self) -> Result<Sketch> {
        self.check()?;
        self.settle(&[])?;
        self.sound()?;
        Ok(self)
    }

    fn check(&self) -> Result<()> {
        let n = self.points.len();
        if self.holes.len() > n || self.cutouts.windows(2).any(|w| w[0] >= w[1]) || self.cutouts.iter().any(|s| *s > self.corners()) {
            return Err(bad("the cutouts do not fit the corners"));
        }
        if self.rings().iter().any(|r| r.len() < if self.closed { 3 } else { 2 }) {
            return Err(bad(if self.closed { "an outline needs at least 3 points" } else { "a wall needs at least 2 points" }));
        }
        if !self.closed && !(self.holes.is_empty() && self.cutouts.is_empty()) {
            return Err(bad("only a closed outline can have holes"));
        }
        if !self.holes.iter().all(|d| *d >= 0.01 && *d < 1e5) {
            return Err(bad("a hole must be at least 0.01 mm wide"));
        }
        if n > MOST {
            return Err(bad(format!("rules work for outlines of up to {MOST} corners; this one has {n}")));
        }
        if !self.points.iter().flatten().all(|c| c.is_finite() && c.abs() < 1e6) {
            return Err(bad("a corner is out of reach"));
        }
        for (i, (line, turn)) in self.bends.iter().enumerate() {
            if *line >= self.lines() {
                return Err(bad(format!("there is no line {line}; they count from 0 to {}", self.lines() - 1)));
            }
            if !(turn.abs() > 0.0 && turn.abs() <= MOST_BENT) {
                return Err(bad(format!("a line can be bent by up to {MOST_BENT} degrees")));
            }
            if self.bends[..i].iter().any(|b| b.0 == *line) {
                return Err(bad(format!("line {line} is bent twice")));
            }
        }
        for r in &self.rules {
            let (lines, corners) = r.about();
            if let Some(l) = lines.iter().find(|l| **l >= self.lines()) {
                return Err(bad(format!("there is no line {l}; they count from 0 to {}", self.lines() - 1)));
            }
            if let Some(c) = corners.iter().find(|c| **c >= n) {
                return Err(bad(format!("there is no corner {c}; they count from 0 to {}", n - 1)));
            }
            if lines.len() == 2 && lines[0] == lines[1] || corners.len() == 2 && corners[0] == corners[1] {
                return Err(bad("a rule between two things needs two different ones"));
            }
            if let (Rule::Offset { line, corner, .. }, true) = (r, true) && self.ends(*line).contains(corner) {
                return Err(bad("that corner is on the line itself"));
            }
            self.check_tie(r)?;
            match *r {
                Rule::Radius { line, .. } if self.bend(line) == 0.0 => return Err(bad(format!("line {line} is straight: only a bent line has a radius"))),
                Rule::Radius { mm, .. } if !(mm >= 0.01 && mm < 1e5) => return Err(bad("a radius must be at least 0.01 mm")),
                Rule::Smooth { line, to } if self.shared(line, to).is_none() => return Err(bad("only neighbours can run into each other")),
                Rule::Smooth { line, to } if self.bend(line) == 0.0 && self.bend(to) == 0.0 => return Err(bad("two straight lines cannot run into each other: bend one of them first")),
                Rule::Angle { degrees, .. } if !(degrees > 0.0 && degrees < 180.0) => return Err(bad("an angle must be more than 0 and less than 180 degrees")),
                Rule::Length { mm, .. } | Rule::Distance { mm, .. } if !(mm >= 0.01 && mm < 1e5) => return Err(bad("a length must be at least 0.01 mm")),
                Rule::Offset { mm, .. } if !(mm >= 0.0 && mm < 1e5) => return Err(bad("a distance must not be less than 0")),
                _ => {}
            }
        }
        Ok(())
    }

    /// Whether what came out is still an outline.
    fn sound(&self) -> Result<()> {
        if let Some(l) = (0..self.lines()).find(|l| self.length(*l) < SHORT) {
            return Err(bad(format!("line {l} would have no length")));
        }
        self.trimmed()?;
        if self.closed {
            let seen: Vec<Vec<Pt>> = if self.bends.is_empty() { self.rings().into_iter().map(|r| self.points[r].to_vec()).collect() } else { self.loops(48)? };
            // Neighbours meet in a point and so never lie on both sides of
            // each other.
            let all: Vec<[Pt; 2]> = seen.iter().flat_map(|r| (0..r.len()).map(|i| [r[i], r[(i + 1) % r.len()]])).collect();
            let side = |a: Pt, b: Pt, c: Pt| cross(sub(b, a), sub(c, a));
            let crossing = all.iter().enumerate().any(|(i, [a, b])| all[i + 1..].iter().any(|[c, d]| {
                a != c && a != d && b != c && b != d && side(*a, *b, *c) * side(*a, *b, *d) < 0.0 && side(*c, *d, *a) * side(*c, *d, *b) < 0.0
            }));
            if crossing {
                return Err(bad("the outline would cross itself"));
            }
            if seen[1..].iter().any(|r| !inside(&seen[0], r[0])) {
                return Err(bad("a cutout would be outside the outline"));
            }
        }
        Ok(())
    }

    /// With one more rule, or another number in one that is there already.
    pub fn with(&self, rule: Rule) -> Result<Sketch> {
        if let Rule::Over { corner: c, .. } | Rule::Along { line: c, .. } = rule {
            self.only_own(c)?;
        }
        let mut next = self.clone();
        // One that gets another number keeps its place in the list.
        let at = next.rules.iter().position(|r| rule.replaces(r)).unwrap_or(next.rules.len());
        next.rules.retain(|r| !rule.replaces(r));
        match rule {
            // A straight line that gets a radius is bent, to the outside.
            Rule::Radius { line, mm } if line < self.lines() && self.bend(line) == 0.0 && mm > 0.0 => {
                let turn = 2.0 * (self.length(line) / (2.0 * mm)).min(1.0).asin().to_degrees();
                next.bends.push((line, if self.area(line) < 0.0 { -turn } else { turn }));
            }
            // The first pair says where the middle is.
            Rule::Mirror { corner, to, across } if corner < self.points.len() && to < self.points.len() => {
                if !next.rules.iter().any(|r| matches!(r, Rule::Mirror { across: a, .. } if *a == across)) {
                    let k = usize::from(across == Axis::X);
                    next.middle[k] = (self.points[corner][k] + self.points[to][k]) / 2.0;
                }
            }
            _ => {}
        }
        let at = at.min(next.rules.len());
        next.rules.insert(at, rule);
        next.check()?;
        let now = next.now(&rule).map(|v| v.min(10.0 * self.size().max(rule.number().unwrap_or(0.0))));
        // A large change goes in small steps, so that nothing turns over.
        let steps = match (now, rule.number()) {
            (Some(a), Some(b)) => {
                let usual = if matches!(rule, Rule::Angle { .. }) { 10.0 } else { 0.1 * self.size() };
                ((b - a).abs() / usual).ceil().clamp(1.0, 60.0) as usize
            }
            _ => 1,
        };
        for i in 1..=steps {
            if let (Some(a), Some(b)) = (now, rule.number()) {
                next.rules[at] = rule.with(if i == steps { b } else { a + (b - a) * i as f64 / steps as f64 });
            }
            next.settle(&[])?;
        }
        next.sound()?;
        Ok(next)
    }

    /// The number of a rule, a hole or a rounded corner follows a sum, or
    /// nothing any more when that is empty.
    #[must_use]
    pub fn following(mut self, of: Measure, text: &str) -> Sketch {
        self.follows.retain(|f| !f.of.is_same(&of));
        if !text.trim().is_empty() {
            self.follows.push(Follow { of, text: text.trim().to_owned() });
        }
        self
    }

    /// What a number follows.
    pub fn formula(&self, of: &Measure) -> Option<&str> {
        self.follows.iter().find(|f| f.of == *of).map(|f| f.text.as_str())
    }

    /// Whether there is such a number with this value.
    fn has(&self, of: &Measure) -> bool {
        match of {
            Measure::Rule(r) => self.rules.contains(r),
            Measure::Hole { corner, wide } => self.hole(*corner).is_some_and(|h| self.holes[h] == *wide),
            Measure::Round { corner, radius } => self.rounds.contains(&(*corner, *radius)),
        }
    }

    /// Numbers that were changed by hand, or are gone, follow nothing.
    pub fn let_go(&mut self) {
        let all = std::mem::take(&mut self.follows);
        self.follows = all.into_iter().filter(|f| self.has(&f.of)).collect();
    }

    /// The lines and corners of what follows get other numbers, and some are
    /// gone.
    fn renumber_follows(&mut self, gone: impl Fn(&[usize], &[usize]) -> bool, lines: impl Fn(usize) -> usize, corners: impl Fn(usize) -> usize) {
        self.follows.retain(|f| {
            let (l, c) = f.of.about();
            !gone(&l, &c)
        });
        for f in &mut self.follows {
            match &mut f.of {
                Measure::Rule(r) => r.renumber(&lines, &corners),
                Measure::Hole { corner, .. } | Measure::Round { corner, .. } => *corner = corners(*corner),
            }
        }
    }

    /// With other values for several numbers at once, which each alone might
    /// not be possible. What follows them goes on doing so.
    pub fn with_numbers(&self, new: &[(Measure, f64)]) -> Result<Sketch> {
        let mut next = self.clone();
        let mut moves = Vec::new();
        let mut steps = 1;
        for (of, v) in new {
            let (v, of) = (*v, *of);
            if !self.has(&of) {
                return Err(bad("the outline has no such number"));
            }
            match of {
                Measure::Rule(r) => {
                    let Some(at) = self.rules.iter().position(|x| *x == r) else { continue };
                    let usual = if matches!(r, Rule::Angle { .. }) { 10.0 } else { 0.1 * self.size() };
                    steps = steps.max(((v - of.number()).abs() / usual).ceil().clamp(1.0, 60.0) as usize);
                    moves.push((at, r, of.number(), v));
                }
                Measure::Hole { corner, .. } => {
                    if let Some(h) = self.hole(corner) {
                        next.holes[h] = v;
                    }
                }
                Measure::Round { corner, .. } => next.rounds.iter_mut().filter(|r| r.0 == corner).for_each(|r| r.1 = v),
            }
            next.follows.iter_mut().filter(|f| f.of == of).for_each(|f| f.of = of.with(v));
        }
        next.check()?;
        for i in 1..=steps {
            for (at, rule, from, to) in &moves {
                next.rules[*at] = rule.with(if i == steps { *to } else { from + (to - from) * i as f64 / steps as f64 });
            }
            next.settle(&[])?;
        }
        next.sound()?;
        Ok(next)
    }

    /// With corners moved by hand as far as the rules let them.
    pub fn moved(&self, to: &[(usize, Pt)]) -> Result<Sketch> {
        let mut next = self.clone();
        next.check()?;
        if let Some((c, _)) = to.iter().find(|t| t.0 >= self.points.len()) {
            return Err(bad(format!("there is no corner {c}")));
        }
        let far = to.iter().map(|(c, p)| long(sub(*p, self.points[*c]))).fold(0.0, f64::max);
        let steps = (far / (0.1 * self.size())).ceil().clamp(1.0, 60.0) as usize;
        let which: Vec<usize> = to.iter().flat_map(|t| [2 * t.0, 2 * t.0 + 1]).collect();
        for i in 1..=steps {
            for (c, p) in to {
                let (from, now) = (self.points[*c], &mut next.points[*c]);
                *now = [0, 1].map(|k| from[k] + (p[k] - from[k]) * i as f64 / steps as f64);
            }
            next.settle(&which)?;
        }
        // The others made room; now it can go all the way.
        for _ in 0..3 {
            let mut all = next.clone();
            to.iter().for_each(|(c, p)| all.points[*c] = *p);
            if all.settle(&which).is_ok() {
                next = all;
            }
        }
        next.sound()?;
        Ok(next)
    }

    /// Twice what the corners go round that a line belongs to, more than 0
    /// when they go round to the left.
    pub fn area(&self, line: usize) -> f64 {
        self.ring(line).map(|i| cross(self.points[i], self.points[self.next(i)])).sum()
    }

    /// With a round hole more; the last one in the list.
    pub fn with_hole(&self, at: Pt, wide: f64) -> Result<Sketch> {
        let mut next = self.clone();
        next.points.push(at);
        next.holes.push(wide);
        next.solved()
    }

    /// With another width of a round hole.
    pub fn bored(&self, hole: usize, wide: f64) -> Result<Sketch> {
        self.only_own(self.corners() + hole)?;
        let mut next = self.clone();
        *next.holes.get_mut(hole).ok_or_else(|| bad(format!("there is no hole {hole}")))? = wide;
        next.solved()
    }

    pub fn without_hole(&self, hole: usize) -> Result<Sketch> {
        if hole >= self.holes.len() {
            return Err(bad(format!("there is no hole {hole}")));
        }
        let at = self.corners() + hole;
        self.only_own(at)?;
        let mut next = self.clone();
        next.points.remove(at);
        next.holes.remove(hole);
        next.rules.retain(|r| !r.about().1.contains(&at));
        next.rules.iter_mut().for_each(|r| r.renumber(|l| l, |c| c - usize::from(c > at)));
        next.renumber_follows(|_, c| c.contains(&at), |l| l, |c| c - usize::from(c > at));
        next.solved()
    }

    /// With an outline inside that is left out; the last one in the list.
    pub fn with_cutout(&self, points: &[Pt]) -> Result<Sketch> {
        let (at, more) = (self.corners(), points.len());
        let mut next = self.clone();
        next.points.splice(at..at, points.iter().copied());
        next.cutouts.push(at);
        next.rules.iter_mut().for_each(|r| r.renumber(|l| l, |c| if c >= at { c + more } else { c }));
        next.renumber_follows(|_, _| false, |l| l, |c| if c >= at { c + more } else { c });
        next.solved()
    }

    pub fn without_cutout(&self, cutout: usize) -> Result<Sketch> {
        let Some(gone) = self.cutouts.get(cutout).map(|s| self.ring(*s)) else { return Err(bad(format!("there is no cutout {cutout}"))) };
        self.only_own(gone.start)?;
        let mut next = self.clone();
        next.points.drain(gone.clone());
        next.cutouts.remove(cutout);
        let down = |i: usize| if i >= gone.end { i - gone.len() } else { i };
        next.cutouts.iter_mut().for_each(|s| *s = down(*s));
        next.rules.retain(|r| {
            let (lines, corners) = r.about();
            !lines.iter().chain(&corners).any(|i| gone.contains(i))
        });
        next.rules.iter_mut().for_each(|r| r.renumber(down, down));
        next.renumber_follows(|l, c| l.iter().chain(c).any(|i| gone.contains(i)), down, down);
        for list in [&mut next.rounds, &mut next.bends] {
            list.retain(|r| !gone.contains(&r.0));
            list.iter_mut().for_each(|r| r.0 = down(r.0));
        }
        next.solved()
    }

    /// With a line bent into an arc that turns by so many degrees from one
    /// end to the other, as far as the rules let it; straight again with 0.
    pub fn bent(&self, line: usize, degrees: f64) -> Result<Sketch> {
        if line >= self.lines() {
            return Err(bad(format!("there is no line {line}")));
        }
        self.only_own(line)?;
        if !(degrees.abs() <= MOST_BENT) {
            return Err(bad(format!("a line can be bent by up to {MOST_BENT} degrees")));
        }
        let mut next = self.clone();
        if degrees.abs() < 0.01 {
            next.bends.retain(|b| b.0 != line);
            let straight = |l: usize| next.bend(l) == 0.0;
            let gone: Vec<Rule> = next.rules.iter().filter(|r| matches!(r, Rule::Radius { line: l, .. } if *l == line) || matches!(r, Rule::Smooth { line: a, to: b } if straight(*a) && straight(*b))).copied().collect();
            next.rules.retain(|r| !gone.contains(r));
            return next.solved();
        }
        let from = self.bend(line);
        let i = next.bends.iter().position(|b| b.0 == line).unwrap_or_else(|| {
            next.bends.push((line, degrees.signum()));
            next.bends.len() - 1
        });
        let value = 2 * self.points.len() + i;
        next.check()?;
        let steps = ((degrees - from).abs() / 10.0).ceil().max(1.0) as usize;
        for k in 1..=steps {
            let turn = from + (degrees - from) * k as f64 / steps as f64;
            next.bends[i].1 = if turn.abs() < 0.01 { 0.01 * degrees.signum() } else { turn };
            next.settle(&[value])?;
        }
        // The others made room; now it can go all the way.
        for _ in 0..3 {
            let mut all = next.clone();
            all.bends[i].1 = degrees;
            if all.settle(&[value]).is_ok() {
                next = all;
            }
        }
        next.sound()?;
        Ok(next)
    }

    pub fn radius(&self, corner: usize) -> f64 {
        self.rounds.iter().find(|r| r.0 == corner).map_or(0.0, |r| r.1)
    }

    /// With a corner rounded, or sharp again with 0.
    pub fn rounded(&self, corner: usize, radius: f64) -> Result<Sketch> {
        if corner >= self.corners() || !self.closed && (corner == 0 || corner + 1 == self.corners()) {
            return Err(bad("only a corner between two lines can be rounded"));
        }
        if !(radius >= 0.0 && radius < 1e5) {
            return Err(bad("a radius must not be less than 0"));
        }
        self.only_own(corner)?;
        let mut next = self.clone();
        next.rounds.retain(|r| r.0 != corner);
        if radius > 0.0 {
            next.rounds.push((corner, radius));
            next.rounds.sort_by_key(|r| r.0);
        }
        next.sound()?;
        Ok(next)
    }

    /// With a new corner in the middle of a line.
    pub fn split(&self, line: usize) -> Result<Sketch> {
        if line >= self.lines() {
            return Err(bad(format!("there is no line {line}")));
        }
        self.only_own(line)?;
        let mut next = self.clone();
        next.points.insert(line + 1, self.half(line));
        next.cutouts.iter_mut().for_each(|s| *s += usize::from(*s > line));
        let l = |i: usize| i + usize::from(i > line);
        // What was said about the length of the line is no longer meant.
        next.rules.retain(|r| !matches!(r, Rule::Length { line: a, .. } if *a == line) && !matches!(r, Rule::Equal { line: a, to: b } if *a == line || *b == line));
        // Half an arc points another way than the whole one did.
        let turn = self.bend(line) / 2.0;
        if turn != 0.0 {
            next.rules.retain(|r| !r.about().0.contains(&line) || matches!(r, Rule::Radius { .. } | Rule::Smooth { .. } | Rule::Along { .. }));
        }
        // The second half is the one that runs on into the next line.
        let after = |r: &Rule| matches!(r, Rule::Smooth { line: a, to: b } if (*a == line || *b == line) && self.shared(*a, *b) == Some(self.ends(line)[1]));
        let runs: Vec<Rule> = self.rules.iter().filter(|r| after(r)).copied().collect();
        next.rules.retain(|r| !after(r));
        next.rules.iter_mut().for_each(|r| r.renumber(l, |c| c + usize::from(c > line)));
        next.renumber_follows(|_, _| false, l, |c| c + usize::from(c > line));
        let following = next.next(line + 1);
        next.rules.extend(runs.iter().map(|_| Rule::Smooth { line: line + 1, to: following }));
        next.bends.iter_mut().for_each(|b| b.0 = l(b.0));
        if turn != 0.0 {
            next.bends.retain(|b| b.0 != line);
            next.bends.extend([(line, turn), (line + 1, turn)]);
            next.rules.push(Rule::Smooth { line, to: line + 1 });
        }
        // Its direction is: both halves keep it.
        for r in self.rules.clone() {
            match r {
                Rule::Level { line: a } if a == line && turn == 0.0 => next.rules.push(Rule::Level { line: line + 1 }),
                Rule::Upright { line: a } if a == line && turn == 0.0 => next.rules.push(Rule::Upright { line: line + 1 }),
                Rule::Radius { line: a, mm } if a == line => next.rules.push(Rule::Radius { line: line + 1, mm }),
                Rule::Along { line: a, part, of, mm } if a == line => next.rules.push(Rule::Along { line: line + 1, part, of, mm }),
                _ => {}
            }
        }
        next.rounds.iter_mut().for_each(|r| r.0 += usize::from(r.0 > line));
        next.solved()
    }

    /// Without a corner. Rules about it and the lines it ended go with it.
    pub fn without(&self, corner: usize) -> Result<Sketch> {
        if corner >= self.corners() {
            return Err(bad(format!("there is no corner {corner}")));
        }
        self.only_own(corner)?;
        let before = self.before(corner);
        let mut next = self.clone();
        next.points.remove(corner);
        next.rules.retain(|r| {
            let (lines, corners) = r.about();
            !corners.contains(&corner) && !lines.contains(&corner) && !lines.contains(&before)
        });
        let down = |i: usize| i - usize::from(i > corner);
        next.cutouts.iter_mut().for_each(|s| *s = down(*s));
        next.rules.iter_mut().for_each(|r| r.renumber(down, down));
        next.renumber_follows(|l, c| c.contains(&corner) || l.contains(&corner) || l.contains(&before), down, down);
        next.rounds.retain(|r| r.0 != corner);
        next.rounds.iter_mut().for_each(|r| r.0 = down(r.0));
        next.bends.retain(|b| b.0 != corner && b.0 != before);
        next.bends.iter_mut().for_each(|b| b.0 = down(b.0));
        next.solved()
    }

    /// With its last corner joined to the first, or not.
    pub fn joined(&self, closed: bool) -> Result<Sketch> {
        self.only_own(0)?;
        let mut next = Sketch { closed, ..self.clone() };
        if !closed {
            let end = self.corners() - 1;
            next.rules.retain(|r| !r.about().0.contains(&end));
            next.rounds.retain(|r| r.0 != 0 && r.0 != end);
            next.bends.retain(|b| b.0 != end);
        }
        next.solved()
    }

    /// How many sizes can still change when no rule is broken. Where the
    /// whole stands and how it is turned does not count.
    pub fn free(&self) -> usize {
        let n = self.points.len();
        let corners = 2 * n + self.bends.len();
        let rows: Vec<Vec<f64>> = self.slopes().into_iter().map(|(_, r)| {
            let mut row = vec![0.0; self.values()];
            r.into_iter().for_each(|(v, d)| row[v] += d);
            row
        }).collect();
        let size = self.size();
        let [cx, cy] = [0, 1].map(|k| self.points.iter().map(|p| p[k]).sum::<f64>() / n as f64);
        // Pushing the whole along X and Y and turning it, as far as the rules
        // leave that open.
        let whole = |v: usize, k: usize| match k {
            _ if (2 * n..corners).contains(&v) => 0.0,
            _ if v >= corners => f64::from(u8::from(v - corners == k)),
            2 if v % 2 == 0 => -(self.points[v / 2][1] - cy) / size,
            2 => (self.points[v / 2][0] - cx) / size,
            _ => f64::from(u8::from(v % 2 == k)),
        };
        let held: Vec<Vec<f64>> = rows.iter().map(|r| (0..3).map(|k| r.iter().enumerate().map(|(v, d)| d * whole(v, k)).sum()).collect()).collect();
        let middles = [Axis::Y, Axis::X].iter().filter(|a| self.rules.iter().any(|r| matches!(r, Rule::Mirror { across, .. } if across == *a))).count();
        (corners + middles).saturating_sub(rank(rows) + 3 - rank(held))
    }

    /// For each corner how much of both its lines the rounding takes.
    fn trimmed(&self) -> Result<Vec<f64>> {
        let n = self.corners();
        let mut trim = vec![0.0; n];
        for &(c, r) in &self.rounds {
            if c >= n || !self.closed && (c == 0 || c + 1 == n) {
                return Err(bad("only a corner between two lines can be rounded"));
            }
            if self.bend(self.before(c)) != 0.0 || self.bend(c) != 0.0 {
                return Err(bad(format!("corner {c} is at a bent line and cannot be rounded: let the lines run into each other instead")));
            }
            let (p, q) = (self.way(self.before(c)), self.way(c));
            let turn = cross(p, q).atan2(dot(p, q)).abs();
            trim[c] = r * (turn / 2.0).tan();
        }
        for l in 0..self.lines() {
            let [a, b] = self.ends(l);
            if trim[a] + trim[b] > self.length(l) + 1e-9 {
                let c = if self.radius(a) > 0.0 { a } else { b };
                return Err(bad(format!("the rounding of corner {c} does not fit on its lines")));
            }
        }
        Ok(trim)
    }

    /// What lies between the two ends of a line: nothing when it is straight.
    fn along(&self, line: usize, segs: u32, out: &mut Vec<Pt>) {
        let turn = self.bend(line).to_radians();
        if turn == 0.0 {
            return;
        }
        let (p, d) = (self.points[line], self.way(line));
        // From the middle of the line to that of the circle.
        let high = 0.5 / (turn / 2.0).tan();
        let mid = [p[0] + d[0] / 2.0 - d[1] * high, p[1] + d[1] / 2.0 + d[0] * high];
        let v = sub(p, mid);
        let steps = (f64::from(segs.max(8)) * turn.abs() / TAU).ceil().max(crate::extras::arc_steps(long(v), turn) as f64) as usize;
        for i in 1..steps {
            let (s, k) = (turn * i as f64 / steps as f64).sin_cos();
            out.push([mid[0] + v[0] * k - v[1] * s, mid[1] + v[0] * s + v[1] * k]);
        }
    }

    /// The points one line goes through, its two corners among them.
    pub fn course(&self, line: usize, segs: u32) -> Vec<Pt> {
        let [a, b] = self.ends(line);
        let mut out = vec![self.points[a]];
        self.along(line, segs, &mut out);
        out.push(self.points[b]);
        out
    }

    /// The outline with its corners rounded. `segs` is the number of pieces
    /// of a full circle.
    pub fn drawn(&self, segs: u32) -> Result<Vec<Pt>> {
        Ok(self.loops(segs)?.swap_remove(0))
    }

    /// The same for the outline and each cutout.
    pub fn loops(&self, segs: u32) -> Result<Vec<Vec<Pt>>> {
        let trim = self.trimmed()?;
        Ok(self.rings().into_iter().map(|ring| self.rounded_off(ring, &trim, segs)).collect())
    }

    fn rounded_off(&self, ring: std::ops::Range<usize>, trim: &[f64], segs: u32) -> Vec<Pt> {
        let mut out = Vec::new();
        for c in ring {
            let p = &self.points[c];
            let r = self.radius(c);
            if r <= 0.0 || trim[c] < 1e-9 {
                out.push(*p);
                if c < self.lines() {
                    self.along(c, segs, &mut out);
                }
                continue;
            }
            let (a, b) = (self.way(self.before(c)), self.way(c));
            let (a, b) = ([a[0] / long(a), a[1] / long(a)], [b[0] / long(b), b[1] / long(b)]);
            let turn = cross(a, b).atan2(dot(a, b));
            let side = turn.signum();
            let from = [p[0] - a[0] * trim[c], p[1] - a[1] * trim[c]];
            let mid = [from[0] - a[1] * r * side, from[1] + a[0] * r * side];
            let steps = (f64::from(segs.max(8)) * turn.abs() / TAU).ceil().max(1.0) as usize;
            for i in 0..=steps {
                let t = turn * i as f64 / steps as f64;
                let (s, k) = t.sin_cos();
                let v = sub(from, mid);
                out.push([mid[0] + v[0] * k - v[1] * s, mid[1] + v[0] * s + v[1] * k]);
            }
        }
        out
    }

    /// What it encloses, or a wall along it when it has a width.
    pub(crate) fn section(&self, width: f64, segs: u32) -> Result<CrossSection> {
        let mut out = self.profile(width, segs)?.section(segs)?;
        if self.holes.is_empty() && self.cutouts.is_empty() {
            return Ok(out);
        }
        if width > 0.0 {
            return Err(bad("only a filled outline can have holes"));
        }
        for points in self.loops(segs)?.into_iter().skip(1) {
            out = out.difference(&Profile::Polygon { points }.section(segs)?);
        }
        for (at, wide) in self.points[self.corners()..].iter().zip(&self.holes) {
            let hole = Profile::circle(wide / 2.0).section(segs)?;
            out = out.difference(&hole.translate(Vec2::new(at[0], at[1])));
        }
        if out.is_empty() || out.area() <= 1e-12 {
            return Err(bad("the holes leave nothing of the outline"));
        }
        Ok(out)
    }

    /// Where a rectangle of this size finds room in what is filled, as near
    /// to the middle as one of a few places is.
    pub fn room(&self, size: [f64; 2]) -> Option<Pt> {
        let filled = self.section(0.0, 32).ok()?;
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in self.loops(32).ok()?.first()? {
            (lo, hi) = ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]);
        }
        const PARTS: i32 = 12;
        let mut places: Vec<(i32, i32)> = (1..PARTS).flat_map(|i| (1..PARTS).map(move |j| (i, j))).collect();
        places.sort_by_key(|(i, j)| (i - PARTS / 2).pow(2) + (j - PARTS / 2).pow(2));
        let at = |(i, j): (i32, i32)| [lo[0] + (hi[0] - lo[0]) * f64::from(i) / f64::from(PARTS), lo[1] + (hi[1] - lo[1]) * f64::from(j) / f64::from(PARTS)];
        let whole = CrossSection::square_vec2(Vec2::new(size[0], size[1]), true);
        places.into_iter().map(at).find(|p| whole.translate(Vec2::new(p[0], p[1])).difference(&filled).area() < 1e-9)
    }

    /// The plain outline it stands for, without its holes: filled, or a wall
    /// when it has a width.
    pub fn profile(&self, width: f64, segs: u32) -> Result<Profile> {
        let points = self.drawn(segs)?;
        Ok(if width > 0.0 { Profile::Path { points, width, closed: self.closed } } else { Profile::Polygon { points } })
    }
}

impl Rule {
    fn renumber(&mut self, lines: impl Fn(usize) -> usize, corners: impl Fn(usize) -> usize) {
        use Rule::*;
        match self {
            Level { line } | Upright { line } | Length { line, .. } | Radius { line, .. } | Along { line, .. } => *line = lines(*line),
            Parallel { line, to } | Square { line, to } | Equal { line, to } | Angle { line, to, .. } | Smooth { line, to } => (*line, *to) = (lines(*line), lines(*to)),
            Place { corner, .. } | Over { corner, .. } => *corner = corners(*corner),
            Distance { corner, to, .. } | Mirror { corner, to, .. } => (*corner, *to) = (corners(*corner), corners(*to)),
            Offset { corner, line, .. } => (*corner, *line) = (corners(*corner), lines(*line)),
        }
    }
}

/// The outline of a part as a sketch, and the width of its wall (0: filled).
pub fn of(shape: &Shape) -> Option<(Sketch, f64)> {
    let Shape::Extrude { profile, .. } = shape else { return None };
    let plain = |points: &Vec<Pt>, closed| Sketch { points: points.clone(), closed, ..Sketch::default() };
    match profile {
        Profile::Sketch { sketch, width } => Some((sketch.clone(), *width)),
        Profile::Polygon { points } => Some((plain(points, true), 0.0)),
        Profile::Path { points, width, closed } => Some((plain(points, *closed), *width)),
        Profile::Rect { w, h, radius } => {
            let (x, y) = (w / 2.0, h / 2.0);
            let mut s = plain(&vec![[-x, -y], [x, -y], [x, y], [-x, y]], true);
            s.rules = vec![Rule::Level { line: 0 }, Rule::Upright { line: 1 }, Rule::Level { line: 2 }, Rule::Upright { line: 3 }];
            let r = radius.min(x).min(y);
            if r > 0.0 {
                s.rounds = (0..4).map(|c| (c, r)).collect();
            }
            Some((s, 0.0))
        }
        _ => None,
    }
}

/// The outline to keep in a part: plain when there is nothing to say about it.
pub fn profile(mut s: Sketch, width: f64) -> Profile {
    s.let_go();
    s.forget_others();
    match s {
        Sketch { points, closed, rules, rounds, bends, cutouts, holes, .. } if rules.is_empty() && rounds.is_empty() && bends.is_empty() && cutouts.is_empty() && holes.is_empty() => if width > 0.0 { Profile::Path { points, width, closed } } else { Profile::Polygon { points } },
        sketch => Profile::Sketch { sketch, width },
    }
}

/// Give an extruded part another outline.
pub fn put(shape: &mut Shape, s: Sketch, width: f64) {
    if let Shape::Extrude { profile: old, .. } = shape {
        *old = profile(s, width);
    }
}

/// Whether a point is inside a closed line.
fn inside(ring: &[Pt], p: Pt) -> bool {
    (0..ring.len()).filter(|i| {
        let (a, b) = (ring[*i], ring[(i + 1) % ring.len()]);
        (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1])
    }).count() % 2 == 1
}

/// Gauss with the largest pivot; the last column is the right side.
fn solve(mut a: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let m = a.len();
    for c in 0..m {
        let p = (c..m).max_by(|i, j| a[*i][c].abs().total_cmp(&a[*j][c].abs()))?;
        if a[p][c].abs() < 1e-300 {
            return None;
        }
        a.swap(c, p);
        let (top, rest) = a.split_at_mut(c + 1);
        for row in rest {
            let k = row[c] / top[c][c];
            if k != 0.0 {
                for j in c..=m {
                    row[j] -= k * top[c][j];
                }
            }
        }
    }
    let mut x = vec![0.0; m];
    for c in (0..m).rev() {
        x[c] = (a[c][m] - (c + 1..m).map(|j| a[c][j] * x[j]).sum::<f64>()) / a[c][c];
    }
    Some(x)
}

fn rank(mut a: Vec<Vec<f64>>) -> usize {
    let (m, n) = (a.len(), a.first().map_or(0, Vec::len));
    let mut r = 0;
    for c in 0..n {
        let Some(p) = (r..m).max_by(|i, j| a[*i][c].abs().total_cmp(&a[*j][c].abs())) else { break };
        if a[p][c].abs() < 1e-6 {
            continue;
        }
        a.swap(r, p);
        let (top, rest) = a.split_at_mut(r + 1);
        for row in rest {
            let k = row[c] / top[r][c];
            for j in c..n {
                row[j] -= k * top[r][j];
            }
        }
        r += 1;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use Rule::*;

    /// A crooked four-sided outline.
    fn crooked() -> Sketch {
        Sketch { points: vec![[0.0, 0.0], [41.0, 2.0], [39.0, 28.0], [-1.0, 31.0]], closed: true, ..Sketch::default() }
    }

    fn all(s: Sketch, rules: &[Rule]) -> Sketch {
        rules.iter().fold(s, |s, r| s.with(*r).unwrap_or_else(|e| panic!("{r:?}: {e}")))
    }

    #[test]
    fn a_crooked_outline_becomes_a_rectangle_of_the_size_asked_for() {
        assert_eq!(crooked().free(), 5);
        let s = all(crooked(), &[Level { line: 0 }, Upright { line: 1 }, Parallel { line: 2, to: 0 }, Square { line: 3, to: 0 }]);
        assert_eq!(s.free(), 2);
        let s = all(s, &[Length { line: 0, mm: 50.0 }, Length { line: 1, mm: 20.0 }]);
        assert_eq!(s.free(), 0);
        let [a, b, c, d] = s.points[..] else { panic!() };
        for (p, q) in [(sub(b, a), [50.0, 0.0]), (sub(c, b), [0.0, 20.0]), (sub(d, c), [-50.0, 0.0])] {
            assert!(long(sub(p, q)) < 1e-5, "{:?}", s.points);
        }
        // Another number takes the place of the first, and it stays a rectangle.
        let s = s.with(Length { line: 0, mm: 400.0 }).unwrap();
        assert!(s.rules.len() == 6 && (s.length(2) - 400.0).abs() < 1e-5 && (s.length(1) - 20.0).abs() < 1e-5);
    }

    #[test]
    fn rules_hold_while_a_corner_is_dragged() {
        let s = all(crooked(), &[Level { line: 0 }, Upright { line: 1 }, Level { line: 2 }, Upright { line: 3 }, Place { corner: 0, at: [0.0, 0.0] }]);
        let t = s.moved(&[(2, [70.0, 12.0])]).unwrap();
        let want = [[0.0, 0.0], [70.0, 0.0], [70.0, 12.0], [0.0, 12.0]];
        assert!(t.points.iter().zip(want).all(|(p, q)| long(sub(*p, q)) < 0.05), "{:?}", t.points);
        assert!(t.worst() < 1e-5);
    }

    #[test]
    fn triangles_come_out_as_they_are_calculated() {
        let s = Sketch { points: vec![[0.0, 0.0], [30.0, 1.0], [12.0, 20.0]], closed: true, ..Sketch::default() };
        let equal = all(s.clone(), &[Equal { line: 0, to: 1 }, Equal { line: 1, to: 2 }, Length { line: 0, mm: 30.0 }]);
        assert!((0..3).all(|i| (equal.angle(i, (i + 1) % 3) - 60.0).abs() < 1e-4));
        let three = all(s, &[Length { line: 0, mm: 40.0 }, Length { line: 1, mm: 30.0 }, Angle { line: 0, to: 1, degrees: 90.0 }]);
        assert!((three.length(2) - 50.0).abs() < 1e-5 && three.free() == 0);
        assert!((three.offset(1, 2) - 24.0).abs() < 1e-5);
    }

    #[test]
    fn what_cannot_be_is_refused_and_changes_nothing() {
        let s = all(crooked(), &[Level { line: 0 }, Level { line: 2 }, Length { line: 0, mm: 40.0 }]);
        for r in [Square { line: 0, to: 2 }, Length { line: 9, mm: 3.0 }, Length { line: 1, mm: 0.0 }, Angle { line: 0, to: 1, degrees: 180.0 }, Equal { line: 1, to: 1 }, Offset { corner: 0, line: 0, mm: 3.0 }] {
            assert!(s.with(r).is_err(), "{r:?}");
        }
        // A triangle with sides of 10, 10 and 30.
        let t = Sketch { points: vec![[0.0, 0.0], [10.0, 0.0], [5.0, 8.0]], closed: true, ..Sketch::default() };
        let t = all(t, &[Length { line: 1, mm: 10.0 }, Length { line: 2, mm: 10.0 }]);
        assert!(t.with(Length { line: 0, mm: 30.0 }).is_err());
        // Saying a thing twice is no harm.
        let s = all(s, &[Parallel { line: 0, to: 2 }]);
        assert!(s.worst() < 1e-5);
    }

    #[test]
    fn rounded_corners_touch_both_lines() {
        let s = Sketch { points: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]], closed: true, ..Sketch::default() };
        let r = s.rounded(1, 5.0).unwrap().rounded(2, 10.0).unwrap();
        let p = r.drawn(64).unwrap();
        assert!(p.iter().all(|p| (-1e-9..=40.0 + 1e-9).contains(&p[0]) && (-1e-9..=30.0 + 1e-9).contains(&p[1])));
        assert!(p.contains(&[0.0, 0.0]) && !p.contains(&[40.0, 0.0]) && p.iter().any(|p| long(sub(*p, [40.0, 5.0])) < 1e-9));
        assert!(r.rounded(1, 21.0).is_err() && r.rounded(1, 0.0).unwrap().rounds.len() == 1);
        let wall = Sketch { closed: false, ..s };
        assert!(wall.rounded(0, 2.0).is_err() && wall.rounded(1, 2.0).is_ok());
        assert!(wall.profile(2.0, 48).unwrap().section(48).unwrap().area() > 190.0);
    }

    /// A plain rectangle, 40 by 20, held at its first corner.
    fn plate() -> Sketch {
        let s = Sketch { points: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]], closed: true, ..Sketch::default() };
        all(s, &[Level { line: 0 }, Upright { line: 1 }, Level { line: 2 }, Upright { line: 3 }, Place { corner: 0, at: [0.0, 0.0] }])
    }

    fn surface(s: &Sketch) -> f64 {
        let p = s.drawn(360).unwrap();
        (0..p.len()).map(|i| cross(p[i], p[(i + 1) % p.len()])).sum::<f64>() / 2.0
    }

    #[test]
    fn a_line_is_bent_into_an_arc_outward_or_inward() {
        let s = plate();
        let half = PI * 100.0 / 2.0;
        let out = s.bent(1, 180.0).unwrap();
        assert!((surface(&out) - 800.0 - half).abs() < 0.3 && (out.bow(1).unwrap() - 10.0).abs() < 1e-9 && out.half(1) == [50.0, 10.0]);
        assert!((surface(&s.bent(1, -180.0).unwrap()) - 800.0 + half).abs() < 0.3);
        assert!((out.bend_through(1, [50.0, 10.0]) - 180.0).abs() < 1e-9 && out.bend_through(1, [30.0, 10.0]) < -179.0);
        assert!((surface(&s.bent(1, 270.0).unwrap()) - 800.0 - 200.0 * (0.75 * PI + 0.5)).abs() < 0.5);
        // What was bent is one more size that is free, and straight again it is none.
        assert_eq!((s.free(), out.free()), (2, 3));
        assert_eq!(out.bent(1, 0.0).unwrap(), s);
        // A radius that is typed bends a straight line, and one that is too small
        // for it makes it shorter.
        let r = s.with(Radius { line: 1, mm: 12.5 }).unwrap();
        assert!((r.bow(1).unwrap() - 12.5).abs() < 1e-5 && (r.length(1) - 20.0).abs() < 1e-3 && r.half(1)[0] > 44.0);
        let r = r.with(Radius { line: 1, mm: 7.0 }).unwrap();
        assert!((r.bow(1).unwrap() - 7.0).abs() < 1e-5 && r.length(1) < 14.1, "{r:?}");
        for refused in [s.bent(1, 350.0), s.bent(9, 20.0), s.bent(0, -200.0).and_then(|s| s.bent(2, -200.0)), out.rounded(1, 2.0), s.rounded(2, 3.0).unwrap().bent(1, 30.0)] {
            assert!(refused.is_err(), "{refused:?}");
        }
    }

    #[test]
    fn lines_run_into_each_other_without_a_corner() {
        // A slot: two straight sides, and ends that touch them.
        let s = plate().bent(1, 90.0).unwrap().bent(3, 90.0).unwrap();
        let s = all(s, &[Smooth { line: 0, to: 1 }, Smooth { line: 1, to: 2 }, Smooth { line: 2, to: 3 }]);
        assert!((s.bend(1) - 180.0).abs() < 1e-4 && (s.bend(3) - 180.0).abs() < 1e-4 && (s.worst() < 1e-5), "{:?}", s.bends);
        let s = all(s, &[Radius { line: 1, mm: 6.0 }, Length { line: 0, mm: 30.0 }]);
        assert!((surface(&s) - 30.0 * 12.0 - PI * 36.0).abs() < 0.2, "{}", surface(&s));
        assert_eq!(s.free(), 0);
        // A straight line has nothing to run into without a bent one.
        assert!(plate().with(Smooth { line: 0, to: 1 }).is_err() && s.with(Smooth { line: 0, to: 2 }).is_err());
        // Straightened, the rules about its arc go.
        let t = s.bent(1, 0.0).unwrap();
        assert!(!t.rules.iter().any(|r| matches!(r, Radius { .. }) || matches!(r, Smooth { line: 0, to: 1 } | Smooth { line: 1, to: 2 })) && t.rules.contains(&Smooth { line: 2, to: 3 }));
        // Cut in two it stays the same arc, and smooth on both sides.
        let t = s.split(1).unwrap();
        assert!((surface(&t) - surface(&s)).abs() < 0.1 && (t.bend(1) - 90.0).abs() < 1e-3 && (t.bow(2).unwrap() - 6.0).abs() < 1e-4);
        for r in [Smooth { line: 0, to: 1 }, Smooth { line: 1, to: 2 }, Smooth { line: 2, to: 3 }, Smooth { line: 3, to: 4 }] {
            assert!(t.rules.contains(&r), "{r:?} in {:?}", t.rules);
        }
        let t = t.without(2).unwrap();
        assert_eq!((t.bends.len(), t.points.len()), (1, 4));
        // Equal arcs have equal radii.
        let u = plate().bent(1, 100.0).unwrap().bent(3, 60.0).unwrap().with(Equal { line: 1, to: 3 }).unwrap();
        assert!((u.bow(1).unwrap() - u.bow(3).unwrap()).abs() < 1e-4);
    }

    #[test]
    fn corners_are_mirrored_at_a_middle_line_that_goes_along() {
        let s = Sketch { points: vec![[10.0, 0.0], [52.0, 1.0], [47.0, 20.0], [31.0, 33.0], [14.0, 22.0]], closed: true, ..Sketch::default() };
        let s = all(s, &[Mirror { corner: 0, to: 1, across: Axis::Y }, Mirror { corner: 2, to: 4, across: Axis::Y }, Mirror { corner: 3, to: 3, across: Axis::Y }]);
        let even = |s: &Sketch| {
            let (p, m) = (&s.points, s.middle[0]);
            (p[0][0] + p[1][0] - 2.0 * m).abs() < 1e-5 && (p[2][0] + p[4][0] - 2.0 * m).abs() < 1e-5 && (p[3][0] - m).abs() < 1e-5 && (p[2][1] - p[4][1]).abs() < 1e-5
        };
        assert!(even(&s) && (s.middle[0] - 31.0).abs() < 1.0, "{s:?}");
        // Five corners: two pairs and one in the middle leave two sizes each and
        // a height, less where the whole stands.
        assert_eq!(s.free(), 4);
        // One side is dragged, the other does the same and the middle stays.
        let t = s.moved(&[(1, [60.0, -4.0])]).unwrap();
        assert!(even(&t) && long(sub(t.points[1], [60.0, -4.0])) < 0.1 && (t.middle[0] - s.middle[0]).abs() < 0.3, "{t:?}");
        // The pair of the other axis may be there as well.
        let u = all(plate(), &[Mirror { corner: 0, to: 1, across: Axis::Y }, Mirror { corner: 1, to: 2, across: Axis::X }]);
        assert!(long(sub(u.middle, [20.0, 10.0])) < 1e-5);
        // Another partner takes the place of the first; the other axis does not.
        let v = s.with(Mirror { corner: 3, to: 3, across: Axis::X }).unwrap();
        assert_eq!(v.rules.len(), 4);
        assert!(Mirror { corner: 2, to: 3, across: Axis::Y }.replaces(&Mirror { corner: 3, to: 3, across: Axis::Y }));
    }

    #[test]
    fn corners_come_and_go_and_the_rules_stay_with_their_lines() {
        let s = all(crooked(), &[Level { line: 0 }, Upright { line: 1 }, Length { line: 3, mm: 30.0 }]).rounded(3, 2.0).unwrap();
        let t = s.split(0).unwrap();
        assert_eq!((t.points.len(), t.radius(4)), (5, 2.0));
        for r in [Level { line: 0 }, Level { line: 1 }, Upright { line: 2 }, Length { line: 4, mm: 30.0 }] {
            assert!(t.rules.contains(&r), "{r:?} in {:?}", t.rules);
        }
        let back = t.without(1).unwrap();
        assert_eq!((back.points.len(), back.rules.len(), back.radius(3)), (4, 2, 2.0));
        assert!(back.without(0).unwrap().without(0).is_err());
        let open = s.joined(false).unwrap();
        assert_eq!((open.lines(), open.rules.len(), open.rounds.len()), (3, 2, 0));
        assert!(open.joined(true).is_ok_and(|c| c.lines() == 4));
    }

    #[test]
    fn holes_and_cutouts_take_rules_and_keep_their_place_when_corners_come_and_go() {
        let s = plate().with_hole([8.0, 7.0], 4.0).unwrap().with_hole([33.0, 12.0], 4.0).unwrap();
        assert_eq!((s.lines(), s.corners(), s.hole(4), s.hole(5), s.hole(3)), (4, 4, Some(0), Some(1), None));
        let s = all(s, &[Offset { corner: 4, line: 3, mm: 6.0 }, Offset { corner: 4, line: 0, mm: 5.0 }, Mirror { corner: 0, to: 1, across: Axis::Y }, Mirror { corner: 4, to: 5, across: Axis::Y }]);
        assert!(long(sub(s.points[4], [6.0, 5.0])) < 1e-4 && long(sub(s.points[5], [s.points[1][0] - 6.0, 5.0])) < 1e-4, "{:?}", s.points);
        let area = |s: &Sketch| s.section(0.0, 360).unwrap().area();
        assert!((area(&s) - 20.0 * s.length(0) + 2.0 * PI * 4.0).abs() < 0.05, "{}", area(&s));
        // The plate gets longer, the right hole goes along.
        let s = s.with(Length { line: 0, mm: 60.0 }).unwrap();
        assert!(long(sub(s.points[5], [54.0, 5.0])) < 1e-3, "{:?}", s.points);
        // A cutout between them, held level and 10 high.
        let t = s.with_cutout(&[[20.0, 6.0], [41.0, 6.5], [40.0, 15.0], [20.0, 15.0]]).unwrap();
        assert_eq!((t.lines(), t.corners(), t.cutout(4), t.cutout(3), t.hole(8), t.ends(7)), (8, 8, Some(0), None, Some(0), [7, 4]));
        assert!(t.rules.contains(&Offset { corner: 8, line: 3, mm: 6.0 }));
        let t = all(t, &[Level { line: 4 }, Upright { line: 5 }, Level { line: 6 }, Upright { line: 7 }, Length { line: 5, mm: 10.0 }, Length { line: 4, mm: 20.0 }, Mirror { corner: 4, to: 5, across: Axis::Y }]);
        assert!((area(&t) - 1200.0 + 200.0 + 8.0 * PI).abs() < 0.05, "{}", area(&t));
        // Its corners are rounded and its lines bent as those outside.
        let r = t.rounded(4, 2.0).unwrap().bent(6, 60.0).unwrap();
        let (round, half) = (4.0 - PI, 200.0 * (PI / 3.0 - (PI / 3.0).sin()));
        assert!((area(&r) - area(&t) - round + half).abs() < 0.05, "{} {}", area(&r), area(&t));
        // Corners outside and inside come and go.
        let more = r.split(0).unwrap().split(8).unwrap();
        assert_eq!((more.cutouts.clone(), more.corners(), more.radius(5), more.bend(7)), (vec![5], 10, 2.0, 60.0));
        assert!((area(&more) - area(&r)).abs() < 1e-3 && more.rules.contains(&Offset { corner: 10, line: 4, mm: 6.0 }), "{:?}", more.rules);
        let back = more.without(9).unwrap().without(1).unwrap();
        assert_eq!((back.cutouts.clone(), back.corners(), back.holes.len()), (vec![4], 8, 2));
        let less = back.without_cutout(0).unwrap();
        assert!(less.cutouts.is_empty() && less.bends.is_empty() && less.rounds.is_empty() && less.corners() == 4 && less.rules.contains(&Offset { corner: 4, line: 3, mm: 6.0 }), "{less:?}");
        let less = less.without_hole(0).unwrap();
        assert!((less.holes.len(), less.points.len()) == (1, 5) && !less.rules.iter().any(|r| matches!(r, Offset { .. })));
        // Room for more is found beside what is there.
        let p = t.room([6.0, 6.0]).unwrap();
        assert!((area(&t.with_hole(p, 6.0).unwrap()) - area(&t) + 9.0 * PI).abs() < 0.01 && t.room([30.0, 30.0]).is_none());
        // What cannot be.
        assert!(s.with_cutout(&[[-9.0, 2.0], [10.0, 2.0], [10.0, 9.0]]).is_err());
        assert!(s.with_cutout(&[[100.0, 2.0], [110.0, 2.0], [110.0, 9.0]]).unwrap_err().to_string().contains("outside"));
        assert!(s.bored(0, 0.0).is_err() && s.bored(0, 300.0).unwrap().section(0.0, 48).is_err() && s.joined(false).is_err() && s.section(2.0, 48).is_err());
        let text = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Sketch>(&text).unwrap(), r);
    }

    #[test]
    fn a_large_outline_is_worked_out_in_time() {
        let n = MOST;
        let mut s = Sketch { points: (0..n).map(|i| { let a = TAU * i as f64 / n as f64; [50.0 * a.cos(), 50.0 * a.sin()] }).collect(), closed: true, ..Sketch::default() };
        s.rules = (1..n).map(|i| Equal { line: i, to: 0 }).collect();
        let t = std::time::Instant::now();
        let s = s.with(Length { line: 0, mm: 2.0 }).unwrap();
        assert!((s.length(77) - 2.0).abs() < 1e-5);
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
    }
}
