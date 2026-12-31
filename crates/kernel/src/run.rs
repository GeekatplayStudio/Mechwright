//! Does a mechanism run, how fast and for how long? A spring, a weight or a
//! motor pushes one joint; everything linked to it follows. What the push
//! gives goes into speed, up against gravity, and into friction.
//!
//! Everything hangs on the position of one leading joint, so the way is cut
//! into small steps and for each the books are balanced: the energy of
//! motion after a step is what makes the work put in equal to the work used.
//! What a gear passes on is followed from the last one back to the first, so
//! that the friction of each pair counts for all that goes through it.
//!
//! Units: mm, g, s, N, and N·mm for energy (a thousandth of a joule).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use glam::{DMat3, DMat4, DVec3};

use crate::scene::{Document, Id, Joint, JointKind};
use crate::spring_work::Known;
use crate::{KernelError, Result, TriMesh};

/// g·mm²/s² in N·mm.
const ENERGY: f64 = 1e-6;
/// m/s² times g in N.
const GRAVITY: f64 = 9.81e-3;
/// Rolling of small printed wheels on a table: push against weight.
pub const ROLLING: f64 = 0.03;
/// Friction the losses in gears are given for (see `gear_loads`).
const GEARS_AT: f64 = 0.3;
/// The slope of a cam where it does most of its work.
const SLOPE_DEG: f64 = 30.0;
/// A follower that goes to and fro this often in a turn of what moves it is
/// knocked, not led: the anchor of a clockwork.
const KNOCKED: usize = 6;
/// Radius of a bearing that was not found, mm.
const USUAL_BEARING: f64 = 3.0;
const MOST_STEPS: usize = 600_000;

/// The weight of a part and where it is, in the part's own axes.
#[derive(Clone, Debug)]
pub struct Weighed {
    pub part: Id,
    pub grams: f64,
    pub middle: DVec3,
    /// g·mm² about the middle.
    pub inertia: DMat3,
    pub mesh: Arc<TriMesh>,
}

impl Weighed {
    /// `grams` spread evenly over the solid.
    pub fn new(part: Id, mesh: Arc<TriMesh>, grams: f64) -> Weighed {
        let (mut volume, mut first, mut second) = (0.0, DVec3::ZERO, DMat3::ZERO);
        // Seen from near the part, so that no digits are lost.
        let near = mesh.positions.first().map_or(DVec3::ZERO, |p| DVec3::from_array(*p));
        for t in &mesh.tris {
            let [a, b, c] = t.map(|i| mesh.p(i) - near);
            let v = a.dot(b.cross(c)) / 6.0;
            let sum = a + b + c;
            volume += v;
            first += sum * (v / 4.0);
            for q in [a, b, c, sum] {
                second += DMat3::from_cols(q * q.x, q * q.y, q * q.z) * (v / 20.0);
            }
        }
        if volume.abs() < 1e-9 {
            return Weighed { part, grams, middle: near, inertia: DMat3::ZERO, mesh };
        }
        let middle = first / volume;
        let spread = second * (1.0 / volume) - DMat3::from_cols(middle * middle.x, middle * middle.y, middle * middle.z);
        let trace = spread.x_axis.x + spread.y_axis.y + spread.z_axis.z;
        let inertia = (DMat3::from_diagonal(DVec3::splat(trace)) - spread) * grams;
        Weighed { part, grams, middle: middle + near, inertia, mesh }
    }
}

/// Wheels that carry the whole thing along.
#[derive(Clone, Debug, PartialEq)]
pub struct Wheels {
    pub joints: Vec<Id>,
    pub diameter: f64,
    /// What they carry, g.
    pub grams: f64,
}

#[derive(Clone, Debug)]
pub struct Setup {
    /// The joint all others follow.
    pub joint: Id,
    /// Where it starts.
    pub from: f64,
    /// Where it is stopped, if it is.
    pub to: Option<f64>,
    /// Seconds after which the calculation ends.
    pub seconds: f64,
    /// A steady push on the leading joint, N·mm or N, by its own sign.
    pub push: f64,
    /// What joints have to overcome, N·mm or N, whichever way they go.
    pub loads: Vec<(Id, f64)>,
    /// The way things fall; none to leave gravity out.
    pub down: Option<DVec3>,
    pub friction: f64,
    pub wheels: Option<Wheels>,
    /// Joints that are knocked to and fro; none to find them.
    pub knocked: Option<Vec<Id>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// It does not start.
    Stuck,
    /// It ran and came to rest.
    Rest,
    /// It got to where it was to stop, or to the end of its joint.
    Arrived,
    /// A spring is closed, or at its end.
    Closed,
    /// It still runs when the time is over.
    Running,
}

/// Where the energy went, N·mm.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Books {
    pub given: f64,
    pub teeth: f64,
    pub bearings: f64,
    /// Cams, cranks and followers.
    pub rubbing: f64,
    pub knocks: f64,
    pub rolling: f64,
    pub load: f64,
    /// Up against gravity; below 0 when things came down.
    pub lifted: f64,
    /// Still moving at the end.
    pub moving: f64,
}

/// A joint while it ran.
#[derive(Clone, Debug, PartialEq)]
pub struct Ran {
    pub joint: Id,
    /// The largest speed: degrees or mm a second.
    pub fastest: f64,
    /// Times it went to and fro.
    pub swings: f64,
    pub knocked: bool,
    /// Radius of the bearing it turns in, and whether that was found.
    pub bearing: f64,
    pub found: bool,
    /// The joint that moves it.
    pub by: Option<Id>,
    /// Lost in its bearing or slide, N·mm.
    pub lost: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub end: End,
    pub seconds: f64,
    /// Seconds and position of the leading joint, evenly in time.
    pub line: Vec<[f64; 2]>,
    pub from: f64,
    pub to: f64,
    /// All the way it went, there and back.
    pub way: f64,
    pub fastest: f64,
    pub books: Books,
    /// What pushes against what is needed to move slowly, where that is
    /// least in the first turn or the first tenth of the way; and where.
    pub margin: Option<(f64, f64)>,
    pub joints: Vec<Ran>,
}

struct Touch {
    to: usize,
    /// Part of the power that gets through onwards, and back.
    gain: [f64; 2],
    /// Radius at the teeth on this side and on the other; 0 when unknown.
    radii: [f64; 2],
    rubs: bool,
    /// The two were found to lie against each other.
    met: bool,
}

struct Node {
    joint: Joint,
    touch: Option<Touch>,
    knocked: bool,
    bearing: f64,
    found: bool,
    /// What its bearing carries, N, without what pushes on its teeth.
    weight: f64,
    load: f64,
    springs: Vec<Known>,
    /// Part of what the wheels carry, g, when it is an axle.
    carries: f64,
}

/// One part that moves: the joints that move it, from the inside out.
struct Mover {
    weighed: usize,
    rest: DMat4,
    /// Place in the list of all joints, and the node when it runs.
    chain: Vec<(usize, Option<usize>)>,
    node: usize,
}

/// Everything at one position of the leading joint.
struct At {
    at: Vec<f64>,
    /// Energy of motion of each node for a speed of 1.
    mass: Vec<f64>,
    whole: f64,
    /// Height times weight.
    up: Vec<f64>,
}

struct Machine<'a> {
    doc: &'a Document,
    setup: &'a Setup,
    parts: &'a [Weighed],
    nodes: Vec<Node>,
    /// Links in the order they act: driver and driven node, and the link.
    links: Vec<(usize, usize, usize)>,
    movers: Vec<Mover>,
    /// From the last to be moved to the first.
    order: Vec<usize>,
    step: f64,
    wheel: f64,
    kept: RefCell<HashMap<i64, Arc<At>>>,
}

fn unit(kind: JointKind) -> f64 {
    if kind == JointKind::Hinge { 1.0_f64.to_radians() } else { 1.0 }
}

fn bad<T>(s: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(s.into()))
}

/// Part of the power that gets past a cam or a crank.
fn past_a_cam(friction: f64) -> f64 {
    let t = SLOPE_DEG.to_radians().tan();
    (t * (1.0 - friction * t) / (t + friction)).clamp(0.05, 1.0)
}

/// Round surfaces about an axis: where a part can turn on another.
struct Round {
    radius: f64,
    low: f64,
    high: f64,
    outward: bool,
    around: u16,
}

fn rounds(mesh: &TriMesh, pose: &DMat4, origin: DVec3, axis: DVec3) -> Vec<Round> {
    let side = axis.any_orthonormal_vector();
    let other = axis.cross(side);
    let mut found: HashMap<(i64, bool), Round> = HashMap::new();
    let points: Vec<DVec3> = mesh.positions.iter().map(|p| pose.transform_point3(DVec3::from_array(*p)) - origin).collect();
    for t in &mesh.tris {
        let [a, b, c] = t.map(|i| points[i as usize]);
        let (Some(n), mid) = ((b - a).cross(c - a).try_normalize(), (a + b + c) / 3.0) else { continue };
        let out = mid - axis * mid.dot(axis);
        let radius = out.length();
        if !(0.4..=80.0).contains(&radius) {
            continue;
        }
        let out = out / radius;
        let lean = n.dot(out);
        // Square to the axis line, or leaning as a cone does.
        if lean.abs() < 0.7 || n.dot(axis.cross(out)).abs() > 0.15 {
            continue;
        }
        let along = [a, b, c].map(|p| p.dot(axis));
        let (low, high) = (along[0].min(along[1]).min(along[2]), along[0].max(along[1]).max(along[2]));
        let r = found.entry(((radius * 5.0).round() as i64, lean > 0.0)).or_insert(Round { radius, low, high, outward: lean > 0.0, around: 0 });
        (r.low, r.high) = (r.low.min(low), r.high.max(high));
        for p in [a, b, c, mid] {
            let turn = p.dot(other).atan2(p.dot(side)) / std::f64::consts::TAU + 0.5;
            r.around |= 1 << ((turn * 12.0) as u32).min(11);
        }
    }
    found.into_values().filter(|r| r.around.count_ones() >= 6).collect()
}

/// Radius of the thinnest place where something turns on something else:
/// a round pin in a round hole with little room between, about the axis.
fn bearing(own: &[Round], others: &[Round]) -> Option<f64> {
    let mut best: Option<f64> = None;
    for a in own {
        for b in others.iter().filter(|b| b.outward != a.outward) {
            let gap = if a.outward { b.radius - a.radius } else { a.radius - b.radius };
            if (-0.05..1.0).contains(&gap) && a.high.min(b.high) - a.low.max(b.low) > 0.8 {
                let r = a.radius.min(b.radius);
                best = Some(best.map_or(r, |x: f64| x.min(r)));
            }
        }
    }
    best
}

impl<'a> Machine<'a> {
    fn new(doc: &'a Document, parts: &'a [Weighed], setup: &'a Setup) -> Result<Machine<'a>> {
        let place = |id: Id| doc.joints.iter().position(|j| j.id == id);
        let Some(first) = place(setup.joint) else { return bad(format!("there is no joint with id {}", setup.joint)) };
        if let Some(l) = doc.links.iter().find(|l| l.driven == setup.joint) {
            return bad(format!("joint {} follows joint {}: choose the one that leads", setup.joint, l.driver));
        }
        // Everything that follows, each after what moves it.
        let mut on = vec![first];
        let mut links = Vec::new();
        let mut at = 0;
        while at < on.len() {
            let driver = doc.joints[on[at]].id;
            for (k, l) in doc.links.iter().enumerate().filter(|(_, l)| l.driver == driver) {
                if let Some(next) = place(l.driven).filter(|n| !on.contains(n)) {
                    links.push((at, on.len(), k));
                    on.push(next);
                }
            }
            at += 1;
        }
        let gears = crate::gear_loads::contacts(doc, &on.iter().map(|i| doc.joints[*i].id).collect::<Vec<_>>());
        let mut nodes: Vec<Node> = on
            .iter()
            .map(|i| {
                let joint = doc.joints[*i].clone();
                Node {
                    springs: doc.springs.iter().filter(|s| s.joint == joint.id).filter_map(|s| Known::of(doc, s)).collect(),
                    load: setup.loads.iter().filter(|l| l.0 == joint.id).map(|l| l.1.abs()).sum(),
                    joint,
                    touch: None,
                    knocked: false,
                    bearing: 0.0,
                    found: false,
                    weight: 0.0,
                    carries: 0.0,
                }
            })
            .collect();
        for l in &setup.loads {
            if !nodes.iter().any(|n| n.joint.id == l.0) {
                return bad(format!("joint {} does not follow joint {}, so nothing can push it here", l.0, setup.joint));
            }
        }
        let mut wheel = 0.0;
        if let Some(w) = &setup.wheels {
            wheel = w.diameter / 2.0;
            for id in &w.joints {
                match nodes.iter_mut().find(|n| n.joint.id == *id && n.joint.kind == JointKind::Hinge) {
                    Some(n) => n.carries = w.grams / w.joints.len() as f64,
                    None => return bad(format!("joint {id} is not a hinge that follows joint {}: wheels have to be driven by it", setup.joint)),
                }
            }
        }
        // Which parts each joint moves.
        let mut movers = Vec::new();
        for (k, w) in parts.iter().enumerate() {
            let Some(part) = doc.part(w.part) else { continue };
            let mut chain: Vec<(usize, Option<usize>)> = Vec::new();
            let mut up = Some(part);
            for _ in 0..64 {
                let Some(p) = up else { break };
                chain.extend(doc.joints.iter().enumerate().filter(|(_, j)| j.part == p.id).map(|(i, _)| (i, on.iter().position(|o| *o == i))));
                up = p.parent.and_then(|id| doc.part(id));
            }
            if let Some(node) = chain.iter().find_map(|c| c.1) {
                movers.push(Mover { weighed: k, rest: part.transform.matrix(), chain, node });
            }
        }
        // How the power runs: through teeth that meet, from the first on.
        let mut done = vec![0];
        let mut at = 0;
        let share = |gain: f64| (1.0 - (1.0 - gain) * setup.friction / GEARS_AT).clamp(0.0, 1.0);
        while at < done.len() {
            let from = done[at];
            for c in &gears {
                for turn in [false, true] {
                    let (a, b) = if turn { (1, 0) } else { (0, 1) };
                    if c.joints[a] != nodes[from].joint.id {
                        continue;
                    }
                    let Some(next) = nodes.iter().position(|n| n.joint.id == c.joints[b]).filter(|n| !done.contains(n)) else { continue };
                    nodes[next].touch = Some(Touch { to: from, gain: [share(c.gains[a]), share(c.gains[b])], radii: [c.radii[b].unwrap_or(0.0), c.radii[a].unwrap_or(0.0)], rubs: false, met: true });
                    done.push(next);
                }
            }
            at += 1;
        }
        // The rest: moved by what is nearest to it, or by what it is linked to.
        let geared = done.clone();
        let solids: RefCell<HashMap<Id, Option<crate::Solid>>> = RefCell::default();
        let gap = |a: usize, b: usize| {
            let of = |node: usize| movers.iter().filter(move |m| m.node == node);
            let solid = |m: &Mover| {
                let w = &parts[m.weighed];
                solids.borrow_mut().entry(w.part).or_insert_with(|| crate::Solid::from_mesh(&w.mesh).ok().zip(doc.part(w.part)).map(|(s, p)| s.transformed(&doc.pose(p)))).clone()
            };
            let mut least = f64::INFINITY;
            for x in of(a) {
                for y in of(b) {
                    let (Some(x), Some(y)) = (solid(x), solid(y)) else { continue };
                    let ((a0, a1), (b0, b1)) = (x.bounds(), y.bounds());
                    if !((a0 - 2.0).cmpgt(b1).any() || (b0 - 2.0).cmpgt(a1).any()) {
                        least = least.min(x.min_gap(&y, 2.0));
                    }
                }
            }
            least
        };
        for &(driver, driven, k) in &links {
            if nodes[driven].touch.is_some() {
                continue;
            }
            let l = &doc.links[k];
            let rubs = l.swing != 0.0 || !l.curve.is_empty();
            let (mut to, mut met) = (driver, geared.len() == 1);
            if rubs && geared.len() > 1 {
                let near = geared.iter().filter(|g| **g != driven).map(|g| (gap(driven, *g), *g)).min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, g)) = near.filter(|n| n.0 < 1.5) {
                    (to, met) = (g, true);
                }
            }
            let gain = if rubs { past_a_cam(setup.friction) } else { share(0.95) };
            nodes[driven].touch = Some(Touch { to, gain: [gain; 2], radii: [0.0; 2], rubs, met });
            done.push(driven);
        }
        let mut order = vec![0usize];
        let mut at = 0;
        while at < order.len() {
            let to = order[at];
            order.extend((0..nodes.len()).filter(|n| nodes[*n].touch.as_ref().is_some_and(|t| t.to == to)));
            at += 1;
        }
        order.reverse();

        // How far one step goes, so that every swing has enough of them.
        let kind = nodes[0].joint.kind;
        let j = &nodes[0].joint;
        let range = if j.limited { (j.max - j.min).abs() } else { f64::INFINITY };
        let mut step = if kind == JointKind::Hinge { 0.5 } else { 0.05 };
        let reach = nodes[0].springs.iter().map(|s| s.closed.min(s.limit) / s.work.gain.abs()).fold(range, f64::min);
        if reach.is_finite() {
            step = f64::min(step, reach / 1000.0).max(1e-5);
        }
        let mut rate = vec![1.0; nodes.len()];
        for &(a, b, k) in &links {
            let l = &doc.links[k];
            rate[b] = if l.ratio != 0.0 { rate[a] * l.ratio.abs() } else { rate[a] };
            let fine = if !l.curve.is_empty() {
                360.0 / l.curve.len() as f64
            } else if l.swing != 0.0 && l.cycles != 0.0 {
                360.0 / l.cycles.abs() / 40.0
            } else {
                continue;
            };
            step = step.min(fine / rate[a].max(1e-9));
        }
        let mut machine = Machine { doc, setup, parts, nodes, links, movers, order, step, wheel, kept: RefCell::default() };
        machine.find_knocked();
        machine.find_bearings();
        for n in 0..machine.nodes.len() {
            let id = machine.nodes[n].joint.id;
            let grams: f64 = machine.movers.iter().filter(|m| m.chain.iter().any(|c| doc.joints[c.0].id == id)).map(|m| parts[m.weighed].grams).sum();
            machine.nodes[n].weight = if setup.down.is_some() { (grams + machine.nodes[n].carries) * GRAVITY } else { 0.0 };
        }
        Ok(machine)
    }

    /// Where every joint is when the first is at `lead`.
    fn values(&self, lead: f64) -> Vec<f64> {
        let mut at = vec![0.0; self.nodes.len()];
        at[0] = lead;
        for &(a, b, k) in &self.links {
            at[b] = self.doc.links[k].at(at[a]);
        }
        at
    }

    fn find_knocked(&mut self) {
        if let Some(list) = &self.setup.knocked {
            for n in &mut self.nodes {
                n.knocked = list.contains(&n.joint.id);
            }
            return;
        }
        // Turns of its own way, for each turn of what moves it.
        for n in 1..self.nodes.len() {
            let Some(to) = self.nodes[n].touch.as_ref().filter(|t| t.rubs && t.met).map(|t| t.to) else { continue };
            if self.nodes[to].joint.kind != JointKind::Hinge {
                continue;
            }
            let (start, mut last) = (self.values(self.setup.from), self.setup.from);
            let (mut was, mut up, mut turns, mut far) = (start[n], None, 0usize, start[n]);
            while turns < 2 * KNOCKED {
                last += self.step;
                let now = self.values(last);
                if (now[to] - start[to]).abs() >= 360.0 || last - self.setup.from > 100_000.0 * self.step {
                    break;
                }
                // Dust on a curve is not a swing.
                if (now[n] - was).abs() > 0.05 {
                    let rises = now[n] > was;
                    if up.is_some_and(|u| u != rises) && (was - far).abs() > 0.2 {
                        turns += 1;
                        far = was;
                    }
                    (was, up) = (now[n], Some(rises));
                }
            }
            self.nodes[n].knocked = turns >= 2 * KNOCKED;
        }
    }

    fn find_bearings(&mut self) {
        // What each part turns with: parts of one body do not turn on each other.
        let bodies: Vec<Id> = self.parts.iter().map(|w| self.doc.body_of(w.part).0).collect();
        let still = |w: &Weighed| !self.doc.body_of(w.part).1;
        let found = crate::clash::in_parallel(self.nodes.len(), |n| {
            let j = &self.nodes[n].joint;
            if j.kind != JointKind::Hinge {
                return None;
            }
            // Now the parts and the axis are where the joints are, carried
            // by those they sit on.
            let mut carry = DMat4::IDENTITY;
            let mut up = self.doc.part(j.part).and_then(|p| p.parent).and_then(|id| self.doc.part(id));
            for _ in 0..64 {
                let Some(p) = up else { break };
                carry = self.doc.motion_of(p.id) * carry;
                up = p.parent.and_then(|id| self.doc.part(id));
            }
            let (origin, axis) = (carry.transform_point3(DVec3::from_array(j.origin)), carry.transform_vector3(DVec3::from_array(j.axis)).normalize_or(DVec3::Z));
            let body = self.doc.body_of(j.part).0;
            let (mut own, mut others) = (Vec::new(), Vec::new());
            for (w, b) in self.parts.iter().zip(&bodies) {
                let Some(part) = self.doc.part(w.part) else { continue };
                let list = if *b == body && !still(w) { &mut own } else { &mut others };
                list.extend(rounds(&w.mesh, &self.doc.pose(part), origin, axis));
            }
            bearing(&own, &others)
        });
        for (n, r) in self.nodes.iter_mut().zip(found) {
            (n.bearing, n.found) = (r.unwrap_or(USUAL_BEARING), r.is_some());
        }
    }

    fn at(&self, index: i64) -> Arc<At> {
        if let Some(a) = self.kept.borrow().get(&index) {
            return a.clone();
        }
        let lead = self.setup.from + self.step * index as f64;
        let (at, before, after) = (self.values(lead), self.values(lead - self.step), self.values(lead + self.step));
        let rate: Vec<f64> = before.iter().zip(&after).map(|(a, b)| (b - a) / (2.0 * self.step)).collect();
        let n = self.nodes.len();
        let (mut mass, mut up) = (vec![0.0; n], vec![0.0; n]);
        for m in &self.movers {
            let w = &self.parts[m.weighed];
            let mut pose = m.rest;
            // Axis, a point on it and speed of each joint, carried along by
            // the joints outside it.
            let mut turns: Vec<(DVec3, DVec3, f64, JointKind)> = Vec::new();
            for (joint, node) in &m.chain {
                let mut j = self.doc.joints[*joint].clone();
                let mut speed = 0.0;
                if let Some(k) = node {
                    (j.value, speed) = (at[*k], rate[*k]);
                }
                let motion = j.motion();
                pose = motion * pose;
                for t in &mut turns {
                    (t.0, t.1) = (motion.transform_vector3(t.0), motion.transform_point3(t.1));
                }
                turns.push((DVec3::from_array(j.axis).normalize_or(DVec3::Z), DVec3::from_array(j.origin), speed * unit(j.kind), j.kind));
            }
            let middle = pose.transform_point3(w.middle);
            let (mut v, mut spin) = (DVec3::ZERO, DVec3::ZERO);
            for (axis, origin, speed, kind) in turns {
                if kind == JointKind::Hinge {
                    v += axis.cross(middle - origin) * speed;
                    spin += axis * speed;
                } else {
                    v += axis * speed;
                }
            }
            let own = DMat3::from_mat4(pose).transpose() * spin;
            mass[m.node] += 0.5 * ENERGY * (w.grams * v.length_squared() + own.dot(w.inertia * own));
            if let Some(down) = self.setup.down {
                up[m.node] -= w.grams * GRAVITY * middle.dot(down);
            }
        }
        for (k, node) in self.nodes.iter().enumerate().filter(|n| n.1.carries > 0.0) {
            mass[k] += 0.5 * ENERGY * node.carries * (self.wheel * rate[k].to_radians()).powi(2);
        }
        let whole = mass.iter().sum::<f64>().max(1e-12);
        let made = Arc::new(At { at, mass, whole, up });
        let mut kept = self.kept.borrow_mut();
        if kept.len() > 60_000 {
            kept.clear();
        }
        kept.insert(index, made.clone());
        made
    }

    /// What is still missing at the leading joint for a step that starts
    /// with the energy `t0` and ends with `t1`, and what the springs and the
    /// steady push gave. Below 0 when there is more than enough.
    fn missing(&self, a: &At, b: &At, t0: f64, t1: f64, books: Option<(&mut Books, &mut [f64])>) -> (f64, f64) {
        let mut lost = vec![0.0; self.nodes.len()];
        let mut flow = vec![0.0; self.nodes.len()];
        let mut own_books = Books::default();
        let mut result = 0.0;
        for &k in &self.order {
            let n = &self.nodes[k];
            let step = b.at[k] - a.at[k];
            let way = step.abs() * unit(n.joint.kind);
            let mut own: f64 = flow[k];
            let faster = t1 * b.mass[k] / b.whole - t0 * a.mass[k] / a.whole;
            if n.knocked && faster < 0.0 {
                // It is thrown against the next tooth and stays there.
                own_books.knocks -= faster;
            } else {
                own += faster;
            }
            let lift = b.up[k] - a.up[k];
            own += lift + n.load * way;
            own_books.lifted += lift;
            own_books.load += n.load * way;
            let mut force = n.weight;
            for s in &n.springs {
                let work = 0.5 * (s.push(a.at[k]) + s.push(b.at[k])) * step;
                own -= work;
                own_books.given += work;
                if s.pin > 0.0 {
                    force += s.load(s.work.moved(a.at[k])) / s.pin;
                }
            }
            if k == 0 && self.setup.push != 0.0 {
                let work = self.setup.push * step * unit(n.joint.kind);
                own -= work;
                own_books.given += work;
            }
            let rub = if n.joint.kind == JointKind::Hinge { n.bearing } else { 1.0 } * self.setup.friction;
            own += rub * force * way;
            own_books.bearings += rub * force * way;
            lost[k] += rub * force * way;
            if n.carries > 0.0 && self.setup.down.is_some() {
                let roll = ROLLING * n.carries * GRAVITY * self.wheel * way;
                own += roll;
                own_books.rolling += roll;
            }
            let Some(t) = &n.touch else {
                result = own;
                continue;
            };
            // The push between the teeth lies on both bearings.
            if t.radii[0] > 0.0 && n.joint.kind == JointKind::Hinge {
                let more = own.abs() * (rub / t.radii[0]).min(0.9);
                own += more;
                own_books.bearings += more;
                lost[k] += more;
            }
            let through = if own >= 0.0 { own / t.gain[0].max(1e-6) } else { own * t.gain[1] };
            *(if t.rubs { &mut own_books.rubbing } else { &mut own_books.teeth }) += through - own;
            let mut into = through;
            if t.radii[1] > 0.0 {
                let more = own.abs() * (self.setup.friction * self.nodes[t.to].bearing / t.radii[1]).min(0.9);
                into += more;
                own_books.bearings += more;
                lost[t.to] += more;
            }
            flow[t.to] += into;
        }
        let given = own_books.given;
        if let Some((books, all)) = books {
            all.iter_mut().zip(&lost).for_each(|(a, l)| *a += l);
            for (to, add) in [
                (&mut books.given, own_books.given),
                (&mut books.teeth, own_books.teeth),
                (&mut books.bearings, own_books.bearings),
                (&mut books.rubbing, own_books.rubbing),
                (&mut books.knocks, own_books.knocks),
                (&mut books.rolling, own_books.rolling),
                (&mut books.load, own_books.load),
                (&mut books.lifted, own_books.lifted),
            ] {
                *to += add;
            }
        }
        (result, given)
    }

    /// Energy of motion after a step, or none when it does not get there.
    fn after(&self, a: &At, b: &At, t0: f64) -> Option<f64> {
        let f = |t: f64| self.missing(a, b, t0, t, None).0;
        let low = f(0.0);
        if low >= 0.0 {
            return None;
        }
        let (mut x0, mut y0, mut x1) = (0.0, low, t0 - low);
        let mut y1 = f(x1);
        for _ in 0..60 {
            if y1 >= 0.0 {
                break;
            }
            (x0, y0) = (x1, y1);
            x1 = 2.0 * x1 + 1e-12;
            y1 = f(x1);
        }
        // It rises in straight pieces: false position, halving the side
        // that does not move.
        let mut side = 0;
        for _ in 0..60 {
            if x1 - x0 <= 1e-12 * x1 || y1 == 0.0 {
                break;
            }
            let x = x0 - y0 * (x1 - x0) / (y1 - y0);
            let y = f(x);
            if y.abs() <= 1e-12 * low.abs() {
                return Some(x);
            }
            if y < 0.0 {
                (x0, y0) = (x, y);
                if side == -1 { y1 /= 2.0 }
                side = -1;
            } else {
                (x1, y1) = (x, y);
                if side == 1 { y0 /= 2.0 }
                side = 1;
            }
        }
        Some(x1)
    }

    fn go(&self) -> Run {
        let s = self.setup;
        let lead = &self.nodes[0].joint;
        let (lo, hi) = (lead.min.min(lead.max), lead.max.max(lead.min));
        // A hinge that is let round once was limited to try it, not to stop.
        let limited = lead.limited && (lead.kind == JointKind::Slider || hi - lo < 359.0);
        let inside = |x: f64| !limited || (lo - 1e-9..=hi + 1e-9).contains(&x);
        let place = |i: i64| s.from + self.step * i as f64;
        let mut i = 0i64;
        let (mut t, mut energy) = (0.0, 0.0);
        let mut times = vec![(0.0, s.from)];
        let mut books = Books::default();
        let mut lost = vec![0.0; self.nodes.len()];
        let mut fastest = vec![0.0f64; self.nodes.len()];
        let mut swings = vec![0usize; self.nodes.len()];
        let mut rises: Vec<Option<bool>> = vec![None; self.nodes.len()];
        let (mut margin, mut margins): (Option<(f64, f64)>, Vec<(f64, f64)>) = (None, Vec::new());
        let (mut way, mut since, mut heading) = (0u64, 0u64, 0i64);
        let mut end = End::Running;
        let mut quick = 0.0f64;
        for count in 0..=MOST_STEPS {
            if count == MOST_STEPS || t >= s.seconds {
                break;
            }
            let a = self.at(i);
            // On, if it can; from rest, whichever way it is pushed.
            let ways: &[i64] = if energy > 0.0 { &[heading] } else if heading >= 0 { &[1, -1] } else { &[-1, 1] };
            let mut next = None;
            let mut stopped = None;
            for w in ways {
                let to = place(i + w);
                if !inside(to) || s.to.is_some_and(|x| (x - place(i)) * *w as f64 >= 0.0 && (to - x) * *w as f64 > 1e-9) {
                    stopped = Some(End::Arrived);
                    continue;
                }
                let b = self.at(i + w);
                if self.nodes.iter().enumerate().any(|(k, n)| n.springs.iter().any(|x| { let m = x.work.moved(b.at[k]); m > x.closed + 1e-6 && m > x.work.moved(a.at[k]) })) {
                    stopped = Some(End::Closed);
                    continue;
                }
                if let Some(e) = self.after(&a, &b, energy) {
                    next = Some((*w, b, e));
                    break;
                }
            }
            let Some((w, b, e)) = next else {
                if energy > 0.0 {
                    // It hits a stop, or turns round within this step.
                    if let Some(why) = stopped {
                        end = why;
                        books.moving = energy;
                        break;
                    }
                    if since < 3 {
                        end = End::Rest;
                        break;
                    }
                    (energy, since) = (0.0, 0);
                    // From here only back: on is where it did not get to.
                    heading = -heading;
                    continue;
                }
                end = if way == 0 { stopped.unwrap_or(End::Stuck) } else { stopped.filter(|_| since > 2).unwrap_or(End::Rest) };
                break;
            };
            let (free, given) = self.missing(&a, &b, 0.0, 0.0, None);
            if given > 0.0 {
                let used = given + free;
                if used > 0.0 {
                    margins.push((given / used, place(i)));
                }
            }
            self.missing(&a, &b, energy, e, Some((&mut books, &mut lost)));
            let (v0, v1) = ((energy / a.whole).sqrt(), (e / b.whole).sqrt());
            t += 2.0 * self.step / (v0 + v1).max(1e-12);
            quick = quick.max(v1);
            for k in 0..self.nodes.len() {
                let move_ = b.at[k] - a.at[k];
                fastest[k] = fastest[k].max(move_.abs() / self.step * (v0 + v1) / 2.0);
                if move_.abs() > 1e-9 {
                    let up = move_ > 0.0;
                    if rises[k].is_some_and(|r| r != up) {
                        swings[k] += 1;
                    }
                    rises[k] = Some(up);
                }
            }
            if heading != w {
                since = 0;
            }
            (i, energy, heading) = (i + w, e, w);
            way += 1;
            since += 1;
            times.push((t, place(i)));
        }
        if end == End::Running {
            books.moving = energy;
        }
        // A spring that is spent has nothing to spare: only its first half counts.
        let half = self.nodes[0].springs.iter().map(|x| (x.work.moved(s.from) / x.work.gain).abs() / 2.0).fold(0.0, f64::max);
        let first = (way as f64 * 0.1 * self.step).max(if lead.kind == JointKind::Hinge { 360.0 } else { 0.0 }).min(if half > 0.0 { half } else { f64::INFINITY });
        for (m, at) in margins.iter().filter(|m| (m.1 - s.from).abs() <= first) {
            if margin.is_none_or(|x| *m < x.0) {
                margin = Some((*m, *at));
            }
        }
        // Stuck: what it would take, at the start.
        if margin.is_none() && end == End::Stuck {
            let a = self.at(0);
            for w in [1, -1] {
                let (free, given) = self.missing(&a, &self.at(w), 0.0, 0.0, None);
                if given > 0.0 {
                    margin = Some((given / (given + free), s.from));
                }
            }
        }
        Run {
            end,
            seconds: t,
            line: evenly(&times, 300),
            from: s.from,
            to: place(i),
            way: way as f64 * self.step,
            fastest: quick,
            books,
            margin,
            joints: self
                .nodes
                .iter()
                .enumerate()
                .map(|(k, n)| Ran { joint: n.joint.id, fastest: fastest[k], swings: swings[k] as f64 / 2.0, knocked: n.knocked, bearing: n.bearing, found: n.found, by: n.touch.as_ref().map(|t| self.nodes[t.to].joint.id), lost: lost[k] })
                .collect(),
        }
    }
}

/// So many points of a line, spread evenly over its time.
fn evenly(line: &[(f64, f64)], count: usize) -> Vec<[f64; 2]> {
    let whole = line.last().map_or(0.0, |l| l.0);
    if line.len() <= count || whole <= 0.0 {
        return line.iter().map(|l| [l.0, l.1]).collect();
    }
    let mut at = 0;
    (0..=count)
        .map(|i| {
            let t = whole * i as f64 / count as f64;
            while at + 2 < line.len() && line[at + 1].0 < t {
                at += 1;
            }
            let ((t0, x0), (t1, x1)) = (line[at], line[at + 1]);
            [t, if t1 > t0 { x0 + (x1 - x0) * ((t - t0) / (t1 - t0)).clamp(0.0, 1.0) } else { x1 }]
        })
        .collect()
}

/// Let it run. `parts` are the visible parts with their weight.
pub fn run(doc: &Document, parts: &[Weighed], setup: &Setup) -> Result<Run> {
    if !(setup.friction.is_finite() && (0.0..=1.5).contains(&setup.friction)) {
        return bad("friction is 0 to 1.5: about 0.3 for dry plastic");
    }
    if !(setup.seconds.is_finite() && setup.seconds > 0.0) || !setup.from.is_finite() || !setup.push.is_finite() {
        return bad("the time must be greater than 0, and the start and the push must be numbers");
    }
    Ok(Machine::new(doc, parts, setup)?.go())
}

/// What the way or the time of a real one says about its friction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Explained {
    /// The friction with which it does the same. None when no friction
    /// does, or when it hardly matters.
    pub friction: Option<f64>,
    /// Of all runs with a friction plastic can have.
    pub least: f64,
    pub most: f64,
}

/// Look for the friction with which `of` the run is `wanted`: its way or its
/// time. Of several, the one nearest to that of the setup.
pub fn friction_for(doc: &Document, parts: &[Weighed], setup: &Setup, wanted: f64, of: impl Fn(&Run) -> f64 + Sync) -> Result<Explained> {
    const TRIED: [f64; 12] = [0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.35, 0.4, 0.5, 0.6, 0.75, 0.9];
    let try_with = |friction: f64| run(doc, parts, &Setup { friction, ..setup.clone() }).map(|r| of(&r));
    let times = crate::clash::in_parallel(TRIED.len(), |i| try_with(TRIED[i])).into_iter().collect::<Result<Vec<f64>>>()?;
    let ran = || times.iter().copied().filter(|t| *t > 0.0);
    let (least, most) = (ran().fold(f64::INFINITY, f64::min), ran().fold(0.0, f64::max));
    let mut out = Explained { friction: None, least: if most > 0.0 { least } else { 0.0 }, most };
    // What lies this close together tells nothing about the friction.
    if most < 1.2 * least {
        return Ok(out);
    }
    let mut gaps: Vec<usize> = (0..TRIED.len() - 1).filter(|i| (times[*i] - wanted) * (times[*i + 1] - wanted) <= 0.0).collect();
    let far = |i: &usize| ((TRIED[*i] + TRIED[*i + 1]) / 2.0 - setup.friction).abs();
    gaps.sort_by(|a, b| far(a).total_cmp(&far(b)));
    for i in gaps {
        let (mut a, mut b) = ((TRIED[i], times[i]), (TRIED[i + 1], times[i + 1]));
        for _ in 0..8 {
            let middle = (a.0 + b.0) / 2.0;
            let t = try_with(middle)?;
            if (a.1 - wanted) * (t - wanted) <= 0.0 { b = (middle, t) } else { a = (middle, t) }
        }
        let near = if (a.1 - wanted).abs() < (b.1 - wanted).abs() { a } else { b };
        // Between running and standing still it jumps: that is no answer.
        if (near.1 - wanted).abs() <= 0.1 * wanted {
            out.friction = Some(near.0);
            break;
        }
    }
    Ok(out)
}
