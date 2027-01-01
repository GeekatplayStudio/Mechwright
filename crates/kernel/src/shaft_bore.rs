//! Holes that hold a shaft, and what goes round them: hubs with a set
//! screw, and webs with less material. Used by gears, and meant for every
//! part that sits on a shaft: pulleys, knobs, couplers.
//!
//! The hole runs along Z through the origin. A flat or a key slot faces +X,
//! and so does the set screw, so that the screw presses on the flat.

use std::f64::consts::{PI, TAU};

use glam::DMat4;
use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use serde::{Deserialize, Serialize};

use crate::mesh::Solid;
use crate::{KernelError, Result, positive};

/// The outline of a shaft hole. Its size is the shaft's diameter for the
/// round ones, and the distance between two flat sides for hex and square.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoreShape {
    #[default]
    Round,
    /// One flat, as on most stepper motors.
    D,
    /// Two flats facing each other, as on small gear motors.
    DoubleD,
    Hex,
    Square,
    /// Round, with a slot for a parallel key (DIN 6885).
    Keyway,
    /// Six straight ribs round the shaft, about as ISO 14 has them. Its size
    /// is the diameter over the ribs.
    Spline,
}

/// Between the ribs, and the width of a rib, against the size of a spline.
const SPLINE: (f64, f64) = (0.8, 0.22);

impl BoreShape {
    pub const ALL: [BoreShape; 7] = [BoreShape::Round, BoreShape::D, BoreShape::DoubleD, BoreShape::Hex, BoreShape::Square, BoreShape::Keyway, BoreShape::Spline];

    /// The name used in files and in the command API.
    pub fn name(self) -> &'static str {
        match self {
            BoreShape::Round => "round",
            BoreShape::D => "d",
            BoreShape::DoubleD => "double_d",
            BoreShape::Hex => "hex",
            BoreShape::Square => "square",
            BoreShape::Keyway => "keyway",
            BoreShape::Spline => "spline",
        }
    }

    pub fn parse(name: &str) -> Option<BoreShape> {
        Self::ALL.into_iter().find(|b| b.name() == name)
    }
}

/// The shaft a hole is made for, apart from its size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shaft {
    pub shape: BoreShape,
    /// For D: from the flat to the far side. For double D: between the two
    /// flats. Left out: 0.9 and 0.6 of the diameter (4.5 and 3 on a 5 mm
    /// shaft).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flat: Option<f64>,
    /// Space left around the shaft, mm per side.
    pub clearance: f64,
}

/// A round collar that gives the shaft more to hold on to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hub {
    pub diameter: f64,
    /// How far it stands out of the part.
    pub height: f64,
    /// Thread of the set screw: 3 for M3; 0 for none. The hole is made at
    /// the size a screw or a tap cuts its thread in.
    #[serde(default)]
    pub screw: f64,
}

/// What is left between the hub and the rim.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Web {
    #[default]
    Solid,
    Holes(u32),
    Spokes(u32),
}

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

fn segments(radius: f64) -> i32 {
    ((TAU * radius / 0.6).ceil() as i32).clamp(12, 48)
}

/// Width of the key and depth of its slot in the hub for a shaft of this
/// diameter: DIN 6885 part 1, normal form. Below 6 mm the standard has no
/// key; the proportions of the smallest are used.
pub fn key_slot(diameter: f64) -> (f64, f64) {
    const TABLE: [(f64, f64, f64); 10] = [
        (8.0, 2.0, 1.0),
        (10.0, 3.0, 1.4),
        (12.0, 4.0, 1.8),
        (17.0, 5.0, 2.3),
        (22.0, 6.0, 2.8),
        (30.0, 8.0, 3.3),
        (38.0, 10.0, 3.3),
        (44.0, 12.0, 3.3),
        (50.0, 14.0, 3.8),
        (58.0, 16.0, 4.3),
    ];
    if diameter <= 6.0 {
        return (diameter / 3.0, diameter / 6.0);
    }
    TABLE.iter().find(|r| diameter <= r.0).map_or((diameter * 0.28, diameter * 0.075), |r| (r.1, r.2))
}

/// The flat of a D shaft nobody has measured: half a millimetre flatter than
/// round, as the common 3, 5, 6 and 8 mm motor shafts are.
pub fn usual_flat(diameter: f64) -> f64 {
    (diameter - 0.5).max(diameter * 0.75)
}

impl Shaft {
    /// A plain round hole with nothing around the shaft.
    pub fn is_plain(&self) -> bool {
        *self == Shaft::default()
    }

    /// The flat that is used, for a shaft of this size.
    pub fn flat_for(&self, size: f64) -> f64 {
        self.flat.unwrap_or(if self.shape == BoreShape::DoubleD { size * 0.6 } else { usual_flat(size) })
    }

    /// The farthest the hole reaches from its middle.
    pub fn reach(&self, size: f64) -> f64 {
        let c = self.clearance.max(0.0);
        match self.shape {
            BoreShape::Hex => (size / 2.0 + c) / (PI / 6.0).cos(),
            BoreShape::Square => (size / 2.0 + c) * 2f64.sqrt(),
            BoreShape::Keyway => size / 2.0 + key_slot(size).1 + c,
            _ => size / 2.0 + c,
        }
    }

    /// The outline of the hole, to cut out of a profile.
    pub(crate) fn section(&self, size: f64) -> Result<CrossSection> {
        let size = positive("the shaft hole", size)?;
        if !(self.clearance.is_finite() && (0.0..=5.0).contains(&self.clearance)) {
            return bad("the space around the shaft is 0 to 5 mm");
        }
        let c = self.clearance;
        let r = size / 2.0 + c;
        let round = CrossSection::circle(r, segments(r));
        let block = |x0: f64, x1: f64, half: f64| CrossSection::square_vec2(Vec2::new(x1 - x0, 2.0 * half), true).translate(Vec2::new((x0 + x1) / 2.0, 0.0));
        Ok(match self.shape {
            BoreShape::Round => round,
            BoreShape::D => {
                let flat = self.flat_for(size);
                if !(flat > size / 2.0 && flat < size) {
                    return bad(format!("the flat of a D shaft is measured to its far side: more than {} and less than {size} mm", size / 2.0));
                }
                round.intersection(&block(-r - 1.0, flat - size / 2.0 + c, r + 1.0))
            }
            BoreShape::DoubleD => {
                let flat = self.flat_for(size);
                if !(flat > size * 0.2 && flat < size) {
                    return bad(format!("the two flats must be less than {size} mm apart, and more than a fifth of that"));
                }
                round.intersection(&block(-flat / 2.0 - c, flat / 2.0 + c, r + 1.0))
            }
            BoreShape::Hex => {
                // A flat side faces +X, for the set screw.
                let corner = self.reach(size);
                let pts = (0..6).map(|i| PI / 6.0 + PI / 3.0 * f64::from(i)).map(|a| Vec2::new(corner * a.cos(), corner * a.sin())).collect();
                CrossSection::new(vec![pts])
            }
            BoreShape::Square => block(-r, r, r),
            BoreShape::Keyway => {
                let (width, depth) = key_slot(size);
                round.union(&block(0.0, size / 2.0 + depth + c, width / 2.0 + c))
            }
            BoreShape::Spline => {
                // One rib faces +X.
                let rib = block(-r - 1.0, r + 1.0, SPLINE.1 * size / 2.0 + c);
                let ribs = rib.union(&rib.rotate(60.0)).union(&rib.rotate(120.0));
                let core = SPLINE.0 * size / 2.0 + c;
                CrossSection::circle(r, 96).intersection(&ribs).union(&CrossSection::circle(core, 96))
            }
        })
    }

    /// Cut the hole into a solid. `place` puts the hole's own axes (Z along
    /// the shaft, +X towards the flat) into those of the solid; it starts at
    /// their origin and is `depth` long.
    pub fn cut(&self, solid: &Solid, size: f64, place: &DMat4, depth: f64) -> Result<Solid> {
        let tool = Solid(pull(&self.section(size)?, 0.0, positive("depth", depth)?)).transformed(place);
        Solid::checked(solid.0.difference(&tool.0))
    }
}

fn pull(cs: &CrossSection, from: f64, to: f64) -> Manifold {
    Manifold::extrude(&cs.to_polygons(), to - from, 0, 0.0, Vec2::new(1.0, 1.0)).translate(Vec3::new(0.0, 0.0, from))
}

/// How far an outline round the origin reaches in one direction, degrees.
pub(crate) fn reach_along(outline: &CrossSection, deg: f64) -> f64 {
    let turned = outline.rotate(-deg).to_polygons();
    let mut far: f64 = 0.0;
    for ring in &turned {
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            if (a.y > 0.0) != (b.y > 0.0) {
                far = far.max(a.x + (b.x - a.x) * a.y / (a.y - b.y));
            }
        }
    }
    far
}

/// The hole a set screw of this thread cuts its own thread in.
fn screw_hole(thread: f64) -> f64 {
    crate::fasteners::MetricSize::from_diameter(thread).map_or(thread * 0.83, |s| crate::fasteners::info(s).tap_drill)
}

/// Everything round the shaft of a disc-like part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    /// Size of the shaft hole; 0 for none.
    pub size: f64,
    pub shaft: Shaft,
    pub hub: Option<Hub>,
    pub web: Web,
}

impl Seat {
    /// The set screw in the hub, with the length that goes in there.
    pub fn set_screw(&self) -> Option<crate::bought::Bought> {
        let h = self.hub.filter(|h| h.screw > 0.0)?;
        let shaft = if self.size > 0.0 { reach_along(&self.shaft.section(self.size).ok()?, 0.0) } else { 0.0 };
        Some(crate::bought::set_screw(h.screw, h.diameter / 2.0 - shaft, 1))
    }

    /// Finish a body that lies between `bottom` and `top` and is solid out
    /// to `solid_radius`: put the hub on, lighten the web and cut the hole.
    /// `rim` is how much must stay whole inside `solid_radius`. The hub
    /// stands on `top`, or hangs under `bottom` with `hub_below`.
    pub fn finish(&self, body: Solid, bottom: f64, top: f64, solid_radius: f64, rim: f64, hub_below: bool) -> Result<Solid> {
        let reach = if self.size > 0.0 { self.shaft.reach(self.size) } else { 0.0 };
        if reach + 0.8 > solid_radius {
            return bad(format!("the shaft hole leaves no material around it: it can reach {:.1} mm from the middle here", (solid_radius - 0.8).max(0.0)));
        }
        let mut m = body.0;
        let (mut lo, mut hi) = (bottom, top);
        let mut inner = reach + (0.15 * solid_radius).clamp(1.6, 6.0);
        if let Some(h) = self.hub {
            let (r, height) = (positive("hub diameter", h.diameter)? / 2.0, positive("hub height", h.height)?);
            if r < reach + 1.2 {
                return bad(format!("the hub is too thin around its hole: make it at least {:.1} mm wide", 2.0 * (reach + 1.2)));
            }
            if r > solid_radius {
                return bad(format!("the hub is wider than what it stands on: at most {:.1} mm", 2.0 * solid_radius));
            }
            if hub_below { lo -= height } else { hi += height }
            // It reaches into the body, so that the two are one.
            let (from, to) = if hub_below { (lo, (bottom + top) / 2.0) } else { ((bottom + top) / 2.0, hi) };
            m = m.union(&pull(&CrossSection::circle(r, segments(r).max(32)), from, to));
            inner = inner.max(r);
        }
        let outer = solid_radius - rim;
        if outer - inner >= 3.0 {
            if let Some(cut) = self.web_cut(inner, outer) {
                m = m.difference(&pull(&cut, bottom - 1.0, top + 1.0));
                // The hub stays whole where it passes through the web.
                if let Some(h) = self.hub {
                    m = m.union(&pull(&CrossSection::circle(h.diameter / 2.0, segments(h.diameter / 2.0).max(32)), bottom, top));
                }
            }
        }
        if self.size > 0.0 {
            m = m.difference(&pull(&self.shaft.section(self.size)?, lo - 1.0, hi + 1.0));
        }
        if let Some(h) = self.hub.filter(|h| h.screw > 0.0) {
            let hole = screw_hole(h.screw);
            if h.height < hole + 1.6 {
                return bad(format!("the hub is too low for its set screw: make it at least {:.1} mm high", hole + 1.6));
            }
            let z = if hub_below { lo + h.height / 2.0 } else { hi - h.height / 2.0 };
            let screw = pull(&CrossSection::circle(hole / 2.0, 24), 0.0, h.diameter / 2.0 + 1.0).rotate(0.0, 90.0, 0.0).translate(Vec3::new(0.0, 0.0, z));
            m = m.difference(&screw);
        }
        Solid::checked(m)
    }

    fn web_cut(&self, inner: f64, outer: f64) -> Option<CrossSection> {
        match self.web {
            Web::Solid => None,
            Web::Holes(n) => {
                let n = n.clamp(3, 24);
                let middle = (inner + outer) / 2.0;
                // At least 2 mm between two holes.
                let r = ((outer - inner) / 2.0).min(middle * (PI / f64::from(n)).sin() - 1.0);
                (r >= 1.0).then(|| {
                    (0..n).fold(CrossSection::default(), |all, k| {
                        let a = TAU * (f64::from(k) + 0.5) / f64::from(n);
                        all.union(&CrossSection::circle(r, segments(r).max(24)).translate(Vec2::new(middle * a.cos(), middle * a.sin())))
                    })
                })
            }
            Web::Spokes(n) => {
                let n = n.clamp(3, 12);
                let width = (0.12 * outer).clamp(2.4, 12.0);
                if TAU * inner / f64::from(n) < width + 1.0 {
                    return None;
                }
                let ring = CrossSection::circle(outer, 96).difference(&CrossSection::circle(inner, 96));
                Some((0..n).fold(ring, |all, k| {
                    let spoke = CrossSection::square_vec2(Vec2::new(outer + 1.0, width), true).translate(Vec2::new((outer + 1.0) / 2.0, 0.0));
                    all.difference(&spoke.rotate(360.0 * f64::from(k) / f64::from(n)))
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc(r: f64, h: f64) -> Solid {
        Solid(pull(&CrossSection::circle(r, 128), 0.0, h))
    }

    fn area(shape: BoreShape, size: f64) -> f64 {
        Shaft { shape, ..Default::default() }.section(size).unwrap().area()
    }

    #[test]
    fn hole_areas_match_hand_calculation() {
        // A 48-sided circle has slightly less area than a round one.
        assert!((area(BoreShape::Round, 10.0) / (PI * 25.0) - 1.0).abs() < 0.004);
        assert!((area(BoreShape::Hex, 10.0) - 3f64.sqrt() / 2.0 * 100.0).abs() < 1e-6);
        assert!((area(BoreShape::Square, 10.0) - 100.0).abs() < 1e-6);
        // Round 5 less the segment beyond the flat at 2 mm from the middle.
        let seg = 2.5f64.powi(2) * (2.0f64 / 2.5).acos() - 2.0 * (2.5f64.powi(2) - 4.0).sqrt();
        let d = area(BoreShape::D, 5.0);
        assert!((d - (PI * 6.25 - seg)).abs() < 0.15, "{d}");
        assert!(area(BoreShape::DoubleD, 5.0) < d);
        assert!(area(BoreShape::Keyway, 12.0) > area(BoreShape::Round, 12.0) + 4.0 * 1.8 * 0.8);
        assert_eq!(key_slot(5.0 * 2.0), (3.0, 1.4));
        // Six ribs of 2.2 on a core of 8, each about 1 high.
        let spline = area(BoreShape::Spline, 10.0);
        assert!((spline - (PI * 16.0 + 6.0 * 2.2)).abs() < 1.5, "{spline}");
    }

    #[test]
    fn clearance_is_left_on_every_side() {
        for shape in BoreShape::ALL {
            let tight = Shaft { shape, ..Default::default() }.section(8.0).unwrap();
            let loose = Shaft { shape, clearance: 0.2, ..Default::default() }.section(8.0).unwrap();
            // The shaft lies inside its hole, and stays 0.2 away from it.
            assert!(tight.difference(&loose).area() < 1e-9, "{shape:?}");
            let grown = crate::profile::offset(&tight, 0.15);
            assert!(grown.difference(&loose).area() < 0.02, "{shape:?}: {}", grown.difference(&loose).area());
        }
    }

    #[test]
    fn a_seat_is_printable_with_every_hole_hub_and_web() {
        for shape in BoreShape::ALL {
            for web in [Web::Solid, Web::Holes(5), Web::Spokes(5)] {
                for below in [false, true] {
                    let seat = Seat { size: 6.0, shaft: Shaft { shape, ..Default::default() }, hub: Some(Hub { diameter: 16.0, height: 7.0, screw: 3.0 }), web };
                    let s = seat.finish(disc(25.0, 6.0), 0.0, 6.0, 25.0, 3.0, below).unwrap();
                    assert!(s.mesh().report().is_printable(), "{shape:?} {web:?}");
                    assert_eq!(s.pieces().len(), 1, "{shape:?} {web:?}");
                    let (lo, hi) = s.bounds();
                    assert!((hi.z - lo.z - 13.0).abs() < 1e-9);
                    if web != Web::Solid {
                        assert!(s.volume() < disc(25.0, 6.0).volume(), "{web:?} saves nothing");
                    }
                }
            }
        }
    }

    #[test]
    fn a_hole_can_be_cut_across_a_solid() {
        let place = DMat4::from_translation(glam::DVec3::new(-20.0, 0.0, 5.0)) * DMat4::from_rotation_y(PI / 2.0);
        let body = disc(10.0, 10.0);
        let cut = Shaft { shape: BoreShape::Square, ..Default::default() }.cut(&body, 4.0, &place, 40.0).unwrap();
        // A 4 x 4 bar through a disc 20 wide takes about 4 x 4 x 20.
        assert!((body.volume() - cut.volume() - 319.0).abs() < 3.0, "{}", body.volume() - cut.volume());
    }

    #[test]
    fn impossible_holes_are_refused_in_words() {
        let seat = |size, hub| Seat { size, shaft: Shaft::default(), hub, web: Web::Solid };
        let say = |s: Seat| s.finish(disc(10.0, 5.0), 0.0, 5.0, 10.0, 2.0, false).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(say(seat(19.0, None)).contains("leaves no material"));
        assert!(say(seat(5.0, Some(Hub { diameter: 6.0, height: 5.0, screw: 0.0 }))).contains("too thin"));
        assert!(say(seat(5.0, Some(Hub { diameter: 12.0, height: 3.0, screw: 3.0 }))).contains("too low"));
        assert!(Shaft { shape: BoreShape::D, flat: Some(2.0), clearance: 0.0 }.section(5.0).is_err());
    }
}
