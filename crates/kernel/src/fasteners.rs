//! Metric fasteners that screw together when printed: bolts, nuts, washers,
//! standoffs, and the holes that receive them.
//!
//! Conventions: the fastener axis is Z. A bolt has the underside of its head
//! at Z = 0 and its shank running down to Z = -length (a countersunk bolt has
//! the top of its head at Z = 0 instead, so it sits flush). A hole cutter has
//! its opening at Z = 0 and runs down. Threads are right-handed and all use
//! the same phase, so a bolt and a hole cutter placed with the same pose
//! engage without any extra alignment; [`screw_transform`] gives the pose of
//! a part that has been screwed further along.
//!
//! External threads are modelled at nominal size, so a printed bolt also fits
//! a bought nut. Print tolerance belongs to the internal thread: holes and
//! nuts are opened up by `clearance` (on diameter).

use std::f64::consts::{PI, TAU};

use glam::{DMat4, DVec3};
use manifold_rust::linalg::Vec3;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::MeshGL64;
use serde::{Deserialize, Serialize};

use crate::mesh::Solid;
use crate::{KernelError, Result, positive};

/// How far a cutter pokes out of an open end, so that subtracting it never
/// leaves a zero-thickness skin on the part's surface.
const POKE: f64 = 0.02;
/// Radial play left around a bolt head sunk into a part.
const HEAD_PLAY: f64 = 0.2;
/// Longest bolt or deepest hole we will build, to keep meshes bounded.
const MAX_LENGTH: f64 = 400.0;

// ---------------------------------------------------------------------------
// Sizes and the dimension table
// ---------------------------------------------------------------------------

/// ISO metric coarse thread sizes this module knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MetricSize {
    M1_6,
    M2,
    M2_5,
    M3,
    M4,
    M5,
    M6,
    M8,
    M10,
    M12,
}

impl MetricSize {
    pub const ALL: [MetricSize; 10] = [
        Self::M1_6,
        Self::M2,
        Self::M2_5,
        Self::M3,
        Self::M4,
        Self::M5,
        Self::M6,
        Self::M8,
        Self::M10,
        Self::M12,
    ];

    /// Nominal (major) thread diameter in millimetres.
    pub fn diameter(self) -> f64 {
        self.row().d
    }

    /// Coarse pitch in millimetres.
    pub fn pitch(self) -> f64 {
        self.row().pitch
    }

    /// Display name such as "M2.5".
    pub fn name(self) -> &'static str {
        self.row().name
    }

    /// The size with this nominal diameter, or an error naming what exists.
    pub fn from_diameter(d: f64) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|s| (s.diameter() - d).abs() < 1e-6)
            .ok_or_else(|| unsupported(&format!("M{d}")))
    }

    /// Parse "M3", "m2.5" or "M2,5".
    pub fn parse(text: &str) -> Result<Self> {
        let t = text.trim();
        let number = t.strip_prefix(['M', 'm']).unwrap_or(t).replace(',', ".");
        match number.parse::<f64>() {
            Ok(d) => Self::from_diameter(d).map_err(|_| unsupported(t)),
            Err(_) => Err(unsupported(t)),
        }
    }

    fn row(self) -> &'static Row {
        &TABLE[self as usize]
    }
}

impl std::fmt::Display for MetricSize {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

fn unsupported(what: &str) -> KernelError {
    KernelError::InvalidDimension(format!(
        "{what} is not a supported thread size; choose one of M1.6, M2, M2.5, M3, M4, M5, M6, M8, M10 or M12"
    ))
}

fn invalid(msg: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(msg.into())
}

struct Row {
    name: &'static str,
    d: f64,
    pitch: f64,
    /// ISO 4762 socket head cap screw: head diameter, head height, key, socket depth.
    cap: [f64; 4],
    /// ISO 4017 hex head: across flats, head height.
    hex: [f64; 2],
    /// ISO 10642 countersunk: head diameter and hex key. The standard starts at M3.
    csk: Option<[f64; 2]>,
    /// ISO 7045 pan head: diameter, height. The standard stops at M10.
    pan: Option<[f64; 2]>,
    /// ISO 4032 hex nut: across flats, thickness.
    nut: [f64; 2],
    /// ISO 7089 plain washer: inner, outer, thickness.
    washer: [f64; 3],
    tap_drill: f64,
    /// ISO 273 clearance holes: close, normal, loose.
    clearance: [f64; 3],
    /// Typical brass heat-set insert: hole diameter, hole depth. Vendor-dependent.
    heat_set: Option<[f64; 2]>,
}

#[rustfmt::skip]
const TABLE: [Row; 10] = [
    Row { name: "M1.6", d: 1.6, pitch: 0.35, cap: [3.0, 1.6, 1.5, 0.7], hex: [3.2, 1.1], csk: None, pan: Some([3.2, 1.3]),
          nut: [3.2, 1.3], washer: [1.7, 4.0, 0.3], tap_drill: 1.25, clearance: [1.7, 1.8, 2.0], heat_set: None },
    Row { name: "M2", d: 2.0, pitch: 0.4, cap: [3.8, 2.0, 1.5, 1.0], hex: [4.0, 1.4], csk: None, pan: Some([4.0, 1.6]),
          nut: [4.0, 1.6], washer: [2.2, 5.0, 0.3], tap_drill: 1.6, clearance: [2.2, 2.4, 2.6], heat_set: Some([3.2, 4.0]) },
    Row { name: "M2.5", d: 2.5, pitch: 0.45, cap: [4.5, 2.5, 2.0, 1.1], hex: [5.0, 1.7], csk: None, pan: Some([5.0, 2.1]),
          nut: [5.0, 2.0], washer: [2.7, 6.0, 0.5], tap_drill: 2.05, clearance: [2.7, 2.9, 3.1], heat_set: Some([4.0, 5.0]) },
    Row { name: "M3", d: 3.0, pitch: 0.5, cap: [5.5, 3.0, 2.5, 1.3], hex: [5.5, 2.0], csk: Some([6.0, 2.0]), pan: Some([5.6, 2.4]),
          nut: [5.5, 2.4], washer: [3.2, 7.0, 0.5], tap_drill: 2.5, clearance: [3.2, 3.4, 3.6], heat_set: Some([4.0, 6.7]) },
    Row { name: "M4", d: 4.0, pitch: 0.7, cap: [7.0, 4.0, 3.0, 2.0], hex: [7.0, 2.8], csk: Some([8.0, 2.5]), pan: Some([8.0, 3.1]),
          nut: [7.0, 3.2], washer: [4.3, 9.0, 0.8], tap_drill: 3.3, clearance: [4.3, 4.5, 4.8], heat_set: Some([5.6, 9.1]) },
    Row { name: "M5", d: 5.0, pitch: 0.8, cap: [8.5, 5.0, 4.0, 2.5], hex: [8.0, 3.5], csk: Some([10.0, 3.0]), pan: Some([9.5, 3.7]),
          nut: [8.0, 4.7], washer: [5.3, 10.0, 1.0], tap_drill: 4.2, clearance: [5.3, 5.5, 5.8], heat_set: Some([6.4, 10.5]) },
    Row { name: "M6", d: 6.0, pitch: 1.0, cap: [10.0, 6.0, 5.0, 3.0], hex: [10.0, 4.0], csk: Some([12.0, 4.0]), pan: Some([12.0, 4.6]),
          nut: [10.0, 5.2], washer: [6.4, 12.0, 1.6], tap_drill: 5.0, clearance: [6.4, 6.6, 7.0], heat_set: Some([8.0, 13.7]) },
    Row { name: "M8", d: 8.0, pitch: 1.25, cap: [13.0, 8.0, 6.0, 4.0], hex: [13.0, 5.3], csk: Some([16.0, 5.0]), pan: Some([16.0, 6.0]),
          nut: [13.0, 6.8], washer: [8.4, 16.0, 1.6], tap_drill: 6.8, clearance: [8.4, 9.0, 10.0], heat_set: None },
    Row { name: "M10", d: 10.0, pitch: 1.5, cap: [16.0, 10.0, 8.0, 5.0], hex: [16.0, 6.4], csk: Some([20.0, 6.0]), pan: Some([20.0, 7.5]),
          nut: [16.0, 8.4], washer: [10.5, 20.0, 2.0], tap_drill: 8.5, clearance: [10.5, 11.0, 12.0], heat_set: None },
    Row { name: "M12", d: 12.0, pitch: 1.75, cap: [18.0, 12.0, 10.0, 6.0], hex: [18.0, 7.5], csk: Some([24.0, 8.0]), pan: None,
          nut: [18.0, 10.8], washer: [13.0, 24.0, 2.5], tap_drill: 10.2, clearance: [13.0, 13.5, 14.5], heat_set: None },
];

/// One row of the fastener table, for showing in the interface.
/// All lengths are millimetres. `None` means the standard does not define
/// that part in this size.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FastenerInfo {
    pub size: MetricSize,
    pub name: &'static str,
    pub diameter: f64,
    pub pitch: f64,
    /// Minor diameter of the basic thread profile (d - 1.0825 P).
    pub minor_diameter: f64,
    /// ISO 4762 socket head cap screw.
    pub socket_head_diameter: f64,
    pub socket_head_height: f64,
    pub socket_key: f64,
    pub socket_depth: f64,
    /// ISO 4017 hex head.
    pub hex_across_flats: f64,
    pub hex_head_height: f64,
    /// ISO 10642 countersunk head (90 degree cone), M3 and up.
    pub countersunk_diameter: Option<f64>,
    pub countersunk_key: Option<f64>,
    /// ISO 7045 pan head, up to M10.
    pub pan_diameter: Option<f64>,
    pub pan_height: Option<f64>,
    /// ISO 4032 hex nut.
    pub nut_across_flats: f64,
    pub nut_thickness: f64,
    /// ISO 7089 plain washer.
    pub washer_inner: f64,
    pub washer_outer: f64,
    pub washer_thickness: f64,
    pub tap_drill: f64,
    /// ISO 273 clearance holes.
    pub clearance_close: f64,
    pub clearance_normal: f64,
    pub clearance_loose: f64,
    /// Typical hole for a brass heat-set insert. Check the vendor's sheet.
    pub heat_set_hole: Option<f64>,
    pub heat_set_depth: Option<f64>,
}

/// The table row for `size`.
pub fn info(size: MetricSize) -> FastenerInfo {
    let r = size.row();
    FastenerInfo {
        size,
        name: r.name,
        diameter: r.d,
        pitch: r.pitch,
        minor_diameter: r.d - 2.0 * thread_depth(r.pitch),
        socket_head_diameter: r.cap[0],
        socket_head_height: r.cap[1],
        socket_key: r.cap[2],
        socket_depth: r.cap[3],
        hex_across_flats: r.hex[0],
        hex_head_height: r.hex[1],
        countersunk_diameter: r.csk.map(|c| c[0]),
        countersunk_key: r.csk.map(|c| c[1]),
        pan_diameter: r.pan.map(|p| p[0]),
        pan_height: r.pan.map(|p| p[1]),
        nut_across_flats: r.nut[0],
        nut_thickness: r.nut[1],
        washer_inner: r.washer[0],
        washer_outer: r.washer[1],
        washer_thickness: r.washer[2],
        tap_drill: r.tap_drill,
        clearance_close: r.clearance[0],
        clearance_normal: r.clearance[1],
        clearance_loose: r.clearance[2],
        heat_set_hole: r.heat_set.map(|h| h[0]),
        heat_set_depth: r.heat_set.map(|h| h[1]),
    }
}

/// Pose of a threaded part after it has been screwed `advance` millimetres
/// along +Z (negative: further down a bolt). Apply it on top of the pose in
/// which the two threads share an origin.
pub fn screw_transform(size: MetricSize, advance: f64) -> DMat4 {
    DMat4::from_translation(DVec3::new(0.0, 0.0, advance)) * DMat4::from_rotation_z(TAU * advance / size.pitch())
}

// ---------------------------------------------------------------------------
// Thread geometry
// ---------------------------------------------------------------------------

/// Radial depth of the ISO basic profile: 5/8 of the sharp triangle height.
fn thread_depth(pitch: f64) -> f64 {
    0.625 * 0.75_f64.sqrt() * pitch
}

/// Where the profile changes direction within one pitch, as a fraction of
/// the pitch: root flat (P/4, centred on 0), flank, crest flat (P/8), flank.
const BREAKS: [f64; 4] = [0.125, 0.4375, 0.5625, 0.875];

struct Helix<'a> {
    pitch: f64,
    r_minor: f64,
    r_major: f64,
    z0: f64,
    z1: f64,
    segments: u32,
    /// The solid is a cutter for an internal thread: `limit` widens instead
    /// of narrowing, and facets are laid outside the true circle so the hole
    /// is never tighter than asked.
    internal: bool,
    /// Radius of the lead-in chamfer or run-out at height z.
    limit: &'a dyn Fn(f64) -> f64,
}

impl Helix<'_> {
    /// Radius of the basic profile at `u` pitches past the centre of a root.
    fn profile(&self, u: f64) -> f64 {
        let u = u.rem_euclid(1.0);
        let (lo, hi) = (self.r_minor, self.r_major);
        let flank = BREAKS[1] - BREAKS[0];
        if u <= BREAKS[0] || u >= BREAKS[3] {
            lo
        } else if u < BREAKS[1] {
            lo + (hi - lo) * (u - BREAKS[0]) / flank
        } else if u <= BREAKS[2] {
            hi
        } else {
            hi - (hi - lo) * (u - BREAKS[2]) / flank
        }
    }

    /// The thread as one closed mesh.
    ///
    /// Vertices sit on a grid of `segments` columns around the axis. Within a
    /// column there is one vertex per corner of the profile, and each column
    /// is raised by pitch/segments over the previous one, so grid rows follow
    /// the helix exactly and four rows per turn describe the whole form.
    /// Rows that fall outside [z0, z1] are pulled onto the end planes and
    /// merged, which closes the ends without any boolean operation.
    fn build(&self) -> Result<Solid> {
        let n = self.segments as i64;
        let p = self.pitch;
        let (z0, z1) = (self.z0, self.z1);
        let snap = p * 1e-4;
        let grow = if self.internal { 1.0 / (PI / n as f64).cos() } else { 1.0 };
        let i0 = 4 * (z0 / p).floor() as i64 - 8;
        let i1 = 4 * (z1 / p).ceil() as i64 + 8;
        let rows = (i1 - i0 + 1) as usize;
        let corner = [self.r_minor, self.r_major, self.r_major, self.r_minor];

        let mut pos: Vec<f64> = Vec::new();
        let mut ids: Vec<Vec<u64>> = Vec::with_capacity(n as usize);
        for j in 0..n {
            let turn = j as f64 / n as f64;
            let (sin, cos) = (TAU * turn).sin_cos();
            let mut col = Vec::with_capacity(rows);
            let mut last_z = f64::NEG_INFINITY;
            for i in i0..=i1 {
                let k = i.rem_euclid(4) as usize;
                let free = p * (i.div_euclid(4) as f64 + BREAKS[k] + turn);
                let (z, r) = if free <= z0 + snap {
                    (z0, self.profile(z0 / p - turn))
                } else if free >= z1 - snap {
                    (z1, self.profile(z1 / p - turn))
                } else {
                    (free, corner[k])
                };
                if z > last_z {
                    let lim = (self.limit)(z);
                    let r = if self.internal { r.max(lim) } else { r.min(lim) } * grow;
                    pos.extend_from_slice(&[r * cos, r * sin, z]);
                    last_z = z;
                }
                col.push((pos.len() / 3 - 1) as u64);
            }
            ids.push(col);
        }

        let mut tris: Vec<u64> = Vec::new();
        let mut tri = |a: u64, b: u64, c: u64| {
            if a != b && b != c && a != c {
                tris.extend_from_slice(&[a, b, c]);
            }
        };
        for j in 0..n as usize {
            // The last column joins the first one a full pitch (4 rows) up.
            let (right, shift) = if j + 1 < n as usize { (j + 1, 0) } else { (0, 4) };
            for i in 0..rows - 1 {
                if i + shift + 1 >= rows {
                    break;
                }
                let (a, d) = (ids[j][i], ids[j][i + 1]);
                let (b, c) = (ids[right][i + shift], ids[right][i + shift + 1]);
                tri(a, b, c);
                tri(a, c, d);
            }
        }
        // End caps: a fan from a point on the axis.
        let centre = |pos: &mut Vec<f64>, z: f64| {
            pos.extend_from_slice(&[0.0, 0.0, z]);
            (pos.len() / 3 - 1) as u64
        };
        let (bottom, top) = (centre(&mut pos, z0), centre(&mut pos, z1));
        for j in 0..n as usize {
            let next = (j + 1) % n as usize;
            tri(bottom, ids[next][0], ids[j][0]);
            tri(top, ids[j][rows - 1], ids[next][rows - 1]);
        }

        let mesh = MeshGL64 { num_prop: 3, vert_properties: pos, tri_verts: tris, ..Default::default() };
        Solid::checked(Manifold::from_mesh_gl64(&mesh))
    }
}

fn segment_count(segments: u32) -> u32 {
    segments.clamp(8, 96)
}

/// External thread from z0 up to z1, with a 45 degree lead-in at the ends asked for.
fn external_thread(size: MetricSize, z0: f64, z1: f64, segments: u32, chamfer: [bool; 2]) -> Result<Solid> {
    let p = size.pitch();
    let r_major = size.diameter() / 2.0;
    let r_minor = r_major - thread_depth(p);
    let tip = r_minor - 0.1 * p;
    let limit = |z: f64| {
        let lo = if chamfer[0] { tip + (z - z0) } else { f64::INFINITY };
        let hi = if chamfer[1] { tip + (z1 - z) } else { f64::INFINITY };
        lo.min(hi)
    };
    Helix { pitch: p, r_minor, r_major, z0, z1, segments, internal: false, limit: &limit }.build()
}

/// Cutter for an internal thread between z0 and z1. `flare` holds the
/// heights of openings that get a 45 degree lead-in.
fn internal_thread(
    size: MetricSize,
    z0: f64,
    z1: f64,
    segments: u32,
    clearance: f64,
    flare: [Option<f64>; 2],
) -> Result<Solid> {
    let p = size.pitch();
    let r_major = size.diameter() / 2.0 + clearance / 2.0;
    let r_minor = r_major - thread_depth(p);
    let mouth = r_major + 0.1 * p;
    let limit = |z: f64| {
        let lo = flare[0].map_or(f64::NEG_INFINITY, |at| mouth - (z - at));
        let hi = flare[1].map_or(f64::NEG_INFINITY, |at| mouth - (at - z));
        lo.max(hi)
    };
    Helix { pitch: p, r_minor, r_major, z0, z1, segments, internal: true, limit: &limit }.build()
}

/// A coarse thread with 45 degree flanks for the necks of jars, between z0
/// and z1, with a lead-in at the top of the thread and at both mouths of the
/// cutter. It is `pitch` * 0.3125 deep.
pub(crate) fn jar_thread(pitch: f64, r_major: f64, z0: f64, z1: f64, internal: bool) -> Result<Solid> {
    let r_minor = r_major - 0.3125 * pitch;
    let segments = 96;
    if internal {
        let limit = |z: f64| (r_major + 0.3 - (z - z0)).max(r_minor);
        Helix { pitch, r_minor, r_major, z0, z1, segments, internal, limit: &limit }.build()
    } else {
        let limit = |z: f64| r_minor - 0.3 + (z1 - z);
        Helix { pitch, r_minor, r_major, z0, z1, segments, internal, limit: &limit }.build()
    }
}

/// A pipe thread that goes into a bought fitting, standing on a shoulder at
/// z0. Its flanks meet at very nearly 55 degrees. It starts behind a narrow
/// neck, so that the fitting comes down to the shoulder.
pub(crate) fn pipe_thread(pitch: f64, r_major: f64, z0: f64, z1: f64) -> Result<Solid> {
    let r_minor = r_major - PIPE_DEPTH * pitch;
    let limit = |z: f64| (r_minor + (z - z0 - 0.4 * pitch).max(0.0)).min(r_minor - 0.1 * pitch + (z1 - z));
    Helix { pitch, r_minor, r_major, z0, z1, segments: 96, internal: false, limit: &limit }.build()
}

/// Depth of a pipe thread, in pitches.
pub(crate) const PIPE_DEPTH: f64 = 0.64;

// ---------------------------------------------------------------------------
// Small building blocks
// ---------------------------------------------------------------------------

/// Round bar between z0 and z1, corners on the given radius.
fn bar(radius: f64, z0: f64, z1: f64, segments: u32) -> Manifold {
    Manifold::cylinder(z1 - z0, radius, radius, segments as i32).translate(Vec3::new(0.0, 0.0, z0))
}

/// Round cutter whose flats touch the given radius, so a printed hole is not
/// undersized by its own facets.
fn bore(radius: f64, z0: f64, z1: f64, segments: u32) -> Manifold {
    bar(radius / (PI / segments as f64).cos(), z0, z1, segments)
}

/// Cone frustum between z0 (radius r0) and z1 (radius r1).
fn cone(r0: f64, r1: f64, z0: f64, z1: f64, segments: u32) -> Manifold {
    Manifold::cylinder(z1 - z0, r0, r1, segments as i32).translate(Vec3::new(0.0, 0.0, z0))
}

/// Hexagonal prism measured across its flats.
fn hex_prism(across_flats: f64, z0: f64, z1: f64) -> Manifold {
    bar(across_flats / 3.0_f64.sqrt(), z0, z1, 6)
}

/// Segment count for plain round holes: finer than a thread needs, since
/// these are cheap.
fn hole_segments(segments: u32) -> u32 {
    segment_count(segments).max(32)
}

fn length_ok(name: &str, v: f64) -> Result<f64> {
    let v = positive(name, v)?;
    if v > MAX_LENGTH {
        return Err(invalid(format!("{name} must be at most {MAX_LENGTH} mm")));
    }
    Ok(v)
}

fn clearance_ok(c: f64) -> Result<f64> {
    if c.is_finite() && (0.0..=2.0).contains(&c) {
        Ok(c)
    } else {
        Err(invalid("clearance must be between 0 and 2 mm"))
    }
}

// ---------------------------------------------------------------------------
// Fasteners
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Head {
    /// Cylindrical head with a hex socket (ISO 4762).
    SocketCap,
    /// Hexagon head (ISO 4017).
    Hex,
    /// 90 degree countersunk head with a hex socket (ISO 10642), M3 and up.
    Countersunk,
    /// Pan head (ISO 7045), up to M10. Modelled without a drive recess.
    Pan,
    /// No head: a threaded rod, chamfered at both ends.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum FastenerKind {
    /// `length` is measured the way bolts are sold: under the head, or
    /// overall for countersunk and headless ones.
    Bolt { head: Head, length: f64 },
    /// Hex nut (ISO 4032), sitting on Z = 0.
    Nut,
    /// Plain washer (ISO 7089), sitting on Z = 0.
    Washer,
    /// Round spacer threaded right through, sitting on Z = 0.
    /// `outer` is its outside diameter.
    Standoff { height: f64, outer: f64 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FastenerSpec {
    pub size: MetricSize,
    pub kind: FastenerKind,
    /// Leave the helix out: a plain cylinder at the major diameter for a
    /// bolt, a tap-drill hole for a nut or standoff. Fast, for layout work.
    pub simplified: bool,
    /// Facets per turn of thread (8 to 96).
    pub segments: u32,
    /// Extra diameter given to the internal thread of nuts and standoffs so
    /// printed parts turn freely. Bolts are always nominal size.
    pub clearance: f64,
}

/// Lengths screws are sold in, mm.
const SOLD: [f64; 24] = [4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 80.0, 90.0, 100.0, 110.0, 120.0, 150.0];

impl FastenerSpec {
    /// The size that is sold nearest to one `times` as large.
    pub fn scaled(&self, times: f64) -> FastenerSpec {
        let nearest = |list: &mut dyn Iterator<Item = f64>, want: f64| list.min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs())).unwrap_or(want);
        let mut to = self.clone();
        // Not every head is made in every size: only sizes that have it.
        let made = |s: &MetricSize| match self.kind {
            FastenerKind::Bolt { head, .. } => head_shape(*s, head).is_ok(),
            _ => true,
        };
        let d = nearest(&mut MetricSize::ALL.iter().filter(|s| made(s)).map(|s| s.diameter()), self.size.diameter() * times);
        to.size = MetricSize::ALL.into_iter().find(|s| s.diameter() == d).unwrap_or(self.size);
        if times != 1.0 {
            match &mut to.kind {
                FastenerKind::Bolt { head, length } => {
                    let want = *length * times;
                    // Beyond the list a longer bolt must not come out shorter.
                    let (first, last) = (SOLD[0], SOLD[SOLD.len() - 1]);
                    let sold = if want > last { (want / 10.0).round() * 10.0 } else if want < first { want.round().max(1.0) } else { nearest(&mut SOLD.into_iter(), want) };
                    let least = head_shape(to.size, *head).map_or(0.0, |h| h.below) + to.size.pitch();
                    *length = sold.max(least.ceil()).min(MAX_LENGTH);
                }
                FastenerKind::Standoff { height, outer } => {
                    *height = (*height * times).clamp(1.0, MAX_LENGTH);
                    // A wall is left around the thread.
                    *outer = (*outer * to.size.diameter() / self.size.diameter()).max(to.size.diameter() + self.clearance + 1.6);
                }
                _ => {}
            }
        }
        to
    }
}

impl Default for FastenerSpec {
    fn default() -> Self {
        Self {
            size: MetricSize::M3,
            kind: FastenerKind::Bolt { head: Head::SocketCap, length: 10.0 },
            simplified: false,
            segments: 24,
            clearance: 0.2,
        }
    }
}

/// Head dimensions the builders and the hole helper both need.
struct HeadShape {
    /// Radius of the smallest round pocket the head fits in.
    radius: f64,
    /// Height above Z = 0 (zero for countersunk and headless).
    above: f64,
    /// Depth of the cone below Z = 0 (countersunk only).
    below: f64,
}

fn head_shape(size: MetricSize, head: Head) -> Result<HeadShape> {
    let r = size.row();
    Ok(match head {
        Head::SocketCap => HeadShape { radius: r.cap[0] / 2.0, above: r.cap[1], below: 0.0 },
        Head::Hex => HeadShape { radius: r.hex[0] / 3.0_f64.sqrt(), above: r.hex[1], below: 0.0 },
        Head::Pan => {
            let [dk, k] = r.pan.ok_or_else(|| {
                invalid(format!("pan heads are not standardised for {}; choose another head", r.name))
            })?;
            HeadShape { radius: dk / 2.0, above: k, below: 0.0 }
        }
        Head::Countersunk => {
            let [dk, _] = r.csk.ok_or_else(|| {
                invalid(format!("countersunk heads are not standardised for {}; choose another head", r.name))
            })?;
            HeadShape { radius: dk / 2.0, above: 0.0, below: (dk - r.d) / 2.0 }
        }
        Head::None => HeadShape { radius: r.d / 2.0, above: 0.0, below: 0.0 },
    })
}

impl FastenerSpec {
    /// Shorthand for a bolt with default settings.
    pub fn bolt(size: MetricSize, head: Head, length: f64) -> Self {
        Self { size, kind: FastenerKind::Bolt { head, length }, ..Self::default() }
    }

    pub fn nut(size: MetricSize) -> Self {
        Self { size, kind: FastenerKind::Nut, ..Self::default() }
    }

    pub fn washer(size: MetricSize) -> Self {
        Self { size, kind: FastenerKind::Washer, ..Self::default() }
    }

    pub fn build(&self) -> Result<Solid> {
        let clearance = clearance_ok(self.clearance)?;
        let segs = segment_count(self.segments);
        crate::guarded(|| match self.kind {
            FastenerKind::Bolt { head, length } => self.build_bolt(head, length, segs),
            FastenerKind::Nut => {
                let [s, m] = self.size.row().nut;
                self.threaded_body(hex_prism(s, 0.0, m), m, segs, clearance)
            }
            FastenerKind::Washer => {
                let [inner, outer, h] = self.size.row().washer;
                let n = hole_segments(self.segments);
                Solid::checked(bar(outer / 2.0, 0.0, h, n).difference(&bore(inner / 2.0, -POKE, h + POKE, n)))
            }
            FastenerKind::Standoff { height, outer } => {
                let height = length_ok("height", height)?;
                positive("outer diameter", outer)?;
                let need = self.size.diameter() + clearance + 1.6;
                if outer < need {
                    return Err(invalid(format!(
                        "outer diameter must be at least {need:.1} mm to leave a wall around the {} thread",
                        self.size
                    )));
                }
                self.threaded_body(bar(outer / 2.0, 0.0, height, hole_segments(self.segments)), height, segs, clearance)
            }
        })
    }

    /// `body` (spanning Z = 0 to `height`) with a threaded hole down its axis.
    fn threaded_body(&self, body: Manifold, height: f64, segs: u32, clearance: f64) -> Result<Solid> {
        let cutter = if self.simplified {
            bore(self.size.row().tap_drill / 2.0, -POKE, height + POKE, hole_segments(self.segments))
        } else {
            internal_thread(self.size, -POKE, height + POKE, segs, clearance, [Some(0.0), Some(height)])?.0
        };
        Solid::checked(body.difference(&cutter))
    }

    fn build_bolt(&self, head: Head, length: f64, segs: u32) -> Result<Solid> {
        let length = length_ok("length", length)?;
        let size = self.size;
        let row = size.row();
        let shape = head_shape(size, head)?;
        if length < shape.below + row.pitch {
            return Err(invalid(if shape.below > 0.0 {
                format!("length must be more than {:.1} mm so some thread is left below the countersunk head", shape.below + row.pitch)
            } else {
                format!("length must be at least one turn of the thread, {} mm", row.pitch)
            }));
        }
        // The shank runs a little way into the head so the two fuse.
        let top = match head {
            Head::None => 0.0,
            Head::Countersunk => -shape.below / 2.0,
            _ => shape.above / 4.0,
        };
        let shank = if self.simplified {
            bar(row.d / 2.0, -length, top, segs)
        } else {
            external_thread(size, -length, top, segs, [true, head == Head::None])?.0
        };
        let round = hole_segments(self.segments);
        let solid = match head {
            Head::None => shank,
            Head::SocketCap => {
                let [_, k, key, depth] = row.cap;
                let socket = hex_prism(key, k - depth, k + POKE);
                bar(shape.radius, 0.0, k, round).union(&shank).difference(&socket)
            }
            Head::Hex => hex_prism(row.hex[0], 0.0, shape.above).union(&shank),
            Head::Pan => {
                // Straight sides for the lower half, then tapering in: a
                // printable stand-in for the domed top.
                let k = shape.above;
                bar(shape.radius, 0.0, k / 2.0, round)
                    .union(&cone(shape.radius, shape.radius * 0.75, k / 2.0, k, round))
                    .union(&shank)
            }
            Head::Countersunk => {
                let key = row.csk.map_or(0.0, |c| c[1]);
                // The standards put the socket roughly a third of a diameter deep.
                let socket = hex_prism(key, -0.36 * row.d, POKE);
                cone(row.d / 2.0, shape.radius, -shape.below, 0.0, round).union(&shank).difference(&socket)
            }
        };
        Solid::checked(solid)
    }
}

// ---------------------------------------------------------------------------
// Holes
// ---------------------------------------------------------------------------

/// ISO 273 clearance series.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fit {
    Close,
    Normal,
    Loose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HoleKind {
    /// Printed internal thread that the matching bolt screws into.
    Threaded,
    /// Plain hole the bolt passes through (ISO 273).
    Clearance(Fit),
    /// Plain hole at tap-drill size, for cutting the thread with a tap.
    TapDrill,
    /// Hole for a brass heat-set insert. Typical sizes; check the vendor.
    HeatSet,
    /// Plain hole at 85 % of the diameter, a common starting point for
    /// driving a machine screw straight into printed plastic.
    SelfTapping,
}

/// What is cut around the opening of the hole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Recess {
    None,
    /// Flat-bottomed pocket that hides a socket cap head.
    Counterbore,
    /// 90 degree cone for a countersunk head.
    Countersink,
    /// Hexagonal pocket that holds a nut captive.
    NutTrap,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HoleSpec {
    pub size: MetricSize,
    pub kind: HoleKind,
    /// Depth of a blind hole. `None` cuts right through the length the
    /// caller passes (a heat-set hole stops at the insert's depth instead).
    pub depth: Option<f64>,
    pub recess: Recess,
    /// Print tolerance on diameter: added to a threaded hole and to the
    /// recess. Plain holes are cut at their table size.
    pub clearance: f64,
    /// Cut a threaded hole as a plain tap-drill hole instead. Fast.
    pub simplified: bool,
    /// Facets per turn of thread (8 to 96).
    pub segments: u32,
    /// Added to the table diameter of a hole a bolt passes through, for
    /// the printer and material; see `fits`.
    #[serde(default, skip_serializing_if = "crate::fits::is_zero")]
    pub oversize: f64,
}

impl Default for HoleSpec {
    fn default() -> Self {
        Self {
            size: MetricSize::M3,
            kind: HoleKind::Threaded,
            depth: None,
            recess: Recess::None,
            clearance: 0.2,
            simplified: false,
            segments: 24,
            oversize: 0.0,
        }
    }
}

impl HoleSpec {
    /// Diameter of the plain part of the hole (for a threaded hole, the
    /// major diameter of its thread).
    pub fn diameter(&self) -> Result<f64> {
        let r = self.size.row();
        Ok(match self.kind {
            HoleKind::Threaded if self.simplified => r.tap_drill,
            HoleKind::Threaded => r.d + self.clearance,
            HoleKind::Clearance(Fit::Close) => r.clearance[0] + self.oversize,
            HoleKind::Clearance(Fit::Normal) => r.clearance[1] + self.oversize,
            HoleKind::Clearance(Fit::Loose) => r.clearance[2] + self.oversize,
            HoleKind::TapDrill => r.tap_drill,
            HoleKind::HeatSet => self.heat_set()?[0],
            HoleKind::SelfTapping => 0.85 * r.d,
        })
    }

    fn heat_set(&self) -> Result<[f64; 2]> {
        self.size.row().heat_set.ok_or_else(|| {
            invalid(format!(
                "no typical heat-set insert size is stored for {}; use a size from M2 to M6",
                self.size
            ))
        })
    }

    /// The solid to subtract from a part: opening at Z = 0, running down.
    /// `length` is the thickness to cut through when `depth` is `None`.
    /// The cutter pokes 0.02 mm out of each open end.
    pub fn cutter(&self, length: f64) -> Result<Solid> {
        let length = length_ok("length", length)?;
        let clearance = clearance_ok(self.clearance)?;
        if !(-2.0..=4.0).contains(&self.oversize) {
            return Err(invalid("a hole can be made at most 2 mm smaller or 4 mm larger than its table size"));
        }
        let (depth, through) = match (self.depth, self.kind) {
            (Some(d), _) => (length_ok("depth", d)?, false),
            (None, HoleKind::HeatSet) => {
                let d = self.heat_set()?[1];
                (d.min(length), d >= length)
            }
            (None, _) => (length, true),
        };
        let bottom = if through { -depth - POKE } else { -depth };
        let segs = segment_count(self.segments);
        let round = hole_segments(self.segments);
        let row = self.size.row();
        crate::guarded(|| {
            let mut cut = if self.kind == HoleKind::Threaded && !self.simplified {
                let flare = [through.then_some(-depth), Some(0.0)];
                internal_thread(self.size, bottom, POKE, segs, clearance, flare)?.0
            } else {
                bore(self.diameter()? / 2.0, bottom, POKE, round)
            };
            let play = clearance / 2.0;
            match self.recess {
                Recess::None => {}
                Recess::Counterbore => {
                    let [dk, k, ..] = row.cap;
                    cut = cut.union(&bore(dk / 2.0 + play, -k, POKE, round));
                }
                Recess::Countersink => {
                    let shape = head_shape(self.size, Head::Countersunk)?;
                    // The cone carries on past both ends so it joins cleanly.
                    let rim = shape.radius + play;
                    let low = row.d / 4.0;
                    cut = cut.union(&cone(low, rim + POKE, -(rim - low), POKE, round));
                }
                Recess::NutTrap => {
                    let [s, m] = row.nut;
                    cut = cut.union(&hex_prism(s + clearance, -(m + clearance), POKE));
                }
            }
            Solid::checked(cut)
        })
    }
}

/// Cut the hole a placed bolt needs out of `target`.
///
/// `bolt_pose` places the bolt (as built by [`FastenerSpec::build`]) in the
/// same space as `target`. Where the shank passes through the part the hole
/// is threaded if `thread`, otherwise an ISO 273 normal clearance hole. If
/// the head is inside the part, a pocket for it is cut too and opened all
/// the way out along the axis so the bolt can be put in. A bolt that misses
/// the part leaves it unchanged.
pub fn cut_holes_for(bolt: &FastenerSpec, bolt_pose: DMat4, target: &Solid, thread: bool) -> Result<Solid> {
    let FastenerKind::Bolt { head, length } = bolt.kind else {
        return Err(invalid("holes can only be cut for bolts; choose a bolt"));
    };
    let length = length_ok("length", length)?;
    if !bolt_pose.is_finite() {
        return Err(invalid("the bolt position must be finite numbers"));
    }
    let size = bolt.size;
    let shape = head_shape(size, head)?;
    let round = hole_segments(bolt.segments);
    crate::guarded(|| {
        // Rough outline of the whole bolt, to see whether it touches the part.
        let mut outline = bar(size.diameter() / 2.0, -length, 0.0, round);
        let head_block = if shape.above > 0.0 {
            Some(bar(shape.radius, 0.0, shape.above, round))
        } else if shape.below > 0.0 {
            Some(cone(size.diameter() / 2.0, shape.radius, -shape.below, 0.0, round))
        } else {
            None
        };
        if let Some(h) = &head_block {
            outline = outline.union(h);
        }
        if target.intersection_opt(&Solid(outline).transformed(&bolt_pose)).is_none() {
            return Ok(target.clone());
        }

        let hole = HoleSpec {
            size,
            kind: if thread { HoleKind::Threaded } else { HoleKind::Clearance(Fit::Normal) },
            depth: None,
            recess: if head == Head::Countersunk { Recess::Countersink } else { Recess::None },
            clearance: 0.2,
            simplified: bolt.simplified,
            segments: bolt.segments,
            oversize: 0.0,
        };
        // A little spare depth so the bolt's tip does not bottom out.
        let mut cut = hole.cutter((length + size.pitch()).min(MAX_LENGTH))?.0;

        let sunk = head_block
            .map(|h| target.intersection_opt(&Solid(h).transformed(&bolt_pose)).is_some())
            .unwrap_or(false);
        if sunk {
            // Open the pocket to the outside: nothing in the part is further
            // away than its own diagonal plus the bolt's distance from it.
            let (lo, hi) = target.bounds();
            let origin = bolt_pose.transform_point3(DVec3::ZERO);
            let reach = (hi - lo).length() + (origin - (lo + hi) / 2.0).length() + shape.above + 1.0;
            cut = cut.union(&bore(shape.radius + HEAD_PLAY, 0.0, reach, round));
        }
        target.boolean(&Solid(cut).transformed(&bolt_pose), crate::mesh::BoolOp::Subtract)
    })
}
