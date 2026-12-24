//! Parametric gears and the relations that make two of them mesh.
//!
//! Conventions: the gear axis is Z, the gear sits on Z = 0, and at rotation 0
//! a tooth points along +X. `module` is the normal module in millimetres.

use std::f64::consts::{PI, TAU};

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use serde::{Deserialize, Serialize};

use crate::mesh::Solid;
use crate::profile::ccw;
use crate::{KernelError, Result, positive};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum GearKind {
    Spur,
    /// Teeth at `helix_deg` to the axis. Positive is right-handed.
    Helical { helix_deg: f64 },
    /// Two mirrored helical halves; no axial thrust and prints well.
    Herringbone { helix_deg: f64 },
    /// Straight rack; `teeth` teeth along X, pitch line through Y = 0.
    Rack,
    /// Screw-like driver; `teeth` is the number of starts, `length` along Z.
    Worm { diameter_factor: f64, length: f64 },
    /// Straight bevel for 90° shafts, meshing with a gear of `mate_teeth`.
    Bevel { mate_teeth: u32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GearSpec {
    pub kind: GearKind,
    pub module: f64,
    pub teeth: u32,
    pub pressure_angle_deg: f64,
    /// Face width (thickness along the axis).
    pub thickness: f64,
    /// Shaft hole diameter; 0 for none.
    pub bore: f64,
    /// Total play between meshing flanks, split between the two gears.
    pub backlash: f64,
    /// Points per tooth flank. 3–5 keeps prints light; more is smoother.
    pub flank_points: u32,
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
        }
    }
}

fn inv(a: f64) -> f64 {
    a.tan() - a
}

impl GearSpec {
    fn alpha(&self) -> f64 {
        self.pressure_angle_deg.to_radians()
    }

    fn helix(&self) -> f64 {
        match self.kind {
            GearKind::Helical { helix_deg } | GearKind::Herringbone { helix_deg } => {
                helix_deg.clamp(-60.0, 60.0).to_radians()
            }
            _ => 0.0,
        }
    }

    /// Module in the plane of rotation (larger than normal for helical gears).
    pub fn transverse_module(&self) -> f64 {
        self.module / self.helix().cos()
    }

    /// Radius of the pitch circle: where two meshing gears roll on each other.
    pub fn pitch_radius(&self) -> f64 {
        match self.kind {
            GearKind::Worm { diameter_factor, .. } => diameter_factor * self.module / 2.0,
            GearKind::Rack => 0.0,
            _ => self.transverse_module() * self.teeth as f64 / 2.0,
        }
    }

    pub fn outer_radius(&self) -> f64 {
        self.pitch_radius() + self.module * (1.0 + self.profile_shift())
    }

    /// Smallest tooth count that cuts cleanly at this pressure angle.
    pub fn min_teeth_without_undercut(&self) -> u32 {
        (2.0 / self.alpha().sin().powi(2)).ceil() as u32
    }

    /// Shift applied automatically so small gears are not undercut.
    pub fn profile_shift(&self) -> f64 {
        match self.kind {
            GearKind::Spur | GearKind::Helical { .. } | GearKind::Herringbone { .. } => {
                (1.0 - self.teeth as f64 * self.alpha().sin().powi(2) / 2.0).clamp(0.0, 0.6)
            }
            _ => 0.0,
        }
    }

    /// Axial advance of a worm per turn.
    pub fn worm_lead(&self) -> f64 {
        PI * self.module * self.teeth as f64
    }

    fn validate(&self) -> Result<()> {
        positive("module", self.module)?;
        positive("thickness", self.thickness)?;
        if !(10.0..=35.0).contains(&self.pressure_angle_deg) {
            return Err(KernelError::InvalidDimension(
                "pressure angle must be between 10° and 35°".into(),
            ));
        }
        let min = if matches!(self.kind, GearKind::Worm { .. }) { 1 } else { 4 };
        if self.teeth < min {
            return Err(KernelError::InvalidDimension(format!("needs at least {min} teeth")));
        }
        if self.bore < 0.0 || self.backlash < 0.0 {
            return Err(KernelError::InvalidDimension("bore and backlash cannot be negative".into()));
        }
        Ok(())
    }

    /// Transverse outline of an involute gear with `z` teeth and module `m`.
    fn involute_outline(&self, m: f64, z: u32, x: f64) -> Vec<Vec2> {
        let alpha = self.alpha();
        let zf = z as f64;
        let r = m * zf / 2.0;
        let rb = r * alpha.cos();
        let rf = (r - m * (1.25 - x)).max(m * 0.5);
        // Half the tooth's angle at the base circle, thinned for backlash.
        let psi = PI / (2.0 * zf) + 2.0 * x * alpha.tan() / zf + inv(alpha) - self.backlash / (4.0 * r);
        let half_at = |rho: f64| psi - inv((rb / rho).clamp(-1.0, 1.0).acos());
        // Stop the tip before the two flanks cross (a pointed tooth).
        let mut ra = r + m * (1.0 + x);
        let min_tip = 0.1 * m / ra;
        if half_at(ra) < min_tip {
            let (mut lo, mut hi) = (rb.max(rf), ra);
            for _ in 0..40 {
                let mid = (lo + hi) / 2.0;
                if half_at(mid) > min_tip { lo = mid } else { hi = mid }
            }
            ra = lo;
        }
        let start = rb.max(rf);
        let n = self.flank_points.clamp(2, 24) as usize;
        // (radius, half angle) from root to tip along one flank.
        let mut flank: Vec<(f64, f64)> = Vec::with_capacity(n + 1);
        if rf < rb - 1e-9 {
            // Below the base circle there is no involute: go straight in.
            flank.push((rf, psi.min(PI / zf * 0.98)));
        }
        for i in 0..n {
            // Quadratic spacing puts more points where the curve bends most.
            let t = i as f64 / (n - 1) as f64;
            let rho = start + (ra - start) * t * t;
            flank.push((rho, half_at(rho).min(PI / zf * 0.98)));
        }
        let mut pts = Vec::with_capacity(z as usize * flank.len() * 2);
        for k in 0..z {
            let c = TAU * k as f64 / zf;
            for &(rho, h) in &flank {
                pts.push(Vec2::new(rho * (c - h).cos(), rho * (c - h).sin()));
            }
            for &(rho, h) in flank.iter().rev() {
                pts.push(Vec2::new(rho * (c + h).cos(), rho * (c + h).sin()));
            }
        }
        pts
    }

    fn with_bore(&self, cs: CrossSection, max_r: f64) -> CrossSection {
        if self.bore <= 0.0 {
            return cs;
        }
        let r = (self.bore / 2.0).min(max_r * 0.8);
        let segs = ((TAU * r / 0.6).ceil() as i32).clamp(12, 48);
        cs.difference(&CrossSection::circle(r, segs))
    }

    pub fn build(&self) -> Result<Solid> {
        self.validate()?;
        let m = self.module;
        let one = Vec2::new(1.0, 1.0);
        let solid = match self.kind {
            GearKind::Spur | GearKind::Helical { .. } | GearKind::Herringbone { .. } => {
                let mt = self.transverse_module();
                let x = self.profile_shift();
                let outline = self.involute_outline(mt, self.teeth, x);
                let root = mt * self.teeth as f64 / 2.0 - 1.25 * m;
                let cs = self.with_bore(CrossSection::new(vec![ccw(outline)]), root);
                let polys = cs.to_polygons();
                let beta = self.helix();
                if beta.abs() < 1e-9 {
                    Manifold::extrude(&polys, self.thickness, 0, 0.0, one)
                } else {
                    let herring = matches!(self.kind, GearKind::Herringbone { .. });
                    let b = if herring { self.thickness / 2.0 } else { self.thickness };
                    let twist = (b * beta.tan() / self.pitch_radius()).to_degrees();
                    let div = ((twist.abs() / 4.0).ceil() as i32).max(2);
                    // A right-handed helix turns clockwise going up.
                    let lower = Manifold::extrude(&polys, b, div, -twist, one);
                    if herring {
                        let upper = lower.mirror(Vec3::new(0.0, 0.0, 1.0)).translate(Vec3::new(0.0, 0.0, 2.0 * b));
                        lower.union(&upper)
                    } else {
                        lower
                    }
                }
            }
            GearKind::Rack => {
                let p = PI * m;
                let t = self.alpha().tan();
                let half = p / 4.0 - self.backlash / 4.0;
                let (top, bot, base) = (m, -1.25 * m, -1.25 * m - (2.0 * m).max(3.0));
                let n = self.teeth as f64;
                let x0 = -n * p / 2.0;
                let mut pts = vec![Vec2::new(x0, base), Vec2::new(-x0, base), Vec2::new(-x0, bot)];
                for k in (0..self.teeth).rev() {
                    let c = x0 + (k as f64 + 0.5) * p;
                    pts.push(Vec2::new(c + half - bot * t, bot));
                    pts.push(Vec2::new(c + half - top * t, top));
                    pts.push(Vec2::new(c - half + top * t, top));
                    pts.push(Vec2::new(c - half + bot * t, bot));
                }
                pts.push(Vec2::new(x0, bot));
                let cs = CrossSection::new(vec![ccw(pts)]);
                Manifold::extrude(&cs.to_polygons(), self.thickness, 0, 0.0, one)
            }
            GearKind::Worm { diameter_factor, length } => {
                let length = positive("length", length)?;
                let q = diameter_factor.max(4.0);
                let r1 = q * m / 2.0;
                let starts = self.teeth as f64;
                let px = PI * m;
                let t = self.alpha().tan();
                let half = px / 4.0 - self.backlash / 4.0;
                let samples = (24 * self.teeth).clamp(24, 144);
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
                let cs = self.with_bore(CrossSection::new(vec![pts]), r1 - 1.25 * m);
                let twist = 360.0 * length / self.worm_lead();
                let div = ((twist / 15.0).ceil() as i32).max(2);
                Manifold::extrude(&cs.to_polygons(), length, div, twist, one)
            }
            GearKind::Bevel { mate_teeth } => {
                let z = self.teeth as f64;
                let delta = (z / mate_teeth.max(4) as f64).atan();
                let r = m * z / 2.0;
                let cone = r / delta.sin();
                let face = self.thickness.min(cone / 3.0);
                // Tooth form of the equivalent spur gear on the back cone.
                let zv = (z / delta.cos()).round().max(z) as u32;
                let virt = self.involute_outline(m, zv, 0.0);
                // Squeeze the virtual gear's angular pitch back onto z teeth.
                let k = zv as f64 / z;
                let per = virt.len() / zv as usize;
                let outline: Vec<Vec2> = virt[..per * self.teeth as usize]
                    .iter()
                    .map(|p| {
                        let (rho, mut a) = (p.x.hypot(p.y), p.y.atan2(p.x));
                        if a < -PI / zv as f64 {
                            a += TAU;
                        }
                        let rho = r + (rho - m * zv as f64 / 2.0) * delta.cos();
                        Vec2::new(rho * (a * k).cos(), rho * (a * k).sin())
                    })
                    .collect();
                let cs = self.with_bore(CrossSection::new(vec![ccw(outline)]), r * (1.0 - face / cone) - 1.25 * m);
                let s = 1.0 - face / cone;
                Manifold::extrude(&cs.to_polygons(), face * delta.cos(), 0, 0.0, Vec2::new(s, s))
            }
        };
        Solid::checked(solid)
    }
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

/// Meshing of two external parallel-axis gears, or `Err` saying why not.
pub fn mesh_pair(driver: &GearSpec, driven: &GearSpec) -> Result<Meshing> {
    let parallel = |g: &GearSpec| {
        matches!(g.kind, GearKind::Spur | GearKind::Helical { .. } | GearKind::Herringbone { .. })
    };
    if !parallel(driver) || !parallel(driven) {
        return Err(KernelError::InvalidDimension(
            "automatic meshing needs two spur, helical or herringbone gears".into(),
        ));
    }
    if (driver.module - driven.module).abs() > 1e-9 {
        return Err(KernelError::InvalidDimension("both gears need the same module".into()));
    }
    if (driver.pressure_angle_deg - driven.pressure_angle_deg).abs() > 1e-9 {
        return Err(KernelError::InvalidDimension("both gears need the same pressure angle".into()));
    }
    if (driver.helix() + driven.helix()).abs() > 1e-9 {
        return Err(KernelError::InvalidDimension(
            "helical gears on parallel shafts need equal and opposite helix angles".into(),
        ));
    }
    let (z1, z2) = (driver.teeth as f64, driven.teeth as f64);
    let alpha = driver.alpha();
    let mt = driver.transverse_module();
    let (x1, x2) = (driver.profile_shift(), driven.profile_shift());
    // Profile-shifted gears sit slightly further apart.
    let center_distance = if x1 + x2 > 1e-9 {
        let target = inv(alpha) + 2.0 * alpha.tan() * (x1 + x2) / (z1 + z2);
        let (mut lo, mut hi) = (alpha, 1.2);
        for _ in 0..60 {
            let mid = (lo + hi) / 2.0;
            if inv(mid) < target { lo = mid } else { hi = mid }
        }
        mt * (z1 + z2) / 2.0 * alpha.cos() / lo.cos()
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

/// Rotation of the driven gear for a driver rotation `theta`, when the driven
/// gear sits at angle `direction` (radians, in the gear plane) from the driver.
pub fn driven_angle(m: &Meshing, z_driver: u32, z_driven: u32, theta: f64, direction: f64) -> f64 {
    let (z1, z2) = (z_driver as f64, z_driven as f64);
    direction + PI - PI / z2 - (theta - direction) * z1 / z2 + (m.phase - (PI - PI / z2))
}
