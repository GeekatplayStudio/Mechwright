//! Containers to print: trays, bins, jars and boxes, with walls inside,
//! lids, and a back that hangs on a wall.
//!
//! Everything stands as it prints, on Z = 0.

use std::f64::consts::TAU;

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::components::{boxy, circle_of, disc, pull};
use crate::mesh::{Solid, TriMesh};
use crate::{KernelError, Result};

pub(crate) fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

pub(crate) fn check(name: &str, v: f64, lo: f64, hi: f64) -> Result<f64> {
    if v.is_finite() && v >= lo - 1e-9 && v <= hi + 1e-9 { Ok(v) } else { bad(format!("`{name}` is {} to {} mm", r(lo), r(hi))) }
}

pub(crate) fn r(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A block between two corners.
pub(crate) fn block(from: [f64; 3], to: [f64; 3]) -> Manifold {
    let (w, d) = (to[0] - from[0], to[1] - from[1]);
    pull(&boxy(w, d), from[2], to[2]).translate(Vec3::new(from[0] + w / 2.0, from[1] + d / 2.0, 0.0))
}

type Ring = Vec<[f64; 2]>;

/// A solid through convex outlines at rising heights. All have the same
/// number of points, in the same order.
pub(crate) fn loft(rings: &[(f64, Ring)]) -> Result<Manifold> {
    let n = rings[0].1.len() as u32;
    let mut m = TriMesh::default();
    for (z, ring) in rings {
        m.positions.extend(ring.iter().map(|p| [p[0], p[1], *z]));
    }
    let last = (rings.len() as u32 - 1) * n;
    for i in 1..n - 1 {
        m.tris.push([0, i + 1, i]);
        m.tris.push([last, last + i, last + i + 1]);
    }
    for k in 0..rings.len() as u32 - 1 {
        for i in 0..n {
            let (a, b) = (k * n + i, k * n + (i + 1) % n);
            m.tris.push([a, b, b + n]);
            m.tris.push([a, b + n, a + n]);
        }
    }
    Ok(Solid::from_mesh(&m)?.0)
}

/// A rectangle with round corners as a ring that can be used in a loft.
/// `steps` pieces per corner; 0 makes it square.
pub(crate) fn round_rect(w: f64, d: f64, radius: f64, steps: [u32; 4]) -> Ring {
    let mut out = Vec::new();
    for (q, (sx, sy)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().enumerate() {
        if steps[q] == 0 {
            out.push([sx * w / 2.0, sy * d / 2.0]);
            continue;
        }
        let r = radius.clamp(0.05, w.min(d) / 2.0 - 0.01);
        for i in 0..=steps[q] {
            let a = TAU / 4.0 * (q as f64 + f64::from(i) / f64::from(steps[q]));
            out.push([sx * (w / 2.0 - r) + r * a.cos(), sy * (d / 2.0 - r) + r * a.sin()]);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// How a thing is held on a wall
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mount {
    /// It stands, or is stuck on with tape.
    Loose,
    /// Countersunk holes for two wood screws, driven in from the front.
    Screws,
    /// It hangs on the heads of screws that are already in the wall.
    Keyhole,
    /// Multiconnect slots 28 mm apart, for the snaps of an openGrid board.
    OpenGrid,
}

impl Mount {
    pub const ALL: [&'static str; 4] = ["none", "screws", "keyhole", "opengrid"];

    pub fn parse(s: &str) -> Result<Mount> {
        Ok(match s {
            "none" => Mount::Loose,
            "screws" => Mount::Screws,
            "keyhole" => Mount::Keyhole,
            "opengrid" => Mount::OpenGrid,
            _ => return bad(format!("`{s}` is not a way to mount; use {}", Mount::ALL.join(", "))),
        })
    }

    /// How thick the back has to be.
    pub fn thickness(self) -> f64 {
        match self {
            Mount::Loose => 3.0,
            Mount::Screws => 4.0,
            Mount::Keyhole | Mount::OpenGrid => 6.5,
        }
    }

    /// The smallest back it works on: width and height.
    pub fn least(self) -> (f64, f64) {
        match self {
            Mount::Loose => (0.0, 0.0),
            Mount::Screws => (12.0, 16.0),
            Mount::Keyhole => (14.0, 26.0),
            Mount::OpenGrid => (25.0, 30.0),
        }
    }

    /// Where along the width it is held.
    pub fn places(self, width: f64) -> Vec<f64> {
        let (count, apart) = match self {
            Mount::Loose => (0, 0.0),
            Mount::OpenGrid => ((((width - 25.0) / 28.0 + 1e-6).floor() as i32 + 1).max(1), 28.0),
            _ if width < 40.0 => (1, 0.0),
            _ => (2, ((width - 20.0) / 5.0).floor() * 5.0),
        };
        (0..count).map(|i| (f64::from(i) - f64::from(count - 1) / 2.0) * apart).collect()
    }

    /// What is taken out of a back `width` wide and `height` high. The wall
    /// is at Y = 0, the back reaches towards -Y and stands on Z = 0.
    pub fn cutter(self, width: f64, height: f64) -> Result<Option<Manifold>> {
        self.cutter_through(width, height, 0.0)
    }

    /// The same, for a back with more in front of it: `reach` is how far
    /// from the wall the material goes. A screw driven in from the front
    /// needs a way in through all of it; the other mounts do not.
    pub fn cutter_through(self, width: f64, height: f64, reach: f64) -> Result<Option<Manifold>> {
        let (w, h) = self.least();
        if width < w - 1e-9 || height < h - 1e-9 {
            return bad(format!("this way to mount it needs a back at least {} mm wide and {} mm high", r(w), r(h)));
        }
        // Drawn looking at the wall, X and Z, and pulled out from it.
        let out = |cs: &CrossSection, from: f64, to: f64| pull(cs, from, to).rotate(90.0, 0.0, 0.0);
        let long = |d: f64, z0: f64, z1: f64| disc(d).translate(Vec2::new(0.0, z0)).union(&disc(d).translate(Vec2::new(0.0, z1))).union(&boxy(d, z1 - z0).translate(Vec2::new(0.0, (z0 + z1) / 2.0)));
        let one = match self {
            Mount::Loose => return Ok(None),
            Mount::Screws => {
                let z = height - 8.0;
                let t = self.thickness();
                let sink = Manifold::cylinder(2.5, 2.25, 4.75, 32).translate(Vec3::new(0.0, 0.0, t - 2.49)).rotate(90.0, 0.0, 0.0).translate(Vec3::new(0.0, 0.0, z));
                let hole = out(&disc(4.5).translate(Vec2::new(0.0, z)), -1.0, t + 0.1).union(&sink);
                // On through whatever stands before it, wide enough for the
                // head, and a little out of the far side.
                if reach > t + 1e-9 { hole.union(&out(&disc(9.5).translate(Vec2::new(0.0, z)), t - 0.01, reach + 0.1)) } else { hole }
            }
            Mount::Keyhole => {
                let z = height - 17.0;
                let neck = disc(9.0).translate(Vec2::new(0.0, z)).union(&long(4.6, z, z + 8.0));
                out(&neck, -1.0, 2.05).union(&out(&long(9.0, z, z + 8.0), 2.0, 5.2))
            }
            Mount::OpenGrid => {
                let z = height - 13.0;
                let half = [(7.65, -0.1), (7.65, 0.438), (10.15, 2.938), (10.15, 4.15)];
                let mut rail: Vec<Vec2> = half.iter().map(|p| Vec2::new(p.0, -p.1)).collect();
                rail.extend(half.iter().rev().map(|p| Vec2::new(-p.0, -p.1)));
                rail.reverse();
                let mut round: Vec<Vec2> = vec![Vec2::new(0.0, -0.1)];
                round.extend(half.iter().map(|p| Vec2::new(p.0, p.1)));
                round.push(Vec2::new(0.0, 4.15));
                let end = Manifold::revolve(&CrossSection::new(vec![round]).to_polygons(), 96, 360.0).rotate(90.0, 0.0, 0.0).translate(Vec3::new(0.0, 0.0, z));
                pull(&CrossSection::new(vec![rail]), -1.0, z).union(&end)
            }
        };
        Ok(self.places(width).into_iter().map(|x| one.translate(Vec3::new(x, 0.0, 0.0))).reduce(|a, b| a.union(&b)))
    }
}

// ---------------------------------------------------------------------------
// Containers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outline {
    Rect,
    Round,
    Hex,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lid {
    None,
    /// Lies on top, with a rim inside the walls.
    Cap,
    /// Screwed on; round containers only.
    Screw,
    /// Slides in from the front; rectangular containers only.
    Slide,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Container {
    pub outline: Outline,
    /// Outside; the diameter of a round one, from flat to flat of a hexagon.
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub wall: f64,
    /// Of the corners of a rectangular one.
    pub radius: f64,
    pub lid: Lid,
    /// Compartments. In a round one `columns` are slices.
    pub columns: u32,
    pub rows: u32,
    /// A foot that stands in the top of the same container below.
    pub stack: bool,
    /// A sloped front edge inside, to sweep small things out.
    pub scoop: bool,
    /// A tab at the back for a label.
    pub label: bool,
    /// Height of a lowered front; 0 for a full one.
    pub front: f64,
    pub mount: Mount,
    /// Space around the lid or the foot, mm per side.
    pub gap: f64,
}

/// What came out: the container, its lid as it prints, and where the lid
/// goes when it is on: (height, turned over).
pub struct Made {
    pub body: Solid,
    pub lid: Option<(Solid, f64, bool)>,
    /// Width, depth and height inside.
    pub inside: [f64; 3],
}

const DIVIDER: f64 = 1.2;
/// Walls thinner than this print badly with the usual nozzle.
const LEAST: f64 = 0.9;
/// The upright edge of a sliding lid, under its slope.
const EDGE: f64 = 0.8;
/// Thickness of a lid that slides.
const LID: f64 = 2.4;
const FOOT: f64 = 2.5;
const NECK: f64 = 10.0;
const PITCH: f64 = 4.0;
/// How far the rim of a cap reaches down.
const RIM: f64 = 4.0;

impl Container {
    fn across(&self) -> (f64, f64) {
        if self.outline == Outline::Rect { (self.width, self.depth) } else { (self.width, self.width) }
    }

    /// The outline, `inset` further in all round.
    fn ring(&self, inset: f64) -> Ring {
        match self.outline {
            Outline::Rect => {
                let round = if self.radius > 0.0 { 8 } else { 0 };
                let back = if self.mount == Mount::Loose { round } else { 0 };
                round_rect(self.width - 2.0 * inset, self.depth - 2.0 * inset, (self.radius - inset).max(0.2), [back, back, round, round])
            }
            Outline::Round => self.regular(96, inset),
            Outline::Hex => self.regular(6, inset),
        }
    }

    fn regular(&self, sides: u32, inset: f64) -> Ring {
        let r = (self.width / 2.0 - inset) / (TAU / 2.0 / f64::from(sides)).cos();
        // A hexagon lies with a flat side to the front.
        (0..sides).map(|i| TAU * f64::from(i) / f64::from(sides)).map(|a| [r * a.cos(), r * a.sin()]).collect()
    }

    fn through(&self, steps: &[(f64, f64)]) -> Result<Manifold> {
        loft(&steps.iter().map(|(z, inset)| (*z, self.ring(*inset))).collect::<Vec<_>>())
    }

    fn validate(&self) -> Result<()> {
        let (w, d) = self.across();
        check("width", w, 10.0, 1000.0)?;
        check("depth", d, 10.0, 1000.0)?;
        check("height", self.height, 5.0, 1000.0)?;
        check("wall", self.wall, 0.8, (w.min(d) / 4.0).min(10.0))?;
        check("clearance", self.gap, 0.0, 1.0)?;
        check("radius", self.radius, 0.0, w.min(d) / 2.0 - self.wall - 0.5)?;
        if !(1..=30).contains(&self.columns) || !(1..=30).contains(&self.rows) {
            return bad("`columns` and `rows` are 1 to 30");
        }
        let rect = self.outline == Outline::Rect;
        if !rect && (self.rows > 1 || self.scoop || self.label || self.front > 0.0 || self.mount != Mount::Loose) {
            return bad("rows, a slope, a label tab, a lowered front and a wall mount need a rectangular container");
        }
        if self.outline == Outline::Hex && self.columns > 1 {
            return bad("a hexagonal container has one compartment");
        }
        let (iw, id) = (w - 2.0 * self.wall, d - 2.0 * self.wall);
        let room = |n: u32, all: f64| (all - f64::from(n - 1) * DIVIDER) / f64::from(n);
        if rect && (room(self.columns, iw) < 4.0 || room(self.rows, id) < 4.0) {
            return bad("the compartments would be narrower than 4 mm: use fewer, or a larger container");
        }
        if self.outline == Outline::Round && self.columns > 1 && iw * TAU / 2.0 / f64::from(self.columns) < 8.0 {
            return bad("the slices would be too narrow: use fewer, or a larger container");
        }
        match self.lid {
            Lid::Screw if self.outline != Outline::Round => return bad("a lid that screws on needs a round container"),
            Lid::Screw if w < 24.0 || self.height < NECK + 12.0 => return bad(format!("a jar with a screw lid is at least 24 mm across and {} mm high", NECK + 12.0)),
            Lid::Screw if self.wall < 1.2 => return bad("a jar with a screw lid needs a wall of at least 1.2 mm"),
            // The neck is two walls and a thread narrower than the jar.
            Lid::Screw if self.neck() < 4.0 => return bad(format!("the neck of this jar would be {} mm wide inside: use a thinner wall or a jar at least {} mm across", r(2.0 * self.neck().max(0.0)), r(w + 2.0 * (4.0 - self.neck())))),
            Lid::Slide if !rect => return bad("a lid that slides needs a rectangular container"),
            Lid::Slide if self.wall < 1.6 => return bad("a sliding lid needs a wall of at least 1.6 mm"),
            Lid::Slide if self.front > 0.0 => return bad("a sliding lid needs a full front"),
            Lid::Slide if self.radius > 2.0 * self.wall => return bad(format!("with a sliding lid `radius` is at most {} mm", r(2.0 * self.wall))),
            Lid::Cap if self.front > 0.0 => return bad("a lid needs a full front"),
            _ => {}
        }
        if self.stack && self.lid != Lid::None {
            return bad("a container that stacks has no lid");
        }
        // What the lid, or the foot of the container above, takes at the top.
        let taken = match self.lid {
            Lid::Cap => RIM,
            Lid::Slide => LID + self.gap,
            _ if self.stack => FOOT + 0.5,
            _ => 0.0,
        };
        if self.height < self.floor() + 3.0 + taken {
            return bad(if self.stack { "the container is too low for its floor and the one that stands in it: make `height` larger" } else { "the container is too low for its floor and lid: make `height` larger" });
        }
        // A back that stands above the box is where the lid has to lie.
        if self.lid == Lid::Cap && self.height < self.mount.least().1 - 1e-9 {
            return bad(format!("with a lid and this way to mount it the container is at least {} mm high", r(self.mount.least().1)));
        }
        if self.front > 0.0 {
            check("front", self.front, self.floor() + 1.0, self.height)?;
        }
        Ok(())
    }

    /// Radius inside the neck of a jar with a screw lid.
    fn neck(&self) -> f64 {
        self.width / 2.0 - 2.0 * self.wall - self.gap - 0.3125 * PITCH
    }

    /// Height of the floor inside.
    fn floor(&self) -> f64 {
        if self.stack { FOOT + self.wall + self.gap + 0.4 } else { self.wall.max(0.8) }
    }

    /// Where the walls between the compartments end.
    fn divider_top(&self) -> f64 {
        self.height - match self.lid {
            Lid::None if self.stack => FOOT + 0.5,
            Lid::None => 0.0,
            Lid::Cap => RIM + 0.5,
            Lid::Screw => NECK + 6.0,
            Lid::Slide => self.lid_thick() + self.gap + 0.3,
        }
    }

    fn lid_thick(&self) -> f64 {
        if self.lid == Lid::Slide { LID } else { self.wall.clamp(1.6, 2.4) }
    }

    /// A sliding lid, grown by `g`, as it lies in the box.
    fn slider(&self, g: f64, ahead: f64) -> Result<Manifold> {
        let t = self.lid_thick();
        // The wall beside the groove stays thick enough to print.
        // The slope ends below the top of the lid, however thick the wall.
        let e = (self.wall - LEAST - self.gap).min(self.wall / 2.0).min(LID - EDGE - 0.4 - self.gap).max(0.4);
        let side = self.wall - e - g;
        let z = self.height - t;
        // Straight edges below and above the slope: neither the lid nor the
        // lip over it runs out to nothing.
        let rise = e + self.gap;
        let top = if g > 0.0 { self.height + 0.5 } else { self.height };
        let steps = vec![(z - g, side), (z + EDGE, side), (z + EDGE + rise, side + rise), (top, side + rise)];
        // Round at the back like the box, and straight out at the front.
        let straight = |inset: f64| {
            let x = self.width / 2.0 - inset;
            vec![[x, 0.0], [-x, 0.0], [-x, -self.depth / 2.0 - ahead], [x, -self.depth / 2.0 - ahead]]
        };
        let out = loft(&steps.iter().map(|(z, inset)| (*z, straight(*inset))).collect::<Vec<_>>())?;
        Ok(self.through(&steps)?.union(&out))
    }

    pub fn build(&self) -> Result<Made> {
        self.validate()?;
        let (w, d) = self.across();
        let (h, t, g) = (self.height, self.wall, self.gap);
        let (iw, id) = (w - 2.0 * t, d - 2.0 * t);
        let floor = self.floor();
        let over = h + 1.0;
        // The walls.
        let outer = if self.stack {
            self.through(&[(0.0, t + g), (FOOT, t + g), (FOOT + t + g, 0.0), (h, 0.0)])?
        } else {
            self.through(&[(0.0, 0.0), (h, 0.0)])?
        };
        let (mut body, inner) = if self.lid == Lid::Screw {
            let major = w / 2.0 - t - g;
            let neck_in = w / 2.0 - (major - 0.3125 * PITCH - t);
            let shoulder = h - NECK;
            let below = self.through(&[(0.0, 0.0), (shoulder, 0.0)])?;
            let thread = crate::fasteners::jar_thread(PITCH, major, shoulder - 0.5, h, false)?.0;
            let turn_in = (shoulder - (neck_in - t) - t).max(floor + 0.5);
            (below.union(&thread), self.through(&[(floor, t), (turn_in, t), (shoulder - t.min(shoulder - turn_in - 0.1), neck_in), (over, neck_in)])?)
        } else {
            (outer.clone(), self.through(&[(floor, t), (over, t)])?)
        };
        body = body.difference(&inner);

        // What stands inside.
        let top = self.divider_top();
        let mut within: Vec<Manifold> = Vec::new();
        if self.outline == Outline::Round && self.columns > 1 {
            let slices = if self.columns == 2 { 2 } else { self.columns };
            for i in 0..slices {
                within.push(block([0.0, -DIVIDER / 2.0, floor - 0.2], [w, DIVIDER / 2.0, top]).rotate(0.0, 0.0, 360.0 * f64::from(i) / f64::from(slices)));
            }
            within.push(pull(&disc(DIVIDER * 1.5), floor - 0.2, top));
        } else if self.outline == Outline::Rect {
            for i in 1..self.columns {
                let x = -iw / 2.0 + (iw + DIVIDER) * f64::from(i) / f64::from(self.columns) - DIVIDER / 2.0;
                within.push(block([x - DIVIDER / 2.0, -d, floor - 0.2], [x + DIVIDER / 2.0, d, top]));
            }
            for i in 1..self.rows {
                let y = -id / 2.0 + (id + DIVIDER) * f64::from(i) / f64::from(self.rows) - DIVIDER / 2.0;
                within.push(block([-w, y - DIVIDER / 2.0, floor - 0.2], [w, y + DIVIDER / 2.0, top]));
            }
            let deep = (id - f64::from(self.rows - 1) * DIVIDER) / f64::from(self.rows);
            for i in 0..self.rows {
                let front = -id / 2.0 + (deep + DIVIDER) * f64::from(i);
                if self.scoop {
                    let rim = if i == 0 && self.front > 0.0 { self.front.min(top) } else { top };
                    let s = (deep / 2.0).min((top - floor) * 0.6).min(rim - floor);
                    within.push(wedge([front - 0.3, floor - 0.3], [front + s, floor - 0.3], [front - 0.3, floor + s], w));
                }
                if self.label {
                    let s = (deep / 2.0).min(12.0).min(top - floor - 1.5);
                    let back = front + deep + 0.3;
                    within.push(wedge([back, top], [back - s, top], [back, top - s], w).union(&block([-w, back - s, top - 1.2], [w, back, top])));
                }
            }
        }
        if let Some(all) = within.into_iter().reduce(|a, b| a.union(&b)) {
            // Only what is inside, and a little into the walls.
            let keep = self.through(&[(floor - 0.3, t * 0.6), (h, t * 0.6)])?;
            body = body.union(&all.intersection(&keep));
        }
        if self.front > 0.0 && self.front < h - 0.05 {
            let side = (self.radius - t).max(1.0);
            body = body.difference(&block([side - iw / 2.0, -d, self.front], [iw / 2.0 - side, t - d / 2.0 + 0.05, over]));
        }
        if self.mount != Mount::Loose {
            let thick = self.mount.thickness().max(t);
            let tall = h.max(self.mount.least().1);
            let wall_at = d / 2.0 - t + thick;
            let mut back = block([-w / 2.0, d / 2.0 - t, 0.0], [w / 2.0, wall_at, tall]);
            // A screw is driven in from inside the box: through a back as
            // thick as the wall, and past a divider or label tab before it,
            // but never as far as the front wall.
            let reach = (thick + 13.0).min(thick + d - 2.0 * t - 0.5);
            if let Some(cut) = self.mount.cutter_through(w, tall, reach)? {
                back = back.difference(&cut.translate(Vec3::new(0.0, wall_at, 0.0)));
                if self.mount == Mount::Screws {
                    body = body.difference(&cut.translate(Vec3::new(0.0, wall_at, 0.0)));
                }
            }
            // The back takes the place of the wall.
            body = body.difference(&block([-w, d / 2.0 - t, -1.0], [w, d, over])).union(&back);
        }

        let lid = match self.lid {
            Lid::None => None,
            Lid::Cap => {
                let rim = t.clamp(1.2, 2.0);
                let mut ring = self.through(&[(t - 0.05, t + g), (t + RIM, t + g)])?;
                if w.min(d) - 2.0 * (t + g + rim) > 2.0 {
                    ring = ring.difference(&self.through(&[(t - 1.0, t + g + rim), (t + RIM + 1.0, t + g + rim)])?);
                }
                Some((Solid::checked(self.through(&[(0.0, 0.0), (t, 0.0)])?.union(&ring))?, h + t, true))
            }
            Lid::Screw => {
                let major = w / 2.0 - t;
                let (foot, roof) = (h - NECK + 0.2, h + 0.3);
                let hole = crate::fasteners::jar_thread(PITCH, major, foot, roof, true)?.0;
                let mut cap = self.through(&[(foot, 0.0), (roof + t, 0.0)])?.difference(&hole);
                // Hollows for the fingers.
                let count = ((w * 0.35) as u32).max(12);
                cap = cap.difference(&pull(&circle_of(&disc(2.4), w + 1.4, count), foot - 1.0, roof + t + 1.0));
                let lid = cap.rotate(180.0, 0.0, 0.0).translate(Vec3::new(0.0, 0.0, roof + t));
                Some((Solid::checked(lid)?, roof + t, true))
            }
            Lid::Slide => {
                body = body.difference(&self.slider(g.max(0.01), 1.0)?);
                // At the rounded front corners the walls beside the groove
                // would run out to nothing.
                let r = self.radius;
                let run = if r > 0.1 { r - (r * r - (r - 0.1).powi(2)).sqrt() } else { 0.0 };
                if run > 0.05 {
                    body = body.difference(&block([-w, -d, h - self.lid_thick() - g], [w, run - d / 2.0, over]));
                }
                let z = h - self.lid_thick();
                let grip = pull(&boxy((w * 0.4).min(24.0), 1.6), h - 0.6, h + 1.0);
                let flush = self.slider(0.0, 0.0)?.intersection(&self.through(&[(0.0, 0.0), (over, 0.0)])?);
                let lid = (0..3).fold(flush, |a, i| a.difference(&grip.translate(Vec3::new(0.0, 4.0 + 3.0 * f64::from(i) - d / 2.0, 0.0))));
                Some((Solid::checked(lid.translate(Vec3::new(0.0, 0.0, -z)))?, z, false))
            }
        };
        let top_room = if self.lid == Lid::Slide { self.lid_thick() + g } else { 0.0 };
        Ok(Made { body: Solid::checked(body)?, lid, inside: [iw, id, h - floor - top_room] })
    }
}

/// A three-sided bar along X through these points of Y and Z.
fn wedge(a: [f64; 2], b: [f64; 2], c: [f64; 2], w: f64) -> Manifold {
    along(&CrossSection::new(vec![crate::profile::ccw([a, b, c].iter().map(|p| Vec2::new(p[0], p[1])).collect())]), 2.0 * w)
}

/// A bar along X, in the middle, with this section in Y and Z.
pub(crate) fn along(section: &CrossSection, length: f64) -> Manifold {
    pull(section, -length / 2.0, length / 2.0).rotate(90.0, 0.0, 90.0)
}

/// Take a cutter from [`Mount::cutter`] out of a solid.
pub fn cut(from: &Solid, cutter: &Manifold) -> Result<Solid> {
    Solid::checked(from.0.difference(cutter))
}
