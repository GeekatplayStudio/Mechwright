//! Parts that hold by bending: a snap hook, a clip for a round bar and a
//! living hinge.
//!
//! Hook: the cantilever formulas of the Bayer guide "Snap-Fit Joints for
//! Plastics". Clip: energy of bending of a thin round bow, with the
//! curvature factor for a flat bar. Hinge: a strip bent to an even bow.
//! Friction between plastics is taken as 0.3; it is anything from 0.2 to
//! 0.6, and the forces go with it.

use std::f64::consts::PI;

use manifold_rust::linalg::Vec3;

use crate::Result;
use crate::mechanisms::Piece;
use crate::mesh::Solid;
use crate::springs::{Problem, Stuff, at_least, at_most, disc, fillet, largest, life_of_strain, outline, pull_up};

const FRICTION: f64 = 0.3;

pub const REASONS: [(&str, &str); 7] = [
    ("snap-deep", "at most {0} mm, or the arm breaks. A longer or thinner arm bends further"),
    ("snap-short", "at least {0} mm for an arm this thick"),
    ("snap-thick", "at most {0} mm for this bar, or it breaks"),
    ("snap-mouth-narrow", "at least {0} mm, or it breaks when the bar goes in"),
    ("snap-mouth-wide", "at most {0} mm, or the bar falls out"),
    ("snap-web-short", "at least {0} mm to bend this far"),
    ("snap-web-thick", "at most {0} mm: thinner than the leaves"),
];

/// What a snap does when it is used.
#[derive(Clone, Debug, PartialEq)]
pub struct Hold {
    /// The highest strain when it bends.
    pub strain: f64,
    /// The strain it takes once.
    pub limit: f64,
    pub life: &'static str,
    /// How far it bends, mm.
    pub bends: f64,
    /// Force to put it together and to take it apart, N. `None`: it does
    /// not come apart by pulling.
    pub push: f64,
    pub pull: Option<f64>,
}

/// Force along the way when a slope at `angle` pushes a spring aside.
fn along(force: f64, angle: f64) -> Option<f64> {
    let t = angle.tan();
    let rest = 1.0 - FRICTION * t;
    (angle < PI / 2.0 - 1e-6 && rest > 0.02).then(|| force * (FRICTION + t) / rest)
}

fn piece(name: &str, solid: Solid) -> Piece {
    Piece { name: name.into(), solid, pos: [0.0; 3], turn_deg: 0.0, joint: None, ratio: None, curve: Vec::new(), parent: None }
}

fn lines(field: &'static str, value: f64, nozzle: Option<f64>) -> Option<Problem> {
    nozzle.and_then(|n| at_least(field, "spring-lines", value, 2.0 * n))
}

/// A hook at the end of an arm.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapHook {
    /// From the root of the arm to the face that holds.
    pub length: f64,
    pub thickness: f64,
    pub width: f64,
    /// How far the hook reaches beyond the arm.
    pub depth: f64,
    /// Slope of the face that slides in, and of the one that holds, degrees
    /// from the way it moves.
    pub lead: f64,
    pub hold: f64,
    /// Half as thick at the hook: the arm bends evenly.
    pub taper: bool,
    /// Also the edge that it grips, with this space around it.
    pub catch: Option<f64>,
}

impl SnapHook {
    /// Strain for each mm it bends: 1.5 h / L², or h / (1.09 L²) tapered.
    fn strain_per_mm(&self) -> f64 {
        self.thickness / (self.length * self.length) * if self.taper { 1.0 / 1.09 } else { 1.5 }
    }

    pub fn check(&self, stuff: &Stuff, nozzle: Option<f64>) -> Option<Problem> {
        let once = stuff.strain_once();
        let per = self.strain_per_mm() * self.length * self.length;
        lines("thickness", self.thickness, nozzle)
            .or_else(|| at_least("length", "snap-short", self.length, (4.0 * self.thickness).max((per * 0.32 / once).sqrt())))
            .or_else(|| at_most("depth", "snap-deep", self.depth, once / self.strain_per_mm()))
    }

    pub fn hold(&self, stuff: &Stuff) -> Hold {
        let strain = self.strain_per_mm() * self.depth;
        let bend = self.width * self.thickness.powi(2) / 6.0 * stuff.e * strain / self.length;
        Hold { strain, limit: stuff.strain_once(), life: life_of_strain(strain, stuff), bends: self.depth, push: along(bend, self.lead.to_radians()).unwrap_or(f64::INFINITY), pull: along(bend, self.hold.to_radians()) }
    }

    /// Lying on its side, so that the layers run along the arm.
    pub fn build(&self) -> Result<Vec<Piece>> {
        let (l, t, u) = (self.length, self.thickness, self.depth);
        let back = if self.taper { t / 2.0 } else { 0.0 };
        let steep = u / self.hold.to_radians().tan().max(1e-9);
        let steep = if self.hold >= 90.0 { 0.0 } else { steep };
        // Flat on top, so that the edge of the hook is not a knife.
        let flat = 0.8;
        let nose = u / self.lead.to_radians().tan();
        let arm = outline(&[(-1.0, 0.0), (0.0, 0.0), (l + steep + flat + nose, back), (l + steep + flat + nose, t), (l + steep + flat, t + u), (l + steep, t + u), (l, t), (-1.0, t)]);
        let block = outline(&[(-6.0, -4.0), (0.0, -4.0), (0.0, t + 4.0), (-6.0, t + 4.0)]);
        let r = (0.6 * t).min(2.0);
        let whole = arm.union(&block).union(&fillet(0.0, t, 1.0, 1.0, r)).union(&fillet(0.0, 0.0, 1.0, -1.0, r));
        let mut out = vec![piece("Snap hook", Solid::checked(pull_up(&whole, self.width))?)];
        if let Some(gap) = self.catch {
            let edge = outline(&[(l - gap - 3.0, t + gap), (l - gap, t + gap), (l - gap, t + u + 8.0), (l - gap - 3.0, t + u + 8.0)]);
            out.push(piece("Catch", Solid::checked(pull_up(&edge, self.width))?));
        }
        Ok(out)
    }
}

/// A bow that snaps over a round bar.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapClip {
    pub bar: f64,
    pub wall: f64,
    pub width: f64,
    /// Width of the opening the bar goes through.
    pub mouth: f64,
}

impl SnapClip {
    /// Angle from the foot to the lip, round the bar.
    fn reach(&self) -> f64 {
        // The rounded lips reach in by half the wall: measured between them.
        PI - ((self.mouth + self.wall) / (self.bar + self.wall)).clamp(0.0, 1.0).asin()
    }

    fn radius(&self) -> f64 {
        (self.bar + self.wall) / 2.0
    }

    /// Movement of a lip for a force across, times E I / (P R³).
    fn give(&self) -> f64 {
        let w = self.reach();
        w / 2.0 + (2.0 * w).sin() / 4.0 - 2.0 * w.cos() * w.sin() + w * w.cos().powi(2)
    }

    fn strain(&self) -> f64 {
        let (r, c) = (self.radius(), 2.0 * self.radius() / self.wall);
        let curved = (3.0 * c * c - c - 0.8) / (3.0 * c * (c - 1.0));
        curved * (self.bar - self.mouth) / 2.0 * self.wall * (1.0 - self.reach().cos()) / (2.0 * r * r * self.give())
    }

    pub fn check(&self, stuff: &Stuff, nozzle: Option<f64>) -> Option<Problem> {
        let once = stuff.strain_once();
        let fits = |wall: f64| SnapClip { wall, mouth: 0.94 * self.bar, ..self.clone() }.strain() <= once;
        let wide = 0.95 * self.bar;
        let least = self.bar - largest(0.0, 0.5 * self.bar, |less| SnapClip { mouth: self.bar - less, ..self.clone() }.strain() <= once);
        lines("wall", self.wall, nozzle)
            .or_else(|| at_most("wall", "snap-thick", self.wall, largest(0.01, 0.5 * self.bar, fits)))
            .or_else(|| at_least("mouth", "snap-mouth-narrow", self.mouth, least))
            .or_else(|| at_most("mouth", "snap-mouth-wide", self.mouth, wide))
    }

    pub fn hold(&self, stuff: &Stuff) -> Hold {
        let strain = self.strain();
        let bends = (self.bar - self.mouth) / 2.0;
        let stiff = stuff.e * self.width * self.wall.powi(3) / 12.0 / self.radius().powi(3) / self.give();
        let each = stiff * bends;
        // Both lips slide: outwards over the rounded lips at about 45°, back
        // out against the slope of the bow at the mouth.
        let out = self.reach() - PI / 2.0;
        Hold { strain, limit: stuff.strain_once(), life: life_of_strain(strain, stuff), bends, push: 2.0 * along(each, PI / 4.0).unwrap_or(f64::INFINITY), pull: along(each, out).map(|f| 2.0 * f) }
    }

    /// Lying on its side, with a flat foot below.
    pub fn build(&self) -> Result<Vec<Piece>> {
        let (inner, r) = (self.bar / 2.0, self.radius());
        let outer = inner + self.wall;
        let w = self.reach();
        let far = 3.0 * outer;
        // The opening is a wedge from the middle through both lips.
        let (x, y) = (far * w.sin(), -far * w.cos());
        let bow = disc(outer, 0.0, 0.0).union(&outline(&[(-0.7 * outer, -outer - 2.0), (0.7 * outer, -outer - 2.0), (0.7 * outer, 0.0), (-0.7 * outer, 0.0)]));
        let mut whole = bow.difference(&disc(inner, 0.0, 0.0)).difference(&outline(&[(0.0, 0.0), (x, y), (x, far), (-x, far), (-x, y)]));
        for side in [-1.0, 1.0] {
            whole = whole.union(&disc(self.wall / 2.0, side * r * w.sin(), -r * w.cos()));
        }
        Ok(vec![piece("Snap clip", Solid::checked(pull_up(&whole, self.width))?)])
    }
}

/// Two leaves with a thin strip between them.
#[derive(Clone, Debug, PartialEq)]
pub struct LivingHinge {
    /// Along the fold.
    pub length: f64,
    pub leaf: f64,
    pub thickness: f64,
    /// Thickness of the strip that bends, and its length between the leaves.
    pub web: f64,
    pub gap: f64,
    /// How far it folds, degrees.
    pub angle: f64,
}

impl LivingHinge {
    /// Tough plastics may flow in a hinge without breaking: polypropylene
    /// hinges live from it. A fifth of the strain at which they break is
    /// used, and no more than 20 %.
    fn most(stuff: &Stuff) -> f64 {
        if stuff.breaks >= 0.5 { (stuff.breaks / 5.0).min(0.2) } else { stuff.strain_once() }
    }

    fn strain(&self) -> f64 {
        self.web * self.angle.to_radians() / (2.0 * self.gap)
    }

    pub fn check(&self, stuff: &Stuff) -> Option<Problem> {
        at_most("web", "snap-web-thick", self.web, 0.8 * self.thickness).or_else(|| at_least("gap", "snap-web-short", self.gap, self.web * self.angle.to_radians() / (2.0 * Self::most(stuff))))
    }

    pub fn hold(&self, stuff: &Stuff) -> Hold {
        let strain = self.strain();
        let limit = Self::most(stuff);
        let life = match life_of_strain(strain, stuff) {
            "once" | "never" if strain <= limit && stuff.breaks >= 0.5 => "sometimes",
            other => other,
        };
        Hold { strain, limit, life, bends: self.angle, push: 0.0, pull: None }
    }

    /// Flat on the plate, the strip in the first layers.
    pub fn build(&self) -> Result<Vec<Piece>> {
        let (half, t) = (self.gap / 2.0, self.thickness);
        let end = half + self.leaf;
        let side = outline(&[(-end, 0.0), (end, 0.0), (end, t), (half, t), (half, self.web), (-half, self.web), (-half, t), (-end, t)]);
        let solid = pull_up(&side, self.length).rotate(90.0, 0.0, 0.0).translate(Vec3::new(0.0, self.length / 2.0, 0.0));
        Ok(vec![piece("Living hinge", Solid::checked(solid)?)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materials;

    fn stuff(id: &str) -> Stuff {
        Stuff::printed(materials::require(id).unwrap())
    }

    fn hook() -> SnapHook {
        SnapHook { length: 20.0, thickness: 2.0, width: 8.0, depth: 1.5, lead: 30.0, hold: 90.0, taper: false, catch: Some(0.2) }
    }

    #[test]
    fn a_hook_gives_the_numbers_of_the_guide() {
        // Bayer, "Snap-Fit Joints for Plastics", example with l = 19,
        // b = 9.5, y = 2.4, permissible strain 2 %: h = 1.09 e l² / y for a
        // tapered arm = 3.28 mm; bending force b h² / 6 x Es e / l with
        // Es = 1815 MPa = 32.5 N; entry at 30° with friction 0.6: 58.5 N.
        let h = SnapHook { length: 19.0, thickness: 1.09 * 0.02 * 361.0 / 2.4, width: 9.5, depth: 2.4, lead: 30.0, hold: 90.0, taper: true, catch: None };
        assert!((h.thickness - 3.28).abs() < 0.01);
        assert!((h.strain_per_mm() * h.depth - 0.02).abs() < 1e-9);
        let it = h.hold(&Stuff { e: 1815.0, ..stuff("pc") });
        let bend = 9.5 * h.thickness.powi(2) / 6.0 * 1815.0 * 0.02 / 19.0;
        assert!((bend - 32.5).abs() < 0.3, "{bend}");
        // With friction 0.3 instead of 0.6: (0.3 + tan 30) / (1 - 0.3 tan 30).
        assert!((it.push - bend * 0.8774 / 0.8268).abs() < 0.05, "{}", it.push);
        assert_eq!(it.pull, None, "a square hook does not slide off");
        assert!(SnapHook { hold: 45.0, ..h }.hold(&stuff("pc")).pull.is_some());
    }

    #[test]
    fn a_hook_and_its_catch_do_not_overlap() {
        for taper in [false, true] {
            for hold in [45.0, 90.0] {
                let made = SnapHook { taper, hold, ..hook() }.build().unwrap();
                assert!(made.iter().all(|p| p.solid.mesh().report().is_printable()));
                assert!(made[0].solid.intersection_opt(&made[1].solid).is_none());
                assert!((made[0].solid.min_gap(&made[1].solid, 5.0) - 0.2).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn the_bow_of_a_clip_bends_as_a_summed_one_does() {
        let c = SnapClip { bar: 20.0, wall: 2.0, width: 10.0, mouth: 17.0 };
        // The energy integral of (cos v - cos w)², summed.
        let w = c.reach();
        let n = 20_000;
        let sum: f64 = (0..n).map(|i| w * (f64::from(i) + 0.5) / f64::from(n)).map(|v| (v.cos() - w.cos()).powi(2)).sum::<f64>() * w / f64::from(n);
        assert!((sum - c.give()).abs() < 1e-6, "{sum} {}", c.give());
        // A half bow (w = 90°) moves P R³ π / 4 EI: Timoshenko.
        assert!((SnapClip { mouth: 20.0, ..c }.give() - PI / 4.0).abs() < 1e-9);
    }

    #[test]
    fn clips_and_hinges_are_solids_of_the_right_size() {
        for (bar, wall) in [(3.0, 0.8), (10.0, 2.0), (60.0, 5.0)] {
            for part in [0.75, 0.95] {
                let c = SnapClip { bar, wall, width: 8.0, mouth: part * bar };
                let made = c.build().unwrap();
                let s = &made[0].solid;
                assert!(s.mesh().report().is_printable() && s.pieces().len() == 1, "{bar}");
                // The bar itself fits, and the opening is as wide as asked.
                let bar = Solid::checked(pull_up(&disc(bar / 2.0 - 0.05, 0.0, 0.0), 8.0)).unwrap();
                assert!(s.intersection_opt(&bar).is_none_or(|o| o.volume() < 0.2), "{c:?}");
                let lips = s.mesh().positions.iter().filter(|p| p[1] > 0.0).map(|p| p[0].abs()).fold(f64::INFINITY, f64::min);
                assert!((2.0 * lips - c.mouth).abs() < 0.03, "{} against {}", 2.0 * lips, c.mouth);
            }
        }
        let h = LivingHinge { length: 40.0, leaf: 15.0, thickness: 2.0, web: 0.4, gap: 4.0, angle: 90.0 };
        let s = &h.build().unwrap()[0].solid;
        assert!(s.mesh().report().is_printable());
        assert!((s.volume() - 40.0 * (2.0 * 15.0 * 2.0 + 0.4 * 4.0)).abs() < 1e-6);
        // Half the thickness over the radius of the bow: 0.2 / (4 / (π/2)).
        assert!((h.strain() - 0.2 * PI / 8.0).abs() < 1e-12);
    }

    #[test]
    fn hinges_live_in_polypropylene_and_break_in_pla() {
        let h = LivingHinge { length: 40.0, leaf: 15.0, thickness: 2.0, web: 0.4, gap: 4.0, angle: 90.0 };
        assert_eq!(h.check(&stuff("pp")), None);
        assert_eq!(h.hold(&stuff("pp")).life, "sometimes");
        let p = h.check(&stuff("pla")).unwrap();
        assert_eq!(p.field, "gap");
        assert_eq!(LivingHinge { gap: p.value, ..h }.check(&stuff("pla")), None);
    }

    #[test]
    fn the_size_named_when_refused_does_work() {
        let pla = stuff("pla");
        let p = SnapHook { depth: 6.0, ..hook() }.check(&pla, Some(0.4)).unwrap();
        assert_eq!((p.field, p.why), ("depth", "snap-deep"));
        let ok = SnapHook { depth: p.value, ..hook() };
        assert_eq!(ok.check(&pla, Some(0.4)), None);
        assert_eq!(ok.hold(&pla).life, "once");
        let c = SnapClip { bar: 10.0, wall: 1.2, width: 8.0, mouth: 5.0 };
        let p = c.check(&pla, Some(0.4)).unwrap();
        assert_eq!(p.field, "mouth");
        assert_eq!(SnapClip { mouth: p.value, ..c }.check(&pla, Some(0.4)), None);
    }
}
