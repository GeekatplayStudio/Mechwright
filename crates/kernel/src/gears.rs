//! Parametric gears and the relations that make two of them mesh.
//!
//! Conventions: the gear axis is Z, the gear sits on Z = 0, and at rotation 0
//! a tooth points along +X (for a ring gear, inward from +X). `module` is in
//! millimetres and, for leaning teeth, measured across them. The tooth form
//! itself (pressure angle, head and foot) is that of the plane of rotation.
//!
//! Involute gears follow ISO 53 (basic rack: tooth head 1 module, foot 1.25
//! modules). Worm wheels and bevel gears are worked out as they are cut: the
//! space between two teeth is all that the tool, a worm or a crown gear,
//! passes through while both turn together. The teeth of crown gears are cut
//! the same way, by the spur gear they run with.

use std::f64::consts::{PI, TAU};

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use serde::{Deserialize, Serialize};

use crate::mesh::{Solid, TriMesh};
use crate::profile::ccw;
use crate::shaft_bore::{Hub, Seat, Shaft, Web};
use crate::{KernelError, Result, positive};

#[path = "gear_crown.rs"]
mod crown;
pub use crown::CrownLimit;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum GearKind {
    Spur,
    /// Teeth at `helix_deg` to the axis. Positive is left-handed.
    Helical { helix_deg: f64 },
    /// Two mirrored helical halves; no axial thrust and prints well.
    Herringbone { helix_deg: f64 },
    /// Straight rack; `teeth` teeth along X, pitch line through Y = 0.
    Rack,
    /// Screw-like driver; `teeth` is the number of starts, `length` along Z.
    /// Right-handed unless `left_hand` is set.
    Worm { diameter_factor: f64, length: f64 },
    /// Straight bevel, meshing with a gear of `mate_teeth` on a shaft at
    /// `axes_deg` to its own, 90° unless set.
    /// The cone tip is above the gear, on its axis.
    Bevel { mate_teeth: u32 },
    /// Teeth on the inside. `rim` is the material outside them. Gears with
    /// at least `smallest_mate` teeth can turn in it.
    Ring { rim: f64, smallest_mate: u32 },
    /// Hollowed teeth that wrap round a worm with this many `starts` and
    /// this `diameter_factor`, which passes over the middle of the width.
    WormWheel { starts: u32, diameter_factor: f64 },
    /// Teeth standing on the face of a disc, for a spur gear of `mate_teeth`
    /// that lies across it, its axis straight out from the middle.
    Crown { mate_teeth: u32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GearSpec {
    pub kind: GearKind,
    pub module: f64,
    pub teeth: u32,
    pub pressure_angle_deg: f64,
    /// Face width (thickness along the axis).
    pub thickness: f64,
    /// Shaft hole diameter; 0 for none. For a hex or square hole, the
    /// distance between two of its sides.
    pub bore: f64,
    /// Total play between meshing flanks, split between the two gears.
    pub backlash: f64,
    /// Points per tooth flank. 3–5 keeps prints light; more is smoother.
    pub flank_points: u32,
    /// The outline of the shaft hole. Files from before had round ones only.
    #[serde(default, skip_serializing_if = "Shaft::is_plain")]
    pub shaft: Shaft,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<Hub>,
    #[serde(default, skip_serializing_if = "is_solid")]
    pub web: Web,
    /// How far the teeth are moved out, in modules. Left out, small gears
    /// are moved just enough not to be undercut, and rings to suit them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift: Option<f64>,
    /// A worm or worm wheel whose thread runs the other way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_hand: bool,
    /// Slope of a rack's teeth, to run with a helical gear.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub slant_deg: f64,
    /// For a bevel gear: the angle between its shaft and that of the gear it
    /// runs with.
    #[serde(default = "square", skip_serializing_if = "is_square")]
    pub axes_deg: f64,
    /// For a bevel gear: how far its teeth lean along the cone. They bend
    /// round it and take over from each other softly. Positive is
    /// left-handed; the gear it runs with has the other hand.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub spiral_deg: f64,
}

fn square() -> f64 {
    90.0
}

fn is_square(v: &f64) -> bool {
    *v == 90.0
}

fn is_solid(w: &Web) -> bool {
    *w == Web::Solid
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl Default for GearSpec {
    fn default() -> Self {
        Self {
            kind: GearKind::Spur,
            module: 2.0,
            teeth: 20,
            pressure_angle_deg: 20.0,
            thickness: 8.0,
            bore: 5.0,
            backlash: 0.1,
            flank_points: 4,
            shaft: Shaft::default(),
            hub: None,
            web: Web::Solid,
            shift: None,
            left_hand: false,
            slant_deg: 0.0,
            axes_deg: 90.0,
            spiral_deg: 0.0,
        }
    }
}

fn bad<T>(text: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(text.into()))
}

fn inv(a: f64) -> f64 {
    a.tan() - a
}

/// The angle whose involute function is `v`.
fn inverse_inv(v: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, 1.4);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if inv(mid) < v { lo = mid } else { hi = mid }
    }
    lo
}

/// One tooth of an involute gear, or one tooth space of a ring, in the plane
/// of rotation.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tooth {
    pub teeth: f64,
    pub module: f64,
    alpha: f64,
    shift: f64,
    /// Pitch, base, root and tip radius.
    pub pitch: f64,
    pub base: f64,
    pub root: f64,
    pub tip: f64,
    /// Half the angle it covers at the base circle.
    psi: f64,
    /// Its foot is cut away by the head of the gear it runs with.
    undercut: bool,
}

impl Tooth {
    /// Half the angle the tooth covers at a radius.
    pub fn half_at(&self, rho: f64) -> f64 {
        let h = self.psi - inv((self.base / rho).clamp(-1.0, 1.0).acos());
        if self.undercut { h.min(self.foot_limit(rho)) } else { h }
    }

    /// What the corner of a straight rack's tooth leaves standing: a rack
    /// reaches further into the foot than any gear with outside teeth.
    fn foot_limit(&self, rho: f64) -> f64 {
        let (r, m) = (self.pitch, self.module);
        let near = r - m * (1.0 - self.shift);
        if rho <= near {
            return f64::INFINITY;
        }
        let corner = m * (PI / 4.0 + self.shift * self.alpha.tan()) + m * (1.0 - self.shift) * self.alpha.tan();
        let s = (rho * rho - near * near).sqrt();
        let at = |s: f64| s.atan2(near) - (s - corner) / r;
        at(s).min(at(-s))
    }

    /// (radius, half angle) from root to tip along one flank.
    fn flank(&self, points: usize) -> Vec<(f64, f64)> {
        let widest = PI / self.teeth * 0.98;
        let start = self.base.max(self.root);
        let mut out = Vec::with_capacity(points + 9);
        if self.root < self.base - 1e-9 {
            // Below the base circle there is no involute: go straight in.
            out.push((self.root, self.half_at(self.root).min(widest)));
            if self.undercut {
                for i in 1..8 {
                    let rho = self.root + (self.base - self.root) * f64::from(i) / 8.0;
                    out.push((rho, self.half_at(rho).min(widest)));
                }
            }
        }
        for i in 0..points {
            // Quadratic spacing puts more points where the curve bends most.
            let t = i as f64 / (points - 1) as f64;
            let rho = start + (self.tip - start) * t * t;
            out.push((rho, self.half_at(rho).min(widest)));
        }
        out
    }
}

/// More teeth only take time: nobody can print them.
const MOST_TEETH: u32 = 1000;

/// More threads on a worm than this are steeper than its outline can show.
const MOST_STARTS: u32 = 8;

/// A worm with more turns of thread than this takes minutes to make.
const MOST_TURNS: f64 = 400.0;

impl GearSpec {
    /// The set screw in its hub.
    pub fn set_screw(&self) -> Option<crate::bought::Bought> {
        Seat { size: self.bore, shaft: self.shaft, hub: self.hub, web: self.web }.set_screw()
    }

    fn alpha(&self) -> f64 {
        self.pressure_angle_deg.to_radians()
    }

    pub(crate) fn helix(&self) -> f64 {
        match self.kind {
            GearKind::Helical { helix_deg } | GearKind::Herringbone { helix_deg } => {
                helix_deg.clamp(-60.0, 60.0).to_radians()
            }
            GearKind::Rack => self.slant_deg.clamp(-60.0, 60.0).to_radians(),
            _ => 0.0,
        }
    }

    /// The name used in the command API.
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            GearKind::Spur => "spur",
            GearKind::Helical { .. } => "helical",
            GearKind::Herringbone { .. } => "herringbone",
            GearKind::Rack => "rack",
            GearKind::Worm { .. } => "worm",
            GearKind::Bevel { .. } => "bevel",
            GearKind::Ring { .. } => "ring",
            GearKind::WormWheel { .. } => "worm_wheel",
            GearKind::Crown { .. } => "crown",
        }
    }

    /// A gear with teeth outside on parallel shafts.
    pub fn is_cylindrical(&self) -> bool {
        matches!(self.kind, GearKind::Spur | GearKind::Helical { .. } | GearKind::Herringbone { .. })
    }

    /// Module in the plane of rotation (larger than normal for helical gears).
    pub fn transverse_module(&self) -> f64 {
        self.module / self.helix().cos()
    }

    /// Pitch diameter of the worm over its module: of this worm, or of the
    /// one this wheel is made for.
    pub(crate) fn worm_factor(&self) -> f64 {
        match self.kind {
            GearKind::Worm { diameter_factor, .. } | GearKind::WormWheel { diameter_factor, .. } => diameter_factor.max(4.0),
            _ => 0.0,
        }
    }

    /// Radius of the pitch circle: where two meshing gears roll on each other.
    pub fn pitch_radius(&self) -> f64 {
        match self.kind {
            GearKind::Worm { .. } => self.worm_factor() * self.module / 2.0,
            GearKind::Rack => 0.0,
            _ => self.transverse_module() * self.teeth as f64 / 2.0,
        }
    }

    /// The farthest a gear reaches from its axis, without its hub. For a
    /// rack: from its pitch line to the tips of its teeth.
    pub fn outer_radius(&self) -> f64 {
        let r = self.pitch_radius();
        match self.kind {
            GearKind::Rack => self.transverse_module(),
            GearKind::Ring { rim, .. } => r + self.module * (1.25 + self.profile_shift()) + rim,
            GearKind::WormWheel { .. } => r + 1.5 * self.module,
            GearKind::Bevel { .. } => self.bevel().map_or(r, |b| b.height * b.tip.tan()),
            GearKind::Crown { .. } => self.crown().map_or(r, |c| c.rim()),
            _ => self.tooth().map_or(r + self.module, |t| t.tip),
        }
    }

    /// Smallest tooth count that cuts cleanly at this pressure angle.
    pub fn min_teeth_without_undercut(&self) -> u32 {
        (2.0 / self.alpha().sin().powi(2)).ceil() as u32
    }

    fn auto_shift(&self, teeth: u32) -> f64 {
        (1.0 - teeth as f64 * self.alpha().sin().powi(2) / 2.0).clamp(0.0, 0.6)
    }

    /// Shift applied automatically so small gears are not undercut.
    pub fn profile_shift(&self) -> f64 {
        match self.kind {
            GearKind::Spur | GearKind::Helical { .. } | GearKind::Herringbone { .. } => self.shift.unwrap_or_else(|| self.auto_shift(self.teeth)).clamp(-1.0, 1.2),
            // The ring follows the smallest gear made for it.
            GearKind::Ring { smallest_mate, .. } => self.shift.unwrap_or_else(|| self.auto_shift(smallest_mate)).clamp(-1.0, 1.2),
            // And a crown gear the pinion it is cut by.
            GearKind::Crown { mate_teeth } => self.shift.unwrap_or_else(|| self.auto_shift(mate_teeth)).clamp(-1.0, 1.2),
            _ => 0.0,
        }
    }

    /// Axial advance of a worm per turn.
    pub fn worm_lead(&self) -> f64 {
        PI * self.module * self.teeth as f64
    }

    /// The angle between a worm's thread and the plane of its rotation, in
    /// degrees; for a worm wheel, of the worm it is made for.
    pub fn lead_angle_deg(&self) -> f64 {
        let starts = match self.kind {
            GearKind::Worm { .. } => self.teeth,
            GearKind::WormWheel { starts, .. } => starts,
            _ => return 0.0,
        };
        (f64::from(starts) / self.worm_factor()).atan().to_degrees()
    }

    /// The face width that is really made: bevel teeth end a third of the
    /// way to the cone tip, and a worm wheel ends where the worm curves away.
    pub fn face(&self) -> f64 {
        match self.kind {
            GearKind::Bevel { .. } => self.bevel().map_or(self.thickness, |b| b.face * b.delta.cos()),
            GearKind::WormWheel { .. } => self.thickness.min(1.7 * (self.worm_factor() / 2.0 - 1.0) * self.module),
            GearKind::Worm { length, .. } => length,
            _ => self.thickness,
        }
    }

    fn validate(&self) -> Result<()> {
        positive("module", self.module)?;
        positive("thickness", self.thickness)?;
        if !(10.0..=35.0).contains(&self.pressure_angle_deg) {
            return bad("pressure angle must be between 10° and 35°");
        }
        let min = match self.kind {
            GearKind::Worm { .. } => 1,
            GearKind::Ring { .. } => 24,
            GearKind::WormWheel { .. } => 8,
            _ => 4,
        };
        if self.teeth < min {
            return bad(format!("needs at least {min} teeth"));
        }
        if self.teeth > MOST_TEETH {
            return bad(format!("a gear has at most {MOST_TEETH} teeth here"));
        }
        let starts = match self.kind {
            GearKind::Worm { .. } => self.teeth,
            GearKind::WormWheel { starts, .. } => starts,
            _ => 1,
        };
        if starts > MOST_STARTS {
            return bad(format!("a worm has at most {MOST_STARTS} threads here"));
        }
        if let GearKind::Worm { length, .. } = self.kind {
            let most = MOST_TURNS * self.worm_lead();
            if length > most {
                return bad(format!("the worm is too long for so fine a thread: at most {} mm at this module", most.floor()));
            }
        }
        if matches!(self.kind, GearKind::Bevel { .. }) && !(-45.0..=45.0).contains(&self.spiral_deg) {
            return bad("the teeth of a spiral bevel gear lean by at most 45 degrees");
        }
        if self.bore < 0.0 || self.backlash < 0.0 {
            return bad("bore and backlash cannot be negative");
        }
        if self.backlash > self.module {
            return bad("the backlash is larger than the teeth: keep it well below the module");
        }
        Ok(())
    }

    /// The tooth form of an involute gear with `z` teeth and module `m`.
    fn involute(&self, m: f64, z: u32, x: f64) -> Tooth {
        let alpha = self.alpha();
        let zf = z as f64;
        let r = m * zf / 2.0;
        let base = r * alpha.cos();
        let root = (r - m * (1.25 - x)).max(m * 0.5);
        // Half the tooth's angle at the base circle, thinned for backlash.
        let psi = PI / (2.0 * zf) + 2.0 * x * alpha.tan() / zf + inv(alpha) - self.backlash / (4.0 * r);
        let undercut = x < 1.0 - zf * alpha.sin().powi(2) / 2.0 - 1e-9;
        let mut t = Tooth { teeth: zf, module: m, alpha, shift: x, pitch: r, base, root, tip: r + m * (1.0 + x), psi, undercut };
        // Stop the tip before the two flanks cross (a pointed tooth).
        let min_tip = 0.1 * m / t.tip;
        if t.half_at(t.tip) < min_tip {
            let (mut lo, mut hi) = (base.max(root), t.tip);
            for _ in 0..40 {
                let mid = (lo + hi) / 2.0;
                if t.half_at(mid) > min_tip { lo = mid } else { hi = mid }
            }
            t.tip = lo;
        }
        t
    }

    /// The tooth of a spur, helical or herringbone gear; for a ring, the
    /// space between two of its teeth, with `tip` at the inside.
    pub(crate) fn tooth(&self) -> Option<Tooth> {
        if self.is_cylindrical() {
            return Some(self.involute(self.transverse_module(), self.teeth, self.profile_shift()));
        }
        let GearKind::Ring { smallest_mate, .. } = self.kind else { return None };
        let (m, z, x, alpha) = (self.module, self.teeth as f64, self.profile_shift(), self.alpha());
        let r = m * z / 2.0;
        let mut t = Tooth {
            teeth: z,
            module: m,
            alpha,
            shift: x,
            pitch: r,
            base: r * alpha.cos(),
            root: r + m * (1.25 + x),
            tip: r - m * (1.0 - x),
            psi: PI / (2.0 * z) + 2.0 * x * alpha.tan() / z + inv(alpha) + self.backlash / (4.0 * r),
            undercut: false,
        };
        t.tip = t.tip.max(t.base + 0.01 * m);
        // The heads are cut back until the smallest gear turns freely: they
        // would dig into its foot, where its flank has no involute.
        let small = GearSpec { kind: GearKind::Spur, teeth: smallest_mate.max(4), shift: None, ..self.clone() };
        let pinion = small.involute(m, small.teeth, small.profile_shift());
        if let Some(c) = internal_distance(alpha, m, z - f64::from(small.teeth), x - small.profile_shift()) {
            while !turns_inside(&t, &pinion, c) && t.tip < r + 0.4 * m {
                t.tip += 0.03 * m;
            }
        }
        Some(t)
    }

    /// Transverse outline of an involute gear.
    fn outline(&self, tooth: &Tooth) -> Vec<Vec2> {
        let flank = tooth.flank(self.flank_points.clamp(2, 24) as usize);
        toothed(tooth.teeth as u32, |_| flank.iter().map(|&(rho, h)| (rho, -h, h)).collect())
    }

    fn seat(&self) -> Seat {
        Seat { size: self.bore, shaft: self.shaft, hub: self.hub, web: self.web }
    }

    /// Whether the shaft hole is more than a plain round one.
    fn is_dressed(&self) -> bool {
        !self.shaft.is_plain() || self.hub.is_some() || self.web != Web::Solid
    }

    /// The widest plain hole this gear can have, mm: a wider one is made
    /// this wide, so that enough is left between it and the teeth.
    pub fn widest_hole(&self) -> f64 {
        if self.is_dressed() {
            // Checked, and refused, where it is cut.
            return f64::INFINITY;
        }
        let root = match self.kind {
            GearKind::Rack | GearKind::Ring { .. } => return f64::INFINITY,
            GearKind::Bevel { .. } => self.bevel().map_or(f64::INFINITY, |b| b.height * b.root.tan() * b.shrink()),
            GearKind::Crown { .. } => self.crown().map_or(f64::INFINITY, |c| c.inner),
            _ => self.pitch_radius() - 1.25 * self.module,
        };
        1.6 * root
    }

    /// The same gear with teeth `times` as large. The shaft hole and the
    /// play stay: the shaft and the printer are the same. Gears made larger
    /// together still run together.
    pub fn scaled(&self, times: f64) -> GearSpec {
        let mut to = self.clone();
        to.module *= times;
        to.thickness *= times;
        if let Some(hub) = &mut to.hub {
            hub.diameter *= times;
            hub.height *= times;
        }
        match &mut to.kind {
            GearKind::Worm { length, .. } => *length *= times,
            GearKind::Ring { rim, .. } => *rim *= times,
            _ => {}
        }
        to
    }

    /// The same teeth, with all of it `times` as long on the shaft; `None`
    /// for a bevel gear, whose teeth run to a point. A hub keeps its height.
    /// A worm wheel stops at the width its worm still reaches.
    pub fn widened(&self, times: f64) -> Option<GearSpec> {
        let mut to = self.clone();
        // A ring and a rack are made without a hub, whatever is asked.
        let hub = match self.kind {
            GearKind::Ring { .. } | GearKind::Rack => 0.0,
            _ => self.hub.map_or(0.0, |h| h.height),
        };
        let longer = |now: f64| ((now + hub) * times - hub).max(0.5);
        match &mut to.kind {
            GearKind::Bevel { .. } => return None,
            GearKind::Worm { length, .. } => *length = longer(*length),
            GearKind::WormWheel { .. } => {
                // From the width that is made: a thickness beyond it would
                // grow in the numbers and not in the part.
                let most = 1.7 * (self.worm_factor() / 2.0 - 1.0) * self.module;
                to.thickness = longer(self.face()).min(most.max(0.5));
            }
            _ => to.thickness = longer(to.thickness),
        }
        Some(to)
    }

    /// An error when the shaft hole would come out smaller than asked.
    pub fn check_hole(&self) -> Result<()> {
        let most = self.widest_hole();
        if self.bore > most + 1e-6 {
            return bad(format!("the shaft hole leaves too little around it: at most {} mm here", (most * 10.0).floor() / 10.0));
        }
        Ok(())
    }

    /// The plain round hole of a gear without a hub.
    fn with_bore(&self, cs: CrossSection, max_r: f64) -> CrossSection {
        if self.bore <= 0.0 || self.is_dressed() {
            return cs;
        }
        let r = (self.bore / 2.0).min(max_r * 0.8);
        let segs = ((TAU * r / 0.6).ceil() as i32).clamp(12, 48);
        cs.difference(&CrossSection::circle(r, segs))
    }

    /// The hub, the web and any other shaft hole, on a finished body.
    fn dressed(&self, body: Manifold, top: f64, solid_radius: f64, below: bool) -> Result<Solid> {
        let body = Solid::checked(body)?;
        if !self.is_dressed() {
            return Ok(body);
        }
        self.seat().finish(body, 0.0, top, solid_radius, (1.5 * self.module).max(2.0), below)
    }

    /// Pull an outline up `height`, turning it so that the teeth lean by the
    /// helix angle.
    fn helical(&self, polys: &[Vec<Vec2>], height: f64, herring: bool) -> Manifold {
        let one = Vec2::new(1.0, 1.0);
        let polys = polys.to_vec();
        let beta = self.helix();
        if beta.abs() < 1e-9 {
            return Manifold::extrude(&polys, height, 0, 0.0, one);
        }
        let b = if herring { height / 2.0 } else { height };
        let twist = (b * beta.tan() / self.pitch_radius()).to_degrees();
        // A very long gear gets coarser slices instead of endless ones.
        let div = ((twist.abs() / 4.0).ceil() as i32).clamp(2, 4000);
        // A positive helix turns clockwise going up: it is left-handed.
        let lower = Manifold::extrude(&polys, b, div, -twist, one);
        if !herring {
            return lower;
        }
        let upper = lower.mirror(Vec3::new(0.0, 0.0, 1.0)).translate(Vec3::new(0.0, 0.0, 2.0 * b));
        lower.union(&upper)
    }

    pub fn build(&self) -> Result<Solid> {
        self.validate()?;
        let m = self.module;
        let one = Vec2::new(1.0, 1.0);
        match self.kind {
            GearKind::Spur | GearKind::Helical { .. } | GearKind::Herringbone { .. } => {
                let tooth = self.involute(self.transverse_module(), self.teeth, self.profile_shift());
                let root = self.pitch_radius() - 1.25 * m;
                let cs = self.with_bore(CrossSection::new(vec![ccw(self.outline(&tooth))]), root);
                let body = self.helical(&cs.to_polygons(), self.thickness, matches!(self.kind, GearKind::Herringbone { .. }));
                self.dressed(body, self.thickness, tooth.root, false)
            }
            GearKind::Ring { .. } => self.build_ring(),
            GearKind::WormWheel { .. } => self.build_wheel(),
            GearKind::Crown { .. } => self.build_crown(),
            GearKind::Rack => {
                let m = self.transverse_module();
                let p = PI * m;
                let t = self.alpha().tan();
                let half = p / 4.0 - self.backlash / 4.0;
                let (top, bot, base) = (m, -1.25 * m, -1.25 * m - (2.0 * m).max(3.0));
                let n = self.teeth as f64;
                let x0 = -n * p / 2.0;
                // At a large pressure angle two flanks meet above the foot
                // line: the gap ends there, half a pitch from the tooth, and
                // no flank reaches past the end of the rack.
                let low = bot.max(-(p / 2.0 - half) / t);
                let mut pts = vec![(x0, base), (-x0, base), (-x0, bot)];
                for k in (0..self.teeth).rev() {
                    let c = x0 + (k as f64 + 0.5) * p;
                    pts.push((c + half - low * t, low));
                    pts.push((c + half - top * t, top));
                    pts.push((c - half + top * t, top));
                    pts.push((c - half + low * t, low));
                }
                pts.push((x0, bot));
                // Where two flanks meet there is one corner, not two.
                pts.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
                let pts: Vec<Vec2> = pts.into_iter().map(|(x, y)| Vec2::new(x, y)).collect();
                let cs = CrossSection::new(vec![ccw(pts)]);
                let solid = Solid::checked(Manifold::extrude(&cs.to_polygons(), self.thickness, 0, 0.0, one))?;
                if self.helix().abs() < 1e-9 {
                    return Ok(solid);
                }
                // Straight teeth that lean: every layer a little further on.
                let mut lean = glam::DMat4::IDENTITY;
                lean.z_axis.x = self.helix().tan();
                Ok(solid.transformed(&lean))
            }
            GearKind::Worm { length, .. } => {
                let length = positive("length", length)?;
                let r1 = self.pitch_radius();
                let starts = self.teeth as f64;
                let px = PI * m;
                let t = self.alpha().tan();
                let half = px / 4.0 - self.backlash / 4.0;
                let samples = (36 * self.teeth).clamp(36, 180);
                // The cross-section of a screw: radius follows the axial
                // tooth profile as the angle sweeps one lead.
                let pts: Vec<Vec2> = (0..samples)
                    .map(|i| {
                        let th = TAU * i as f64 / samples as f64;
                        let phase = (th * starts / TAU).rem_euclid(1.0);
                        let d = phase.min(1.0 - phase) * px;
                        let y = ((half - d) / t).clamp(-1.25 * m, m);
                        let rr = r1 + y;
                        Vec2::new(rr * th.cos(), rr * th.sin())
                    })
                    .collect();
                let root = r1 - 1.25 * m;
                let cs = self.with_bore(CrossSection::new(vec![pts]), root);
                // Turning anticlockwise on the way up makes a right-hand thread.
                let twist = 360.0 * length / self.worm_lead() * if self.left_hand { -1.0 } else { 1.0 };
                // The length is held back before this; the slices are too.
                let div = ((twist.abs() / 10.0).ceil() as i32).clamp(2, 16000);
                self.dressed(Manifold::extrude(&cs.to_polygons(), length, div, twist, one), length, root, false)
            }
            GearKind::Bevel { .. } => {
                let b = self.bevel()?;
                let s = b.shrink();
                let top = b.face * b.delta.cos();
                let mut body = if self.spiral_deg == 0.0 {
                    let cs = CrossSection::new(vec![ccw(b.outline(self))]);
                    Manifold::extrude(&cs.to_polygons(), top, 0, 0.0, Vec2::new(s, s))
                } else {
                    loft(&b.spiral(self, top))?
                };
                // The hole does not get smaller with the teeth.
                if self.bore > 0.0 && !self.is_dressed() {
                    let hole = CrossSection::square_vec2(Vec2::new(4.0 * b.height, 4.0 * b.height), true);
                    let hole = hole.difference(&self.with_bore(hole.clone(), b.height * b.root.tan() * s));
                    body = body.difference(&Manifold::extrude(&hole.to_polygons(), top + 2.0, 0, 0.0, one).translate(Vec3::new(0.0, 0.0, -1.0)));
                }
                // The hub is on the wide side, away from the other gear. It
                // hangs below Z = 0, so that the teeth stay where they were.
                self.dressed(body, top, b.height * b.root.tan() * s, true)
            }
        }
    }

    fn build_ring(&self) -> Result<Solid> {
        let GearKind::Ring { rim, smallest_mate } = self.kind else { unreachable!() };
        let rim = positive("rim", rim)?;
        if smallest_mate > self.teeth {
            return bad("the smallest gear inside a ring has fewer teeth than the ring");
        }
        let space = self.tooth().ok_or(KernelError::Empty)?;
        if self.teeth < smallest_mate + 8 || self.largest_mate() < smallest_mate {
            return bad(format!("a ring for a gear of {smallest_mate} teeth needs more teeth than {}", self.teeth));
        }
        let outer = space.root + rim;
        let disc = CrossSection::circle(outer, ((TAU * outer / 0.8).ceil() as i32).clamp(48, 180));
        let n = self.flank_points.clamp(6, 24) as usize;
        let flank: Vec<(f64, f64)> = (0..n)
            .map(|i| space.tip + (space.root - space.tip) * i as f64 / (n - 1) as f64)
            .map(|rho| (rho, space.half_at(rho)))
            .collect();
        let step = TAU / space.teeth;
        // The spaces lie between the teeth, and one tooth points along +X.
        let hole: Vec<Vec2> = toothed(self.teeth, |_| flank.iter().map(|&(rho, h)| (rho, step / 2.0 - h, step / 2.0 + h)).collect());
        let cs = disc.difference(&CrossSection::new(vec![ccw(hole)]));
        Solid::checked(Manifold::extrude(&cs.to_polygons(), self.thickness, 0, 0.0, Vec2::new(1.0, 1.0)))
    }

    /// The most teeth a gear may have to turn inside this ring, 0 when none
    /// can.
    pub fn largest_mate(&self) -> u32 {
        let (GearKind::Ring { smallest_mate, .. }, Some(space)) = (self.kind, self.tooth()) else { return 0 };
        let fits = |z: u32| {
            let g = GearSpec { kind: GearKind::Spur, teeth: z, shift: None, ..self.clone() };
            let pinion = g.involute(self.module, z, g.profile_shift());
            internal_distance(self.alpha(), self.module, f64::from(self.teeth - z), self.profile_shift() - g.profile_shift()).is_some_and(|c| turns_inside(&space, &pinion, c))
        };
        (smallest_mate.max(4)..=self.teeth.saturating_sub(6)).rev().find(|z| fits(*z)).unwrap_or(0)
    }

    /// A worm wheel, layer by layer: in each plane across its axis the worm
    /// is a rack of its own shape, and the wheel is what that rack leaves.
    fn build_wheel(&self) -> Result<Solid> {
        let GearKind::WormWheel { starts, .. } = self.kind else { unreachable!() };
        let (m, z) = (self.module, self.teeth as f64);
        let r1 = self.worm_factor() * m / 2.0;
        let pitch = m * z / 2.0;
        let distance = r1 + pitch;
        let lead = PI * m * f64::from(starts.max(1)) * if self.left_hand { -1.0 } else { 1.0 };
        let t = self.alpha().tan();
        let width = self.face();
        // The tool: the worm itself, with taller threads that also cut the
        // room under the tips, and wider ones that cut the play.
        let half = PI * m / 4.0 + self.backlash / 4.0;
        let layers = ((width / 0.7).ceil() as usize).clamp(6, 28);
        let points = self.flank_points.clamp(5, 16) as usize;
        let step = TAU / z;
        let mut rings: Vec<(f64, Vec<Vec2>)> = Vec::with_capacity(layers + 1);
        let mut foot = f64::INFINITY;
        for layer in 0..=layers {
            let s = width * (layer as f64 / layers as f64 - 0.5);
            // Depth of a circle of the worm under its axis in this plane.
            let under = |r: f64| (r * r - s * s).max(0.0).sqrt();
            let root = distance - under(r1 + 1.25 * m);
            // The space's two edges at a radius: as far as the tool reaches
            // on either side while wheel and worm turn together. Every
            // place on that circle meets the tool at some depth.
            let space = |rho: f64| {
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                let far = (rho * rho - root * root).max(0.0).sqrt();
                for i in -24..=24 {
                    let y = far * f64::from(i) / 24.0;
                    let d = (rho * rho - y * y).sqrt();
                    let r = (distance - d).hypot(s);
                    let h = r - r1;
                    if h < -1.3 * m {
                        continue;
                    }
                    let slip = lead / TAU * (s / r).asin();
                    let w = (half - h * t).max(0.02 * m);
                    let a = y.atan2(d);
                    lo = lo.min(a - (y - slip + w) / pitch);
                    hi = hi.max(a - (y - slip - w) / pitch);
                }
                (lo, hi)
            };
            let mut tip = (distance - under(r1 - m)).min(pitch + 1.5 * m);
            // End the tooth before its two sides cross.
            while tip > root + 0.3 * m && {
                let (lo, hi) = space(tip);
                step - (hi - lo) < 0.15 * m / tip
            } {
                tip -= 0.02 * m;
            }
            foot = foot.min(root);
            let flank: Vec<(f64, f64, f64)> = (0..points)
                .map(|i| {
                    let rho = root + (tip - root) * i as f64 / (points - 1) as f64;
                    let (lo, hi) = space(rho.max(root + 1e-6));
                    // From the space before the tooth to the space after it.
                    (rho, hi - step / 2.0, lo + step / 2.0)
                })
                .collect();
            rings.push((s + width / 2.0, toothed(self.teeth, |_| flank.clone())));
        }
        let body = loft(&rings)?;
        if self.is_dressed() || self.bore <= 0.0 {
            return self.dressed(body, width, foot, false);
        }
        Shaft::default().cut(&Solid::checked(body)?, self.bore.min(foot * 1.6), &glam::DMat4::from_translation(glam::DVec3::new(0.0, 0.0, -1.0)), width + 2.0)
    }

    /// The cones of a bevel gear.
    pub(crate) fn bevel(&self) -> Result<Bevel> {
        let GearKind::Bevel { mate_teeth } = self.kind else { return bad("this is not a bevel gear") };
        let (z, mate) = (self.teeth as f64, f64::from(mate_teeth.max(4)));
        let m = self.module;
        if !(2.0..=170.0).contains(&self.axes_deg) {
            return bad("the shafts of two bevel gears must stand at 2 to 170 degrees to each other");
        }
        let (sin, cos) = self.axes_deg.to_radians().sin_cos();
        let delta = sin.atan2(mate / z + cos);
        let cone = m * z / (2.0 * delta.sin());
        let mut b = Bevel {
            delta,
            cone,
            face: self.thickness.min(cone / 3.0),
            height: cone * delta.cos(),
            root: delta - (1.25 * m / cone).atan(),
            tip: delta + (m / cone).atan(),
        };
        if b.tip > 80f64.to_radians() {
            return bad(if self.axes_deg > 90.0 {
                "this bevel gear would be nearly flat: use a smaller angle between the shafts or more equal tooth counts"
            } else {
                "one of the two bevel gears is far larger than the other: keep the ratio under about 4"
            });
        }
        while PI / z - b.space(self, b.tip) < 0.05 * m / cone && b.tip > delta {
            b.tip -= 0.02 * m / cone;
        }
        Ok(b)
    }

    /// Height of the cone tip of a bevel gear over its large end.
    pub fn cone_tip(&self) -> f64 {
        self.bevel().map_or(0.0, |b| b.height)
    }
}

/// The cones of a bevel gear, angles from its axis.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bevel {
    pub delta: f64,
    /// From the cone tip to the large end, along the pitch cone.
    pub cone: f64,
    /// Length of the teeth along the pitch cone.
    pub face: f64,
    /// The cone tip over the large end.
    pub height: f64,
    pub root: f64,
    pub tip: f64,
}

impl Bevel {
    /// Size of the small end against the large one.
    pub fn shrink(&self) -> f64 {
        1.0 - self.face / self.cone
    }

    /// Half the angle of the space between two teeth at a cone angle. Both
    /// gears are cut by one flat crown gear with straight flanks, the way
    /// bevel gears are planed, and so fit each other exactly.
    fn space(&self, gear: &GearSpec, kappa: f64) -> f64 {
        let (m, alpha) = (gear.module, gear.alpha());
        let (sd, cd) = self.delta.sin_cos();
        let half = (PI * m / 4.0 + gear.backlash / 4.0) / self.cone;
        let deep = (1.25 * m / self.cone).atan();
        // How far the crown gear turns while the tip of its tooth is inside
        // this cone.
        let far = ((kappa.cos() - sd * deep.sin()) / (cd * deep.cos())).clamp(-1.0, 1.0).acos();
        let mut widest = f64::NEG_INFINITY;
        for i in -32..=32 {
            let turn = far * f64::from(i) / 32.0;
            // The depth at which the crown gear meets the cone there.
            let (x, y) = (cd * turn.cos(), sd);
            let sink = (kappa.cos() / x.hypot(y)).clamp(-1.0, 1.0).acos() - y.atan2(x);
            if sink > 1.1 * deep {
                continue;
            }
            // Its flank is flat and leans by the pressure angle.
            let eta = (-sink.sin() / alpha.cos()).asin();
            let round = half - (eta.sin() * alpha.sin()).atan2(eta.cos());
            let at = (sink.cos() * turn.sin()).atan2(sink.cos() * turn.cos() * sd + sink.sin() * cd);
            widest = widest.max(at - (turn - round) / sd);
        }
        widest
    }

    /// (cone angle, half angle of the tooth there) from root to tip.
    fn flank(&self, gear: &GearSpec) -> Vec<(f64, f64)> {
        let n = gear.flank_points.clamp(8, 24) as usize;
        let step = PI / gear.teeth as f64;
        (0..n)
            .map(|i| self.root + (self.tip - self.root) * i as f64 / (n - 1) as f64)
            .map(|k| (k, (step - self.space(gear, k)).max(0.02 * step)))
            .collect()
    }

    /// Outline of the large end, in the plane across the axis.
    fn outline(&self, gear: &GearSpec) -> Vec<Vec2> {
        let flank: Vec<(f64, f64, f64)> = self.flank(gear).into_iter().map(|(k, h)| (self.height * k.tan(), -h, h)).collect();
        toothed(gear.teeth, |_| flank.clone())
    }

    /// Outlines from the large end up to `top` of a gear whose teeth bend
    /// round the cone. On every ball about the cone tip the teeth are those
    /// of a straight bevel gear, turned on by an angle that depends on the
    /// size of the ball alone. The other gear is turned back by as much on
    /// the same ball, so the two still fit exactly.
    fn spiral(&self, gear: &GearSpec, top: f64) -> Vec<(f64, Vec<Vec2>)> {
        let flank = self.flank(gear);
        let lean = gear.spiral_deg.to_radians().tan() / self.delta.sin();
        let whole = (lean * self.shrink().ln()).abs().to_degrees();
        let layers = ((whole / 2.0).ceil() as usize).clamp(6, 40);
        (0..=layers)
            .map(|i| {
                let z = top * i as f64 / layers as f64;
                let rows: Vec<(f64, f64, f64)> = flank
                    .iter()
                    .map(|&(k, h)| {
                        let turn = lean * ((self.height - z) / k.cos() / self.cone).ln();
                        ((self.height - z) * k.tan(), turn - h, turn + h)
                    })
                    .collect();
                (z, toothed(gear.teeth, |_| rows.clone()))
            })
            .collect()
    }
}

/// A closed outline made of `n` equal teeth. Each is given as rows of
/// (radius, angle of its first side, angle of its second side) from the
/// root outwards, about a middle at angle 0.
fn toothed(n: u32, tooth: impl Fn(u32) -> Vec<(f64, f64, f64)>) -> Vec<Vec2> {
    let mut pts = Vec::new();
    for k in 0..n {
        let c = TAU * k as f64 / n as f64;
        let rows = tooth(k);
        for &(rho, a, _) in &rows {
            pts.push(Vec2::new(rho * (c + a).cos(), rho * (c + a).sin()));
        }
        for &(rho, _, b) in rows.iter().rev() {
            pts.push(Vec2::new(rho * (c + b).cos(), rho * (c + b).sin()));
        }
    }
    pts
}

/// A body through outlines at rising heights, all with the same number of
/// points.
fn loft(rings: &[(f64, Vec<Vec2>)]) -> Result<Manifold> {
    let n = rings.first().map_or(0, |r| r.1.len()) as u32;
    let mut mesh = TriMesh::default();
    for (z, ring) in rings {
        mesh.positions.extend(ring.iter().map(|p| [p.x, p.y, *z]));
    }
    for layer in 0..rings.len() as u32 - 1 {
        for i in 0..n {
            let (a, b) = (layer * n + i, layer * n + (i + 1) % n);
            mesh.tris.push([a, b, b + n]);
            mesh.tris.push([a, b + n, a + n]);
        }
    }
    let last = (rings.len() as u32 - 1) * n;
    for (at, up) in [(0, false), (last, true)] {
        let ring = rings[if up { rings.len() - 1 } else { 0 }].1.clone();
        for t in manifold_rust::polygon::triangulate(&vec![ring], -1.0, false) {
            let t = [t[0] as u32 + at, t[1] as u32 + at, t[2] as u32 + at];
            mesh.tris.push(if up { t } else { [t[0], t[2], t[1]] });
        }
    }
    Ok(Solid::from_mesh(&mesh)?.0)
}

/// Distance between the axes of a ring and the gear inside it. `dz` and `dx`
/// are the ring's teeth and shift less those of the gear.
fn internal_distance(alpha: f64, m: f64, dz: f64, dx: f64) -> Option<f64> {
    let v = inv(alpha) + 2.0 * alpha.tan() * dx / dz;
    (dz > 0.0 && v > 0.0).then(|| m * dz / 2.0 * alpha.cos() / inverse_inv(v).cos())
}

/// Whether a gear turns in a ring at this distance of axes without its teeth
/// touching those of the ring anywhere they should not: neither may a head
/// dig into a foot, nor may the heads cross where the teeth part.
fn turns_inside(space: &Tooth, pinion: &Tooth, distance: f64) -> bool {
    let edge = space.half_at(space.tip);
    let ratio = pinion.teeth / space.teeth;
    for i in -120..=120 {
        let turn = PI * 0.6 * f64::from(i) / 120.0;
        for side in [1.0, -1.0] {
            // The pinion's flank against the space it turns in.
            for k in 0..5 {
                let rho = pinion.base + (pinion.tip - pinion.base) * f64::from(k) / 4.0;
                let a = turn + side * pinion.half_at(rho);
                let (x, y) = (distance + rho * a.cos(), rho * a.sin());
                let at = x.hypot(y);
                if at > space.tip && (at > space.root || (y.atan2(x) - turn * ratio).abs() > space.half_at(at)) {
                    return false;
                }
            }
            // The corners of the ring's teeth against the pinion.
            let a = turn * ratio + side * edge;
            let (x, y) = (space.tip * a.cos() - distance, space.tip * a.sin());
            let at = x.hypot(y);
            if at < pinion.tip {
                let off = (y.atan2(x) - turn + PI).rem_euclid(TAU) - PI;
                if at < pinion.root || off.abs() < pinion.half_at(at) {
                    return false;
                }
            }
        }
    }
    true
}

/// How one gear must sit and turn to mesh with another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Meshing {
    /// Distance between the two parallel axes.
    pub center_distance: f64,
    /// Turns of the driven gear per turn of the driver (negative: reversed).
    pub ratio: f64,
    /// Driven gear's rotation (radians) when the driver is at 0 and the
    /// driven gear lies along +X from the driver.
    pub phase: f64,
}

/// Why two gears on parallel shafts cannot have teeth that fit each other.
fn same_teeth(a: &GearSpec, b: &GearSpec) -> Result<()> {
    if (a.module - b.module).abs() > 1e-9 {
        return bad("both gears need the same module");
    }
    if (a.pressure_angle_deg - b.pressure_angle_deg).abs() > 1e-9 {
        return bad("both gears need the same pressure angle");
    }
    Ok(())
}

/// Meshing of two external parallel-axis gears, or `Err` saying why not.
pub fn mesh_pair(driver: &GearSpec, driven: &GearSpec) -> Result<Meshing> {
    if !driver.is_cylindrical() || !driven.is_cylindrical() {
        return bad("automatic meshing needs two spur, helical or herringbone gears");
    }
    same_teeth(driver, driven)?;
    if (driver.helix() + driven.helix()).abs() > 1e-9 {
        return bad("helical gears on parallel shafts need equal and opposite helix angles");
    }
    let (z1, z2) = (driver.teeth as f64, driven.teeth as f64);
    let alpha = driver.alpha();
    let mt = driver.transverse_module();
    let (x1, x2) = (driver.profile_shift(), driven.profile_shift());
    // Profile-shifted gears sit slightly further apart.
    let center_distance = if (x1 + x2).abs() > 1e-9 {
        let target = inv(alpha) + 2.0 * alpha.tan() * (x1 + x2) / (z1 + z2);
        mt * (z1 + z2) / 2.0 * alpha.cos() / inverse_inv(target).cos()
    } else {
        mt * (z1 + z2) / 2.0
    };
    Ok(Meshing {
        center_distance,
        ratio: -z1 / z2,
        // Driver has a tooth on the line of centres; the driven gear needs a gap.
        phase: PI - PI / z2,
    })
}

impl GearSpec {
    /// The gear with `teeth` teeth that runs with this one on a shaft beside
    /// or across it. A crown gear takes a spur gear, and one that is not cut
    /// for this count is cut for it first: ask the first gear with
    /// [`GearSpec::for_mate`].
    pub fn mate(&self, teeth: u32) -> GearSpec {
        let (kind, spiral_deg) = match self.kind {
            // Leaning teeth on parallel shafts lean opposite ways.
            GearKind::Helical { helix_deg } => (GearKind::Helical { helix_deg: -helix_deg }, 0.0),
            GearKind::Herringbone { helix_deg } => (GearKind::Herringbone { helix_deg: -helix_deg }, 0.0),
            GearKind::Bevel { .. } => (GearKind::Bevel { mate_teeth: self.teeth }, -self.spiral_deg),
            GearKind::Crown { .. } => (GearKind::Spur, 0.0),
            k => (k, 0.0),
        };
        GearSpec { teeth, kind, spiral_deg, ..self.clone() }
    }

    /// The same gear, cut for another one with this many teeth. Only bevel
    /// and crown gears care.
    pub fn for_mate(&self, teeth: u32) -> GearSpec {
        let mut to = self.clone();
        if let GearKind::Bevel { mate_teeth } | GearKind::Crown { mate_teeth } = &mut to.kind {
            *mate_teeth = teeth;
        }
        to
    }

    /// Whether a second gear can be put beside this one at once.
    pub fn takes_mate(&self) -> bool {
        self.is_cylindrical() || matches!(self.kind, GearKind::Bevel { .. } | GearKind::Crown { .. })
    }
}

/// Rotation of the driven gear for a driver rotation `theta`, when the driven
/// gear sits at angle `direction` (radians, in the gear plane) from the driver.
pub fn driven_angle(m: &Meshing, z_driver: u32, z_driven: u32, theta: f64, direction: f64) -> f64 {
    let (z1, z2) = (z_driver as f64, z_driven as f64);
    direction + PI - PI / z2 - (theta - direction) * z1 / z2 + (m.phase - (PI - PI / z2))
}

/// Meshing of a ring with a gear inside it. `phase` is the turn of the ring
/// when the gear inside lies along +X from the middle and is at 0.
pub fn mesh_inside(pinion: &GearSpec, ring: &GearSpec) -> Result<Meshing> {
    let (true, GearKind::Ring { .. }, Some(teeth), Some(space)) = (matches!(pinion.kind, GearKind::Spur), ring.kind, pinion.tooth(), ring.tooth()) else {
        return bad("a ring gear works with a spur gear inside it");
    };
    same_teeth(pinion, ring)?;
    let (z1, z2) = (teeth.teeth, space.teeth);
    match internal_distance(ring.alpha(), ring.module, z2 - z1, ring.profile_shift() - pinion.profile_shift()) {
        Some(center_distance) if turns_inside(&space, &teeth, center_distance) => Ok(Meshing { center_distance, ratio: z1 / z2, phase: PI / z2 }),
        _ => {
            let GearKind::Ring { smallest_mate, .. } = ring.kind else { unreachable!() };
            bad(format!("a gear with {z1} teeth would jam in this ring of {z2}: it takes gears of {smallest_mate} to {} teeth", ring.largest_mate()))
        }
    }
}

/// The shift that lets a ring run with a gear at a given distance of axes.
pub fn ring_shift_for(pinion: &GearSpec, ring_teeth: u32, distance: f64) -> Option<f64> {
    let (m, alpha) = (pinion.module, pinion.alpha());
    let dz = f64::from(ring_teeth) - f64::from(pinion.teeth);
    let c = m * dz / 2.0 * alpha.cos() / distance;
    (dz > 0.0 && c < 1.0).then(|| pinion.profile_shift() + (inv(c.acos()) - inv(alpha)) * dz / (2.0 * alpha.tan()))
}
