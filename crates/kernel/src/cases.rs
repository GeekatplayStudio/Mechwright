//! Cases that close: a box and its lid with a hinge, latches, magnets, a
//! seal, holes for a padlock, a carrying handle and walls that lift out.
//!
//! Everything is worked out as the closed case stands, the front towards
//! -Y, and then either laid out as it prints or left closed with joints.

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::components::{boxy, disc, hole_disc, pull};
use crate::containers::{along, block, loft, r, round_rect};
use crate::mesh::Solid;
use crate::{KernelError, Result};

/// What holds the lid down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Latch {
    None,
    /// One bowed piece on the lid that clicks under a pin of the box.
    Snap,
    /// A lever on the box pulls a hook down over a pin of the lid, past the
    /// point where it could spring open.
    Toggle,
    /// Bought disc magnets in the corners.
    Magnets,
}

impl Latch {
    pub const ALL: [&'static str; 4] = ["none", "snap", "toggle", "magnets"];

    pub fn parse(s: &str) -> Result<Latch> {
        Ok(match s {
            "none" => Latch::None,
            "snap" => Latch::Snap,
            "toggle" => Latch::Toggle,
            "magnets" => Latch::Magnets,
            _ => return Err(KernelError::InvalidDimension(format!("`{s}` is not a latch; use {}", Latch::ALL.join(", ")))),
        })
    }

    fn moves(self) -> bool {
        matches!(self, Latch::Snap | Latch::Toggle)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    /// Outside of the walls. The rim, hinge, latches and handle stand out.
    pub width: f64,
    pub depth: f64,
    /// Of the closed case, lid and all.
    pub height: f64,
    pub lid_height: f64,
    pub wall: f64,
    pub radius: f64,
    pub hinge: bool,
    pub latch: Latch,
    /// How many latches; 0 lets the width decide.
    pub latches: u32,
    /// Diameter and thickness of the disc magnets.
    pub magnet: [f64; 2],
    /// Thickness of the cord in the rim; 0 for no seal.
    pub seal: f64,
    pub padlock: bool,
    pub handle: bool,
    /// Compartments, parted by walls that lift out.
    pub columns: u32,
    pub rows: u32,
    /// Diameter of all pins.
    pub pin: f64,
    /// Space around what moves, mm per side.
    pub gap: f64,
}

/// Why a case cannot be made: the input, what is wrong with it, and the
/// number that would work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub field: &'static str,
    pub why: &'static str,
    pub number: f64,
}

/// How a piece is laid down to print.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lay {
    AsItIs,
    /// Turned over.
    Over,
    /// On its side, the way it was drawn.
    Side,
    /// On the face that looks to the front.
    Face,
    /// A wall along the depth, laid flat.
    Flat,
}

/// One piece of a case, where it is in the closed case.
pub struct Item {
    pub name: String,
    pub solid: Solid,
    pub lay: Lay,
    /// The piece that carries it.
    pub on: Option<usize>,
    /// A hinge along -X through this Y and Z, from 0 to so many degrees.
    pub turns: Option<([f64; 2], f64)>,
    /// How far it has turned for every 5 degrees of the piece that carries
    /// it. Only for the hook of a toggle latch.
    pub follows: Vec<f64>,
    /// A seal is drawn as it prints, so it is not put into a closed case.
    pub in_place: bool,
}

pub struct Made {
    pub items: Vec<Item>,
    pub inside: [f64; 3],
    /// Things to buy: what, and how many.
    pub magnets: u32,
    /// Lengths of the pins.
    pub pins: Vec<f64>,
    /// How much the snap latch is stretched when it clicks, percent.
    pub strain: Option<f64>,
}

/// How far the tongue of the lid goes into the rim of the box.
const TONGUE: f64 = 1.8;
/// Material on both sides of the groove.
const CHEEK: f64 = 1.2;
/// Thickness of the walls that lift out.
const SHEET: f64 = 1.6;
/// How deep they stand in the ribs of the walls.
const RIB: f64 = 2.0;
/// Of what a seal is pressed together.
const SQUEEZE: f64 = 0.2;
/// Width of an eye that holds a pin, and between them.
const EYE: f64 = 5.0;
const LATCH: f64 = 16.8;
const SIDE: f64 = 0.4;
/// Half the room a latch takes with its eyes.
const PLACE: f64 = LATCH / 2.0 + SIDE + EYE;
/// How far the pins of a latch stand out from the rim, and how far below
/// and above the split they are.
const OUT: f64 = 5.0;
const LOW: f64 = 5.5;
/// From the pivot of a toggle lever to its pin, and how far that has gone
/// past the dead point.
const THROW: f64 = 7.0;
const PAST: f64 = 12.0;
/// A padlock tab.
const TAB: f64 = 14.0;
/// How far round its pin a snap latch reaches, in degrees.
const HOLD: f64 = 40.0;
const BRIDGE: f64 = 8.0;
/// Depth of the handle in front, and the room for the fingers.
const GRIP: f64 = 7.0;
const FINGERS: f64 = 26.0;
/// The hinge: eyes of the box, eye of the lid, and the space between.
const LEAF: [f64; 2] = [8.0, 10.0];

fn at(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn hull(discs: &[([f64; 2], f64)], points: &[[f64; 2]]) -> CrossSection {
    let mut all: Vec<Vec2> = points.iter().map(|p| at(p[0], p[1])).collect();
    for (c, radius) in discs {
        all.extend((0..32).map(|i| {
            let a = std::f64::consts::TAU * f64::from(i) / 32.0;
            at(c[0] + radius * a.cos(), c[1] + radius * a.sin())
        }));
    }
    CrossSection::hull_points(&all)
}

/// A strip of even thickness along a line.
fn strip(line: &[[f64; 2]], thick: f64) -> CrossSection {
    line.windows(2).map(|w| hull(&[(w[0], thick / 2.0), (w[1], thick / 2.0)], &[])).reduce(|a, b| a.union(&b)).unwrap_or_default()
}

/// A section in Y and Z, drawn from one X to another.
fn bar(section: &CrossSection, from: f64, to: f64) -> Manifold {
    along(section, to - from).translate(Vec3::new((from + to) / 2.0, 0.0, 0.0))
}

/// Everything taken together; nothing when the list is empty.
fn all(of: Vec<Manifold>) -> Option<Manifold> {
    of.into_iter().reduce(|a, b| a.union(&b))
}

impl Case {
    fn groove(&self) -> f64 {
        if self.seal > 0.0 { (1.25 * self.seal).max(self.seal + 0.4) } else { 1.6 + 2.0 * self.gap }
    }

    fn groove_depth(&self) -> f64 {
        TONGUE + if self.seal > 0.0 { self.seal * (1.0 - SQUEEZE) } else { 0.3 }
    }

    /// How far the rim stands out from the wall.
    fn rim(&self) -> f64 {
        (self.groove() + 2.0 * CHEEK - self.wall).max(0.0)
    }

    fn rim_height(&self) -> f64 {
        (self.groove_depth() + 1.2).max(4.0)
    }

    /// Height at which the case opens.
    pub fn split(&self) -> f64 {
        self.height - self.lid_height
    }

    /// Radius of the material round a pin.
    fn eye(&self) -> f64 {
        self.pin / 2.0 + 2.0
    }

    /// Half the straight part of the front.
    fn straight(&self) -> f64 {
        self.width / 2.0 - self.radius
    }

    fn hinge_half(&self) -> f64 {
        LEAF[0] + LEAF[1] / 2.0 + self.gap + 0.1
    }

    /// Where along the width the hinges are.
    fn hinges(&self) -> Vec<f64> {
        let (s, h) = (self.straight(), self.hinge_half());
        if !self.hinge {
            vec![]
        } else if s >= 2.0 * h + 4.0 {
            vec![h - s, s - h]
        } else {
            vec![0.0]
        }
    }

    fn latch_places(&self) -> Vec<f64> {
        let s = self.straight();
        let two = match self.latches {
            0 => s >= 2.0 * PLACE + 2.0,
            n => n > 1,
        };
        match self.latch {
            Latch::Snap | Latch::Toggle if two => vec![PLACE - s, s - PLACE],
            Latch::Snap | Latch::Toggle => vec![0.0],
            _ => vec![],
        }
    }

    /// Room left of the middle that latches do not take.
    fn free(&self) -> f64 {
        match self.latch_places().len() {
            0 => self.straight(),
            1 => -1.0,
            _ => self.straight() - 2.0 * PLACE - 1.5,
        }
    }

    fn tabs(&self) -> Vec<f64> {
        if !self.padlock {
            return vec![];
        }
        let x = self.free() - TAB / 2.0;
        match self.latch_places().len() {
            1 => vec![-PLACE - 1.5 - TAB / 2.0, PLACE + 1.5 + TAB / 2.0],
            _ if !self.handle && x < TAB => vec![0.0],
            _ => vec![-x, x],
        }
    }

    /// Half the width of the handle over its eyes.
    fn handle_half(&self) -> f64 {
        (self.free() - if self.padlock { TAB + 1.5 } else { 0.0 }).min(65.0)
    }

    /// Height of the pin of the lid over the split.
    fn high(&self) -> f64 {
        (self.lid_height - 4.5).clamp(LOW, 8.0)
    }

    /// Where the handle turns, below the split.
    fn handle_drop(&self) -> f64 {
        self.rim_height() + self.rim() + self.eye() + 1.0
    }

    /// The first thing that cannot be made.
    pub fn limit(&self) -> Option<Limit> {
        let no = |field, why, number: f64| Some(Limit { field, why, number });
        let sizes: [(&'static str, f64, f64, f64); 11] = [
            ("width", self.width, 30.0, 1000.0),
            ("depth", self.depth, 30.0, 1000.0),
            ("height", self.height, 15.0, 1000.0),
            ("wall", self.wall, 1.6, 6.0),
            ("radius", self.radius, 0.0, 100.0),
            ("clearance", self.gap, 0.05, 0.6),
            ("pin", self.pin, 1.7, 5.0),
            ("seal", self.seal, 0.0, 5.0),
            ("magnet", self.magnet[0], 3.0, 20.0),
            ("magnet_height", self.magnet[1], 1.0, 10.0),
            ("lid_height", self.lid_height, 4.0, 500.0),
        ];
        for (field, v, lo, hi) in sizes {
            if !v.is_finite() || v < lo - 1e-9 {
                return no(field, "least", lo);
            }
            if v > hi + 1e-9 {
                return no(field, "most", hi);
            }
        }
        if self.latches > 2 {
            return no("latches", "most", 2.0);
        }
        if self.latch.moves() && !self.hinge {
            return no("latch", "hinge", 0.0);
        }
        // Rounded so far that the wall inside would be a point.
        let round = self.width.min(self.depth) / 2.0 - self.wall - 1.0;
        if self.radius > round + 1e-9 {
            return no("radius", "most", down(round));
        }
        // Along the front and back.
        let edge = |half: f64| up(2.0 * (half + self.radius));
        let hinge = if self.hinge { self.hinge_half() } else { 0.0 };
        let moving = if self.latch.moves() { if self.latches == 2 { 2.0 * PLACE + 1.0 } else { PLACE } } else { 0.0 };
        let need = hinge.max(moving);
        if self.straight() < need - 1e-9 {
            return no("width", "least", edge(need));
        }
        let tab = TAB + 1.5;
        let latches = if self.latch.moves() { 2.0 * PLACE + 1.5 } else { 0.0 };
        if self.handle {
            if self.latches == 1 && self.latch.moves() {
                return no("latches", "handle", 2.0);
            }
            let need = 25.0 + 2.0 * EYE + 2.0 * SIDE + BRIDGE + if self.padlock { tab } else { 0.0 } + latches;
            if self.straight() < need - 1e-9 {
                return no("width", "handle", edge(need));
            }
        } else if self.padlock {
            let need = if self.latch_places().len() == 1 { PLACE + tab } else { latches + TAB / 2.0 };
            if self.straight() < need - 1e-9 {
                return no("width", "least", edge(need));
            }
        }
        // Lid and box, each high enough for what is on it.
        let fold = self.rim() + self.rim_height();
        let mut lid = (self.wall + 1.0).max(4.0 + self.rim() + 0.4);
        let mut base = (self.wall + 5.0).max(fold + 0.4);
        if self.hinge {
            lid = lid.max(self.eye());
            base = base.max(TONGUE / 2.0 + self.eye());
        }
        if self.latch.moves() {
            lid = lid.max(LOW + self.eye());
            base = base.max(LOW + if self.latch == Latch::Toggle { THROW + 16.0 } else { 13.0 });
        }
        if self.latch == Latch::Magnets {
            lid = lid.max(self.wall + self.magnet[1] + 0.2);
            base = base.max(self.wall + self.magnet[1] + 1.2);
        }
        if self.handle {
            base = base.max(self.handle_drop() + FINGERS + 9.0 + 1.0);
        }
        if self.lid_height < lid - 1e-9 {
            return no("lid_height", "least", up(lid));
        }
        if self.split() < base - 1e-9 {
            return no("height", if self.handle { "handle" } else { "base" }, up(base + self.lid_height));
        }
        if self.latch == Latch::Magnets && self.width.min(self.depth) < 2.0 * self.wall + 4.0 * (self.magnet[0] + 3.2) - 1e-9 {
            let most = down((self.width.min(self.depth) - 2.0 * self.wall) / 4.0 - 3.2);
            // No magnet is that small: the case has to grow.
            if most < 3.0 {
                return no(if self.width <= self.depth { "width" } else { "depth" }, "least", up(2.0 * self.wall + 4.0 * (self.magnet[0] + 3.2)));
            }
            return no("magnet", "most", most);
        }
        for (field, n, long) in [("columns", self.columns, self.width), ("rows", self.rows, self.depth)] {
            if n < 1 {
                return no(field, "least", 1.0);
            }
            // The outermost wall stands clear of the round corner and of
            // the posts of the magnets.
            let corner = (self.radius - self.wall).max(if self.latch == Latch::Magnets { self.magnet[0] + 2.0 } else { 0.0 });
            let room = 12.0f64.max(corner + 2.2);
            let most = ((long - 2.0 * self.wall + SHEET) / (room + SHEET)).floor();
            if f64::from(n) > most.max(1.0) {
                return no(field, "most", most.max(1.0));
            }
        }
        None
    }

    fn ring(&self, inset: f64) -> Vec<[f64; 2]> {
        let k = if self.radius > 0.0 { 10 } else { 0 };
        let radius = if self.radius > 0.0 { (self.radius - inset).max(0.2) } else { 0.0 };
        round_rect(self.width - 2.0 * inset, self.depth - 2.0 * inset, radius, [k; 4])
    }

    fn through(&self, steps: &[(f64, f64)]) -> Result<Manifold> {
        loft(&steps.iter().map(|(z, inset)| (*z, self.ring(*inset))).collect::<Vec<_>>())
    }

    /// A ring in the rim, between two heights, `g` narrower on both sides
    /// than the groove.
    fn band(&self, from: f64, to: f64, g: f64) -> Result<Manifold> {
        let (whole, wide) = (self.wall + self.rim(), self.groove());
        let outer = -self.rim() + (whole - wide) / 2.0;
        Ok(self.through(&[(from, outer + g), (to, outer + g)])?.difference(&self.through(&[(from - 1.0, outer + wide - g), (to + 1.0, outer + wide - g)])?))
    }

    /// An eye for a pin, on the front (`side` -1) or the back (1), standing
    /// on a slope that prints without supports. `up` for one on the lid.
    fn lug(&self, side: f64, pin: [f64; 2], up: bool) -> CrossSection {
        let (split, e) = (self.split(), self.eye());
        let (face, inner) = (self.depth / 2.0 + self.rim(), self.depth / 2.0 - 0.4);
        let slope = (pin[0].abs() - inner) + e * std::f64::consts::SQRT_2;
        let end = if up { pin[1] + slope } else { pin[1] - slope };
        let shape = hull(&[(pin, e)], &[[side * face, split], [side * inner, split], [side * inner, end]]);
        // Not beyond the top or the plate.
        let keep = boxy(4.0 * self.depth, self.height).translate(at(0.0, self.height / 2.0));
        // On the other side of the split only the round eye itself, or it
        // would run into the rim when the lid turns.
        let z = if up { split - self.height } else { split };
        let beyond = boxy(4.0 * self.depth, self.height).translate(at(0.0, z + self.height / 2.0)).difference(&disc(2.0 * e + 0.1).translate(at(pin[0], pin[1])));
        shape.intersection(&keep).difference(&beyond)
    }

    /// The hole for a pin through a pair of eyes: open towards the side
    /// `open`, blind at the other end.
    fn pin_hole(&self, x: [f64; 2], open: f64, pin: [f64; 2]) -> Manifold {
        let (a, b) = if open > 0.0 { (x[0] + 1.5, x[1] + 1.0) } else { (x[0] - 1.0, x[1] - 1.5) };
        bar(&hole_disc(self.pin + self.gap / 2.0).translate(at(pin[0], pin[1])), a, b)
    }

    /// A pin with one flat side to print on, in the hole between `x`.
    fn pin_in(&self, x: [f64; 2], open: f64, pin: [f64; 2]) -> Result<Solid> {
        let d = self.pin;
        let shape = disc(d).intersection(&boxy(2.0 * d, d).translate(at(0.0, 0.1 * d)));
        let (a, b) = if open > 0.0 { (x[0] + 1.6, x[1]) } else { (x[0], x[1] - 1.6) };
        Solid::checked(bar(&shape.translate(at(pin[0], pin[1])), a, b))
    }

    pub fn build(&self) -> Result<Made> {
        if let Some(l) = self.limit() {
            return Err(KernelError::InvalidDimension(l.text()));
        }
        let (w, d, t, g) = (self.width, self.depth, self.wall, self.gap);
        let (split, f, rh) = (self.split(), self.rim(), self.rim_height());
        let (iw, id) = (w - 2.0 * t, d - 2.0 * t);
        let face = d / 2.0 + f;
        let e = self.eye();

        // The box and the lid as shells with a rim.
        let outer = |from: f64, to: f64, rim: [f64; 2]| -> Result<Manifold> {
            // `rim` is where the rim begins and ends; it grows out at 45°.
            let mut steps = vec![(from, if (rim[0] - from).abs() < 1e-9 { -f } else { 0.0 })];
            if f > 1e-6 {
                if rim[0] > from + 1e-9 {
                    steps.extend([(rim[0] - f, 0.0), (rim[0], -f)]);
                } else {
                    steps.extend([(rim[1], -f), (rim[1] + f, 0.0)]);
                }
            }
            steps.push((to, if (rim[1] - to).abs() < 1e-9 { -f } else { 0.0 }));
            self.through(&steps)
        };
        let mut base = outer(0.0, split, [split - rh, split])?.difference(&self.through(&[(t, t), (split + 1.0, t)])?);
        let mut lid = outer(split, self.height, [split, split + 4.0])?.difference(&self.through(&[(split - 1.0, t), (self.height - t, t)])?);

        let mut add_base: Vec<Manifold> = Vec::new();
        let mut add_lid: Vec<Manifold> = Vec::new();
        let mut cut_base: Vec<Manifold> = Vec::new();
        let mut cut_lid: Vec<Manifold> = Vec::new();
        // Box and lid come first; what follows is carried by them.
        let mut rest: Vec<Item> = Vec::new();
        let mut pins: Vec<f64> = Vec::new();
        let item = |name: &str, solid: Solid, lay: Lay, on: usize| Item { name: name.into(), solid, lay, on: Some(on), turns: None, follows: Vec::new(), in_place: true };

        // The hinge. Its line lies half the tongue below the split, so that
        // the tongue leaves the groove without rubbing.
        let axis = [face + 0.4 + e, split - TONGUE / 2.0];
        for x in self.hinges() {
            let open = if x < 0.0 { -1.0 } else { 1.0 };
            let half = self.hinge_half();
            let (own, other) = (self.lug(1.0, axis, false), self.lug(1.0, axis, true));
            add_base.push(bar(&own, x - half, x - half + LEAF[0]));
            add_base.push(bar(&own, x + half - LEAF[0], x + half));
            add_lid.push(bar(&other, x - LEAF[1] / 2.0, x + LEAF[1] / 2.0));
            let span = [x - half, x + half];
            cut_base.push(self.pin_hole(span, open, axis));
            cut_lid.push(bar(&hole_disc(self.pin + 2.0 * g).translate(at(axis[0], axis[1])), x - LEAF[1], x + LEAF[1]));
            rest.push(item("Hinge pin", self.pin_in(span, open, axis)?, Lay::AsItIs, 0));
            pins.push(2.0 * half - 1.6);
        }

        // The latches: a pin in two eyes of the box and one in two of the
        // lid, whatever holds them together.
        let front = -(face + OUT);
        let (low, high) = ([front, split - LOW], [front, split + self.high()]);
        let mut strain = None;
        for x in self.latch_places() {
            let open = if x < 0.0 { -1.0 } else { 1.0 };
            let span = [x - PLACE, x + PLACE];
            for (list, cuts, pin, up) in [(&mut add_base, &mut cut_base, low, false), (&mut add_lid, &mut cut_lid, high, true)] {
                let eye = self.lug(-1.0, pin, up);
                list.push(bar(&eye, x - PLACE, x - PLACE + EYE));
                list.push(bar(&eye, x + PLACE - EYE, x + PLACE));
                cuts.push(self.pin_hole(span, open, pin));
            }
            rest.push(item("Latch pin", self.pin_in(span, open, low)?, Lay::AsItIs, 0));
            rest.push(item("Latch pin", self.pin_in(span, open, high)?, Lay::AsItIs, 1));
            pins.extend([2.0 * PLACE - 1.6; 2]);
            if self.latch == Latch::Snap {
                let (part, bend) = self.snap(x, low, high)?;
                strain = Some(bend);
                rest.push(part);
            } else {
                let carrier = rest.len() + 2;
                let (lever, pin, hook) = self.toggle(x, low, high, carrier)?;
                pins.push(LATCH - 1.6);
                rest.extend([lever, pin, hook]);
            }
        }

        // Tabs with a hole for a padlock, one on the box and one on the lid.
        for x in self.tabs() {
            let (y0, reach) = (-(d / 2.0 - 0.4), face + 10.5);
            for (list, dir) in [(&mut add_base, -1.0), (&mut add_lid, 1.0)] {
                let z = |v: f64| (split + dir * v).clamp(0.0, self.height);
                let section = hull(&[], &[[y0, z(0.0)], [-reach, z(0.0)], [-reach, z(2.5)], [y0, z(2.5 + reach + y0)]]);
                let keep = pull(&boxy(TAB, 2.0 * reach).intersection(&disc(TAB).translate(at(0.0, 7.0 - reach)).union(&boxy(TAB, 2.0 * (reach - 7.0)))), -1.0, self.height + 1.0);
                let hole = pull(&hole_disc(6.5), -1.0, self.height + 1.0).translate(Vec3::new(0.0, 6.0 - reach, 0.0));
                list.push(along(&section, TAB).intersection(&keep).difference(&hole).translate(Vec3::new(x, 0.0, 0.0)));
            }
        }

        if self.handle {
            let half = self.handle_half();
            let pin = [-(d / 2.0 + f.max(0.4) + e + 1.0), split - self.handle_drop()];
            let inner = -(d / 2.0 - 0.4);
            let slope = (pin[0].abs() + inner) + e * std::f64::consts::SQRT_2;
            let eye = hull(&[(pin, e)], &[[inner, pin[1] + e], [inner, pin[1] - slope]]);
            for s in [-1.0, 1.0] {
                let outside = [half - EYE, half].map(|v| s * v);
                let inside = [half - 2.0 * EYE - 2.0 * SIDE - BRIDGE, half - EYE - 2.0 * SIDE - BRIDGE].map(|v| s * v);
                for x in [outside, inside] {
                    add_base.push(bar(&eye, x[0].min(x[1]), x[0].max(x[1])));
                }
                let span = [outside[1].min(inside[0]), outside[1].max(inside[0])];
                // Put in from between the eyes of the two sides.
                cut_base.push(self.pin_hole(span, -s, pin));
                rest.push(item("Handle pin", self.pin_in(span, -s, pin)?, Lay::AsItIs, 0));
                pins.push(span[1] - span[0] - 1.6);
            }
            rest.push(self.carry(half, pin)?);
        }

        let mut magnets = 0;
        if self.latch == Latch::Magnets {
            let [md, mh] = self.magnet;
            let c = (self.radius - t).max(md / 2.0);
            let off = (c - md / 2.0) / std::f64::consts::SQRT_2;
            let (mx, my) = (w / 2.0 - t - c + off, d / 2.0 - t - c + off);
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                if self.hinge && sy > 0.0 {
                    continue;
                }
                let post = |from: f64, to: f64| -> Result<Manifold> {
                    let round = pull(&disc(md + 3.2), from, to).translate(Vec3::new(sx * mx, sy * my, 0.0));
                    let (x, y) = ([sx * mx, sx * w], [sy * my, sy * d]);
                    let m = md / 2.0 + 1.6;
                    let fill = block([x[0].min(x[1]) - m * f64::from(sx < 0.0), y[0].min(y[1]), from], [x[0].max(x[1]), y[0].max(y[1]), to]);
                    Ok(round.union(&fill).intersection(&self.through(&[(from, t * 0.6), (to, t * 0.6)])?))
                };
                let hole = |from: f64, to: f64| pull(&hole_disc(md + 0.2), from, to).translate(Vec3::new(sx * mx, sy * my, 0.0));
                add_base.push(post(t - 0.3, split)?);
                add_lid.push(post(split, self.height - t + 0.3)?);
                cut_base.push(hole(split - mh - 0.2, split + 1.0));
                cut_lid.push(hole(split - 1.0, split + mh + 0.2));
                magnets += 2;
            }
        }

        // Walls that lift out, in ribs on the walls of the box.
        let top = split - 1.0;
        let slot = SHEET + 2.0 * g;
        let place = |n: u32, long: f64| -> Vec<f64> { (1..n).map(|i| -long / 2.0 + (long + SHEET) * f64::from(i) / f64::from(n) - SHEET / 2.0).collect() };
        let (xs, ys) = (place(self.columns, iw), place(self.rows, id));
        for (list, turned) in [(&xs, false), (&ys, true)] {
            for v in list {
                let across = if turned { iw } else { id };
                for s in [-1.0, 1.0] {
                    for k in [-1.0, 1.0] {
                        let mid = v + k * (slot / 2.0 + 0.7);
                        let (a, b) = (s * (across / 2.0 - RIB), s * (across / 2.0 + 0.4));
                        let (lo, hi) = (a.min(b), a.max(b));
                        add_base.push(if turned { block([lo, mid - 0.7, t - 0.2], [hi, mid + 0.7, top]) } else { block([mid - 0.7, lo, t - 0.2], [mid + 0.7, hi, top]) });
                    }
                }
            }
        }
        let (z0, z1) = (t + 0.1, top);
        let mid = (z0 + z1) / 2.0;
        for v in &xs {
            // Slots from above for the walls that cross it.
            let mut wall = block([v - SHEET / 2.0, -id / 2.0 + g, z0], [v + SHEET / 2.0, id / 2.0 - g, z1]);
            for y in &ys {
                wall = wall.difference(&block([v - 5.0, y - slot / 2.0, mid - 0.1], [v + 5.0, y + slot / 2.0, z1 + 1.0]));
            }
            rest.push(item("Divider, front to back", Solid::checked(wall)?, Lay::Flat, 0));
        }
        for v in &ys {
            let mut wall = block([-iw / 2.0 + g, v - SHEET / 2.0, z0], [iw / 2.0 - g, v + SHEET / 2.0, z1]);
            for x in &xs {
                wall = wall.difference(&block([x - slot / 2.0, v - 5.0, z0 - 1.0], [x + slot / 2.0, v + 5.0, mid + 0.1]));
            }
            rest.push(item("Divider, side to side", Solid::checked(wall)?, Lay::Face, 0));
        }

        if let Some(more) = all(add_base) {
            base = base.union(&more);
        }
        // Last, so that nothing added to the walls fills the groove.
        base = base.difference(&self.band(split - self.groove_depth(), split + 1.0, 0.0)?);
        lid = lid.union(&self.band(split - TONGUE, split + 0.5, g)?);
        if let Some(less) = all(cut_base) {
            base = base.difference(&less);
        }
        if let Some(more) = all(add_lid) {
            lid = lid.union(&more);
        }
        if let Some(less) = all(cut_lid) {
            lid = lid.difference(&less);
        }
        let mut items = vec![
            Item { name: "Case".into(), solid: Solid::checked(base)?, lay: Lay::AsItIs, on: None, turns: None, follows: Vec::new(), in_place: true },
            Item { name: "Lid".into(), solid: Solid::checked(lid)?, lay: Lay::Over, on: None, turns: self.hinge.then_some((axis, 180.0)), follows: Vec::new(), in_place: true },
        ];
        if self.hinge {
            items[1].on = Some(0);
        }
        items.extend(rest);
        if self.seal > 0.0 {
            let room = (self.groove() - self.seal) / 2.0;
            let floor = split - self.groove_depth();
            let mut seal = item("Seal", Solid::checked(self.band(floor, floor + self.seal, room)?)?, Lay::AsItIs, 0);
            seal.in_place = false;
            items.push(seal);
        }
        Ok(Made { items, inside: [iw, id, self.height - 2.0 * t], magnets, pins, strain })
    }

    /// A latch in one bowed piece. It turns on the pin of the lid, and its
    /// lower end clicks under the pin of the box.
    fn snap(&self, x: f64, low: [f64; 2], high: [f64; 2]) -> Result<(Item, f64)> {
        let g = self.gap;
        let half = self.pin / 2.0;
        // Drawn where the pull of the lower end puts it: the hole hangs on
        // the upper pin and the seat lies against the lower one.
        let up = [high[0], high[1] - g];
        let thick = 2.2;
        let seat = half + 0.05;
        let mid = seat + thick / 2.0;
        // Half an ellipse from the upper pin out and round below the lower.
        let (tall, bow) = ((up[1] - low[1] + mid) / 2.0, 6.0);
        let centre = up[1] - tall;
        let mut line: Vec<[f64; 2]> = (0..=20).map(|i| (90.0 - 9.0 * f64::from(i)).to_radians()).map(|a| [up[0] - bow * a.cos(), centre + tall * a.sin()]).collect();
        // On round the pin, towards the case: this end has to spring out.
        line.extend((1..=5).map(|i| (HOLD / 5.0 * f64::from(i)).to_radians()).map(|a| [low[0] + mid * a.sin(), low[1] - mid * a.cos()]));
        // A tab for the finger.
        let end = [low[0] - bow * 0.55, low[1] - mid + 0.4];
        let tab = strip(&[end, [low[0] - bow - 0.5, low[1] - 9.0]], thick);
        let section = strip(&line, thick)
            .union(&hull(&[(up, half + g + 1.8)], &[]))
            .union(&tab)
            .difference(&hole_disc(2.0 * (half + g)).translate(at(up[0], up[1])))
            .difference(&hole_disc(2.0 * seat).translate(at(low[0], low[1])));
        let solid = Solid::checked(bar(&section, x - LATCH / 2.0, x + LATCH / 2.0))?;
        // How far it is stretched to pass the pin, and what that does to
        // the bow: a bar bent by a pull beside it.
        let lift = half - seat * HOLD.to_radians().cos();
        let length = 2.0 * tall * 1.2;
        let bend = 1.5 * thick * lift / (bow * 0.7 * length) * 100.0;
        let item = Item { name: "Latch".into(), solid, lay: Lay::Side, on: Some(1), turns: Some((up, 110.0)), follows: Vec::new(), in_place: true };
        Ok((item, bend))
    }

    /// A toggle latch: the lever, its pin and the hook. `carrier` is the
    /// place of the lever in the list of all pieces.
    fn toggle(&self, x: f64, low: [f64; 2], high: [f64; 2], carrier: usize) -> Result<(Item, Item, Item)> {
        let g = self.gap;
        let half = self.pin / 2.0;
        // The pull of the hook takes up the play: the lever hangs on the
        // lower pin, and the hook on the pin of the lever.
        let turn = [low[0], low[1] + g];
        let past = PAST.to_radians();
        let carry = [turn[0] + THROW * past.sin(), turn[1] - THROW * past.cos()];
        let ring = half + 1.7;
        let outside = turn[0] - ring;
        let foot = carry[1] - ring - 0.5;
        let end = foot - 12.0;
        let cheek = hull(&[(turn, ring), (carry, ring)], &[[outside, end + 1.0], [outside, turn[1]], [outside + 4.0, end + 1.0]]);
        let grip = hull(&[], &[[outside, foot], [outside + 4.0, foot], [outside + 4.0, end + 1.0], [outside + 3.0, end], [outside, end]]);
        let wide = (LATCH - BRIDGE) / 2.0 - SIDE;
        let (a, b) = (x - LATCH / 2.0, x + LATCH / 2.0);
        let open = if x < 0.0 { -1.0 } else { 1.0 };
        let lever = bar(&cheek, a, a + wide)
            .union(&bar(&cheek, b - wide, b))
            .union(&bar(&grip, a, b).difference(&bar(&boxy(20.0, 12.0).translate(at(turn[0], foot)), x - BRIDGE / 2.0 - SIDE, x + BRIDGE / 2.0 + SIDE)))
            .difference(&bar(&hole_disc(self.pin + 2.0 * g).translate(at(turn[0], turn[1])), a - 1.0, b + 1.0))
            .difference(&self.pin_hole([a, b], open, carry));
        // The hook: an eye on the lever, round in front of the lower pin,
        // and over the upper one.
        let eye = [carry[0], carry[1] + g];
        let thick = 2.4;
        let seat = half + 0.15;
        let middle = seat + thick / 2.0;
        let over = [high[0], high[1] - (seat - half)];
        let bow = half + 0.7 + thick / 2.0;
        let mut line = vec![eye, [turn[0] - bow, low[1] - 2.0], [turn[0] - bow, low[1] + 2.0], [over[0] - middle, over[1] - 0.5]];
        // The end stops short, or it would not come off the pin again.
        line.extend((0..=10).map(|i| (15.0 * f64::from(i)).to_radians()).map(|t| [over[0] - middle * t.cos(), over[1] + middle * t.sin()]));
        let section = strip(&line, thick)
            .union(&hull(&[(eye, half + g + 1.7)], &[]))
            .difference(&hole_disc(2.0 * (half + g)).translate(at(eye[0], eye[1])))
            .difference(&hull(&[(over, seat), ([over[0], over[1] - 1.5], seat)], &[]));
        let hook = Solid::checked(bar(&section, x - BRIDGE / 2.0, x + BRIDGE / 2.0))?;

        // As the lever comes up, the hook rises straight until it is over
        // the pin, and then swings out of the way.
        let far = 100.0;
        let reach = [over[0] - eye[0], over[1] - eye[1]];
        let (long, lean) = (reach[0].hypot(reach[1]), reach[1].atan2(-reach[0]));
        let own = [turn[0] - eye[0], eye[1] - turn[1]];
        let relative = |deg: f64| -> f64 {
            let th = deg.to_radians();
            // Seen with the front to the right: turning is anticlockwise.
            let out = own[0] * th.cos() - own[1] * th.sin();
            let ahead = (turn[0] - over[0]) + out;
            let stand = (-ahead / long).clamp(-1.0, 1.0).acos();
            let swing = ((deg - 80.0) / (far - 80.0)).clamp(0.0, 1.0) * 28.0;
            (stand - lean).to_degrees() - swing - deg
        };
        let last = relative(far);
        let follows = (0..72)
            .map(|i| 5.0 * f64::from(i))
            .map(|deg| if deg <= far { relative(deg) } else { last * (360.0 - deg) / (360.0 - far) })
            .collect();
        let part = |name: &str, solid: Solid, lay: Lay, on: usize| Item { name: name.into(), solid, lay, on: Some(on), turns: None, follows: Vec::new(), in_place: true };
        let mut lever = part("Lever", Solid::checked(lever)?, Lay::Face, 0);
        lever.turns = Some((turn, far));
        let pin = part("Lever pin", self.pin_in([a, b], open, carry)?, Lay::AsItIs, carrier);
        let mut hook = part("Hook", hook, Lay::Side, carrier);
        hook.turns = Some((eye, 0.0));
        hook.follows = follows;
        Ok((lever, pin, hook))
    }

    /// The carrying handle, hanging down in front of the case.
    fn carry(&self, half: f64, pin: [f64; 2]) -> Result<Item> {
        let e = GRIP / 2.0;
        let x = half - EYE - SIDE;
        let drop = FINGERS + self.eye();
        // One section in front view, with rounded corners below.
        let arm = |s: f64| {
            let (a, b) = (s * x, s * (x - BRIDGE));
            bar(&hull(&[(pin, e)], &[[pin[0] - e, pin[1] - drop], [pin[0] + e, pin[1] - drop]]), a.min(b), a.max(b))
        };
        // The grip: eight sides, wider than it is deep.
        let (gy, gz, c) = (e, 5.0, 1.8);
        let ring: Vec<[f64; 2]> = [(gy, gz - c), (gy - c, gz), (c - gy, gz), (-gy, gz - c), (-gy, c - gz), (c - gy, -gz), (gy - c, -gz), (gy, c - gz)].iter().map(|p| [pin[0] + p.0, pin[1] - drop + 1.0 + p.1]).collect();
        let solid = arm(-1.0)
            .union(&arm(1.0))
            .union(&bar(&hull(&[], &ring), -x, x))
            .difference(&bar(&hole_disc(self.pin + 2.0 * self.gap).translate(at(pin[0], pin[1])), -x - 1.0, x + 1.0));
        Ok(Item { name: "Handle".into(), solid: Solid::checked(solid)?, lay: Lay::Face, on: Some(0), turns: Some((pin, 100.0)), follows: Vec::new(), in_place: true })
    }
}

fn up(v: f64) -> f64 {
    ((v - 1e-9) * 10.0).ceil() / 10.0
}

fn down(v: f64) -> f64 {
    ((v + 1e-9) * 10.0).floor() / 10.0
}

impl Limit {
    pub fn text(&self) -> String {
        let (f, n) = (self.field, r(self.number));
        match self.why {
            "least" => format!("`{f}` is at least {n} here"),
            "most" => format!("`{f}` is at most {n} here"),
            "hinge" => "latches that move need a hinge at the back: set `hinge`, or use magnets".into(),
            "handle" if f == "latches" => "a handle needs a latch on both sides of it: set `latches` to 2".into(),
            "handle" => format!("with a handle `{f}` is at least {n} mm"),
            _ => format!("`{f}` is at least {n} mm for this lid and what is on the case"),
        }
    }
}

impl Item {
    /// The piece as it prints, standing on Z = 0 in the middle of X and Y.
    pub fn laid(&self) -> Solid {
        let m = &self.solid.0;
        let turned = match self.lay {
            Lay::AsItIs => m.clone(),
            Lay::Over => m.rotate(180.0, 0.0, 0.0),
            Lay::Side | Lay::Flat => m.rotate(0.0, 90.0, 0.0),
            Lay::Face => m.rotate(90.0, 0.0, 0.0),
        };
        let s = Solid(turned);
        let (lo, hi) = s.bounds();
        s.translated(-glam::DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z))
    }
}
