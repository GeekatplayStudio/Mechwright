//! Drives with a large reduction in one step, the cycloidal reducer and
//! the strain-wave drive, and a helper that plans a train of spur gears
//! from speeds and a torque.

use std::f64::consts::{PI, TAU};
use std::sync::Mutex;

use glam::DVec2;
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::OpType;
use serde::{Deserialize, Serialize};

use crate::drives::{bored, disc, opening, pull};
use crate::fits::{self, Conditions, Fit};
use crate::gears::{GearKind, GearSpec, mesh_pair};
use crate::mesh::Solid;
use crate::{KernelError, Result, positive};

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

fn at(cs: CrossSection, p: DVec2) -> CrossSection {
    cs.translate(Vec2::new(p.x, p.y))
}

fn all(list: &[CrossSection]) -> CrossSection {
    CrossSection::batch_boolean(list, OpType::Add)
}

/// A part of a reducer in its place, standing as it works.
pub struct Part {
    pub name: &'static str,
    pub solid: Solid,
    pub at: [f64; 3],
    pub turn_deg: f64,
    /// Turns for each turn of the input. `None`: it stands still.
    pub ratio: Option<f64>,
    /// The part (by its place in the list) that carries this one.
    pub parent: Option<usize>,
    /// Turned over for printing.
    pub flip: bool,
}

// ---- cycloidal reducer --------------------------------------------------------

/// Room between parts that lie on each other, mm.
const LAYER: f64 = 0.4;
/// The widest play of a strain-wave drive, mm per side.
pub const MOST_WAVE_PLAY: f64 = 0.4;

/// The measures of a cycloidal reducer, mm.
#[derive(Clone, Debug)]
pub struct Cycloid {
    /// Lobes of the disc: turns of the input for one of the output.
    pub ratio: u32,
    pub discs: u32,
    /// Circle of the ring pins, and their radius.
    pub ring: f64,
    pub pin: f64,
    /// How far the discs are off the middle.
    pub offset: f64,
    /// Circle of the output pins, their radius and number.
    pub out_ring: f64,
    pub out_pin: f64,
    pub out_pins: u32,
    pub outer: f64,
    pub thickness: f64,
    pub bore: f64,
    pub play: f64,
    /// Radii of the eccentric: its foot, each cam, its top.
    foot: f64,
    cams: Vec<f64>,
    top: f64,
}

impl Cycloid {
    /// Choose the measures for a reduction inside an outer diameter.
    pub fn plan(ratio: u32, diameter: f64, discs: u32, thickness: f64, bore: f64, play: f64) -> Result<Cycloid> {
        if !(5..=60).contains(&ratio) {
            return bad("a cycloidal reducer reduces 5 to 60 times");
        }
        if !(1..=2).contains(&discs) {
            return bad("use one disc, or two that balance each other");
        }
        positive("thickness", thickness)?;
        if !(0.0..=0.6).contains(&play) || bore < 0.0 {
            return bad("the play must be 0 to 0.6 mm, and the shaft hole not negative");
        }
        let half = positive("diameter", diameter)? / 2.0;
        let pins = f64::from(ratio + 1);
        // The pins take up less than half of the ring, and stand half in it.
        let share = (0.24 * TAU / pins).min(0.14);
        let ring = (half - 2.0) / (1.0 + share);
        let pin = ring * share;
        let mut offset = (0.6 * ring / pins).min((1.3 * pin - play - 0.5) / 2.0);
        while offset > 0.05 && tightest_bend(ring, offset, pins) < pin + play + 0.2 {
            offset *= 0.97;
        }
        let too_small = || KernelError::InvalidDimension("too small for this reduction: the lobes would be finer than the play between the parts. Use a larger diameter or a smaller reduction".into());
        if offset < (2.5 * play).max(0.35) {
            return Err(too_small());
        }
        // Each step up is narrower and inside the one below, so the
        // eccentric prints without supports.
        let top = (bore / 2.0 + 1.5).max(2.5);
        let mut cams = vec![top + offset];
        if discs == 2 {
            cams.insert(0, cams[0] + 2.0 * offset);
        }
        let foot = cams[0] + offset;
        let (inside, outside) = (cams[0] + play + 1.5, ring - pin - offset - play - 1.5);
        let out_pin = ((outside - inside) / 2.0 - offset - play).min(0.12 * ring).min(6.0);
        if out_pin < 1.5 {
            return bad("there is no room for the output pins: use a larger diameter, a smaller shaft hole or one disc");
        }
        let out_ring = (inside + outside) / 2.0;
        let hole = out_pin + offset + play;
        let Some(out_pins) = (3..=8).rev().find(|n| 2.0 * out_ring * (PI / f64::from(*n)).sin() > 2.0 * hole + 1.5) else {
            return bad("there is no room for the output pins: use a larger diameter, a smaller shaft hole or one disc");
        };
        Ok(Cycloid { ratio, discs, ring, pin, offset, out_ring, out_pin, out_pins, outer: half, thickness, bore, play, foot, cams, top })
    }

    /// The outline of the disc round its own middle: the curve that stays
    /// in touch with every ring pin, moved inwards by the play.
    pub fn outline(&self) -> Vec<DVec2> {
        let (r, e, n) = (self.ring, self.offset, f64::from(self.ratio + 1));
        let pin = self.pin + self.play;
        let steps = (self.ratio * 60).max(360);
        (0..steps).map(|i| {
            let t = TAU * f64::from(i) / f64::from(steps);
            let lean = ((1.0 - n) * t).sin().atan2(r / (e * n) - ((1.0 - n) * t).cos());
            DVec2::new(r * t.cos() - pin * (t + lean).cos() - e * (n * t).cos(), -r * t.sin() + pin * (t + lean).sin() + e * (n * t).sin())
        }).collect()
    }

    fn wall_inside(&self) -> f64 {
        self.ring + 0.3 * self.pin
    }

    /// Whole height, mm.
    pub fn height(&self) -> f64 {
        self.plate_at() + 4.0
    }

    /// Height of the plate with the output pins.
    fn plate_at(&self) -> f64 {
        FLOOR + LAYER + f64::from(self.discs) * (self.thickness + LAYER)
    }

    /// Free turning of the output, degrees: the play at the lobes and at
    /// the output pins, without that of the eccentric.
    pub fn backlash_deg(&self) -> f64 {
        (2.0 * self.play / (self.offset * f64::from(self.ratio)) + 2.0 * self.play / self.out_ring).to_degrees()
    }

    /// The parts: eccentric (the input), housing, discs, output.
    pub fn parts(&self) -> Result<Vec<Part>> {
        let still = |name, solid, at| Part { name, solid, at, turn_deg: 0.0, ratio: None, parent: None, flip: false };
        let (e, play, n) = (self.offset, self.play, f64::from(self.ratio));
        let plate = self.plate_at();
        let disc_at = |k: u32| FLOOR + LAYER + f64::from(k) * (self.thickness + LAYER);
        let side = |k: u32| if k == 0 { 1.0 } else { -1.0 };

        // Each step begins a little inside the one below it.
        let mut shaft = pull(&disc(self.foot), 0.0, FLOOR + LAYER / 2.0);
        for (k, r) in self.cams.iter().enumerate() {
            let k = k as u32;
            let from = if k == 0 { FLOOR } else { disc_at(k) - LAYER / 2.0 - 0.01 };
            shaft = shaft.union(&pull(&at(disc(*r), DVec2::new(side(k) * e, 0.0)), from, disc_at(k + 1) - LAYER / 2.0));
        }
        shaft = shaft.union(&pull(&disc(self.top), plate - LAYER, self.height()));
        let mut input = still("Eccentric shaft", Solid::checked(bored(shaft, self.bore, 0.0, self.height()))?, [0.0; 3]);
        input.ratio = Some(1.0);

        let wall = disc(self.outer).difference(&opening(self.wall_inside()));
        let floor = disc(self.outer).difference(&opening(self.foot + play));
        let count = self.ratio + 1;
        let pins: Vec<CrossSection> = (0..count).map(|k| at(disc(self.pin), DVec2::from_angle(TAU * f64::from(k) / f64::from(count)) * self.ring)).collect();
        let pins = all(&pins).intersection(&disc(self.outer - 0.5));
        let housing = pull(&floor, 0.0, FLOOR).union(&pull(&wall, FLOOR - 0.01, self.height())).union(&pull(&pins, FLOOR - 0.01, plate - LAYER / 2.0));
        let mut out = vec![input, still("Housing", Solid::checked(housing)?, [0.0; 3])];

        let out_at = |k: u32| DVec2::from_angle(TAU * f64::from(k) / f64::from(self.out_pins)) * self.out_ring;
        for k in 0..self.discs {
            // A disc on the other side is one that has run half a turn of
            // the input further.
            let turn = if k == 0 { 0.0 } else { -PI / n };
            let outline = self.outline().into_iter().map(|p| {
                let p = DVec2::from_angle(turn).rotate(p);
                Vec2::new(p.x, p.y)
            }).collect();
            let holes: Vec<CrossSection> = (0..self.out_pins).map(|i| at(opening(self.out_pin + e + play), out_at(i))).chain([opening(self.cams[k as usize] + play)]).collect();
            let body = CrossSection::new(vec![crate::profile::ccw(outline)]).difference(&all(&holes));
            let mut part = still(if k == 0 { "Cycloidal disc 1" } else { "Cycloidal disc 2" }, Solid::checked(pull(&body, 0.0, self.thickness))?, [side(k) * e, 0.0, disc_at(k)]);
            // It is carried round by the eccentric and turns back on it.
            part.ratio = Some(-1.0 - 1.0 / n);
            part.parent = Some(0);
            out.push(part);
        }

        let mut top = disc(self.wall_inside() - play).difference(&opening(self.top + play));
        // Screw holes between the pins, for what is driven.
        let between = self.out_ring * (PI / f64::from(self.out_pins)).sin();
        if between > self.out_pin + 1.7 + 1.0 {
            let holes: Vec<CrossSection> = (0..self.out_pins).map(|k| at(opening(1.7), DVec2::from_angle(TAU * (f64::from(k) + 0.5) / f64::from(self.out_pins)) * self.out_ring)).collect();
            top = top.difference(&all(&holes));
        }
        let pins = all(&(0..self.out_pins).map(|k| at(disc(self.out_pin), out_at(k))).collect::<Vec<_>>());
        let low = FLOOR + 2.0 * LAYER - plate;
        let mut output = still("Output plate", Solid::checked(pull(&top, 0.0, self.height() - plate).union(&pull(&pins, low, 0.01)))?, [0.0, 0.0, plate]);
        output.ratio = Some(-1.0 / n);
        output.flip = true;
        out.push(output);
        Ok(out)
    }
}

/// Thickness of the floor of the housing, mm.
const FLOOR: f64 = 3.0;

/// The tightest outward bend of the curve on which the middles of the ring
/// pins run round the disc. The pins must be smaller, or they would cut
/// away what they roll on.
fn tightest_bend(ring: f64, offset: f64, pins: f64) -> f64 {
    let mut least = f64::MAX;
    for i in 0..=120 {
        let t = TAU / (pins - 1.0) * f64::from(i) / 120.0;
        // The curve is ring * e^(it) - offset * e^(i pins t).
        let (a, b) = (DVec2::from_angle(t), DVec2::from_angle(pins * t));
        let first = a.perp() * ring - b.perp() * offset * pins;
        let second = -a * ring + b * offset * pins * pins;
        let turn = first.perp_dot(second);
        if turn > 1e-9 {
            least = least.min(first.length().powi(3) / turn);
        }
    }
    least
}

// ---- strain-wave drive ----------------------------------------------------------

/// The thin cup of a strain-wave drive with its teeth outside. It has two
/// teeth fewer than the ring round it, and an oval plug presses it into
/// the ring at two places.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlexCup {
    pub teeth: u32,
    pub module: f64,
    /// Thickness of the wall that is bent, mm.
    pub wall: f64,
    /// Height of the teeth along the axis, mm.
    pub band: f64,
    pub length: f64,
    pub bore: f64,
    /// Bent by the plug, or round as it is printed.
    pub bent: bool,
    /// Where the plug points, degrees from the cup's own X.
    pub wave_deg: f64,
}

/// Tooth sizes in modules. The teeth are low, so that they are out of each
/// other's way at the narrow side of the oval.
const ABOVE: f64 = 0.7;
const BELOW: f64 = 0.9;
/// Half the width of a tooth on the pitch circle.
const HALF: f64 = 0.74;
const SLANT_DEG: f64 = 25.0;
/// Thickness of the bottom of the cup, mm.
const BASE: f64 = 2.5;

impl FlexCup {
    /// Radius of the middle of the wall when round.
    pub fn neutral(&self) -> f64 {
        self.module * (f64::from(self.teeth) / 2.0 - BELOW) - self.wall / 2.0
    }

    /// How far the plug pushes the wall out at its long ends. The two teeth
    /// of difference make the pitch circles one module apart.
    pub fn push(&self) -> f64 {
        self.module
    }

    /// Stretch of the outside of the wall when bent, as a share: a ring
    /// bent to an oval, without its teeth and its bottom.
    pub fn strain(&self) -> f64 {
        1.5 * self.push() * self.wall / self.neutral().powi(2)
    }

    /// Where a point of the cup is when it is bent. The wall keeps its
    /// length, so what moves in or out also moves along.
    fn bend(&self, p: DVec2, share: f64) -> DVec2 {
        let (r0, w) = (self.neutral(), self.push() * share);
        let angle = p.to_angle();
        let x = 2.0 * (angle - self.wave_deg.to_radians());
        let along = angle - w / 2.0 * x.sin() / r0;
        let lean = 1.5 * w / r0 * x.sin();
        DVec2::from_angle(along) * (r0 + w * x.cos()) + DVec2::from_angle(along + lean) * (p.length() - r0)
    }

    /// Corners of the tooth at angle 0: how far out, and across.
    fn tooth(&self) -> [DVec2; 4] {
        let (m, r) = (self.module, self.module * f64::from(self.teeth) / 2.0);
        let t = SLANT_DEG.to_radians().tan();
        let low = BELOW + 0.05;
        [DVec2::new(r - low * m, -(HALF + low * t) * m), DVec2::new(r + ABOVE * m, -(HALF - ABOVE * t) * m), DVec2::new(r + ABOVE * m, (HALF - ABOVE * t) * m), DVec2::new(r - low * m, (HALF + low * t) * m)]
    }

    fn band_from(&self) -> f64 {
        self.length - self.band
    }

    fn round_cup(&self) -> Result<Manifold> {
        let (r0, t) = (self.neutral(), self.wall / 2.0);
        let steps = (self.teeth * 4) as i32;
        let circle = |r: f64| CrossSection::circle(r, steps);
        let mut floor = circle(r0 + t);
        let mut holes: Vec<CrossSection> = Vec::new();
        if self.bore > 0.0 {
            holes.push(opening(self.bore / 2.0));
        }
        // Screw holes for what is driven, where there is room.
        let screws = (self.bore / 2.0 + r0) / 2.0;
        if r0 - self.bore / 2.0 > 9.0 {
            holes.extend((0..4).map(|k| at(opening(1.7), DVec2::from_angle(TAU / 4.0 * (f64::from(k) + 0.5)) * screws)));
        }
        if !holes.is_empty() {
            floor = floor.difference(&all(&holes));
        }
        let ring = circle(r0 + t).difference(&circle(r0 - t));
        let teeth = all(&(0..self.teeth).map(|k| {
            let q = self.tooth().map(|p| Vec2::new(p.x, p.y)).to_vec();
            CrossSection::new(vec![q]).rotate(360.0 * f64::from(k) / f64::from(self.teeth))
        }).collect::<Vec<_>>()).difference(&circle(r0));
        // The teeth grow out of the wall at 45 degrees, to print without
        // supports.
        let (root, tip) = (r0 + t, self.module * (f64::from(self.teeth) / 2.0 + ABOVE) + 0.01);
        let (from, rise) = (self.band_from(), tip - root);
        let cone = Manifold::extrude(&circle(root).to_polygons(), rise, 0, 0.0, Vec2::new(tip / root, tip / root)).translate(Vec3::new(0.0, 0.0, from - rise));
        let cone = cone.union(&pull(&circle(tip + 1.0), from, self.length + 1.0));
        let teeth = pull(&teeth, from - rise, self.length).intersection(&cone);
        // The wall in two lengths, so that it bends evenly from the bottom.
        let bend_from = from - rise - 0.5;
        let wall = pull(&ring, BASE - 0.01, bend_from + 0.01).union(&pull(&ring, bend_from, self.length));
        Ok(pull(&floor, 0.0, BASE).union(&wall).union(&teeth))
    }

    pub fn validate(&self) -> Result<()> {
        for (name, v) in [("module", self.module), ("wall", self.wall), ("band", self.band), ("length", self.length)] {
            positive(name, v)?;
        }
        if self.teeth < 20 || self.teeth > 240 || self.neutral() < self.bore / 2.0 + self.wall + 1.5 || self.length < self.band + 2.0 * self.module + BASE + 2.0 {
            return bad("these sizes do not make a cup: check teeth, module, shaft hole and length");
        }
        Ok(())
    }

    pub fn build(&self) -> Result<Solid> {
        self.validate()?;
        if !self.bent {
            return Solid::checked(self.round_cup()?);
        }
        // While it turns only the bend changes: the round cup is kept.
        static KEPT: Mutex<Option<(FlexCup, Manifold)>> = Mutex::new(None);
        let key = FlexCup { wave_deg: 0.0, ..*self };
        let kept = KEPT.lock().ok().and_then(|k| k.as_ref().filter(|k| k.0 == key).map(|k| k.1.clone()));
        let round = match kept {
            Some(m) => m,
            None => {
                let m = self.round_cup()?;
                if let Ok(mut k) = KEPT.lock() {
                    *k = Some((key, m.clone()));
                }
                m
            }
        };
        let full = self.band_from() - self.module * (ABOVE + BELOW) - 0.5;
        Solid::checked(round.warp(|p| {
            let share = ((p.z - BASE) / (full - BASE)).clamp(0.0, 1.0);
            if share > 0.0 {
                let q = self.bend(DVec2::new(p.x, p.y), share);
                (p.x, p.y) = (q.x, q.y);
            }
        }))
    }
}

/// The parts of a strain-wave drive.
pub struct StrainWave {
    pub cup: FlexCup,
    pub ring: Solid,
    pub plug: Solid,
    /// Heights of ring and plug above the bottom of the cup, mm.
    pub band_at: f64,
    pub ratio: u32,
}

/// Room between the tips of the ring's teeth and its outside, mm.
const RING_RIM: f64 = 4.0;

/// The cup of a strain-wave drive, or why these sizes make none.
pub fn plan_cup(ratio: u32, diameter: f64, band: f64, wall: f64, bore: f64, play: f64) -> Result<FlexCup> {
    if !(15..=80).contains(&ratio) {
        return bad("a strain-wave drive reduces 15 to 80 times");
    }
    if !(0.0..=MOST_WAVE_PLAY).contains(&play) {
        return bad("the play must be 0 to 0.4 mm");
    }
    if wall < 0.4 {
        return bad("the wall of the cup must be at least 0.4 mm");
    }
    let teeth = 2 * ratio;
    let rim = RING_RIM;
    let outer = positive("diameter", diameter)? / 2.0;
    let module = (outer - rim) / (f64::from(teeth) / 2.0 + 1.0 + ABOVE + 0.3);
    if module < 0.6 {
        return bad(format!("the teeth would be too fine to print: use a diameter of at least {:.0} mm, or a smaller reduction", (2.0 * (rim + 0.6 * (f64::from(teeth) / 2.0 + 2.0))).ceil()));
    }
    let mut cup = FlexCup { teeth, module, wall: positive("wall", wall)?, band: positive("band", band)?, length: 0.0, bore, bent: true, wave_deg: 0.0 };
    cup.length = (cup.neutral() * 0.9).max(12.0) + band;
    cup.validate()?;
    if wall > 0.08 * cup.neutral() {
        return bad(format!("the wall is too thick to bend: at most {:.1} mm here", (0.8 * cup.neutral()).floor() / 10.0));
    }
    if plug_radius(&cup, play) - module < bore / 2.0 + 1.5 {
        return bad("the shaft hole is too wide for the plug");
    }
    Ok(cup)
}

/// Radius of the plug before it is pressed oval.
fn plug_radius(cup: &FlexCup, play: f64) -> f64 {
    cup.neutral() - cup.wall / 2.0 - play - 0.05
}

/// A strain-wave drive with a ring that stands still. `ratio` turns of the
/// plug give one turn of the cup, the other way.
pub fn strain_wave(ratio: u32, diameter: f64, band: f64, wall: f64, bore: f64, play: f64) -> Result<StrainWave> {
    let cup = plan_cup(ratio, diameter, band, wall, bore, play)?;
    let (teeth, module, outer) = (cup.teeth, cup.module, diameter / 2.0);
    // The gap in the ring is all the room one tooth of the cup passes
    // through while the plug goes by, so the two never touch.
    let count = teeth + 2;
    let back = 2.0 / f64::from(teeth);
    let place = |wave: f64| -> Vec<Vec2> {
        let turned = -back * wave;
        let bent = FlexCup { wave_deg: (wave - turned).to_degrees(), ..cup };
        bent.tooth().iter().map(|p| {
            let q = DVec2::from_angle(turned).rotate(bent.bend(*p, 1.0));
            Vec2::new(q.x, q.y)
        }).collect()
    };
    let steps = 60;
    let wave = |i: i32| f64::from(i) / f64::from(steps) * 1.15;
    let swept: Vec<CrossSection> = (-steps..steps).map(|i| {
        let mut both = place(wave(i));
        both.extend(place(wave(i + 1)));
        CrossSection::hull_points(&both)
    }).collect();
    let mut gap = all(&swept);
    // A straight-sided path a little wider: what the play asks for, and the
    // difference between arcs and their chords.
    gap = gap.offset(play + 0.02);
    let gaps: Vec<CrossSection> = (0..count).map(|k| gap.rotate(360.0 * f64::from(k) / f64::from(count))).collect();
    let tip = module * (f64::from(count) / 2.0 - ABOVE);
    let ring = disc(outer).difference(&all(&gaps)).difference(&CrossSection::circle(tip, (count * 4) as i32));
    let ring = Solid::checked(pull(&ring, 0.0, band))?;

    let inner = plug_radius(&cup, play);
    let oval: Vec<Vec2> = (0..240).map(|i| {
        let q = cup.bend(DVec2::from_angle(TAU * f64::from(i) / 240.0) * inner, 1.0);
        Vec2::new(q.x, q.y)
    }).collect();
    let plug = Solid::checked(bored(pull(&CrossSection::new(vec![oval]), 0.0, band), bore, 0.0, band))?;
    Ok(StrainWave { cup, ring, plug, band_at: cup.band_from(), ratio })
}

// ---- a train of gears -------------------------------------------------------------

/// What a gearbox has to do.
#[derive(Clone, Debug)]
pub struct Wanted {
    pub motor_rpm: f64,
    pub out_rpm: f64,
    /// Torque at the output, N·m.
    pub torque: f64,
    /// Strength of the material, MPa.
    pub strength: f64,
    pub bore: f64,
    /// Decides the play between the teeth.
    pub printer: Conditions,
}

#[derive(Clone, Debug)]
pub struct Stage {
    pub pinion: u32,
    pub wheel: u32,
    pub module: f64,
    pub width: f64,
    /// Strength over the bending stress at the foot of the weaker teeth, as
    /// the load check of finished gears works it out.
    pub safety: f64,
    pub center: f64,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub stages: Vec<Stage>,
    pub out_rpm: f64,
    /// Estimated: how much of the power arrives.
    pub efficiency: f64,
    /// Torque the motor must give, N·m.
    pub motor_torque: f64,
    /// Outer measures of all gears together, mm.
    pub size: [f64; 3],
}

/// What a printed stage of spur gears passes on. An estimate.
pub const STAGE_EFFICIENCY: f64 = crate::gear_loads::OUTSIDE;
/// The stress may be this part of the strength: printed layers, wear and
/// repeated load eat up the rest.
pub const SAFETY: f64 = 3.0;
/// Room between gears on different levels, mm.
pub const LEVEL_GAP: f64 = 1.0;
const MODULES: [f64; 10] = [0.8, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0];

impl Plan {
    pub fn ratio(&self) -> f64 {
        self.stages.iter().map(|s| f64::from(s.wheel) / f64::from(s.pinion)).product()
    }

    /// Where each shaft stands: forward and back, so the box stays short.
    pub fn shafts(&self) -> Vec<f64> {
        let mut x = vec![0.0];
        for (i, s) in self.stages.iter().enumerate() {
            x.push(x[i] + if i % 2 == 0 { s.center } else { -s.center });
        }
        x
    }
}

fn spec(teeth: u32, module: f64, thickness: f64, w: &Wanted) -> GearSpec {
    GearSpec { kind: GearKind::Spur, module, teeth, thickness, bore: w.bore, backlash: 2.0 * fits::teeth_gap(Fit::Snug, module, &w.printer), ..GearSpec::default() }
}

impl Stage {
    /// The two gears. The pinion is longer by what lies between the levels.
    pub fn gears(&self, first: bool, w: &Wanted) -> (GearSpec, GearSpec) {
        (spec(self.pinion, self.module, self.width + if first { 0.0 } else { LEVEL_GAP }, w), spec(self.wheel, self.module, self.width, w))
    }
}

/// Tooth counts of `n` stages whose product comes closest to `ratio`.
fn counts(ratio: f64, n: u32) -> Option<Vec<(u32, u32)>> {
    let each = ratio.powf(1.0 / f64::from(n));
    if each > 6.0 || (n > 1 && each < 1.5) {
        return None;
    }
    let mut best: Option<(f64, Vec<(u32, u32)>)> = None;
    for first in 12..=20u32 {
        for last in 12..=20u32 {
            let mut left = ratio;
            let mut list = Vec::new();
            for k in 0..n {
                let pinion = if k == 0 { first } else if k + 1 == n { last } else { 15 };
                let share = left.powf(1.0 / f64::from(n - k));
                let wheel = ((f64::from(pinion) * share).round() as u32).max(12);
                left *= f64::from(pinion) / f64::from(wheel);
                list.push((pinion, wheel));
            }
            // Of equally good ones the smaller.
            let teeth: u32 = list.iter().map(|s| s.0 + s.1).sum();
            let error = left.ln().abs().max(0.002) + f64::from(teeth) * 1e-6;
            if best.as_ref().is_none_or(|b| error < b.0) {
                best = Some((error, list));
            }
        }
    }
    best.map(|b| b.1)
}

fn plan_with(w: &Wanted, n: u32) -> Option<Plan> {
    let teeth = counts(w.motor_rpm / w.out_rpm, n)?;
    let mut torque = w.torque;
    let mut rpm = w.motor_rpm * teeth.iter().map(|t| f64::from(t.0) / f64::from(t.1)).product::<f64>();
    let mut stages = Vec::new();
    for (pinion, wheel) in teeth.into_iter().rev() {
        // From the output back to the motor: this is the pinion's torque.
        torque *= f64::from(pinion) / f64::from(wheel) / STAGE_EFFICIENCY;
        rpm *= f64::from(wheel) / f64::from(pinion);
        let stage = MODULES.iter().find_map(|m| {
            let width = (8.0 * m).max(6.0);
            let (a, b) = (spec(pinion, *m, width, w), spec(wheel, *m, width, w));
            let safety = w.strength / crate::gear_loads::pair_stress(&a, &b, 1000.0 * torque, rpm);
            (safety >= SAFETY && a.check_hole().is_ok() && b.check_hole().is_ok()).then(|| Stage { pinion, wheel, module: *m, width, safety, center: 0.0 })
        });
        let mut stage = stage?;
        let (a, b) = stage.gears(true, w);
        stage.center = mesh_pair(&a, &b).ok()?.center_distance;
        stages.push(stage);
    }
    stages.reverse();
    let mut plan = Plan { stages, out_rpm: 0.0, efficiency: STAGE_EFFICIENCY.powi(n as i32), motor_torque: torque, size: [0.0; 3] };
    plan.out_rpm = w.motor_rpm / plan.ratio();
    let x = plan.shafts();
    let (mut lo, mut hi, mut wide, mut high) = (0.0f64, 0.0f64, 0.0f64, 0.0);
    for (i, s) in plan.stages.iter().enumerate() {
        for (at, teeth) in [(x[i], s.pinion), (x[i + 1], s.wheel)] {
            let r = spec(teeth, s.module, s.width, w).outer_radius();
            lo = lo.min(at - r);
            hi = hi.max(at + r);
            wide = wide.max(2.0 * r);
        }
        high += s.width + if i == 0 { 0.0 } else { LEVEL_GAP };
    }
    plan.size = [hi - lo, wide, high];
    Some(plan)
}

/// The three ways to do it: with the fewest gears, the smallest, and the
/// one closest to the wanted speed. They can be the same.
pub fn plan_gearbox(w: &Wanted) -> Result<[Plan; 3]> {
    for (name, v) in [("motor speed", w.motor_rpm), ("wanted speed", w.out_rpm), ("torque", w.torque), ("strength", w.strength)] {
        positive(name, v)?;
    }
    if w.bore < 0.0 {
        return bad("the shaft hole cannot be negative");
    }
    if w.out_rpm > w.motor_rpm {
        return bad("this gearbox only makes slower: the wanted speed must be below the motor's");
    }
    if w.motor_rpm / w.out_rpm > 5000.0 {
        return bad("the reduction is more than 5000 times: use a worm or a cycloidal reducer first");
    }
    let plans: Vec<Plan> = (1..=6).filter_map(|n| plan_with(w, n)).collect();
    let volume = |p: &Plan| p.size.iter().product::<f64>();
    let error = |p: &Plan| (p.out_rpm / w.out_rpm).ln().abs();
    let best = |score: &dyn Fn(&Plan) -> f64| plans.iter().min_by(|a, b| score(a).total_cmp(&score(b))).cloned();
    match (plans.first().cloned(), best(&volume), best(&error)) {
        (Some(few), Some(small), Some(exact)) => Ok([few, small, exact]),
        _ => bad("no gears up to module 6 hold this torque: use a stronger material or less torque"),
    }
}
