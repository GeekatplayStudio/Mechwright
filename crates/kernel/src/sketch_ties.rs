//! Outlines that go along with the outline of another part: single corners
//! and lines, or the whole of it with the same gap all round.

use serde::{Deserialize, Serialize};

use super::{MOST_BENT, Rule, SHORT, Sketch, bad, cross, dot, long, sub};
use crate::Result;
use crate::profile::Pt;
use crate::scene::Id;

/// Two directions that differ by less than this run into each other.
const STRAIGHT: f64 = 1e-5;
/// Closer than this is the same place, mm.
const SAME: f64 = 1e-6;

/// The outline of another part, as this one sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Other {
    pub part: Id,
    /// Which piece of that part, when it is a combined one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub piece: Vec<usize>,
    /// Where its X, its Y and its zero point are in this outline. This stays
    /// as it was when they were tied, so that either part can be moved away.
    pub map: [Pt; 3],
    /// How it was when this one followed it last, in the places of this one.
    pub seen: Sketch,
    /// Set when all of it is followed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whole: Option<Whole>,
}

/// How an outline is followed all round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Whole {
    /// How far outside it this one runs, mm; less than 0 is inside. For a
    /// wall this is its middle line.
    pub mm: f64,
    /// Its round holes are followed too.
    pub holes: bool,
    pub cutouts: bool,
}

fn through(map: &[Pt; 3], p: Pt) -> Pt {
    [0, 1].map(|k| map[0][k] * p[0] + map[1][k] * p[1] + map[2][k])
}

/// An outline in the places of another one, without what it keeps to.
pub fn seen_through(s: &Sketch, map: &[Pt; 3]) -> Sketch {
    let turned = cross(map[0], map[1]).signum();
    Sketch {
        points: s.points.iter().map(|p| through(map, *p)).collect(),
        closed: s.closed,
        bends: s.bends.iter().map(|b| (b.0, b.1 * turned)).collect(),
        rounds: s.rounds.clone(),
        cutouts: s.cutouts.clone(),
        holes: s.holes.clone(),
        ..Sketch::default()
    }
}

/// A line moved outward: straight on, or around a middle.
enum Edge {
    Straight { from: Pt, out: Pt },
    Round { middle: Pt, radius: f64, out: f64 },
}

impl Edge {
    /// How far outside it a point is.
    fn off(&self, p: Pt) -> f64 {
        match self {
            Edge::Straight { from, out } => dot(sub(p, *from), *out),
            Edge::Round { middle, radius, out } => (long(sub(p, *middle)) - radius) * out,
        }
    }

    fn outward(&self, p: Pt) -> Pt {
        match self {
            Edge::Straight { out, .. } => *out,
            Edge::Round { middle, out, .. } => {
                let (d, l) = (sub(p, *middle), long(sub(p, *middle)).max(1e-12));
                [d[0] / l * out, d[1] / l * out]
            }
        }
    }
}

impl Sketch {
    /// The same form, whatever its sizes are.
    fn is_like(&self, other: &Sketch) -> bool {
        self.points.len() == other.points.len() && self.closed == other.closed && self.cutouts == other.cutouts && self.holes.len() == other.holes.len()
    }

    pub(crate) fn is_at(&self, other: &Sketch) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let pairs = |a: &[(usize, f64)], b: &[(usize, f64)]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && near(a.1, b.1));
        self.is_like(other) && self.points.iter().flatten().zip(other.points.iter().flatten()).all(|(a, b)| near(*a, *b)) && pairs(&self.bends, &other.bends) && pairs(&self.rounds, &other.rounds) && self.holes.iter().zip(&other.holes).all(|(a, b)| near(*a, *b))
    }

    /// 1 when the outside is to the right of the line. An open line has
    /// none: its right is taken for it.
    fn right_is_out(&self, line: usize) -> f64 {
        if self.closed && self.area(line) < 0.0 { -1.0 } else { 1.0 }
    }

    /// A line moved outward by so much. `None` when an arc would shrink to
    /// nothing.
    fn edge(&self, line: usize, mm: f64) -> Option<Edge> {
        let [a, b] = self.ends(line).map(|c| self.points[c]);
        let (d, l) = (sub(b, a), long(sub(b, a)).max(1e-12));
        let out = self.right_is_out(line);
        let right = [d[1] / l, -d[0] / l];
        let bend = self.bend(line);
        if bend == 0.0 {
            return Some(Edge::Straight { from: [0, 1].map(|k| a[k] + right[k] * out * mm), out: right.map(|v| v * out) });
        }
        // The middle is to the left of a line that turns to the left.
        let back = l / (2.0 * (bend.to_radians() / 2.0).tan());
        let middle = [0, 1].map(|k| (a[k] + b[k]) / 2.0 - right[k] * back);
        let out = out * bend.signum();
        let radius = self.bow(line)? + mm * out;
        (radius > SHORT).then_some(Edge::Round { middle, radius, out })
    }

    /// The direction a line has at its start or its end.
    fn heading(&self, line: usize, end: bool) -> Pt {
        let d = self.way(line);
        let l = long(d).max(1e-12);
        let turn = self.bend(line).to_radians() / if end { 2.0 } else { -2.0 };
        let (s, c) = turn.sin_cos();
        [(d[0] * c - d[1] * s) / l, (d[0] * s + d[1] * c) / l]
    }

    /// Where a corner goes when both its lines are moved outward by so much.
    /// The middle of a hole stays.
    pub(super) fn outward_of(&self, c: usize, mm: f64) -> Option<Pt> {
        let p = *self.points.get(c)?;
        if mm == 0.0 || c >= self.corners() {
            return Some(p);
        }
        let (first, last) = (!self.closed && c == 0, !self.closed && c + 1 == self.corners());
        let lines = [(!first).then(|| self.before(c)), (!last).then_some(c)];
        let (Some(a), Some(b)) = (lines[0], lines[1]) else {
            let line = lines[0].or(lines[1])?;
            let out = self.edge(line, mm)?.outward(p);
            return Some([0, 1].map(|k| p[k] + out[k] * mm));
        };
        let (ea, eb) = (self.edge(a, mm)?, self.edge(b, mm)?);
        let (ta, tb) = (self.heading(a, true), self.heading(b, false));
        if cross(ta, tb).abs() < STRAIGHT && dot(ta, tb) > 0.0 {
            let out = [ta[1], -ta[0]].map(|v| v * self.right_is_out(a));
            return Some([0, 1].map(|k| p[k] + out[k] * mm));
        }
        // Where both cross, looked for from the corner.
        let mut q = p;
        for _ in 0..40 {
            let (fa, fb) = (ea.off(q), eb.off(q));
            if fa.abs().max(fb.abs()) < 1e-10 {
                // Far out at a sharp corner, but not at another crossing.
                return Some(q);
            }
            let (na, nb) = (ea.outward(q), eb.outward(q));
            let d = cross(na, nb);
            if d.abs() < 1e-9 {
                return None;
            }
            let step = [(fa * nb[1] - fb * na[1]) / d, (fb * na[0] - fa * nb[0]) / d];
            q = sub(q, step);
        }
        None
    }

    /// The corners, bends and roundings of one ring that is moved outward by
    /// so much all round, counted from its first corner.
    #[allow(clippy::type_complexity)]
    fn grown(&self, ring: std::ops::Range<usize>, mm: f64) -> Option<(Vec<Pt>, Vec<(usize, f64)>, Vec<(usize, f64)>)> {
        let points = ring.clone().map(|c| self.outward_of(c, mm)).collect::<Option<Vec<Pt>>>()?;
        let (mut bends, mut rounds) = (Vec::new(), Vec::new());
        for l in ring.clone() {
            let [a, b] = self.ends(l).map(|c| points[c - ring.start]);
            // What turned over is past the middle.
            if dot(self.way(l), sub(b, a)) <= 0.0 {
                return None;
            }
            let at = l - ring.start;
            if self.bend(l) != 0.0 {
                bends.push((at, self.bend_between(l, mm, a, b)?));
            }
            // The rounding keeps its middle.
            let r = self.radius(l);
            if r > 0.0 {
                let outside = cross(self.heading(self.before(l), true), self.heading(l, false)) * self.right_is_out(l) > 0.0;
                let r = r + if outside { mm } else { -mm };
                if r > SHORT {
                    rounds.push((at, r));
                }
            }
        }
        Some((points, bends, rounds))
    }

    /// The outside of a closed wall that is `width` wide along this line.
    pub(crate) fn outside_of_wall(&self, width: f64) -> Option<Sketch> {
        let (points, bends, rounds) = self.grown(0..self.corners(), width / 2.0)?;
        Some(Sketch { points, closed: true, bends, rounds, ..Sketch::default() })
    }

    /// By how much an arc is bent between two places on it, when it was
    /// moved outward.
    fn bend_between(&self, line: usize, mm: f64, a: Pt, b: Pt) -> Option<f64> {
        let Edge::Round { middle, .. } = self.edge(line, mm)? else { return Some(0.0) };
        let (u, v) = (sub(a, middle), sub(b, middle));
        let turn = cross(u, v).atan2(dot(u, v)).to_degrees();
        let was = self.bend(line);
        let turn = [turn - 360.0, turn, turn + 360.0].into_iter().filter(|t| t * was > 0.0).min_by(|a, b| (a - was).abs().total_cmp(&(b - was).abs()))?;
        (turn.abs() <= MOST_BENT).then_some(turn)
    }

    /// How far a line runs outside a line of another outline, on average.
    pub fn outside(&self, line: usize, other: &Other, of: usize) -> Option<f64> {
        let e = other.seen.edge(of, 0.0)?;
        let [a, b] = self.ends(line).map(|c| e.off(self.points[c]));
        Some(if self.bend(line) == 0.0 { (a + b) / 2.0 } else { e.off(self.half(line)) })
    }

    pub(super) fn other(&self, part: Id) -> Option<&Other> {
        self.others.iter().find(|o| o.part == part)
    }

    /// How far a corner or a line is from where its tie wants it.
    pub(super) fn off_tie(&self, rule: &Rule) -> [f64; 3] {
        let none = [0.0; 3];
        match *rule {
            Rule::Over { corner, part, of, mm } => self.other(part).and_then(|o| o.seen.outward_of(of, mm)).map_or(none, |to| {
                let d = sub(self.points[corner], to);
                [d[0], d[1], 0.0]
            }),
            Rule::Along { line, part, of, mm } => self.other(part).and_then(|o| o.seen.edge(of, mm)).map_or(none, |e| {
                let [a, b] = self.ends(line).map(|c| e.off(self.points[c]));
                [a, b, if matches!(e, Edge::Round { .. }) { e.off(self.half(line)) } else { 0.0 }]
            }),
            _ => none,
        }
    }

    pub(super) fn check_tie(&self, rule: &Rule) -> Result<()> {
        let (Rule::Over { part, of, mm, .. } | Rule::Along { part, of, mm, .. }) = *rule else { return Ok(()) };
        let seen = &self.other(part).ok_or_else(|| bad("an outline is tied to another part with `change_sketch`, once it is there"))?.seen;
        if !(mm.abs() < 1e5) {
            return Err(bad("a distance is out of reach"));
        }
        match *rule {
            Rule::Over { .. } if of >= seen.points.len() => return Err(bad(format!("the other outline has no corner {of}; they count from 0 to {}", seen.points.len() - 1))),
            Rule::Over { .. } if mm != 0.0 && of >= seen.corners() => return Err(bad("nothing is outside or inside the middle of a hole: leave out `mm`")),
            Rule::Along { .. } if of >= seen.lines() => return Err(bad(format!("the other outline has no line {of}; they count from 0 to {}", seen.lines() - 1))),
            Rule::Along { line, .. } if (self.bend(line) == 0.0) != (seen.bend(of) == 0.0) => return Err(bad("only a straight line runs along a straight one, and an arc along an arc")),
            _ => {}
        }
        let there = if matches!(rule, Rule::Over { .. }) { seen.outward_of(of, mm).is_some() } else { seen.edge(of, mm).is_some() };
        if there { Ok(()) } else { Err(bad("the other outline cannot be followed that far inside or outside")) }
    }

    /// The outline that all of this one follows: which of `others`, how many
    /// corners it has outside, and how many cutouts and holes come along.
    fn followed(&self) -> Option<(usize, usize, usize, usize)> {
        let k = self.others.iter().position(|o| o.whole.is_some())?;
        let o = &self.others[k];
        let w = o.whole?;
        Some((k, o.seen.rings()[0].len(), if w.cutouts { o.seen.cutouts.len() } else { 0 }, if w.holes { o.seen.holes.len() } else { 0 }))
    }

    /// Whether a corner comes from the outline that is followed as a whole.
    /// A line does when its first corner does.
    pub fn is_followed(&self, c: usize) -> bool {
        self.followed().is_some_and(|(_, outer, cuts, holes)| match (self.hole(c), self.cutout(c)) {
            (Some(h), _) => h < holes,
            (_, Some(i)) => i < cuts,
            _ => c < outer,
        })
    }

    /// Whether a rule only says that the whole is followed.
    pub fn is_of_whole(&self, rule: &Rule) -> bool {
        let Some((k, ..)) = self.followed() else { return false };
        match *rule {
            Rule::Over { corner: c, part, .. } | Rule::Along { line: c, part, .. } => part == self.others[k].part && self.is_followed(c),
            _ => false,
        }
    }

    /// Changes that the next look at the other outline would undo are
    /// refused.
    pub(super) fn only_own(&self, c: usize) -> Result<()> {
        if self.is_followed(c) { Err(bad("this follows the outline of another part: change it there, or let it go first")) } else { Ok(()) }
    }

    /// Every rule that holds on to something that is where it was goes along
    /// when the other outline has more or fewer corners than before.
    fn found_again(&mut self, k: usize, now: &Sketch) {
        let (part, old) = (self.others[k].part, &self.others[k].seen);
        if old.is_like(now) {
            return;
        }
        let same = |a: Pt, b: Pt| long(sub(a, b)) < SAME;
        let corner = |of: usize| {
            let p = old.points[of];
            let all = if of >= old.corners() { now.corners()..now.points.len() } else { 0..now.corners() };
            all.into_iter().find(|c| same(now.points[*c], p))
        };
        // A line that got a corner is still there as two halves.
        let line = |of: usize| {
            let e = old.edge(of, 0.0)?;
            let [a, b] = old.ends(of).map(|c| old.points[c]);
            (0..now.lines()).find(|l| {
                let ends = now.ends(*l).map(|c| now.points[c]);
                (now.bend(*l) == 0.0) == (old.bend(of) == 0.0) && ends.iter().all(|p| e.off(*p).abs() < SAME) && e.off(now.half(*l)).abs() < SAME && ends.iter().any(|p| same(*p, a) || same(*p, b))
            })
        };
        let mut rules = std::mem::take(&mut self.rules);
        rules.retain_mut(|r| match r {
            Rule::Over { part: p, of, .. } if *p == part => corner(*of).is_some_and(|c| {
                *of = c;
                true
            }),
            Rule::Along { part: p, of, .. } if *p == part => line(*of).is_some_and(|l| {
                *of = l;
                true
            }),
            _ => true,
        });
        self.rules = rules;
    }

    /// This outline after the other one, `others[k]`, has become `now`.
    pub(crate) fn renewed(&self, k: usize, now: Sketch) -> Result<Sketch> {
        if let Some(w) = self.others[k].whole {
            let had = self.followed().map_or((0, 0), |f| (f.2, f.3));
            return self.rebuilt(k, now, w, had);
        }
        let mut next = self.clone();
        let old = &self.others[k].seen;
        if !old.is_like(&now) || old.bends.len() != now.bends.len() {
            next.found_again(k, &now);
            next.others[k].seen = now;
            return next.solved();
        }
        // In steps, so that nothing turns inside out on the way.
        let far = old.points.iter().zip(&now.points).map(|(a, b)| long(sub(*a, *b))).fold(0.0, f64::max);
        let steps = (far / (0.1 * self.size())).ceil().clamp(1.0, 60.0) as usize;
        for i in 1..=steps {
            let t = i as f64 / steps as f64;
            let mut seen = now.clone();
            if i < steps {
                seen.points.iter_mut().zip(&old.points).for_each(|(p, was)| *p = [0, 1].map(|k| was[k] + (p[k] - was[k]) * t));
                seen.bends.iter_mut().zip(&old.bends).for_each(|(b, was)| b.1 = was.1 + (b.1 - was.1) * t);
            }
            next.others[k].seen = seen;
            next.check()?;
            next.settle(&[])?;
        }
        next.sound()?;
        Ok(next)
    }

    /// With the outside of another outline all round, and what is its own
    /// inside. `had` is how many cutouts and holes came along before.
    fn rebuilt(&self, k: usize, now: Sketch, w: Whole, had: (usize, usize)) -> Result<Sketch> {
        if !self.closed || !now.closed {
            return Err(bad("only a closed outline can be followed as a whole"));
        }
        let far = || bad("the other outline cannot be followed that far inside or outside");
        let mut base = self.clone();
        base.found_again(k, &now);
        let part = self.others[k].part;
        let (rings, others) = (self.rings(), now.rings());
        let cuts = if w.cutouts { now.cutouts.len() } else { 0 };
        let holes = if w.holes { now.holes.len() } else { 0 };

        // Where each corner goes that is there already.
        let mut to: Vec<Option<usize>> = vec![None; self.points.len()];
        let mut next = Sketch { points: Vec::new(), cutouts: Vec::new(), holes: Vec::new(), bends: Vec::new(), rounds: Vec::new(), ..base.clone() };
        next.others[k].whole = Some(w);
        for (i, ring) in others.iter().take(1 + cuts).enumerate() {
            let mm = if i == 0 { w.mm } else { 0.0 };
            let first = next.points.len();
            if i > 0 {
                next.cutouts.push(first);
            }
            let was = if i == 0 { Some(&rings[0]) } else if i <= had.0 { rings.get(i) } else { None };
            if let Some(was) = was.filter(|r| r.len() == ring.len()) {
                was.clone().enumerate().for_each(|(n, c)| to[c] = Some(first + n));
            }
            let (points, bends, rounds) = now.grown(ring.clone(), mm).ok_or_else(far)?;
            next.points.extend(points);
            next.bends.extend(bends.into_iter().map(|b| (first + b.0, b.1)));
            next.rounds.extend(rounds.into_iter().map(|r| (first + r.0, r.1)));
        }
        for ring in rings.iter().skip(1 + had.0) {
            let first = next.points.len();
            next.cutouts.push(first);
            next.points.extend_from_slice(&self.points[ring.clone()]);
            ring.clone().enumerate().for_each(|(n, c)| to[c] = Some(first + n));
        }
        for h in 0..holes {
            if h < had.1 {
                to[self.corners() + h] = Some(next.points.len());
            }
            next.points.push(now.points[now.corners() + h]);
            next.holes.push(now.holes[h]);
        }
        for h in had.1..self.holes.len() {
            to[self.corners() + h] = Some(next.points.len());
            next.points.push(self.points[self.corners() + h]);
            next.holes.push(self.holes[h]);
        }
        // What was bent and rounded of its own.
        let own = |c: usize| c >= rings.get(1 + had.0).map_or(usize::MAX, |r| r.start) && c < self.corners();
        let moved = |all: &[(usize, f64)]| all.iter().filter(|x| own(x.0)).filter_map(|x| Some((to[x.0]?, x.1))).collect::<Vec<_>>();
        next.bends.extend(moved(&self.bends));
        next.rounds.extend(moved(&self.rounds));
        next.rounds.sort_by_key(|r| r.0);

        next.others[k].seen = now;
        let gone = |l: &[usize], c: &[usize]| l.iter().chain(c).any(|i| to[*i].is_none());
        let place = |i: usize| to[i].unwrap_or(0);
        next.rules.retain(|r| {
            let (l, c) = r.about();
            !gone(&l, &c)
        });
        next.rules.iter_mut().for_each(|r| r.renumber(place, place));
        next.renumber_follows(gone, place, place);
        // What is said only of what is followed is settled by that.
        let rules = std::mem::take(&mut next.rules);
        next.rules = rules.into_iter().filter(|r| {
            let (l, c) = r.about();
            !l.iter().chain(&c).all(|i| next.is_followed(*i))
        }).collect();
        let (corners, seen) = (next.corners(), next.others[k].seen.corners());
        for c in (0..next.points.len()).filter(|c| next.is_followed(*c)).collect::<Vec<_>>() {
            let of = if c >= corners { c - corners + seen } else { c };
            let mm = if c < others[0].len() { w.mm } else { 0.0 };
            next.rules.push(Rule::Over { corner: c, part, of, mm });
            if c < corners && next.bend(c) != 0.0 {
                next.rules.push(Rule::Along { line: c, part, of, mm });
            }
        }
        next.solved()
    }

    /// Look at another outline as well. One that is known already stays as
    /// it was seen first.
    pub fn with_other(&self, other: Other) -> Result<Sketch> {
        let mut next = self.clone();
        match next.others.iter().find(|o| o.part == other.part) {
            Some(o) if o.piece == other.piece => {}
            Some(_) => return Err(bad("this outline is tied to another piece of that part already")),
            None => next.others.push(other),
        }
        Ok(next)
    }

    /// Follow another outline all round, in place of the outside there is.
    pub fn following_all(&self, part: Id, whole: Whole) -> Result<Sketch> {
        if !(whole.mm.abs() < 1e5) {
            return Err(bad("a distance is out of reach"));
        }
        let k = self.others.iter().position(|o| o.part == part).ok_or_else(|| bad(format!("this outline is not tied to part {part}")))?;
        let had = match self.followed() {
            Some((old, _, cuts, holes)) if old == k => (cuts, holes),
            Some(_) => return Err(bad("this outline follows another one already: let it go first")),
            None => (0, 0),
        };
        self.rebuilt(k, self.others[k].seen.clone(), whole, had)
    }

    /// No longer following a part, all round or with single corners. All
    /// stays where it is.
    pub fn untied(&self, part: Option<Id>) -> Sketch {
        let mut next = self.clone();
        let of = |p: Id| part.is_none_or(|x| x == p);
        next.rules.retain(|r| !matches!(r, Rule::Over { part, .. } | Rule::Along { part, .. } if of(*part)));
        next.others.retain(|o| !of(o.part));
        next
    }

    /// Only what is followed all round is let go; single ties stay.
    pub fn let_whole_go(&self) -> Sketch {
        let mut next = self.clone();
        next.rules.retain(|r| !self.is_of_whole(r));
        next.others.iter_mut().for_each(|o| o.whole = None);
        next
    }

    /// Outlines that nothing holds on to are forgotten.
    pub(super) fn forget_others(&mut self) {
        let rules = &self.rules;
        self.others.retain(|o| o.whole.is_some() || rules.iter().any(|r| matches!(r, Rule::Over { part, .. } | Rule::Along { part, .. } if *part == o.part)));
    }

    /// The other part has another number now.
    pub(crate) fn rename_other(&mut self, from: Id, to: Id, piece: Vec<usize>) {
        for o in self.others.iter_mut().filter(|o| o.part == from) {
            o.part = to;
            o.piece = piece.clone();
        }
        for r in &mut self.rules {
            if let Rule::Over { part, .. } | Rule::Along { part, .. } = r && *part == from {
                *part = to;
            }
        }
    }
}
