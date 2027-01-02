//! Stress and bending of one part under the loads put on its faces: linear
//! elastic finite elements on a grid of small bricks.
//!
//! The part is filled with equal eight-node bricks that also have the nine
//! "incompatible" bending modes of Wilson and Taylor, so that a single brick
//! across a wall already bends as it should. A brick that is only partly
//! filled is as much softer. The equations are never written out as a
//! matrix; they are solved by conjugate gradients with a multigrid step in
//! front, on all but one of the processor's threads.
//!
//! What it assumes: small movements, a material that springs back, the same
//! stiffness in every direction (datasheets give no other), and a separate,
//! lower strength across the layers. Millimetres, newtons and MPa.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use glam::DVec3;

use crate::materials::{self, Axis, Lasting, Material, PrintSettings};
use crate::mesh::{Solid, TriMesh};
use crate::{KernelError, Result};

/// How much a bar thins when it is pulled. Datasheets of printing materials
/// rarely give it; plastics lie between 0.33 and 0.40, rubbers higher. It
/// hardly changes the bending of a part.
pub const POISSON: f64 = 0.35;
/// Edges flatter than this belong to one face, as they are drawn.
pub const SMOOTH_DEG: f64 = 28.0;
/// Bricks in the part: usual, and at most.
pub const USUAL_CELLS: usize = 80_000;
pub const MOST_CELLS: usize = 400_000;
/// Places in the box around the part, filled or not. A thin ring in a large
/// box gets coarser bricks before it takes all the memory.
const MOST_PLACES: usize = 12_000_000;
/// Below this share of the highest use, material does next to nothing.
pub const IDLE: f64 = 0.1;

fn bad(text: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(text.into())
}

/// The faces of a part as triangles of its mesh.
pub type Patch = Vec<[DVec3; 3]>;

#[derive(Clone, Debug)]
pub enum Load {
    /// A force in newtons, spread evenly over the face.
    Force { on: Patch, newton: DVec3 },
    /// Pressure in MPa (N/mm²), square to the face and into the part.
    Pressure { on: Patch, mpa: f64 },
    /// The part's own weight, in this direction.
    Weight { down: DVec3 },
}

/// What is asked. Everything is in the part's own axes.
pub struct Setup<'a> {
    pub solid: &'a Solid,
    pub material: &'a Material,
    pub settings: PrintSettings,
    /// Faces that cannot move at all.
    pub held: Patch,
    pub loads: Vec<Load>,
    /// Bricks to aim for.
    pub cells: usize,
}

/// How far it is, and whether it should stop.
pub struct Watch<'a> {
    pub stop: &'a AtomicBool,
    pub progress: &'a (dyn Fn(f64) + Sync),
}

impl Watch<'_> {
    fn check(&self) -> Result<()> {
        if self.stop.load(Ordering::Relaxed) { Err(KernelError::Internal(STOPPED.into())) } else { Ok(()) }
    }
}

/// The reason given when it was stopped by hand.
pub const STOPPED: &str = "stopped";

/// Where the part comes closest to its limit.
#[derive(Clone, Copy, Debug)]
pub struct Weakest {
    pub at: DVec3,
    /// Equivalent (von Mises) stress there, MPa.
    pub stress: f64,
    /// What pulls and shears the layers apart there, MPa.
    pub between_layers: f64,
    /// The layers part before the plastic gives way.
    pub layers: bool,
    /// Limit over stress, of whichever is nearer.
    pub safety: f64,
}

pub struct Outcome {
    grid: Grid,
    /// Movement of each node, mm.
    moved: Vec<DVec3>,
    /// Equivalent stress of each node, MPa.
    stress: Vec<f64>,
    /// Stress over limit of each node: 1 is the limit.
    used: Vec<f64>,
    pub cell: DVec3,
    pub cells: usize,
    pub most_moved: f64,
    pub most_moved_at: DVec3,
    pub weakest: Weakest,
    /// The highest equivalent stress, and the highest that parts the layers,
    /// away from held faces, MPa. They need not be in one place.
    pub peaks: [f64; 2],
    /// The highest use right at a held face, when that is clearly
    /// above the weakest place. It depends on the size of the bricks.
    pub at_edges: Option<f64>,
    /// How much the largest movement differs from that with bricks twice as
    /// large, as a share.
    pub grid_error: f64,
    /// Share of the material used less than `IDLE` of the most used.
    pub idle_share: f64,
    /// Everything that pushes, added up, N.
    pub total_force: DVec3,
    pub mass_g: f64,
    /// About how many bricks lie across the walls.
    pub across_wall: f64,
    /// Gaps up to this many mm were too narrow for the bricks, which join the
    /// two sides: the part is weaker there than this says.
    pub bridged: Option<f64>,
    /// The part was worked out a second time with everything around such gaps
    /// taken away, and the numbers are the worse of the two.
    pub opened: Option<f64>,
    /// About how many times the load a wall thinner than two bricks takes. A
    /// brick that is not full hides part of the stress of such a wall.
    pub thin_safety: Option<f64>,
    /// Pieces that hang together with nothing that is held. They were left out.
    pub loose: usize,
}

/// How many times the safety asked for is enough to trust an answer that
/// may be some way off.
const AMPLE: f64 = 4.0;

/// Why a part that looks strong enough cannot be called so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Doubt {
    /// Gaps up to this many mm count as solid.
    Gaps(f64),
    /// A thin wall carries load, and there are too few bricks across it.
    ThinWall,
    /// Smaller bricks would give clearly another answer.
    Coarse,
}

impl Outcome {
    /// What keeps the answer from being trusted, if anything does.
    pub fn doubt(&self, target: f64) -> Option<Doubt> {
        // With this much to spare, even a stress several times higher than
        // the bricks show would be carried.
        let ample = self.weakest.safety >= AMPLE * target;
        // Not so with gaps: each one that was filled in can halve the
        // strength, and a pack of leaves has many.
        if let Some(gap) = self.bridged {
            return Some(Doubt::Gaps(gap));
        }
        if self.thin_safety.is_some_and(|s| s < 1.5 * target) {
            return Some(Doubt::ThinWall);
        }
        (self.grid_error > 0.35 && !ample).then_some(Doubt::Coarse)
    }
}

impl Outcome {
    /// Use, stress in MPa and movement at a point on or in the part.
    pub fn at(&self, p: DVec3) -> Option<(f64, f64, DVec3)> {
        let (nodes, weights) = self.grid.place(p, DVec3::ZERO)?;
        let mut out = (0.0, 0.0, DVec3::ZERO);
        for (n, w) in nodes.into_iter().zip(weights) {
            let n = n as usize;
            out.0 += w * self.used[n];
            out.1 += w * self.stress[n];
            out.2 += self.moved[n] * w;
        }
        Some(out)
    }

    /// The surface cut fine enough to show the colours, as triangles with
    /// the use, the stress and the movement at each corner.
    pub fn surface(&self, mesh: &TriMesh) -> Vec<[(DVec3, f64, f64, DVec3); 3]> {
        let long = self.cell.max_element() * 1.5;
        let mut out = Vec::new();
        let mut left: Vec<[DVec3; 3]> = mesh.tris.iter().map(|t| t.map(|i| mesh.p(i))).collect();
        while let Some(t) = left.pop() {
            let sides = [0, 1, 2].map(|k| (t[(k + 1) % 3] - t[k]).length());
            let k = (0..3).max_by(|a, b| sides[*a].total_cmp(&sides[*b])).unwrap_or(0);
            // Enough to look at; more would only slow the view down.
            if sides[k] > long && out.len() + left.len() < 300_000 {
                let middle = (t[k] + t[(k + 1) % 3]) / 2.0;
                left.push([t[k], middle, t[(k + 2) % 3]]);
                left.push([middle, t[(k + 1) % 3], t[(k + 2) % 3]]);
                continue;
            }
            out.push(t.map(|p| {
                let (used, stress, moved) = self.at(p).unwrap_or_default();
                (p, used, stress, moved)
            }));
        }
        out
    }
}

/// How the same part would do in another material.
#[derive(Clone, Debug)]
pub struct Other {
    pub material: &'static Material,
    /// Limit over stress, as in `Weakest`.
    pub safety: f64,
    pub moved: f64,
    pub mass_g: f64,
    pub cost_usd: f64,
}

impl Outcome {
    /// The same part, held and loaded the same way, in every material that is
    /// made by the same process. Nothing has to be worked out again: the
    /// stress does not depend on how stiff the material is, and the movement
    /// goes against it in proportion. Those that hold come first, the
    /// cheapest of them at the top, then the rest, the strongest at the top.
    pub fn others(&self, own: &Material, by_weight: bool, lasting: Lasting, target: f64) -> Vec<Other> {
        let mut all: Vec<Other> = materials::library().iter().filter(|m| m.process == own.process).map(|m| {
            let heavier = m.density_g_cm3 / own.density_g_cm3;
            let load = if by_weight { heavier } else { 1.0 };
            let strength = m.tensile_strength_mpa * lasting.share();
            let used = (self.peaks[0] / strength).max(self.peaks[1] / (strength * m.layer_adhesion_factor)) * load;
            let mass_g = self.mass_g * heavier;
            Other { material: m, safety: 1.0 / used.max(1e-12), moved: self.most_moved * own.tensile_modulus_mpa / m.tensile_modulus_mpa * load, mass_g, cost_usd: materials::print_cost_usd(mass_g, m) }
        }).collect();
        all.sort_by(|a, b| {
            let holds = |o: &Other| o.safety >= target;
            holds(b).cmp(&holds(a)).then(if holds(a) { a.cost_usd.total_cmp(&b.cost_usd) } else { b.safety.total_cmp(&a.safety) })
        });
        all
    }
}

/// What can be done about a result. The program says it; it never changes
/// the part by itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Advice {
    /// Lay the part another way, so that the load runs along the layers.
    TurnLayers,
    /// Thicker at the weakest place, by about this share. Bending stress
    /// falls with the square of the thickness.
    Thicken(f64),
    /// More of the inside filled, or thicker outer walls.
    Fill,
    /// Strong enough, but it gives a lot.
    Stiffen,
    /// This share of the plastic carries next to nothing.
    Lighten(f64),
}

impl Outcome {
    /// Movement large enough that the forces would act another way: small
    /// movements were assumed.
    pub fn bends_far(&self, mesh: &TriMesh) -> bool {
        let (lo, hi) = mesh.positions.iter().map(|p| DVec3::from_array(*p)).fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        self.most_moved > 0.05 * (hi - lo).length()
    }

    /// `target` is the safety factor that is wanted.
    pub fn advice(&self, settings: &PrintSettings, target: f64) -> Vec<Advice> {
        let mut out = Vec::new();
        if self.weakest.safety < target {
            if self.weakest.layers {
                out.push(Advice::TurnLayers);
            }
            out.push(Advice::Thicken((target / self.weakest.safety.max(1e-3)).sqrt() - 1.0));
            if settings.infill_percent < 60.0 {
                out.push(Advice::Fill);
            }
        } else {
            let size = self.cell * DVec3::from_array(self.grid.n.map(|n| n as f64));
            if self.most_moved > 0.02 * size.length() {
                out.push(Advice::Stiffen);
            }
            if self.weakest.safety >= 1.5 * target && self.idle_share >= 0.25 && self.doubt(target).is_none() {
                out.push(Advice::Lighten(self.idle_share));
            }
        }
        out
    }
}

/// The triangles of the face under a point: everything around it up to the
/// edges that are drawn.
pub fn face_at(mesh: &TriMesh, point: DVec3, normal: Option<DVec3>) -> Vec<usize> {
    let near = |i: usize| {
        let t = mesh.tris[i];
        // Of two faces that meet at the point, the one that was looked at.
        let turned = normal.map_or(0.0, |w| 1.0 - w.dot(mesh.face_normal(t)));
        distance(point, t.map(|v| mesh.p(v))) + turned * 1e-3
    };
    let first = (0..mesh.tris.len()).map(|i| (near(i), i)).min_by(|a, b| a.0.total_cmp(&b.0));
    first.map_or_else(Vec::new, |f| face_of(mesh, f.1))
}

/// The triangles of the face that this one belongs to, itself first.
pub fn face_of(mesh: &TriMesh, first: usize) -> Vec<usize> {
    Faces::new(mesh).of(first)
}

/// A mesh with what is beside each side of its triangles, to find many of
/// its faces without looking at all of it each time.
pub struct Faces<'a> {
    pub mesh: &'a TriMesh,
    pub normals: Vec<DVec3>,
    beside: Vec<[u32; 3]>,
}

/// No triangle on that side.
const ALONE: u32 = u32::MAX;
/// A triangle lower than this is no more than a line, mm. Cutting leaves
/// such ones in flat faces, and their normal means nothing.
const LINE: f64 = 1e-6;

impl<'a> Faces<'a> {
    pub fn new(mesh: &'a TriMesh) -> Self {
        // Both directions of an edge stand together when sorted.
        let mut sides: Vec<(u32, u32, u32, u8)> = Vec::with_capacity(mesh.tris.len() * 3);
        for (i, t) in mesh.tris.iter().enumerate() {
            for k in 0..3u8 {
                let (a, b) = (t[usize::from(k)], t[(usize::from(k) + 1) % 3]);
                sides.push((a.min(b), a.max(b), i as u32, k));
            }
        }
        sides.sort_unstable();
        let mut beside = vec![[ALONE; 3]; mesh.tris.len()];
        for edge in sides.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
            let starts = |s: &(u32, u32, u32, u8)| mesh.tris[s.2 as usize][usize::from(s.3)];
            for s in edge {
                if let Some(other) = edge.iter().rfind(|o| starts(o) != starts(s)) {
                    beside[s.2 as usize][usize::from(s.3)] = other.2;
                }
            }
        }
        let normals = mesh.tris.iter().map(|t| {
            let (a, b, c) = (mesh.p(t[0]), mesh.p(t[1]), mesh.p(t[2]));
            let cross = (b - a).cross(c - a);
            let longest = (b - a).length().max((c - b).length()).max((a - c).length());
            if cross.length() <= LINE * longest { DVec3::ZERO } else { cross.normalize_or_zero() }
        }).collect();
        Self { mesh, normals, beside }
    }

    /// The triangles of the face that this one belongs to, itself first.
    pub fn of(&self, first: usize) -> Vec<usize> {
        self.grow(first, &mut vec![false; self.mesh.tris.len()])
    }

    fn grow(&self, first: usize, seen: &mut [bool]) -> Vec<usize> {
        let least = SMOOTH_DEG.to_radians().cos();
        // What is only a line looks as the one before it does.
        let mut face = vec![(first, self.normals[first])];
        seen[first] = true;
        let mut next = 0;
        while next < face.len() {
            let (at, normal) = face[next];
            next += 1;
            for other in self.beside[at].into_iter().filter(|o| *o != ALONE).map(|o| o as usize) {
                let own = self.normals[other];
                let own = if own == DVec3::ZERO { normal } else { own };
                if !seen[other] && normal.dot(own) > least {
                    seen[other] = true;
                    face.push((other, own));
                }
            }
        }
        face.into_iter().map(|f| f.0).collect()
    }

    /// Every face of the mesh, as its triangles.
    pub fn all(&self) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.mesh.tris.len()];
        (0..self.mesh.tris.len()).filter_map(|i| (!seen[i]).then(|| self.grow(i, &mut seen))).collect()
    }

    /// The triangle nearest to a point among those that look this way, with
    /// their normals turned no further from it than `cos` says, and how far
    /// away it is. Nothing when none is within `reach`.
    pub fn nearest(&self, point: DVec3, normal: DVec3, cos: f64, reach: f64) -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64)> = None;
        for (i, n) in self.normals.iter().enumerate() {
            let limit = best.map_or(reach, |b| b.1);
            let t = self.mesh.tris[i];
            // Further from its plane than that is further from it, too.
            if n.dot(normal) < cos || (point - self.mesh.p(t[0])).dot(*n).abs() > limit {
                continue;
            }
            let far = distance(point, t.map(|v| self.mesh.p(v)));
            if far <= limit && best.is_none_or(|b| far < b.1) {
                best = Some((i, far));
            }
        }
        best
    }
}

/// The faces under several points, each triangle once.
pub fn patch(mesh: &TriMesh, points: &[(DVec3, Option<DVec3>)]) -> Patch {
    let mut all: Vec<usize> = points.iter().flat_map(|(p, n)| face_at(mesh, *p, *n)).collect();
    all.sort_unstable();
    all.dedup();
    all.into_iter().map(|i| mesh.tris[i].map(|v| mesh.p(v))).collect()
}

/// Area of a patch, and its normals added up by area: square to a flat face,
/// nothing for a hole.
pub fn area(patch: &Patch) -> (f64, DVec3) {
    let cross = patch.iter().map(|t| (t[1] - t[0]).cross(t[2] - t[0]) / 2.0);
    cross.fold((0.0, DVec3::ZERO), |(a, n), c| (a + c.length(), n + c))
}

/// The way into the part through a patch, or none when it looks every way,
/// like the wall of a hole.
pub fn into(patch: &Patch) -> Option<DVec3> {
    let (area, way) = area(patch);
    (way.length() > area * 0.05).then(|| -way.normalize())
}

/// From a point to a triangle.
pub fn distance(p: DVec3, [a, b, c]: [DVec3; 3]) -> f64 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return ap.length();
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return bp.length();
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (ap - ab * (d1 / (d1 - d3))).length();
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return cp.length();
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (ap - ac * (d2 / (d2 - d6))).length();
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 >= d3 && d5 >= d6 {
        return (bp - (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)))).length();
    }
    ap.dot(ab.cross(ac).normalize_or_zero()).abs()
}

// ---------------------------------------------------------------------------
// One brick
// ---------------------------------------------------------------------------

type Stiff = [[f64; 24]; 24];

/// A brick of a material with a modulus of 1: how stiff it is, and the
/// stresses at its corners from the movements of its corners.
struct Brick {
    stiff: Box<Stiff>,
    stress: Box<[[[f64; 24]; 6]; 8]>,
}

fn corner(a: usize) -> [f64; 3] {
    [0, 1, 2].map(|k| if a >> k & 1 == 1 { 1.0 } else { -1.0 })
}

impl Brick {
    fn new(size: DVec3) -> Brick {
        let size = size.to_array();
        let (l, g) = (POISSON / ((1.0 + POISSON) * (1.0 - 2.0 * POISSON)), 0.5 / (1.0 + POISSON));
        // Stress from strain: xx yy zz xy yz zx.
        let hooke = |e: [f64; 6]| {
            let sum = l * (e[0] + e[1] + e[2]);
            [sum + 2.0 * g * e[0], sum + 2.0 * g * e[1], sum + 2.0 * g * e[2], g * e[3], g * e[4], g * e[5]]
        };
        // Strain from a slope (d/dx, d/dy, d/dz) of the movement along `way`.
        let strain = |d: [f64; 3], way: usize| match way {
            0 => [d[0], 0.0, 0.0, d[1], 0.0, d[2]],
            1 => [0.0, d[1], 0.0, d[0], d[2], 0.0],
            _ => [0.0, 0.0, d[2], 0.0, d[1], d[0]],
        };
        // The strains of all 24 movements of the corners and the 9 modes inside.
        let strains = |at: [f64; 3]| {
            let mut all = [[0.0; 6]; 33];
            for a in 0..8 {
                let c = corner(a);
                let f = [0, 1, 2].map(|k| 1.0 + c[k] * at[k]);
                let d = [c[0] * f[1] * f[2], f[0] * c[1] * f[2], f[0] * f[1] * c[2]];
                let d = [0, 1, 2].map(|k| d[k] / 8.0 * 2.0 / size[k]);
                for way in 0..3 {
                    all[3 * a + way] = strain(d, way);
                }
            }
            for m in 0..3 {
                let mut d = [0.0; 3];
                d[m] = -2.0 * at[m] * 2.0 / size[m];
                for way in 0..3 {
                    all[24 + 3 * m + way] = strain(d, way);
                }
            }
            all
        };
        let mut k = vec![[0.0; 33]; 33];
        let (point, weight) = (1.0 / 3f64.sqrt(), size[0] * size[1] * size[2] / 8.0);
        for g in 0..8 {
            let b = strains(corner(g).map(|c| c * point));
            for (i, row) in k.iter_mut().enumerate() {
                let s = hooke(b[i]);
                for (j, cell) in row.iter_mut().enumerate() {
                    *cell += weight * (0..6).map(|q| s[q] * b[j][q]).sum::<f64>();
                }
            }
        }
        // The modes inside follow the corners: take them out of the equations,
        // keeping how they follow.
        let mut follow = k[24..].to_vec();
        for i in 0..9 {
            let p = follow[i][24 + i];
            follow[i].iter_mut().for_each(|v| *v /= p);
            let row = follow[i];
            for (j, other) in follow.iter_mut().enumerate() {
                let f = other[24 + i];
                if j != i {
                    other.iter_mut().zip(row).for_each(|(v, r)| *v -= f * r);
                }
            }
        }
        let mut stiff = Box::new([[0.0; 24]; 24]);
        for i in 0..24 {
            for j in 0..24 {
                stiff[i][j] = k[i][j] - (0..9).map(|m| k[i][24 + m] * follow[m][j]).sum::<f64>();
            }
        }
        let mut stress = Box::new([[[0.0; 24]; 6]; 8]);
        for (a, own) in stress.iter_mut().enumerate() {
            let b = strains(corner(a));
            for j in 0..24 {
                let e = std::array::from_fn(|q| b[j][q] - (0..9).map(|m| b[24 + m][q] * follow[m][j]).sum::<f64>());
                let s = hooke(e);
                for q in 0..6 {
                    own[q][j] = s[q];
                }
            }
        }
        Brick { stiff, stress }
    }
}

// ---------------------------------------------------------------------------
// The grid
// ---------------------------------------------------------------------------

const NONE: u32 = u32::MAX;

/// The bricks that hold material, and their corners, both in the order of
/// z, y, x.
struct Grid {
    low: DVec3,
    cell: DVec3,
    n: [usize; 3],
    /// For each place its brick, or `NONE`.
    brick_at: Vec<u32>,
    corners: Vec<[u32; 8]>,
    places: Vec<[u32; 3]>,
    /// Where each node is, counted in bricks.
    nodes: Vec<[u32; 3]>,
}

impl Grid {
    fn new(low: DVec3, cell: DVec3, n: [usize; 3], filled: &[bool]) -> Grid {
        let mut g = Grid { low, cell, n, brick_at: vec![NONE; filled.len()], corners: Vec::new(), places: Vec::new(), nodes: Vec::new() };
        let (nx, ny) = (n[0] + 1, n[1] + 1);
        let node = |p: [usize; 3], a: usize| p[0] + (a & 1) + nx * (p[1] + (a >> 1 & 1) + ny * (p[2] + (a >> 2)));
        let mut number = vec![NONE; nx * ny * (n[2] + 1)];
        for (i, _) in filled.iter().enumerate().filter(|f| *f.1) {
            let p = [i % n[0], i / n[0] % n[1], i / n[0] / n[1]];
            g.brick_at[i] = g.places.len() as u32;
            g.places.push(p.map(|v| v as u32));
            for a in 0..8 {
                number[node(p, a)] = 0;
            }
        }
        for (i, slot) in number.iter_mut().enumerate().filter(|(_, s)| **s == 0) {
            *slot = g.nodes.len() as u32;
            g.nodes.push([(i % nx) as u32, (i / nx % ny) as u32, (i / nx / ny) as u32]);
        }
        g.corners = g.places.iter().map(|p| std::array::from_fn(|a| number[node(p.map(|v| v as usize), a)])).collect();
        g
    }

    fn node(&self, i: usize) -> DVec3 {
        self.low + self.cell * DVec3::from_array(self.nodes[i].map(f64::from))
    }

    /// The brick at a point, or the nearest one within reach of it.
    fn brick(&self, p: DVec3) -> Option<usize> {
        let at = ((p - self.low) / self.cell).to_array();
        let home: [i64; 3] = std::array::from_fn(|k| (at[k].floor() as i64).clamp(0, self.n[k] as i64 - 1));
        let get = |c: [i64; 3]| {
            if (0..3).any(|k| c[k] < 0 || c[k] >= self.n[k] as i64) {
                return None;
            }
            let i = self.brick_at[c[0] as usize + self.n[0] * (c[1] as usize + self.n[1] * c[2] as usize)];
            (i != NONE).then_some(i as usize)
        };
        if let Some(i) = get(home) {
            return Some(i);
        }
        let around = (0..125).map(|d| [home[0] + d % 5 - 2, home[1] + d / 5 % 5 - 2, home[2] + d / 25 - 2]);
        let off = |c: [i64; 3]| (0..3).map(|k| ((at[k] - c[k] as f64 - 0.5).abs() - 0.5).max(0.0).powi(2)).sum::<f64>();
        around.filter_map(|c| Some((off(c), get(c)?))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.1)
    }

    /// The corners around a point and how much each counts. `into` is the way
    /// into the material, for points that lie on the surface.
    fn place(&self, p: DVec3, into: DVec3) -> Option<([u32; 8], [f64; 8])> {
        let i = self.brick(p + into * self.cell.min_element() * 1e-3)?;
        let base = DVec3::from_array(self.places[i].map(f64::from));
        let t = ((p - self.low) / self.cell - base).clamp(DVec3::ZERO, DVec3::ONE).to_array();
        let weights = std::array::from_fn(|a| (0..3).map(|k| if a >> k & 1 == 1 { t[k] } else { 1.0 - t[k] }).product());
        Some((self.corners[i], weights))
    }
}

/// Rays to a side of a place.
const RAYS: usize = 3;

/// Where rays along one axis go into the part and come out: the number of
/// the ray, how far along it is, counted in bricks, and whether it goes in.
/// Three by three rays to a place, in the order of the rays.
fn crossings(mesh: &TriMesh, low: DVec3, cell: DVec3, n: [usize; 3], axis: usize) -> Vec<(u32, f64, bool)> {
    let (p, q) = ((axis + 1) % 3, (axis + 2) % 3);
    let (rx, ry) = (n[p] * RAYS, n[q] * RAYS);
    // A hair off the middle, so that no ray runs along an edge.
    let ray = |i: usize, k: usize, own: usize| low[k] + (i as f64 + 0.5 + 1.37e-4 * (1.0 + own as f64)) / RAYS as f64 * cell[k];
    let mut hits: Vec<(u32, f64, bool)> = Vec::new();
    for t in &mesh.tris {
        let [a, b, c] = t.map(|i| mesh.p(i)).map(|v| [v[p], v[q], v[axis]]);
        let twice = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if twice.abs() < 1e-14 {
            continue;
        }
        let range = |own: usize, k: usize, most: usize| {
            let (lo, hi) = (a[own].min(b[own]).min(c[own]), a[own].max(b[own]).max(c[own]));
            let at = |v: f64| (v - low[k]) / cell[k] * RAYS as f64 - 0.5;
            (at(lo).floor().max(0.0) as usize)..((at(hi).ceil() + 1.0).clamp(0.0, most as f64) as usize)
        };
        for j in range(1, q, ry) {
            let y = ray(j, q, 1);
            for i in range(0, p, rx) {
                let x = ray(i, p, 0);
                let u = ((c[0] - b[0]) * (y - b[1]) - (c[1] - b[1]) * (x - b[0])) / twice;
                let v = ((a[0] - c[0]) * (y - c[1]) - (a[1] - c[1]) * (x - c[0])) / twice;
                let w = 1.0 - u - v;
                if u >= 0.0 && v >= 0.0 && w >= 0.0 {
                    let far = (a[2] * u + b[2] * v + c[2] * w - low[axis]) / cell[axis];
                    hits.push(((i + rx * j) as u32, far, twice < 0.0));
                }
            }
        }
    }
    hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    hits
}

/// The stretches of one ray that lie in the part.
fn stretches(own: &[(u32, f64, bool)]) -> Vec<(f64, f64)> {
    let (mut depth, mut from, mut out) = (0, 0.0, Vec::new());
    for (_, z, enters) in own {
        if *enters {
            if depth == 0 {
                from = *z;
            }
            depth += 1;
            continue;
        }
        depth -= 1;
        if depth == 0 {
            out.push((from, *z));
        }
    }
    out
}

/// How full each place is, from 0 to 1, exact along the rays.
fn filling(hits: &[(u32, f64, bool)], n: [usize; 3]) -> Vec<f32> {
    let rx = n[0] * RAYS;
    let mut full = vec![0f32; n[0] * n[1] * n[2]];
    for own in hits.chunk_by(|a, b| a.0 == b.0) {
        let (i, j) = (own[0].0 as usize % rx, own[0].0 as usize / rx);
        let column = i / RAYS + n[0] * (j / RAYS);
        for (from, z) in stretches(own) {
            for k in (from.floor().max(0.0) as usize)..(z.ceil().max(0.0) as usize).min(n[2]) {
                let share = z.min(k as f64 + 1.0) - from.max(k as f64);
                full[column + n[0] * n[1] * k] += share.max(0.0) as f32 / (RAYS * RAYS) as f32;
            }
        }
    }
    full
}

/// What the bricks are too large to show.
#[derive(Default)]
struct Unseen {
    /// The widest gap that has no empty brick in it, mm.
    gap: Option<f64>,
    /// The places in walls thinner than two bricks.
    thin: Vec<bool>,
    /// The places such gaps run through.
    joined: Vec<bool>,
}

/// Look along all three axes for narrow gaps and thin walls. Where a round
/// hole or an edge runs out it is narrow too; there the rays beside it see
/// it wide, and it does not count.
fn unseen(mesh: &TriMesh, low: DVec3, cell: DVec3, n: [usize; 3], filled: &[bool], along_z: Vec<(u32, f64, bool)>) -> Unseen {
    let mut out = Unseen { gap: None, thin: vec![false; filled.len()], joined: vec![false; filled.len()] };
    let mut along_z = Some(along_z);
    for axis in [2, 0, 1] {
        let hits = if axis == 2 { along_z.take().unwrap_or_default() } else { crossings(mesh, low, cell, n, axis) };
        let (p, q) = ((axis + 1) % 3, (axis + 2) % 3);
        let (rx, ry) = (n[p] * RAYS, n[q] * RAYS);
        let step = [1, n[0], n[0] * n[1]];
        let base = |r: usize| r % rx / RAYS * step[p] + r / rx / RAYS * step[q];
        // Narrow and wide stretches of each ray: from, to, and which it is.
        type Row = Vec<(f64, f64, bool)>;
        let (mut gaps, mut walls): (HashMap<u32, Row>, HashMap<u32, Row>) = (HashMap::new(), HashMap::new());
        for own in hits.chunk_by(|a, b| a.0 == b.0) {
            let inside = stretches(own);
            let at = base(own[0].0 as usize);
            let air = inside.windows(2).map(|w| (w[0].1, w[1].0)).filter(|g| g.1 - g.0 > 1e-6);
            let row: Row = air.map(|(a, b)| {
                let whole = (a.floor().max(0.0) as usize)..=(b.floor().max(0.0) as usize).min(n[axis] - 1);
                (a, b, whole.into_iter().all(|k| filled[at + k * step[axis]]))
            }).collect();
            if !row.is_empty() {
                gaps.insert(own[0].0, row);
            }
            walls.insert(own[0].0, inside.into_iter().map(|(a, b)| (a, b, b - a < 2.0)).collect());
        }
        // Narrow here and nowhere wide beside it.
        let alone = |rows: &HashMap<u32, Row>, r: u32, a: f64, b: f64| {
            let (i, j) = ((r as usize % rx) as i64, (r as usize / rx) as i64);
            let reach = RAYS as i64 + 1;
            [(reach, 0), (-reach, 0), (0, reach), (0, -reach), (2, 0), (-2, 0), (0, 2), (0, -2)].into_iter().all(|(di, dj)| {
                let (i, j) = (i + di, j + dj);
                if i < 0 || j < 0 || i >= rx as i64 || j >= ry as i64 {
                    return true;
                }
                let other = rows.get(&((i as usize + rx * j as usize) as u32));
                !other.is_some_and(|o| o.iter().any(|(c, d, narrow)| !narrow && *c < b + 0.5 && *d > a - 0.5))
            })
        };
        let (mut count, mut widest) = (0, 0.0f64);
        for (r, row) in &gaps {
            for (a, b, _) in row.iter().filter(|g| g.2 && alone(&gaps, *r, g.0, g.1)) {
                count += 1;
                // A ray may also run along a slit: that is not how wide it is.
                if b - a < 2.0 {
                    widest = widest.max((b - a) * cell[axis]);
                }
                for k in (a.floor().max(0.0) as usize)..(b.ceil().max(0.0) as usize).min(n[axis]) {
                    out.joined[base(*r as usize) + k * step[axis]] = true;
                }
            }
        }
        // A few rays are a dent, not a gap.
        if count >= 3 * RAYS * RAYS && widest > 0.0 {
            out.gap = Some(out.gap.map_or(widest, |g| g.max(widest)));
        }
        for (r, row) in &walls {
            for (a, b, _) in row.iter().filter(|g| g.2 && alone(&walls, *r, g.0, g.1)) {
                for k in (a.floor().max(0.0) as usize)..(b.ceil().max(0.0) as usize).min(n[axis]) {
                    out.thin[base(*r as usize) + k * step[axis]] = true;
                }
            }
        }
    }
    out
}

/// The pieces of a part that something holds, and how many are left out. The
/// bricks could not tell two pieces with a narrow gap between them from one.
fn held_pieces(mesh: &TriMesh, held: &Patch, loads: &[Load]) -> Result<(TriMesh, usize)> {
    // Vertices that triangles tie together.
    let mut up: Vec<u32> = (0..mesh.positions.len() as u32).collect();
    fn top(up: &mut [u32], mut i: u32) -> u32 {
        while up[i as usize] != i {
            up[i as usize] = up[up[i as usize] as usize];
            i = up[i as usize];
        }
        i
    }
    for t in &mesh.tris {
        let a = top(&mut up, t[0]);
        for v in &t[1..] {
            let b = top(&mut up, *v);
            up[b as usize] = a;
        }
    }
    struct Shell { volume: f64, low: DVec3, high: DVec3, owner: u32 }
    let mut shells: HashMap<u32, Shell> = HashMap::new();
    let mut of = Vec::with_capacity(mesh.tris.len());
    for t in &mesh.tris {
        let id = top(&mut up, t[0]);
        of.push(id);
        let [a, b, c] = t.map(|i| mesh.p(i));
        let s = shells.entry(id).or_insert(Shell { volume: 0.0, low: DVec3::MAX, high: DVec3::MIN, owner: id });
        s.volume += a.dot(b.cross(c)) / 6.0;
        s.low = s.low.min(a).min(b).min(c);
        s.high = s.high.max(a).max(b).max(c);
    }
    if shells.len() < 2 {
        return Ok((mesh.clone(), 0));
    }
    // A hollow inside is a shell of its own, inside out: it belongs to the
    // smallest piece around it.
    let outer: Vec<(u32, f64, DVec3, DVec3)> = shells.iter().filter(|s| s.1.volume > 0.0).map(|(i, s)| (*i, s.volume, s.low, s.high)).collect();
    for s in shells.values_mut().filter(|s| s.volume <= 0.0) {
        let around = outer.iter().filter(|o| o.2.cmple(s.low + 1e-9).all() && o.3.cmpge(s.high - 1e-9).all());
        if let Some(o) = around.min_by(|a, b| a.1.total_cmp(&b.1)) {
            s.owner = o.0;
        }
    }
    let bits = |t: [DVec3; 3]| t.map(|v| v.to_array().map(f64::to_bits));
    let known: HashMap<_, u32> = mesh.tris.iter().zip(&of).map(|(t, id)| (bits(t.map(|i| mesh.p(i))), shells[id].owner)).collect();
    let owner = |t: &[DVec3; 3]| known.get(&bits(*t)).copied().or_else(|| {
        let middle = (t[0] + t[1] + t[2]) / 3.0;
        let far = |t: &[u32; 3]| distance(middle, t.map(|i| mesh.p(i)));
        let near = (0..mesh.tris.len()).min_by(|a, b| far(&mesh.tris[*a]).total_cmp(&far(&mesh.tris[*b])))?;
        Some(shells[&of[near]].owner)
    });
    let stay: std::collections::HashSet<u32> = held.iter().filter_map(owner).collect();
    for load in loads {
        if let Load::Force { on, .. } | Load::Pressure { on, .. } = load {
            if on.iter().filter_map(owner).any(|o| !stay.contains(&o)) {
                return Err(bad("a pushed face is on a piece that does not hang together with what is held"));
            }
        }
    }
    let tris = mesh.tris.iter().zip(&of).filter(|(_, id)| stay.contains(&shells[*id].owner)).map(|(t, _)| *t).collect();
    let loose = outer.iter().filter(|o| !stay.contains(&o.0)).count();
    Ok((TriMesh { positions: mesh.positions.clone(), tris }, loose))
}

/// Volume, surface and the box around a mesh.
fn sizes(mesh: &TriMesh) -> (f64, f64, DVec3, DVec3) {
    mesh.tris.iter().map(|t| t.map(|i| mesh.p(i))).fold((0.0, 0.0, DVec3::MAX, DVec3::MIN), |s, [a, b, c]| {
        (s.0 + a.dot(b.cross(c)) / 6.0, s.1 + (b - a).cross(c - a).length() / 2.0, s.2.min(a).min(b).min(c), s.3.max(a).max(b).max(c))
    })
}

/// All but one, so that the window keeps moving; fewer for little work.
fn threads(work: usize) -> usize {
    let free = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)).clamp(1, 16);
    free.min(work / 1500 + 1)
}

/// How much of each brick lies in the solid outer walls of the print.
fn wall_share(mesh: &TriMesh, grid: &Grid, wall: f64) -> Vec<f64> {
    let count = grid.places.len();
    let mut near = vec![[f32::INFINITY; 8]; count];
    let chunk = count.div_ceil(threads(count)).max(1);
    std::thread::scope(|scope| {
        for (part, own) in near.chunks_mut(chunk).enumerate() {
            let first = part * chunk;
            let (z0, z1) = (i64::from(grid.places[first][2]), i64::from(grid.places[first + own.len() - 1][2]));
            scope.spawn(move || {
                let half = grid.cell / 4.0;
                for t in &mesh.tris {
                    let t = t.map(|i| mesh.p(i));
                    let (lo, hi) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
                    let reach = DVec3::splat(wall) + grid.cell;
                    let from = ((lo - reach - grid.low) / grid.cell).floor().max(DVec3::ZERO);
                    let to = ((hi + reach - grid.low) / grid.cell).ceil();
                    let to: [i64; 3] = std::array::from_fn(|k| (to[k] as i64).min(grid.n[k] as i64));
                    for z in (from.z as i64).max(z0)..to[2].min(z1 + 1) {
                        for y in from.y as i64..to[1] {
                            for x in from.x as i64..to[0] {
                                let i = grid.brick_at[x as usize + grid.n[0] * (y as usize + grid.n[1] * z as usize)];
                                if i == NONE || (i as usize) < first || i as usize >= first + own.len() {
                                    continue;
                                }
                                let middle = grid.low + grid.cell * (DVec3::new(x as f64, y as f64, z as f64) + 0.5);
                                for (a, best) in own[i as usize - first].iter_mut().enumerate() {
                                    *best = best.min(distance(middle + half * DVec3::from_array(corner(a)), t) as f32);
                                }
                            }
                        }
                    }
                }
            });
        }
    });
    let step = grid.cell.element_sum() / 6.0;
    near.iter().map(|d| d.iter().map(|d| ((wall - f64::from(*d)) / step + 0.5).clamp(0.0, 1.0)).sum::<f64>() / 8.0).collect()
}

// ---------------------------------------------------------------------------
// Solving
// ---------------------------------------------------------------------------

/// The equations on one grid. The multigrid step has a row of them, each
/// with bricks twice as large as the one before.
struct Level {
    grid: Grid,
    /// How stiff each brick is, compared with a full one.
    share: Vec<f64>,
    brick: Brick,
    fixed: Vec<bool>,
    /// One over the diagonal, 0 where nothing can move.
    inverse: Vec<f64>,
    damping: f64,
    /// How many of the finer bricks make one of these, along each axis.
    steps: [usize; 3],
}

impl Level {
    fn new(grid: Grid, share: Vec<f64>, fixed: Vec<bool>, steps: [usize; 3]) -> Level {
        let brick = Brick::new(grid.cell);
        let mut diagonal = vec![0.0; grid.nodes.len() * 3];
        for (c, k) in grid.corners.iter().zip(&share) {
            for (a, n) in c.iter().enumerate() {
                for w in 0..3 {
                    diagonal[*n as usize * 3 + w] += k * brick.stiff[3 * a + w][3 * a + w];
                }
            }
        }
        let inverse: Vec<f64> = diagonal.iter().enumerate().map(|(i, d)| if fixed[i / 3] || *d <= 0.0 { 0.0 } else { 1.0 / d }).collect();
        let mut level = Level { grid, share, brick, fixed, inverse, damping: 0.5, steps };
        // The largest stretch of the scaled equations, by repeated use.
        let mut v: Vec<f64> = level.inverse.iter().enumerate().map(|(i, d)| if *d > 0.0 { ((i * 7919) % 101) as f64 / 50.0 - 1.0 } else { 0.0 }).collect();
        let mut most = 2.0;
        for _ in 0..12 {
            let size = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if size <= 0.0 {
                break;
            }
            v.iter_mut().for_each(|x| *x /= size);
            let mut out = level.pull(&v);
            out.iter_mut().zip(&level.inverse).for_each(|(o, d)| *o *= d);
            most = out.iter().map(|x| x * x).sum::<f64>().sqrt();
            v = out;
        }
        level.damping = 1.33 / (1.15 * most).max(1e-9);
        level
    }

    /// The forces that hold the given movements.
    fn pull(&self, u: &[f64]) -> Vec<f64> {
        let count = self.grid.corners.len();
        let work = threads(count);
        let run = |corners: &[[u32; 8]], share: &[f64]| {
            // Nodes are numbered as the bricks are, so a run of bricks has a run of nodes.
            let low = corners.iter().map(|c| c[0]).min().unwrap_or(0) as usize;
            let high = corners.iter().map(|c| c[7]).max().unwrap_or(0) as usize + 1;
            let mut out = vec![0.0; (high - low) * 3];
            for (c, k) in corners.iter().zip(share) {
                let mut own = [0.0; 24];
                for (a, n) in c.iter().enumerate() {
                    let n = *n as usize * 3;
                    own[3 * a..3 * a + 3].copy_from_slice(&u[n..n + 3]);
                }
                let mut force = [0.0; 24];
                for (v, row) in own.iter().zip(self.brick.stiff.iter()) {
                    let v = v * k;
                    for (f, s) in force.iter_mut().zip(row) {
                        *f += v * s;
                    }
                }
                for (a, n) in c.iter().enumerate() {
                    let n = (*n as usize - low) * 3;
                    for w in 0..3 {
                        out[n + w] += force[3 * a + w];
                    }
                }
            }
            (low, out)
        };
        let pieces: Vec<(usize, Vec<f64>)> = if work == 1 {
            vec![run(&self.grid.corners, &self.share)]
        } else {
            let chunk = count.div_ceil(work);
            std::thread::scope(|scope| {
                let run = &run;
                let all: Vec<_> = self.grid.corners.chunks(chunk).zip(self.share.chunks(chunk)).map(|(c, s)| scope.spawn(move || run(c, s))).collect();
                all.into_iter().filter_map(|t| t.join().ok()).collect()
            })
        };
        let mut out = vec![0.0; u.len()];
        for (low, piece) in pieces {
            out[low * 3..low * 3 + piece.len()].iter_mut().zip(piece).for_each(|(o, p)| *o += p);
        }
        for (n, _) in self.fixed.iter().enumerate().filter(|f| *f.1) {
            out[3 * n..3 * n + 3].fill(0.0);
        }
        out
    }

    /// The same part with bricks twice as large.
    fn coarser(&self) -> Option<Level> {
        let steps = self.grid.n.map(|n| if n >= 2 && (n % 2 == 0 || n > 8) { 2 } else { 1 });
        if steps == [1; 3] {
            return None;
        }
        let n: [usize; 3] = std::array::from_fn(|k| self.grid.n[k].div_ceil(steps[k]));
        let mut sum = vec![0.0; n[0] * n[1] * n[2]];
        for (p, k) in self.grid.places.iter().zip(&self.share) {
            let p: [usize; 3] = std::array::from_fn(|a| p[a] as usize / steps[a]);
            sum[p[0] + n[0] * (p[1] + n[1] * p[2])] += k / steps.iter().product::<usize>() as f64;
        }
        let filled: Vec<bool> = sum.iter().map(|s| *s > 0.0).collect();
        let cell = self.grid.cell * DVec3::from_array(steps.map(|s| s as f64));
        let grid = Grid::new(self.grid.low, cell, n, &filled);
        let share = sum.into_iter().filter(|s| *s > 0.0).collect();
        let mut fixed = vec![false; grid.nodes.len()];
        let at = numbers(&grid);
        for (p, _) in self.grid.nodes.iter().zip(&self.fixed).filter(|f| *f.1) {
            for (q, _) in parents(*p, steps) {
                if let Some(n) = at.get(&q) {
                    fixed[*n as usize] = true;
                }
            }
        }
        Some(Level::new(grid, share, fixed, steps))
    }
}

/// The number of each node by its place.
fn numbers(grid: &Grid) -> HashMap<[u32; 3], u32> {
    grid.nodes.iter().enumerate().map(|(i, p)| (*p, i as u32)).collect()
}

/// The nodes of the next grid around a node of this one, and their weights.
fn parents(p: [u32; 3], steps: [usize; 3]) -> impl Iterator<Item = ([u32; 3], f64)> {
    let odd: [bool; 3] = std::array::from_fn(|k| steps[k] == 2 && p[k] % 2 == 1);
    let base: [u32; 3] = std::array::from_fn(|k| p[k] / steps[k] as u32);
    let weight = odd.iter().filter(|o| **o).fold(1.0, |w, _| w / 2.0);
    (0..8usize).filter(move |a| (0..3).all(|k| a >> k & 1 == 0 || odd[k])).map(move |a| (std::array::from_fn(|k| base[k] + (a >> k & 1) as u32), weight))
}

/// The row of grids, how to go from one to the next, and the last solved
/// outright.
struct Solver {
    levels: Vec<Level>,
    /// For each level but the last: the parents of its nodes.
    up: Vec<Vec<Vec<(u32, f64)>>>,
    /// The lower triangle of the coarsest equations, taken apart.
    root: Vec<Vec<f64>>,
}

impl Solver {
    fn new(first: Level) -> Solver {
        let mut levels = vec![first];
        while levels.len() < 12 && levels[levels.len() - 1].grid.nodes.len() > 350 {
            match levels[levels.len() - 1].coarser() {
                Some(next) => levels.push(next),
                None => break,
            }
        }
        let up = levels.windows(2).map(|w| {
            let at = numbers(&w[1].grid);
            w[0].grid.nodes.iter().map(|p| parents(*p, w[1].steps).filter_map(|(q, k)| at.get(&q).map(|i| (*i, k))).collect()).collect()
        }).collect();
        let last = &levels[levels.len() - 1];
        // Too many equations to take apart: smoothing has to do there.
        let root = if last.inverse.len() <= 3000 { apart(last) } else { Vec::new() };
        Solver { levels, up, root }
    }

    /// One pass from fine to coarse and back: a good guess at the movements
    /// that the given forces cause.
    fn guess(&self, l: usize, force: &[f64]) -> Vec<f64> {
        let level = &self.levels[l];
        let last = l + 1 == self.levels.len();
        if last && !self.root.is_empty() {
            let mut x: Vec<f64> = force.iter().zip(&level.inverse).map(|(f, d)| if *d == 0.0 { 0.0 } else { *f }).collect();
            for i in 0..x.len() {
                let sum: f64 = self.root[i][..i].iter().zip(&x).map(|(a, b)| a * b).sum();
                x[i] = (x[i] - sum) / self.root[i][i];
            }
            for i in (0..x.len()).rev() {
                x[i] /= self.root[i][i];
                let v = x[i];
                x[..i].iter_mut().zip(&self.root[i]).for_each(|(a, b)| *a -= b * v);
            }
            return x;
        }
        let smooth = |x: &mut [f64]| {
            let pulled = level.pull(x);
            for i in 0..x.len() {
                x[i] += level.damping * level.inverse[i] * (force[i] - pulled[i]);
            }
        };
        let mut x: Vec<f64> = force.iter().zip(&level.inverse).map(|(f, d)| level.damping * f * d).collect();
        if last {
            (0..20).for_each(|_| smooth(&mut x));
            return x;
        }
        smooth(&mut x);
        let pulled = level.pull(&x);
        let mut coarse = vec![0.0; self.levels[l + 1].inverse.len()];
        for (n, parents) in self.up[l].iter().enumerate() {
            for (q, k) in parents {
                for w in 0..3 {
                    coarse[*q as usize * 3 + w] += k * (force[3 * n + w] - pulled[3 * n + w]);
                }
            }
        }
        let coarse = self.guess(l + 1, &coarse);
        for (n, parents) in self.up[l].iter().enumerate().filter(|(n, _)| !level.fixed[*n]) {
            for (q, k) in parents {
                for w in 0..3 {
                    x[3 * n + w] += k * coarse[*q as usize * 3 + w];
                }
            }
        }
        smooth(&mut x);
        smooth(&mut x);
        x
    }

    /// The movements that the forces cause, for a modulus of 1. Progress is
    /// told between `from` and `to`.
    fn solve(&self, force: &[f64], watch: &Watch, from: f64, to: f64) -> Result<Vec<f64>> {
        const WANTED: f64 = 1e-7;
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let level = &self.levels[0];
        let mut rest: Vec<f64> = force.iter().zip(&level.inverse).map(|(f, d)| if *d > 0.0 { *f } else { 0.0 }).collect();
        let start = dot(&rest, &rest).sqrt();
        let mut x = vec![0.0; force.len()];
        if start <= 0.0 {
            return Ok(x);
        }
        let mut z = self.guess(0, &rest);
        let mut way = z.clone();
        let mut old = dot(&rest, &z);
        let mut left = 1.0f64;
        for _ in 0..600 {
            watch.check()?;
            let pulled = level.pull(&way);
            let bend = dot(&way, &pulled);
            if !(bend > 0.0 && old.is_finite()) {
                break;
            }
            let step = old / bend;
            let before = rest.clone();
            for i in 0..x.len() {
                x[i] += step * way[i];
                rest[i] -= step * pulled[i];
            }
            left = dot(&rest, &rest).sqrt() / start;
            (watch.progress)(from + (to - from) * (left.ln() / WANTED.ln()).clamp(0.0, 1.0));
            if left < WANTED {
                return Ok(x);
            }
            z = self.guess(0, &rest);
            // The guess is not quite the same each time; this keeps it honest.
            let new = dot(&rest, &z);
            let turn = ((new - dot(&before, &z)) / old).max(0.0);
            old = new;
            way.iter_mut().zip(&z).for_each(|(w, z)| *w = z + turn * *w);
        }
        if left < 1e-4 { Ok(x) } else { Err(bad("the calculation did not settle; hold a larger face, or check that the part has no pieces hanging by a thread")) }
    }
}

/// The equations of a small grid written out and taken apart (Cholesky).
fn apart(level: &Level) -> Vec<Vec<f64>> {
    let size = level.inverse.len();
    let mut full: Vec<Vec<f64>> = (0..size).map(|i| vec![0.0; i + 1]).collect();
    for (c, k) in level.grid.corners.iter().zip(&level.share) {
        for a in 0..24 {
            let i = c[a / 3] as usize * 3 + a % 3;
            for b in 0..24 {
                let j = c[b / 3] as usize * 3 + b % 3;
                if j <= i && level.inverse[i] > 0.0 && level.inverse[j] > 0.0 {
                    full[i][j] += k * level.brick.stiff[a][b];
                }
            }
        }
    }
    for (i, row) in full.iter_mut().enumerate() {
        // A trace of stiffness keeps loose ends from giving no answer.
        row[i] = if level.inverse[i] > 0.0 { row[i] * (1.0 + 1e-9) } else { 1.0 };
    }
    for i in 0..size {
        let (done, rest) = full.split_at_mut(i);
        let row = &mut rest[0];
        for j in 0..i {
            let sum: f64 = row[..j].iter().zip(&done[j][..j]).map(|(a, b)| a * b).sum();
            row[j] = (row[j] - sum) / done[j][j];
        }
        let sum: f64 = row[..i].iter().map(|a| a * a).sum();
        row[i] = (row[i] - sum).max(row[i] * 1e-12).max(1e-300).sqrt();
    }
    full
}

// ---------------------------------------------------------------------------
// The whole question
// ---------------------------------------------------------------------------

/// Points spread over a patch closer than the bricks, with the area each
/// stands for and the way out of the part. The longest side is halved until
/// it is short enough, so a sliver gets a row of points and not a square.
fn spread(patch: &Patch, cell: DVec3) -> Vec<(DVec3, f64, DVec3)> {
    let step = cell.min_element() * 0.85;
    let mut out = Vec::new();
    let mut left = Vec::new();
    for t in patch {
        let normal = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
        left.push(*t);
        while let Some(t) = left.pop() {
            let area = (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0;
            if area <= 0.0 {
                continue;
            }
            let sides = [0, 1, 2].map(|k| (t[(k + 1) % 3] - t[k]).length());
            let k = (0..3).max_by(|a, b| sides[*a].total_cmp(&sides[*b])).unwrap_or(0);
            if sides[k] > step && out.len() + left.len() < 4_000_000 {
                let middle = (t[k] + t[(k + 1) % 3]) / 2.0;
                left.push([t[k], middle, t[(k + 2) % 3]]);
                left.push([middle, t[(k + 1) % 3], t[(k + 2) % 3]]);
            } else {
                out.push(((t[0] + t[1] + t[2]) / 3.0, area, normal));
            }
        }
    }
    out
}

/// The part cut into bricks, with what is held and what pushes.
struct Model {
    level: Level,
    force: Vec<f64>,
    /// Plastic in each brick, mm³.
    plastic: Vec<f64>,
    filled: Vec<f64>,
    /// Nodes of bricks that touch a held face.
    edge: Vec<bool>,
    /// Bricks in walls thinner than two of them.
    thin: Vec<bool>,
    gap: Option<f64>,
    total: DVec3,
}

fn grid_size(size: DVec3, volume: f64, wanted: usize) -> [usize; 3] {
    let mut h = (volume / wanted.max(100) as f64).cbrt();
    loop {
        let n: [usize; 3] = std::array::from_fn(|k| {
            let n = (size[k] / h).round().max(1.0) as usize;
            // Numbers that can be halved a few times make solving quick.
            let even = if n >= 24 { 8 } else if n >= 12 { 4 } else if n >= 4 { 2 } else { 1 };
            n.div_ceil(even) * even
        });
        if n.iter().product::<usize>() <= MOST_PLACES {
            return n;
        }
        h *= 1.1;
    }
}

/// The places that hang together with those in `queue`.
fn joined(filled: &[bool], n: [usize; 3], mut queue: Vec<[u32; 3]>) -> Vec<bool> {
    let mut reached = vec![false; filled.len()];
    while let Some(c) = queue.pop() {
        let at = c[0] as usize + n[0] * (c[1] as usize + n[1] * c[2] as usize);
        if !filled[at] || std::mem::replace(&mut reached[at], true) {
            continue;
        }
        for k in 0..3 {
            for next in [c[k].wrapping_sub(1), c[k] + 1] {
                if (next as usize) < n[k] {
                    let mut c = c;
                    c[k] = next;
                    queue.push(c);
                }
            }
        }
    }
    reached
}

/// `open` leaves out every brick that a narrow gap runs through.
fn build(s: &Setup, mesh: &TriMesh, wanted: usize, open: bool, watch: &Watch) -> Result<Model> {
    let (volume, _, low, high) = sizes(mesh);
    let size = high - low;
    let n = grid_size(size, volume, wanted);
    let cell = size / DVec3::from_array(n.map(|v| v as f64));
    let hits = crossings(mesh, low, cell, n, 2);
    let full = filling(&hits, n);
    watch.check()?;
    // A sliver of material would only make the equations hard to solve.
    let mut filled: Vec<bool> = full.iter().map(|f| *f > 0.04).collect();
    let mut unseen = unseen(mesh, low, cell, n, &filled, hits);
    watch.check()?;
    if open {
        filled.iter_mut().zip(&unseen.joined).for_each(|(f, gone)| *f &= !gone);
        unseen.gap = None;
    }
    let mut grid = Grid::new(low, cell, n, &filled);
    if grid.places.is_empty() {
        return Err(bad("the part is too thin for this calculation"));
    }

    // Only what hangs together with a held face can carry anything.
    let held = spread(&s.held, cell);
    let into = |p: DVec3, out: DVec3| p - out * cell.min_element() * 1e-3;
    let start: Vec<[u32; 3]> = held.iter().filter_map(|(p, _, out)| grid.brick(into(*p, *out))).map(|i| grid.places[i]).collect();
    let reached = joined(&filled, n, start);
    if reached != filled {
        grid = Grid::new(low, cell, n, &reached);
    }
    if grid.places.is_empty() {
        return Err(bad("choose at least one face that is held"));
    }

    let at = |p: &[u32; 3]| p[0] as usize + n[0] * (p[1] as usize + n[1] * p[2] as usize);
    let thin = grid.places.iter().map(|p| unseen.thin[at(p)]).collect();
    let share: Vec<f64> = grid.places.iter().map(|p| f64::from(full[p[0] as usize + n[0] * (p[1] as usize + n[1] * p[2] as usize)]).min(1.0)).collect();
    let infill = s.settings.infill_percent;
    let walls = if infill >= 100.0 { vec![1.0; share.len()] } else { wall_share(mesh, &grid, s.settings.walls_mm) };
    watch.check()?;
    let factor = materials::infill_factor(infill);
    let box_volume = cell.element_product();
    let plastic: Vec<f64> = share.iter().zip(&walls).map(|(f, w)| f * box_volume * (w + (1.0 - w) * (infill / 100.0).min(1.0))).collect();
    // Even an empty inside must not come loose.
    let stiff: Vec<f64> = share.iter().zip(&walls).map(|(f, w)| f * (w + (1.0 - w) * factor).max(1e-4)).collect();

    let mut fixed = vec![false; grid.nodes.len()];
    let mut edge = vec![false; grid.nodes.len()];
    let mut slanted = Vec::new();
    for (p, _, out) in &held {
        let Some(i) = grid.brick(into(*p, *out)) else { continue };
        if out.abs().max_element() < 0.999 {
            slanted.push(i);
        }
        let half = (out.abs() * cell).element_sum() / 2.0 * 1.001;
        for c in grid.corners[i] {
            edge[c as usize] = true;
            if (grid.node(c as usize) - *p).dot(*out).abs() <= half {
                fixed[c as usize] = true;
            }
        }
    }
    // A held face at an angle is held in steps, and each step draws stress:
    // the bricks beside it are as little to be trusted as those at its edge.
    if !slanted.is_empty() {
        let mut beside = vec![false; grid.nodes.len()];
        slanted.iter().flat_map(|i| grid.corners[*i]).for_each(|c| beside[c as usize] = true);
        for c in grid.corners.iter().filter(|c| c.iter().any(|n| beside[*n as usize])) {
            c.iter().for_each(|n| edge[*n as usize] = true);
        }
    }
    let points: Vec<DVec3> = (0..fixed.len()).filter(|i| fixed[*i]).map(|i| grid.node(i)).collect();
    let line = points.iter().map(|p| *p - points[0]).max_by(|a, b| a.length().total_cmp(&b.length())).unwrap_or(DVec3::ZERO);
    if points.iter().all(|p| (*p - points[0]).cross(line).length() < 1e-9 * line.length_squared().max(1e-12)) {
        return Err(bad("the held face is too small: the part would turn about it"));
    }

    let mut force = vec![0.0; grid.nodes.len() * 3];
    let mut total = DVec3::ZERO;
    let mut add = |n: u32, push: DVec3| (0..3).for_each(|w| force[n as usize * 3 + w] += push[w]);
    for load in &s.loads {
        match load {
            Load::Weight { down } => {
                // g/cm³ to N/mm³.
                let pull = down.normalize_or_zero() * s.material.density_g_cm3 * 9.81e-6;
                for (c, v) in grid.corners.iter().zip(&plastic) {
                    c.iter().for_each(|n| add(*n, pull * *v / 8.0));
                    total += pull * *v;
                }
            }
            Load::Force { on, .. } | Load::Pressure { on, .. } => {
                let points = spread(on, cell);
                let whole: f64 = points.iter().map(|p| p.1).sum();
                if whole <= 0.0 {
                    return Err(bad("choose at least one face that is pushed"));
                }
                let mut missed = 0.0;
                for (p, area, out) in points {
                    let push = match load {
                        Load::Force { newton, .. } => *newton * (area / whole),
                        Load::Pressure { mpa, .. } => -out * *mpa * area,
                        Load::Weight { .. } => DVec3::ZERO,
                    };
                    let Some((nodes, weights)) = grid.place(p, -out) else {
                        missed += area;
                        continue;
                    };
                    for (n, k) in nodes.iter().zip(weights) {
                        add(*n, push * k);
                    }
                    total += push;
                }
                if missed > 0.02 * whole {
                    return Err(bad("a pushed face is on a piece that does not hang together with what is held"));
                }
            }
        }
    }
    if force.chunks_exact(3).zip(&fixed).all(|(f, fixed)| *fixed || f.iter().all(|v| *v == 0.0)) {
        return Err(bad("everything that is pushed is held as well, so nothing can move"));
    }
    let level = Level::new(grid, stiff, fixed, [1; 3]);
    Ok(Model { level, force, plastic, filled: share, edge, thin, gap: unseen.gap, total })
}

/// The six stresses at each node, and which nodes belong to bricks that the
/// surface runs through. They do not depend on the modulus.
fn stresses(level: &Level, filled: &[f64], x: &[f64]) -> (Vec<[f64; 6]>, Vec<bool>) {
    let mut sum = vec![[0.0; 6]; level.grid.nodes.len()];
    let mut weight = vec![0.0; sum.len()];
    for (c, f) in level.grid.corners.iter().zip(filled) {
        let mut own = [0.0; 24];
        for (a, n) in c.iter().enumerate() {
            own[3 * a..3 * a + 3].copy_from_slice(&x[*n as usize * 3..*n as usize * 3 + 3]);
        }
        // What a brick with little in it says is the least to be trusted.
        let k = if *f >= 0.5 { *f } else { f * 1e-3 };
        for (a, n) in c.iter().enumerate() {
            weight[*n as usize] += k;
            for q in 0..6 {
                sum[*n as usize][q] += k * level.brick.stress[a][q].iter().zip(own).map(|(s, u)| s * u).sum::<f64>();
            }
        }
    }
    sum.iter_mut().zip(weight).for_each(|(s, w)| s.iter_mut().for_each(|v| *v /= w.max(1e-300)));
    let cut = from_within(level, filled, x, &mut sum);
    (sum, cut)
}

/// This full, a brick tells the stress in its middle as it is.
const FULL: f64 = 0.99;
/// How far around a node full bricks are looked for, in bricks.
const AROUND: i64 = 3;

/// Where the surface runs through the bricks, in a wall at an angle or around
/// a hole, they make steps, and what they say there is too low. Further in
/// they are right: the stress at such a node is the straight continuation of
/// that in the middle of the full bricks around it.
fn from_within(level: &Level, filled: &[f64], x: &[f64], stress: &mut [[f64; 6]]) -> Vec<bool> {
    let grid = &level.grid;
    let mut cut = vec![false; stress.len()];
    for (c, _) in grid.corners.iter().zip(filled).filter(|(_, f)| **f < FULL) {
        c.iter().for_each(|n| cut[*n as usize] = true);
    }
    let nodes: Vec<usize> = (0..cut.len()).filter(|n| cut[*n]).collect();
    if nodes.is_empty() {
        return cut;
    }
    let middle = |brick: usize| {
        let c = &grid.corners[brick];
        let own: [f64; 24] = std::array::from_fn(|i| x[c[i / 3] as usize * 3 + i % 3]);
        std::array::from_fn::<f64, 6, _>(|q| level.brick.stress.iter().map(|s| s[q].iter().zip(own).map(|(s, u)| s * u).sum::<f64>()).sum::<f64>() / 8.0)
    };
    let fitted = |node: usize| -> Option<[f64; 6]> {
        let at = grid.nodes[node].map(i64::from);
        // Weighted least squares for a value and three slopes.
        let (mut left, mut right, mut count) = ([[0.0; 4]; 4], [[0.0; 6]; 4], 0);
        for dz in -AROUND..AROUND {
            for dy in -AROUND..AROUND {
                for dx in -AROUND..AROUND {
                    let p = [at[0] + dx, at[1] + dy, at[2] + dz];
                    if (0..3).any(|k| p[k] < 0 || p[k] >= grid.n[k] as i64) {
                        continue;
                    }
                    let i = grid.brick_at[p[0] as usize + grid.n[0] * (p[1] as usize + grid.n[1] * p[2] as usize)];
                    if i == NONE || filled[i as usize] < FULL {
                        continue;
                    }
                    let d = [dx, dy, dz].map(|v| v as f64 + 0.5);
                    let w = 1.0 / d.iter().map(|v| v * v).sum::<f64>().powi(2);
                    let base = [1.0, d[0], d[1], d[2]];
                    let s = middle(i as usize);
                    for a in 0..4 {
                        for b in 0..4 {
                            left[a][b] += w * base[a] * base[b];
                        }
                        for q in 0..6 {
                            right[a][q] += w * base[a] * s[q];
                        }
                    }
                    count += 1;
                }
            }
        }
        if count < 6 {
            return None;
        }
        // A slope that too few bricks tell stays small.
        let firm = left[0][0] * 1e-3;
        (1..4).for_each(|a| left[a][a] += firm);
        for a in 0..4 {
            let p = left[a][a];
            if p.abs() < 1e-12 {
                return None;
            }
            left[a].iter_mut().for_each(|v| *v /= p);
            right[a].iter_mut().for_each(|v| *v /= p);
            for b in (0..4).filter(|b| *b != a) {
                let f = left[b][a];
                let (row, known) = (left[a], right[a]);
                left[b].iter_mut().zip(row).for_each(|(v, r)| *v -= f * r);
                right[b].iter_mut().zip(known).for_each(|(v, r)| *v -= f * r);
            }
        }
        Some(right[0])
    };
    let chunk = nodes.len().div_ceil(threads(nodes.len())).max(1);
    let found: Vec<Option<[f64; 6]>> = std::thread::scope(|scope| {
        let fitted = &fitted;
        let all: Vec<_> = nodes.chunks(chunk).map(|own| scope.spawn(move || own.iter().map(|n| fitted(*n)).collect::<Vec<_>>())).collect();
        all.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
    });
    for (n, s) in nodes.iter().zip(found) {
        // Around a small hole the stress climbs faster than straight on, and
        // the bricks at its edge show more of it: the higher of the two.
        if let Some(s) = s.filter(|s| von_mises(s) > von_mises(&stress[*n])) {
            stress[*n] = s;
        }
    }
    cut
}

fn von_mises(s: &[f64; 6]) -> f64 {
    let d = (s[0] - s[1]).powi(2) + (s[1] - s[2]).powi(2) + (s[2] - s[0]).powi(2);
    (d / 2.0 + 3.0 * (s[3] * s[3] + s[4] * s[4] + s[5] * s[5])).sqrt()
}

/// What pulls the layers apart and shears them against each other, as one
/// number that can be compared with the strength across them. Pressing them
/// together does no harm.
fn between_layers(s: &[f64; 6], up: Axis) -> f64 {
    let (pull, a, b) = match up {
        Axis::X => (s[0], s[3], s[5]),
        Axis::Y => (s[1], s[3], s[4]),
        Axis::Z => (s[2], s[4], s[5]),
    };
    (pull.max(0.0).powi(2) + 3.0 * (a * a + b * b)).sqrt()
}

fn check(s: &Setup) -> Result<()> {
    s.material.validate().map_err(bad)?;
    let p = &s.settings;
    if !(p.walls_mm.is_finite() && p.walls_mm > 0.0 && (0.0..=100.0).contains(&p.infill_percent)) {
        return Err(bad("the walls must be thicker than 0 and the infill between 0 and 100 percent"));
    }
    if s.held.is_empty() {
        return Err(bad("choose at least one face that is held"));
    }
    if s.loads.is_empty() {
        return Err(bad("choose what pushes: a face, or the part's own weight"));
    }
    let bits = |t: &[DVec3; 3]| t.map(|v| v.to_array().map(f64::to_bits));
    let held: std::collections::HashSet<_> = s.held.iter().map(bits).collect();
    for load in &s.loads {
        let (on, fine) = match load {
            Load::Force { on, newton } => (Some(on), newton.is_finite() && newton.length() > 0.0),
            Load::Pressure { on, mpa } => (Some(on), mpa.is_finite() && *mpa != 0.0),
            Load::Weight { down } => (None, down.is_finite() && down.length() > 0.0),
        };
        if on.is_some_and(Vec::is_empty) {
            return Err(bad("choose at least one face that is pushed"));
        }
        if on.is_some_and(|on| on.iter().any(|t| held.contains(&bits(t)))) {
            return Err(bad("the same face is held as well as pushed; choose another for one of them"));
        }
        if !fine {
            return Err(bad("the force must be greater than 0"));
        }
    }
    Ok(())
}

/// Work out how the part bends and where it is used most.
pub fn study(s: &Setup, watch: &Watch) -> Result<Outcome> {
    study_once(s, false, watch)
}

/// Work it out with the usual bricks, and when that leaves the answer in
/// doubt again: with narrow gaps wide open, which is the worst they can do,
/// and then with the smallest bricks. `target` is the safety asked for.
pub fn study_surely(s: &Setup, target: f64, watch: &Watch) -> Result<Outcome> {
    if s.cells != USUAL_CELLS {
        return settled(study_once(s, false, watch)?, s, target, watch);
    }
    let first = study_once(s, false, &Watch { stop: watch.stop, progress: &|p| (watch.progress)(p * 0.15) })?;
    // Smaller bricks show more stress, not less: what breaks already with
    // large ones needs no second look.
    if first.doubt(target).is_none() || first.weakest.safety < 1.0 {
        return Ok(first);
    }
    // Larger bricks show less stress than there is, so near the limit only
    // the smallest can tell.
    let first = settled(first, s, 1.5 * target, &Watch { stop: watch.stop, progress: &|p| (watch.progress)(0.15 + p * 0.1) })?;
    if first.doubt(target).is_none() {
        return Ok(first);
    }
    let again = Setup { solid: s.solid, material: s.material, settings: s.settings, held: s.held.clone(), loads: s.loads.clone(), cells: MOST_CELLS };
    match study_once(&again, false, &Watch { stop: watch.stop, progress: &|p| (watch.progress)(0.25 + p * 0.65) }) {
        Ok(second) => settled(second, &again, target, &Watch { stop: watch.stop, progress: &|p| (watch.progress)(0.9 + p * 0.1) }),
        // Stopped by the user: that is no answer. Anything else leaves the
        // first one.
        Err(e) if watch.stop.load(std::sync::atomic::Ordering::Relaxed) => Err(e),
        Err(_) => Ok(first),
    }
}

/// Bricks join the two sides of a gap narrower than they are. Taken away,
/// they leave less than there really is: a part that holds even so holds,
/// and the lower numbers are given. One that does not stays in doubt.
fn settled(mut out: Outcome, s: &Setup, enough: f64, watch: &Watch) -> Result<Outcome> {
    let Some(gap) = out.bridged.filter(|_| out.weakest.safety >= enough) else { return Ok(out) };
    let less = match study_once(s, true, watch) {
        Ok(less) => less,
        Err(e) if watch.stop.load(std::sync::atomic::Ordering::Relaxed) => return Err(e),
        // It falls apart, or what is pushed is gone: that says nothing.
        Err(_) => return Ok(out),
    };
    if less.weakest.safety < enough {
        return Ok(out);
    }
    if less.weakest.safety < out.weakest.safety {
        out.weakest = less.weakest;
    }
    out.peaks = [0, 1].map(|i| out.peaks[i].max(less.peaks[i]));
    if less.most_moved > out.most_moved {
        (out.most_moved, out.most_moved_at) = (less.most_moved, less.most_moved_at);
    }
    out.thin_safety = [out.thin_safety, less.thin_safety].into_iter().flatten().reduce(f64::min);
    (out.bridged, out.opened) = (None, Some(gap));
    Ok(out)
}

fn study_once(s: &Setup, open: bool, watch: &Watch) -> Result<Outcome> {
    check(s)?;
    crate::guarded(|| {
        let (mesh, loose) = held_pieces(&s.solid.mesh(), &s.held, &s.loads)?;
        let wanted = s.cells.clamp(500, MOST_CELLS);
        let most = |x: &[f64]| x.chunks_exact(3).map(|u| DVec3::from_slice(u).length()).fold(0.0, f64::max);
        // First with bricks twice as large: the difference says how far the
        // numbers can be trusted.
        let rough_most = if open {
            0.0
        } else {
            let rough = build(s, &mesh, (wanted / 8).max(200), false, watch)?;
            (watch.progress)(0.04);
            most(&Solver::new(rough.level).solve(&rough.force, watch, 0.05, 0.15)?)
        };

        let Model { level, force, plastic, filled, edge, thin, gap, total } = build(s, &mesh, wanted, open, watch)?;
        (watch.progress)(0.25);
        let solver = Solver::new(level);
        let x = solver.solve(&force, watch, 0.3, 0.97)?;
        let level = &solver.levels[0];
        let (sharp, cut) = stresses(level, &filled, &x);
        watch.check()?;

        let strength = s.material.tensile_strength_mpa;
        let across = strength * s.material.layer_adhesion_factor;
        let up = s.settings.layer_direction;
        let stress: Vec<f64> = sharp.iter().map(von_mises).collect();
        let layer: Vec<f64> = sharp.iter().map(|v| between_layers(v, up)).collect();
        let used: Vec<f64> = stress.iter().zip(&layer).map(|(v, l)| (v / strength).max(l / across)).collect();
        let moved: Vec<DVec3> = x.chunks_exact(3).map(|u| DVec3::from_slice(u) / s.material.tensile_modulus_mpa).collect();

        // Nodes that only slivers touch say little about the stress.
        let mut sound = vec![false; used.len()];
        for (c, _) in level.grid.corners.iter().zip(&filled).filter(|(_, f)| **f >= 0.5) {
            c.iter().for_each(|n| sound[*n as usize] = true);
        }
        // A node of a brick the surface runs through may lie outside the part:
        // there the surface itself is looked at.
        struct Spot { at: DVec3, stress: f64, layer: f64, used: f64, edge: bool }
        let node = |i: usize| Spot { at: level.grid.node(i), stress: stress[i], layer: layer[i], used: used[i], edge: edge[i] };
        let mut spots: Vec<Spot> = (0..used.len()).filter(|i| sound[*i] && !cut[*i]).map(node).collect();
        if cut.contains(&true) {
            let skin: Patch = mesh.tris.iter().map(|t| t.map(|i| mesh.p(i))).collect();
            for (p, _, out) in spread(&skin, level.grid.cell) {
                let Some((nodes, weights)) = level.grid.place(p, -out) else { continue };
                let own = nodes.map(|n| n as usize);
                if !own.iter().any(|n| cut[*n]) || !own.iter().all(|n| sound[*n]) {
                    continue;
                }
                let v: [f64; 6] = std::array::from_fn(|q| own.iter().zip(weights).map(|(n, w)| sharp[*n][q] * w).sum());
                let (stress, layer) = (von_mises(&v), between_layers(&v, up));
                spots.push(Spot { at: p, stress, layer, used: (stress / strength).max(layer / across), edge: own.iter().any(|n| edge[*n]) });
            }
        }
        let worst = |take: &dyn Fn(&Spot) -> bool| spots.iter().filter(|s| take(s)).max_by(|a, b| a.used.total_cmp(&b.used));
        let any = node((0..used.len()).max_by(|a, b| used[*a].total_cmp(&used[*b])).unwrap_or(0));
        let anywhere = worst(&|_| true).unwrap_or(&any);
        // Right at a clamp the answer grows without end as bricks get smaller.
        let away = worst(&|s| !s.edge).unwrap_or(anywhere);
        let weakest = Weakest {
            at: away.at,
            stress: away.stress,
            between_layers: away.layer,
            layers: away.layer / across > away.stress / strength * (1.0 + 1e-9),
            safety: 1.0 / away.used.max(1e-12),
        };
        let peak = |of: &dyn Fn(&Spot) -> f64| spots.iter().filter(|s| !s.edge).map(of).fold(of(away), f64::max);
        let peaks = [peak(&|s| s.stress), peak(&|s| s.layer)];
        let (most_used, at_edges) = (away.used, (anywhere.used > 1.25 * away.used).then_some(anywhere.used));
        // In a wall of less than two bricks the bending is spread over the
        // whole height of bricks that are partly empty. By the filling the
        // stress is that much higher.
        let mut thin_used = 0.0f64;
        for ((c, f), _) in level.grid.corners.iter().zip(&filled).zip(&thin).filter(|b| *b.1) {
            let own: [f64; 24] = std::array::from_fn(|i| x[c[i / 3] as usize * 3 + i % 3]);
            for (a, _) in c.iter().enumerate().filter(|(_, n)| !edge[**n as usize]) {
                let v: [f64; 6] = std::array::from_fn(|q| level.brick.stress[a][q].iter().zip(own).map(|(s, u)| s * u).sum());
                thin_used = thin_used.max((von_mises(&v) / strength).max(between_layers(&v, up) / across) / f.max(0.05));
            }
        }
        let furthest = (0..moved.len()).max_by(|a, b| moved[*a].length().total_cmp(&moved[*b].length())).unwrap_or(0);

        let (mut idle, mut all) = (0.0, 0.0);
        for (c, v) in level.grid.corners.iter().zip(&plastic) {
            let mean = c.iter().map(|n| used[*n as usize]).sum::<f64>() / 8.0;
            all += v;
            idle += if mean < IDLE * most_used { *v } else { 0.0 };
        }
        let (volume, surface, ..) = sizes(&mesh);
        let fine_most = most(&x);
        (watch.progress)(1.0);
        let (cell, cells, most_moved_at) = (level.grid.cell, level.grid.places.len(), level.grid.node(furthest));
        let Some(level) = solver.levels.into_iter().next() else { return Err(KernelError::Empty) };
        Ok(Outcome {
            grid: level.grid,
            most_moved: moved[furthest].length(),
            most_moved_at,
            moved,
            stress,
            at_edges,
            used,
            cell,
            cells,
            weakest,
            peaks,
            grid_error: if fine_most > 0.0 { ((fine_most - rough_most) / fine_most).abs() } else { 0.0 },
            idle_share: if all > 0.0 { idle / all } else { 0.0 },
            total_force: total,
            mass_g: all * s.material.density_g_cm3 / 1000.0,
            // Of a plate, twice the volume over the surface is the thickness.
            across_wall: 2.0 * volume / surface.max(1e-9) / cell.max_element(),
            bridged: gap,
            opened: None,
            thin_safety: (thin_used > 0.0).then(|| 1.0 / thin_used),
            loose,
        })
    })
}
