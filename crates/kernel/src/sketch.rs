//! Drawn outlines with rules: this line is level, those two are equal, that
//! corner has 60 degrees. Whatever is changed, the rest gives way as little
//! as it can so that all rules still hold.

use std::f64::consts::{PI, TAU};

use serde::{Deserialize, Serialize};

use crate::profile::{Profile, Pt};
use crate::shape::Shape;
use crate::{KernelError, Result};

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
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sketch {
    pub points: Vec<Pt>,
    /// The last corner is joined to the first.
    pub closed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    /// Corners that are rounded: which, and the radius in mm.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<(usize, f64)>,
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
            Level { line } | Upright { line } | Length { line, .. } => (vec![line], vec![]),
            Parallel { line, to } | Square { line, to } | Equal { line, to } | Angle { line, to, .. } => (vec![line, to], vec![]),
            Place { corner, .. } => (vec![], vec![corner]),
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
        same(self, old) && (way(self) && way(old) || between(self) && between(old) || std::mem::discriminant(self) == std::mem::discriminant(old))
    }

    fn with(mut self, v: f64) -> Rule {
        match &mut self {
            Rule::Length { mm, .. } | Rule::Distance { mm, .. } | Rule::Offset { mm, .. } => *mm = v,
            Rule::Angle { degrees, .. } => *degrees = v,
            _ => {}
        }
        self
    }

    /// The number it asks for.
    pub fn number(&self) -> Option<f64> {
        match self {
            Rule::Length { mm, .. } | Rule::Distance { mm, .. } | Rule::Offset { mm, .. } => Some(*mm),
            Rule::Angle { degrees, .. } => Some(*degrees),
            _ => None,
        }
    }
}

impl Sketch {
    pub fn lines(&self) -> usize {
        let n = self.points.len();
        if self.closed { n } else { n.saturating_sub(1) }
    }

    /// The two corners of a line.
    pub fn ends(&self, line: usize) -> [usize; 2] {
        [line, (line + 1) % self.points.len().max(1)]
    }

    fn way(&self, line: usize) -> Pt {
        let [a, b] = self.ends(line);
        sub(self.points[b], self.points[a])
    }

    pub fn length(&self, line: usize) -> f64 {
        long(self.way(line))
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

    /// How far a rule is from being kept, in mm: one number, or two for a place.
    fn off(&self, rule: &Rule) -> [f64; 2] {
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
            Rule::Equal { line, to } => self.length(line) - self.length(to),
            Rule::Length { line, mm } => self.length(line) - mm,
            Rule::Angle { line, to, degrees } => {
                let (c, d, l) = pair(line, to);
                let turn = if self.shared(line, to).is_some() { 180.0 - degrees } else { degrees }.to_radians();
                // To the side it turns to already.
                let off = c.atan2(d) - if c < 0.0 { -turn } else { turn };
                ((off + PI).rem_euclid(TAU) - PI) * l
            }
            Rule::Place { corner, at } => return sub(self.points[corner], at),
            Rule::Distance { corner, to, mm } => long(sub(self.points[to], self.points[corner])) - mm,
            Rule::Offset { corner, line, mm } => self.offset(corner, line) - mm,
        };
        [one, 0.0]
    }

    /// How each rule changes when a corner moves: one row for each number.
    fn slopes(&self) -> Vec<(f64, Vec<(usize, f64)>)> {
        let h = self.size() * 1e-6;
        let mut rows = Vec::new();
        let mut moved = self.clone();
        for rule in &self.rules {
            let (lines, mut corners) = rule.about();
            corners.extend(lines.into_iter().flat_map(|l| self.ends(l)));
            corners.sort_unstable();
            corners.dedup();
            let now = self.off(rule);
            let mut row = [Vec::new(), Vec::new()];
            for c in corners {
                for k in 0..2 {
                    let was = moved.points[c][k];
                    moved.points[c][k] = was + h;
                    let more = moved.off(rule);
                    moved.points[c][k] = was - h;
                    let less = moved.off(rule);
                    moved.points[c][k] = was;
                    for (i, row) in row.iter_mut().enumerate() {
                        let d = (more[i] - less[i]) / (2.0 * h);
                        // An angle that jumps over the half turn says nothing.
                        if d.abs() > 1e-9 && d.abs() < 1e6 {
                            row.push((2 * c + k, d));
                        }
                    }
                }
            }
            let [a, b] = row;
            rows.push((now[0], a));
            if matches!(rule, Rule::Place { .. }) {
                rows.push((now[1], b));
            }
        }
        rows
    }

    fn worst(&self) -> f64 {
        self.rules.iter().flat_map(|r| self.off(r)).map(f64::abs).fold(0.0, f64::max)
    }

    /// Move the corners as little as it takes for every rule to hold.
    /// `stay` are those that should move least.
    fn settle(&mut self, stay: &[usize]) -> Result<()> {
        let weight = |v: usize| if stay.contains(&(v / 2)) { 1e-4 } else { 1.0 };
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
            let mut step = vec![0.0; 2 * self.points.len()];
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
            let from = self.points.clone();
            let mut better = false;
            for _ in 0..12 {
                for (i, p) in self.points.iter_mut().enumerate() {
                    *p = [from[i][0] + part * step[2 * i], from[i][1] + part * step[2 * i + 1]];
                }
                if self.worst() < worst {
                    better = true;
                    break;
                }
                part *= 0.5;
            }
            if !better {
                self.points = from;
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
        if n < if self.closed { 3 } else { 2 } {
            return Err(bad(if self.closed { "an outline needs at least 3 points" } else { "a wall needs at least 2 points" }));
        }
        if n > MOST {
            return Err(bad(format!("rules work for outlines of up to {MOST} corners; this one has {n}")));
        }
        if !self.points.iter().flatten().all(|c| c.is_finite() && c.abs() < 1e6) {
            return Err(bad("a corner is out of reach"));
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
            match *r {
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
        let n = self.lines();
        if self.closed {
            let crossing = (0..n).any(|i| (i + 2..n).filter(|j| (j + 1) % n != i).any(|j| {
                let ([a, b], [c, d]) = (self.ends(i).map(|k| self.points[k]), self.ends(j).map(|k| self.points[k]));
                let side = |a: Pt, b: Pt, c: Pt| cross(sub(b, a), sub(c, a));
                side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
            }));
            if crossing {
                return Err(bad("the outline would cross itself"));
            }
        }
        self.trimmed().map(|_| ())
    }

    /// With one more rule, or another number in one that is there already.
    pub fn with(&self, rule: Rule) -> Result<Sketch> {
        let mut next = self.clone();
        next.rules.retain(|r| !rule.replaces(r));
        next.rules.push(rule);
        next.check()?;
        let last = next.rules.len() - 1;
        // A large change goes in small steps, so that nothing turns over.
        let steps = match (self.now(&rule), rule.number()) {
            (Some(a), Some(b)) => {
                let usual = if matches!(rule, Rule::Angle { .. }) { 10.0 } else { 0.1 * self.size() };
                ((b - a).abs() / usual).ceil().clamp(1.0, 60.0) as usize
            }
            _ => 1,
        };
        for i in 1..=steps {
            if let (Some(a), Some(b)) = (self.now(&rule), rule.number()) {
                next.rules[last] = rule.with(a + (b - a) * i as f64 / steps as f64);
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
        let which: Vec<usize> = to.iter().map(|t| t.0).collect();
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

    pub fn radius(&self, corner: usize) -> f64 {
        self.rounds.iter().find(|r| r.0 == corner).map_or(0.0, |r| r.1)
    }

    /// With a corner rounded, or sharp again with 0.
    pub fn rounded(&self, corner: usize, radius: f64) -> Result<Sketch> {
        if corner >= self.points.len() || !self.closed && (corner == 0 || corner + 1 == self.points.len()) {
            return Err(bad("only a corner between two lines can be rounded"));
        }
        if !(radius >= 0.0 && radius < 1e5) {
            return Err(bad("a radius must not be less than 0"));
        }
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
        let [a, b] = self.ends(line).map(|c| self.points[c]);
        let mut next = self.clone();
        next.points.insert(line + 1, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
        let l = |i: usize| i + usize::from(i > line);
        // What was said about the length of the line is no longer meant.
        next.rules.retain(|r| !matches!(r, Rule::Length { line: a, .. } if *a == line) && !matches!(r, Rule::Equal { line: a, to: b } if *a == line || *b == line));
        next.rules.iter_mut().for_each(|r| r.renumber(l, |c| c + usize::from(c > line)));
        // Its direction is: both halves keep it.
        for r in self.rules.clone() {
            match r {
                Rule::Level { line: a } if a == line => next.rules.push(Rule::Level { line: line + 1 }),
                Rule::Upright { line: a } if a == line => next.rules.push(Rule::Upright { line: line + 1 }),
                _ => {}
            }
        }
        next.rounds.iter_mut().for_each(|r| r.0 += usize::from(r.0 > line));
        next.solved()
    }

    /// Without a corner. Rules about it and the lines it ended go with it.
    pub fn without(&self, corner: usize) -> Result<Sketch> {
        let n = self.points.len();
        if corner >= n {
            return Err(bad(format!("there is no corner {corner}")));
        }
        let before = if corner == 0 { n - 1 } else { corner - 1 };
        let mut next = self.clone();
        next.points.remove(corner);
        next.rules.retain(|r| {
            let (lines, corners) = r.about();
            !corners.contains(&corner) && !lines.contains(&corner) && !lines.contains(&before)
        });
        let down = |i: usize| i - usize::from(i > corner);
        next.rules.iter_mut().for_each(|r| r.renumber(down, down));
        next.rounds.retain(|r| r.0 != corner);
        next.rounds.iter_mut().for_each(|r| r.0 = down(r.0));
        next.solved()
    }

    /// With its last corner joined to the first, or not.
    pub fn joined(&self, closed: bool) -> Result<Sketch> {
        let mut next = Sketch { closed, ..self.clone() };
        if !closed {
            let end = self.points.len() - 1;
            next.rules.retain(|r| !r.about().0.contains(&end));
            next.rounds.retain(|r| r.0 != 0 && r.0 != end);
        }
        next.solved()
    }

    /// How many sizes can still change when no rule is broken. Where the
    /// whole stands and how it is turned does not count.
    pub fn free(&self) -> usize {
        let n = self.points.len();
        let rows: Vec<Vec<f64>> = self.slopes().into_iter().map(|(_, r)| {
            let mut row = vec![0.0; 2 * n];
            r.into_iter().for_each(|(v, d)| row[v] += d);
            row
        }).collect();
        let size = self.size();
        let [cx, cy] = [0, 1].map(|k| self.points.iter().map(|p| p[k]).sum::<f64>() / n as f64);
        // Pushing the whole along X and Y and turning it, as far as the rules
        // leave that open.
        let whole = |v: usize, k: usize| match k {
            2 if v % 2 == 0 => -(self.points[v / 2][1] - cy) / size,
            2 => (self.points[v / 2][0] - cx) / size,
            _ => f64::from(u8::from(v % 2 == k)),
        };
        let held: Vec<Vec<f64>> = rows.iter().map(|r| (0..3).map(|k| r.iter().enumerate().map(|(v, d)| d * whole(v, k)).sum()).collect()).collect();
        (2 * n).saturating_sub(rank(rows) + 3 - rank(held))
    }

    /// For each corner how much of both its lines the rounding takes.
    fn trimmed(&self) -> Result<Vec<f64>> {
        let n = self.points.len();
        let mut trim = vec![0.0; n];
        for &(c, r) in &self.rounds {
            if c >= n || !self.closed && (c == 0 || c + 1 == n) {
                return Err(bad("only a corner between two lines can be rounded"));
            }
            let (p, q) = (self.way((c + n - 1) % n), self.way(c));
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

    /// The outline with its corners rounded. `segs` is the number of pieces
    /// of a full circle.
    pub fn drawn(&self, segs: u32) -> Result<Vec<Pt>> {
        let trim = self.trimmed()?;
        let n = self.points.len();
        let mut out = Vec::new();
        for (c, p) in self.points.iter().enumerate() {
            let r = self.radius(c);
            if r <= 0.0 || trim[c] < 1e-9 {
                out.push(*p);
                continue;
            }
            let (a, b) = (self.way((c + n - 1) % n), self.way(c));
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
        Ok(out)
    }

    /// The plain outline it stands for: filled, or a wall when it has a width.
    pub fn profile(&self, width: f64, segs: u32) -> Result<Profile> {
        let points = self.drawn(segs)?;
        Ok(if width > 0.0 { Profile::Path { points, width, closed: self.closed } } else { Profile::Polygon { points } })
    }
}

impl Rule {
    fn renumber(&mut self, lines: impl Fn(usize) -> usize, corners: impl Fn(usize) -> usize) {
        use Rule::*;
        match self {
            Level { line } | Upright { line } | Length { line, .. } => *line = lines(*line),
            Parallel { line, to } | Square { line, to } | Equal { line, to } | Angle { line, to, .. } => (*line, *to) = (lines(*line), lines(*to)),
            Place { corner, .. } => *corner = corners(*corner),
            Distance { corner, to, .. } => (*corner, *to) = (corners(*corner), corners(*to)),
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
pub fn profile(s: Sketch, width: f64) -> Profile {
    match s {
        Sketch { points, closed, rules, rounds } if rules.is_empty() && rounds.is_empty() => if width > 0.0 { Profile::Path { points, width, closed } } else { Profile::Polygon { points } },
        sketch => Profile::Sketch { sketch, width },
    }
}

/// Give an extruded part another outline.
pub fn put(shape: &mut Shape, s: Sketch, width: f64) {
    if let Shape::Extrude { profile: old, .. } = shape {
        *old = profile(s, width);
    }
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
