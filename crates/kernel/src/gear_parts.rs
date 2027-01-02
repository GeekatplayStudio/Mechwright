//! What goes with gears: printed shafts, several toothed wheels in one
//! piece, a hand crank, and a planetary gearbox in a closed housing.
//!
//! Every piece is built on Z = 0 the way it prints, and knows where it goes
//! when all is put together.

use std::f64::consts::{PI, TAU};

use glam::{DMat4, DVec3};
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::components::{boxy, circle_of, disc, hole_disc, pull, rod};
use crate::fasteners::{MetricSize, info};
use crate::gears::{GearKind, GearSpec};
use crate::mechanisms::{PlanetaryPlan, planetary_plan};
use crate::mesh::{BoolOp, Solid};
use crate::shaft_bore::{BoreShape, Hub, Seat, Shaft, Web};
use crate::shape::{Child, Fill, Shape, Transform};
use crate::{KernelError, Result};

/// Room between two pieces above each other, mm.
const LEVEL: f64 = 0.2;
/// Lengths M3 screws are sold in.
const SCREWS: [f64; 12] = [6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0];

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

/// A number that does not go with the others, and the nearest that does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub field: &'static str,
    /// The number is the largest possible one, not the smallest.
    pub most: bool,
    pub number: f64,
}

impl Limit {
    fn refuse(self) -> KernelError {
        KernelError::InvalidDimension(format!("`{}` is at {} {} here", self.field, if self.most { "most" } else { "least" }, (self.number * 100.0).round() / 100.0))
    }
}

/// The number is rounded to a tenth to the safe side before it is compared,
/// so that the one that is named does work.
fn at_least(field: &'static str, now: f64, least: f64) -> Option<Limit> {
    let number = (least * 10.0 - 1e-6).ceil() / 10.0;
    (now < number - 1e-9).then_some(Limit { field, most: false, number })
}

fn at_most(field: &'static str, now: f64, most: f64) -> Option<Limit> {
    let number = ((most * 10.0 + 1e-6).floor() / 10.0).max(0.0);
    (now > number + 1e-9).then_some(Limit { field, most: true, number })
}

/// The largest shaft whose hole stays within `room` of the axis.
fn widest(shaft: &Shaft, room: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 200.0);
    for _ in 0..50 {
        let mid = (lo + hi) / 2.0;
        if shaft.reach(mid) <= room { lo = mid } else { hi = mid }
    }
    lo
}

/// One piece as it prints, and where it goes.
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub shape: Shape,
    /// From the piece as it prints to its place in the whole.
    pub place: DMat4,
    /// Turns for one turn of the first piece that turns, against what
    /// carries it.
    pub ratio: Option<f64>,
    /// The piece that carries it, by its place in the list.
    pub on: Option<usize>,
    /// It turns about its own axis with nothing driving it.
    pub free: bool,
}

fn item(name: impl Into<String>, solid: &Solid, place: DMat4) -> Item {
    Item { name: name.into(), shape: Shape::Fixed(solid.mesh().into()), place, ratio: None, on: None, free: false }
}

fn up(z: f64) -> DMat4 {
    DMat4::from_translation(DVec3::new(0.0, 0.0, z))
}

/// Turned over, so that what was at height 0 is at `z`.
fn over(z: f64) -> DMat4 {
    up(z) * DMat4::from_rotation_x(PI)
}

// ---------------------------------------------------------------------------
// A shaft
// ---------------------------------------------------------------------------

/// A shaft to print, for the holes of [`crate::shaft_bore`]. The hole has
/// the room; the shaft has its plain size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrintedShaft {
    pub shape: BoreShape,
    pub size: f64,
    pub flat: Option<f64>,
    pub length: f64,
    /// Lying, its layers run along it, and it does not snap between them.
    pub lying: bool,
}

impl PrintedShaft {
    pub fn limit(&self) -> Option<Limit> {
        // Finer ribs than this are thinner than two lines of plastic.
        let least = if self.shape == BoreShape::Spline { 6.0 } else { 2.0 };
        at_least("size", self.size, least).or_else(|| at_most("size", self.size, 100.0)).or_else(|| at_least("length", self.length, 5.0)).or_else(|| at_most("length", self.length, 500.0))
    }

    pub fn build(&self) -> Result<Solid> {
        if self.shape == BoreShape::Keyway {
            return bad("a shaft with a key is not printed: use spline, hex, square, d or double_d");
        }
        if let Some(l) = self.limit() {
            return Err(l.refuse());
        }
        let mut face = Shaft { shape: self.shape, flat: self.flat, clearance: 0.0 }.section(self.size)?;
        if self.lying {
            // Something flat to lie on, where there is nothing flat.
            let low = match self.shape {
                BoreShape::Round => Some(0.45),
                BoreShape::Spline => Some(0.36),
                _ => None,
            };
            if let Some(low) = low {
                let half = boxy(4.0 * self.size, 4.0 * self.size).translate(Vec2::new((low - 2.0) * self.size, 0.0));
                face = face.intersection(&half);
            }
        }
        // The ends are a little slimmer, to go into the hole easily.
        let edge = (0.05 * self.size).clamp(0.2, 0.6);
        let slim = |by: f64| crate::profile::offset(&face, -by);
        let (h, half) = (self.length, edge / 2.0);
        let mut body = pull(&face, edge, h - edge);
        for (from, to, by) in [(0.0, half, edge), (half - 0.01, edge + 0.01, half), (h - edge - 0.01, h - half + 0.01, half), (h - half, h, edge)] {
            body = body.union(&pull(&slim(by), from, to));
        }
        let solid = Solid::checked(body)?;
        if !self.lying {
            return Ok(solid);
        }
        // The side that faces +X goes down, and the shaft runs along X.
        let lay = DMat4::from_cols((-DVec3::Z).extend(0.0), DVec3::Y.extend(0.0), DVec3::X.extend(0.0), DVec3::ZERO.extend(1.0));
        let solid = solid.transformed(&lay);
        let (lo, hi) = solid.bounds();
        Ok(solid.transformed(&DMat4::from_translation(DVec3::new(-(lo.x + hi.x) / 2.0, 0.0, -lo.z))))
    }
}

// ---------------------------------------------------------------------------
// Several wheels in one piece
// ---------------------------------------------------------------------------

/// Two or three spur gears on one shaft, in one piece.
#[derive(Clone, Debug, PartialEq)]
pub struct Compound {
    /// Teeth, module and width of each, from the plate up.
    pub wheels: Vec<(u32, f64, f64)>,
    pub bore: f64,
    pub shaft: Shaft,
    pub backlash: f64,
    /// How much longer the smaller of two neighbours is, so that the gear
    /// that runs with it does not rub on the larger one.
    pub gap: f64,
}

impl Compound {
    fn spec(&self, i: usize) -> GearSpec {
        let (teeth, module, thickness) = self.wheels[i];
        GearSpec { teeth, module, thickness, bore: self.bore, shaft: self.shaft, backlash: self.backlash, ..GearSpec::default() }
    }

    /// The widest shaft hole there is room for.
    pub fn widest_bore(&self) -> f64 {
        let root = |i: usize| {
            let g = self.spec(i);
            g.pitch_radius() - 1.25 * g.module
        };
        let room = (0..self.wheels.len()).map(root).fold(f64::INFINITY, f64::min);
        widest(&self.shaft, (room - 0.8).min(0.8 * room))
    }

    pub fn limit(&self) -> Option<Limit> {
        let finest = self.wheels.iter().map(|w| w.1).fold(f64::INFINITY, f64::min);
        at_most("backlash", self.backlash, finest).or_else(|| (self.bore > 0.0).then(|| at_most("bore", self.bore, self.widest_bore())).flatten())
    }

    /// Whether a wheel hangs over the one below it, and needs supports.
    pub fn overhangs(&self) -> bool {
        (1..self.wheels.len()).any(|i| self.spec(i).outer_radius() > self.spec(i - 1).outer_radius() + 0.01)
    }

    /// The wheels as gears: each with the height it starts at.
    pub fn gears(&self) -> Result<Vec<(f64, GearSpec)>> {
        if !(2..=3).contains(&self.wheels.len()) {
            return bad("two or three wheels go in one piece");
        }
        if !(0.0..=20.0).contains(&self.gap) {
            return bad("the gap between two wheels is 0 to 20 mm");
        }
        if let Some(l) = self.limit() {
            return Err(l.refuse());
        }
        let mut list: Vec<GearSpec> = (0..self.wheels.len()).map(|i| self.spec(i)).collect();
        let (mut starts, mut z) = (Vec::new(), 0.0);
        for i in 0..list.len() {
            let wide = |k: usize| self.spec(k).outer_radius();
            let mut from = z;
            if i > 0 && wide(i) <= wide(i - 1) {
                list[i].thickness += self.gap;
            } else if i > 0 {
                list[i - 1].thickness += self.gap;
                from += self.gap;
            }
            z = from + list[i].thickness;
            starts.push(from);
        }
        Ok(starts.into_iter().zip(list).collect())
    }

    /// One part, which still knows its gears.
    pub fn shape(&self) -> Result<Shape> {
        let children = self.gears()?.into_iter().map(|(z, g)| Child::new(Shape::Gear(g), Fill::Solid, Transform::at([0.0, 0.0, z]))).collect();
        Ok(Shape::Group { op: BoolOp::Add, children })
    }
}

// ---------------------------------------------------------------------------
// A hand crank
// ---------------------------------------------------------------------------

/// An arm on a shaft with a knob that turns on it. The arm points along -X,
/// so that the flat of the shaft and the set screw stay free at +X.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crank {
    /// From the shaft to the middle of the knob.
    pub radius: f64,
    pub thickness: f64,
    pub bore: f64,
    pub shaft: Shaft,
    pub knob: f64,
    pub knob_length: f64,
    /// Room round what turns, mm per side.
    pub clearance: f64,
}

/// The crank's hub stands out this far, for its set screw.
const CRANK_HUB: f64 = 8.0;
const CAP: f64 = 2.0;

impl Crank {
    /// The post the knob turns on.
    fn post(&self) -> f64 {
        (0.4 * self.knob).clamp(7.0, 14.0)
    }

    fn cap(&self) -> f64 {
        self.post() + 5.0
    }

    /// The hollow at the end of the knob, for the cap and the screw's head.
    fn hollow(&self) -> f64 {
        CAP + info(MetricSize::M3).socket_head_height + 0.3 + LEVEL
    }

    fn hub(&self) -> f64 {
        2.0 * (self.shaft.reach(self.bore) + 4.0)
    }

    /// How far the post stands out of the arm.
    fn high(&self) -> f64 {
        self.knob_length - self.hollow() + 2.0 * LEVEL
    }

    fn seat(&self) -> Seat {
        let screw = if matches!(self.shaft.shape, BoreShape::Round | BoreShape::D | BoreShape::DoubleD | BoreShape::Keyway) { 3.0 } else { 0.0 };
        Seat { size: self.bore, shaft: self.shaft, hub: Some(Hub { diameter: self.hub(), height: CRANK_HUB, screw }), web: Web::Solid }
    }

    /// The set screw in its hub, for a shaft one can press on.
    pub fn set_screw(&self) -> Option<crate::bought::Bought> {
        self.seat().set_screw()
    }

    /// The longest screw that does not come out of the arm.
    pub fn screw(&self) -> f64 {
        let room = CAP + self.high() + self.thickness - 1.2;
        SCREWS.iter().rev().copied().find(|l| *l <= room).unwrap_or(SCREWS[0])
    }

    pub fn limit(&self) -> Option<Limit> {
        at_least("thickness", self.thickness, 4.0)
            .or_else(|| at_least("knob", self.knob, 17.0 + 2.0 * self.clearance))
            .or_else(|| at_least("knob_length", self.knob_length, self.hollow() + 10.0))
            .or_else(|| at_least("bore", self.bore, 2.0))
            .or_else(|| at_most("bore", self.bore, 60.0))
            .or_else(|| at_least("radius", self.radius, (self.hub() + self.knob) / 2.0 + 1.0))
    }

    /// Arm, knob and cap.
    pub fn parts(&self) -> Result<Vec<Item>> {
        if !(0.05..=1.0).contains(&self.clearance) {
            return bad("the room round the knob's post is 0.05 to 1 mm");
        }
        if let Some(l) = self.limit() {
            return Err(l.refuse());
        }
        let screw = info(MetricSize::M3);
        let (post, t, high) = (self.post(), self.thickness, self.high());
        let (big, small) = (self.hub() / 2.0, post / 2.0 + 3.5);
        // Two round ends with straight sides between them.
        let lean = ((big - small) / self.radius).acos();
        let arc = |x: f64, r: f64, from: f64, to: f64| (0..=32).map(move |i| PI + from + (to - from) * f64::from(i) / 32.0).map(move |a| Vec2::new(x + r * a.cos(), r * a.sin()));
        let face = CrossSection::new(vec![arc(-self.radius, small, -lean, lean).chain(arc(0.0, big, lean, TAU - lean)).collect()]);
        let arm = self.seat().finish(Solid::checked(pull(&face, 0.0, t))?, 0.0, t, big, 0.0, false)?;
        let foot = Vec3::new(-self.radius, 0.0, 0.0);
        let arm = arm.0.union(&rod(post, t / 2.0, t + high).translate(foot)).difference(&pull(&hole_disc(screw.tap_drill), (t + high + CAP - self.screw() - 1.0).max(1.0), t + high + 1.0).translate(foot));

        let (r, l, edge) = (self.knob / 2.0, self.knob_length, 1.0);
        let round = |r: f64, top: f64, from: f64, to: f64| Manifold::cylinder(to - from, r, top, 96).translate(Vec3::new(0.0, 0.0, from));
        let knob = round(r - edge, r, 0.0, edge).union(&round(r, r, edge - 0.001, l - edge)).union(&round(r, r - edge, l - edge - 0.001, l));
        let knob = knob.difference(&rod(post + 2.0 * self.clearance, -1.0, l + 1.0)).difference(&rod(self.cap() + 1.0, l - self.hollow(), l + 1.0));
        let cap = pull(&disc(self.cap()).difference(&hole_disc(screw.clearance_normal)), 0.0, CAP);

        let at = |z: f64| DMat4::from_translation(DVec3::new(-self.radius, 0.0, z));
        Ok(vec![
            Item { ratio: Some(1.0), ..item("Crank arm", &Solid::checked(arm)?, DMat4::IDENTITY) },
            Item { on: Some(0), free: true, ..item("Crank knob", &Solid::checked(knob)?, at(t + LEVEL)) },
            Item { on: Some(0), ..item("Crank cap", &Solid::checked(cap)?, at(t + high)) },
        ])
    }
}

// ---------------------------------------------------------------------------
// A closed planetary gearbox
// ---------------------------------------------------------------------------

/// A planetary gear set in a housing. The motor turns the sun from below;
/// the carrier turns slower, the same way, and its shaft comes out on top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanetaryBox {
    pub module: f64,
    pub sun: u32,
    pub planet: u32,
    pub planets: u32,
    pub thickness: f64,
    /// The hole in the sun.
    pub bore: f64,
    pub input: Shaft,
    /// The shaft that comes out.
    pub output: f64,
    pub output_shape: BoreShape,
    pub output_length: f64,
    pub wall: f64,
    /// Room round what turns, mm per side, and the play of the teeth.
    pub clearance: f64,
}

/// The sizes that follow from it.
struct Inside {
    plan: PlanetaryPlan,
    /// Radius of the room above the ring's teeth.
    room: f64,
    /// Radius of the sun's hub.
    hub: f64,
    pin: f64,
    disc: f64,
    floor: f64,
    /// Heights: the carrier's underside, and the top of the housing.
    carrier: f64,
    top: f64,
}

/// How far the cover reaches into the housing.
const LIP: f64 = 1.5;

impl PlanetaryBox {
    fn inside(&self) -> Result<Inside> {
        let (c, t) = (self.clearance, self.thickness);
        if !(0.05..=0.6).contains(&c) {
            return bad("the clearance of a gearbox is 0.05 to 0.6 mm");
        }
        let mut plan = planetary_plan(self.module, self.sun, self.planet, self.planets, t, 0.0, 1.0, c)?;
        let root = |g: &GearSpec| g.tooth().map_or(0.0, |t| t.root);
        let (room, hub, planet) = (root(&plan.ring), root(&plan.sun) - 0.1, root(&plan.planet));
        let pin = ((1.6 * (planet - 1.6 - c)).clamp(3.0, 8.0) * 2.0).floor() / 2.0;
        let disc = (0.8 * pin).max(4.0);
        let floor = self.wall.max(2.4);
        let carrier = floor + t + 3.0 * LEVEL;
        plan.sun.bore = self.bore;
        plan.sun.shaft = self.input;
        plan.sun.hub = Some(Hub { diameter: 2.0 * hub, height: floor + LEVEL, screw: 0.0 });
        plan.planet.bore = pin + 2.0 * c;
        Ok(Inside { plan, room, hub, pin, disc, floor, carrier, top: carrier + disc + LEVEL + LIP })
    }

    /// What does not fit, when the tooth counts go together.
    pub fn limit(&self) -> Option<Limit> {
        let first = at_least("thickness", self.thickness, 4.0).or_else(|| at_least("wall", self.wall, 2.0)).or_else(|| at_least("output_length", self.output_length, 3.0)).or_else(|| at_least("bore", self.bore, 2.0)).or_else(|| at_least("output", self.output, self.least_output()));
        if first.is_some() {
            return first;
        }
        let small = |b: &PlanetaryBox| {
            b.inside().is_ok_and(|i| i.plan.planet.tooth().map_or(0.0, |t| t.root) >= i.pin / 2.0 + b.clearance + 1.6 - 1e-9 && widest(&b.input, i.hub - 1.2) >= 2.0 && widest(&b.out(), b.journal_room(&i)) >= b.least_output())
        };
        if !small(self) {
            // Larger teeth make room for everything.
            let module = (1..200).map(|i| ((self.module * 20.0).floor() + f64::from(i)) / 20.0).find(|m| small(&PlanetaryBox { module: *m, ..*self }))?;
            return Some(Limit { field: "module", most: false, number: module });
        }
        let i = self.inside().ok()?;
        at_most("bore", self.bore, widest(&self.input, i.hub - 1.2)).or_else(|| at_most("output", self.output, widest(&self.out(), self.journal_room(&i))))
    }

    /// Thinner shafts break off, and finer ribs are not printed.
    fn least_output(&self) -> f64 {
        if self.output_shape == BoreShape::Spline { 6.0 } else { 3.0 }
    }

    fn out(&self) -> Shaft {
        Shaft { shape: self.output_shape, ..Default::default() }
    }

    /// How far the output shaft may reach: it stands between the pins.
    fn journal_room(&self, i: &Inside) -> f64 {
        i.plan.distance - i.pin / 2.0 - 1.0
    }

    /// Turns of the output for one of the input.
    pub fn ratio(&self) -> f64 {
        f64::from(self.sun) / f64::from(2 * (self.sun + self.planet))
    }

    /// Pins, their diameter and length: to buy, when they are not printed.
    pub fn pins(&self) -> Result<(u32, f64, f64)> {
        let i = self.inside()?;
        Ok((self.planets, i.pin, self.thickness + 2.0 * LEVEL + i.disc))
    }

    /// How many M3 screws hold the cover, and how long they are.
    pub fn screws(&self) -> Result<(u32, f64)> {
        let i = self.inside()?;
        let least = i.floor + 6.0;
        Ok((if i.room > 45.0 { 6 } else { 4 }, SCREWS.iter().copied().find(|l| *l >= least).unwrap_or(20.0)))
    }

    /// Housing, sun, carrier, planets, pins and cover.
    pub fn parts(&self) -> Result<Vec<Item>> {
        if self.output_shape == BoreShape::Keyway {
            return bad("the output shaft is round, d, double_d, hex, square or spline");
        }
        // Tooth counts that do not go together say so themselves.
        let i = self.inside()?;
        if let Some(l) = self.limit() {
            return Err(l.refuse());
        }
        let (c, t) = (self.clearance, self.thickness);
        let screw = info(MetricSize::M3);
        let (count, long) = self.screws()?;
        // A round body with an ear round each screw.
        let ear = i.room + screw.tap_drill / 2.0 + 2.0;
        let place = |cs: &CrossSection| circle_of(cs, 2.0 * ear, count);
        let outline = disc(2.0 * (i.room + self.wall)).union(&place(&disc(screw.tap_drill + 5.0)));

        // The ring's teeth stand on the floor and reach into the wall.
        let sunk = 0.4;
        let ring = GearSpec { thickness: t + 2.0 * LEVEL + sunk, kind: GearKind::Ring { rim: 0.6 * self.wall, smallest_mate: self.planet }, ..i.plan.ring.clone() }.build()?;
        let housing = pull(&outline, 0.0, i.top)
            .difference(&rod(2.0 * i.room, i.floor, i.top + 1.0))
            .union(&ring.0.rotate(0.0, 0.0, i.plan.ring_turn_deg).translate(Vec3::new(0.0, 0.0, i.floor - sunk)))
            .difference(&rod(2.0 * (i.hub + c), -1.0, i.floor + 1.0))
            .difference(&pull(&place(&hole_disc(screw.tap_drill)), i.top - (long - i.floor) - 1.0, i.top + 1.0));

        let pins: Vec<([f64; 3], f64)> = (0..self.planets).map(|k| i.plan.planet_at(k)).collect();
        // The pins are pressed in: a quarter of the room of what turns.
        let holes = circle_of(&disc(i.pin + c / 2.0), 2.0 * i.plan.distance, self.planets).rotate(-180.0 / f64::from(self.planets));
        let journal = 2.0 * self.out().reach(self.output);
        let (from, through) = (i.disc, i.disc + LEVEL + LIP + i.floor + 0.5);
        let carrier = pull(&disc(2.0 * (i.room - c)).difference(&holes), 0.0, i.disc)
            .union(&rod(journal, from - 1.0, through))
            .union(&pull(&self.out().section(self.output)?, through - 0.5, through + self.output_length));

        let lip = disc(2.0 * (i.room - c)).difference(&disc(2.0 * (i.room - c) - 4.0));
        let cover = pull(&outline, 0.0, i.floor).union(&pull(&lip, i.floor - 0.5, i.floor + LIP));
        let cover = cover.difference(&rod(journal + 2.0 * c, -1.0, i.floor + LIP + 1.0)).difference(&pull(&place(&hole_disc(screw.clearance_normal)), -1.0, i.floor + LIP + 1.0));

        let slow = self.ratio();
        let low = i.floor + LEVEL;
        let mut out = vec![
            item("Gearbox housing", &Solid::checked(housing)?, DMat4::IDENTITY),
            Item { ratio: Some(1.0), ..item("Sun gear", &i.plan.sun.build()?, over(low + t)) },
            Item { ratio: Some(slow), ..item("Carrier with shaft", &Solid::checked(carrier)?, up(i.carrier)) },
        ];
        let planet = i.plan.planet.build()?;
        // Against the carrier, which goes round with them.
        let spin = -(1.0 - slow) * f64::from(self.sun) / f64::from(self.planet);
        for (k, (at, turn)) in pins.iter().enumerate() {
            let place = DMat4::from_translation(DVec3::new(at[0], at[1], low)) * DMat4::from_rotation_z(turn.to_radians());
            out.push(Item { ratio: Some(spin), on: Some(2), ..item(format!("Planet gear {}", k + 1), &planet, place) });
        }
        let (_, pin, length) = self.pins()?;
        let shaft = PrintedShaft { shape: BoreShape::Round, size: pin, flat: None, length, lying: true }.build()?;
        // It lies along X with its middle 0.45 of its size up.
        let stand = DMat4::from_rotation_y(-PI / 2.0) * up(-0.45 * pin);
        for (k, (at, _)) in pins.iter().enumerate() {
            let place = DMat4::from_translation(DVec3::new(at[0], at[1], low + length / 2.0)) * stand;
            out.push(Item { on: Some(2), ..item(format!("Planet pin {}", k + 1), &shaft, place) });
        }
        out.push(item("Gearbox cover", &Solid::checked(cover)?, over(i.top + i.floor)));
        Ok(out)
    }

    /// Outside width and height without the shaft, mm.
    pub fn size(&self) -> Result<(f64, f64)> {
        let i = self.inside()?;
        let ear = i.room + info(MetricSize::M3).tap_drill + 4.5;
        Ok((2.0 * ear.max(i.room + self.wall), i.top + i.floor))
    }
}
