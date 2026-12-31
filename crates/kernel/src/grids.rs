//! Parts of two open storage grids: boards and snaps of openGrid, and the
//! base plates and bins of Gridfinity.
//!
//! openGrid and the Multiconnect head are designs by David D, published
//! under CC BY 4.0 (<https://github.com/openGrid-3D/openGrid-docs>).
//! Gridfinity is a design by Zack Freedman, Voidstar Lab, published under the
//! MIT licence (<https://gridfinity.xyz>). The sizes follow what they
//! publish; the shapes are built here from those numbers.

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::Result;
use crate::components::{at_corners, boxy, disc, pull, rod};
use crate::containers::{bad, block, loft, round_rect};
use crate::mesh::Solid;

/// The size of an openGrid tile.
pub const OPENGRID: f64 = 28.0;
pub const OPENGRID_FULL: f64 = 6.8;
pub const OPENGRID_LITE: f64 = 4.0;
/// The size of a Gridfinity cell, and of one unit of height.
pub const GRIDFINITY: f64 = 42.0;
pub const GRIDFINITY_HEIGHT: f64 = 7.0;

fn cells(columns: u32, rows: u32) -> Result<()> {
    if (1..=20).contains(&columns) && (1..=20).contains(&rows) { Ok(()) } else { bad("`columns` and `rows` are 1 to 20") }
}

/// The middles of the cells along one side.
fn middles(count: u32, pitch: f64) -> impl Iterator<Item = f64> + Clone {
    (0..count).map(move |i| (f64::from(i) - f64::from(count - 1) / 2.0) * pitch)
}

fn everywhere(one: &Manifold, columns: u32, rows: u32, pitch: f64) -> Manifold {
    let line = middles(columns, pitch).map(|x| one.translate(Vec3::new(x, 0.0, 0.0))).collect::<Vec<_>>();
    let line = Manifold::compose(&line);
    Manifold::compose(&middles(rows, pitch).map(|y| line.translate(Vec3::new(0.0, y, 0.0))).collect::<Vec<_>>())
}

/// A square with cut corners: half its width, and half of a straight side.
fn octagon(h: f64, v: f64) -> Vec<[f64; 2]> {
    vec![[h, v], [v, h], [-v, h], [-h, v], [-h, -v], [-v, -h], [v, -h], [h, -v]]
}

/// The opening of a tile of a full board at height `z` from its back.
fn opening(z: f64) -> Vec<[f64; 2]> {
    let z = z.min(OPENGRID_FULL - z).max(0.0);
    let line = |points: &[(f64, f64)]| points.windows(2).find(|p| z <= p[1].0).map_or(points[points.len() - 1].1, |p| p[0].1 + (p[1].1 - p[0].1) * (z - p[0].0) / (p[1].0 - p[0].0));
    let wall = line(&[(0.0, 1.1), (0.4, 1.5), (1.4, 1.5), (2.4, 0.8)]);
    let corner = line(&[(0.0, 4.1698), (1.4, 5.5698)]);
    let h = OPENGRID / 2.0 - wall;
    octagon(h, OPENGRID - corner * 2f64.sqrt() - h)
}

/// An openGrid board, lying on its back.
pub fn opengrid_board(columns: u32, rows: u32, lite: bool, screws: bool) -> Result<Solid> {
    cells(columns, rows)?;
    let from = if lite { OPENGRID_FULL - OPENGRID_LITE } else { 0.0 };
    let mut rings = vec![(-0.5, opening(from))];
    rings.extend([0.0, 0.4, 1.4, 2.4, 4.4, 5.4, 6.4, 6.8].into_iter().filter(|z| *z >= from).map(|z| (z - from, opening(z))));
    if lite {
        rings.insert(1, (0.0, opening(from)));
    }
    let t = OPENGRID_FULL - from;
    rings.push((t + 0.5, opening(OPENGRID_FULL)));
    let (w, d) = (f64::from(columns) * OPENGRID, f64::from(rows) * OPENGRID);
    // The corners of the board are cut off, 4.2 mm along each side.
    let (x, y, c) = (w / 2.0, d / 2.0, 4.2);
    let edge = [(x, y - c), (x - c, y), (c - x, y), (-x, y - c), (-x, c - y), (c - x, -y), (x - c, -y), (x, c - y)];
    let plate = pull(&CrossSection::new(vec![edge.iter().map(|p| Vec2::new(p.0, p.1)).collect()]), 0.0, t);
    let mut board = plate.difference(&everywhere(&loft(&rings)?, columns, rows, OPENGRID));
    // Pockets for the pieces that join two boards, at every seam.
    let pocket = disc(5.2).translate(Vec2::new(0.0, -2.5)).union(&boxy(4.634, 1.6).translate(Vec2::new(0.0, -0.7)));
    let (z0, z1) = if lite { (0.6, 3.0) } else { (2.2, 4.6) };
    let pocket = pull(&pocket, z0, z1);
    let mut cuts = Vec::new();
    for i in 1..columns {
        let at = f64::from(i) * OPENGRID - x;
        cuts.push(pocket.translate(Vec3::new(at, y, 0.0)));
        cuts.push(pocket.rotate(0.0, 0.0, 180.0).translate(Vec3::new(at, -y, 0.0)));
    }
    for i in 1..rows {
        let at = f64::from(i) * OPENGRID - y;
        cuts.push(pocket.rotate(0.0, 0.0, -90.0).translate(Vec3::new(x, at, 0.0)));
        cuts.push(pocket.rotate(0.0, 0.0, 90.0).translate(Vec3::new(-x, at, 0.0)));
    }
    if screws {
        // Where four tiles meet; on small boards there is no such place.
        let hole = rod(4.1, -1.0, t + 1.0).union(&Manifold::cylinder(1.55, 2.05, 3.6, 32).translate(Vec3::new(0.0, 0.0, t - 2.55))).union(&rod(7.2, t - 1.0, t + 1.0));
        let spots = |n: u32| if n < 2 { Vec::new() } else if n < 4 { vec![1] } else { vec![1, n - 1] };
        for i in spots(columns) {
            for k in spots(rows) {
                cuts.push(hole.translate(Vec3::new(f64::from(i) * OPENGRID - x, f64::from(k) * OPENGRID - y, 0.0)));
            }
        }
    }
    if !cuts.is_empty() {
        board = board.difference(&Manifold::compose(&cuts));
    }
    Solid::checked(board)
}

/// The piece that joins two openGrid boards.
pub fn opengrid_joiner() -> Result<Solid> {
    let lobe = |x: f64| disc(5.0).translate(Vec2::new(x, 0.0));
    Solid::checked(pull(&lobe(2.5).union(&lobe(-2.5)).union(&boxy(2.8, 4.5)), 0.0, 2.2))
}

/// Thickness of a snap that fits full and lite boards.
pub const SNAP: f64 = 3.4;

/// An openGrid snap, wall side down. With `head` it carries the Multiconnect
/// head that the slots of holders and containers slide onto.
pub fn opengrid_snap(head: bool) -> Result<Solid> {
    let body = octagon(12.4, 24.8 - 4.8184 - 12.4);
    let wide = octagon(12.4, 24.8 - 3.262743 - 12.4);
    let mut snap = loft(&[(0.0, body.clone()), (SNAP - 1.5, body), (SNAP - 0.4, wide.clone()), (SNAP, wide)])?;
    // The nub that clicks behind the lip of the board, one on each side.
    let nub = loft(&[
        (0.2, vec![[5.4, 12.3], [5.4, 12.4], [-5.4, 12.4], [-5.4, 12.3]]),
        (0.77, vec![[5.4, 12.3], [3.4, 12.8], [-3.4, 12.8], [-5.4, 12.3]]),
        (1.43, vec![[5.4, 12.3], [3.4, 12.8], [-3.4, 12.8], [-5.4, 12.3]]),
        (2.0, vec![[5.4, 12.3], [5.4, 12.4], [-5.4, 12.4], [-5.4, 12.3]]),
    ])?;
    // Slots behind and above it, so that it can give way.
    let slots = block([-6.2, 11.1, -1.0], [6.2, 11.7, 2.8]).union(&block([-6.2, 11.6, 2.2], [6.2, 14.0, 2.6]));
    for i in 0..4 {
        let turn = 90.0 * f64::from(i);
        snap = snap.difference(&slots.rotate(0.0, 0.0, turn)).union(&nub.rotate(0.0, 0.0, turn));
    }
    if head {
        let half = [(0.0, -0.5), (7.5, -0.5), (7.5, 0.5), (10.0, 3.0), (10.0, 4.0), (0.0, 4.0)];
        let cs = CrossSection::new(vec![half.iter().map(|p| Vec2::new(p.0, p.1)).collect()]);
        snap = snap.union(&Manifold::revolve(&cs.to_polygons(), 96, 360.0).translate(Vec3::new(0.0, 0.0, SNAP)));
    }
    Solid::checked(snap)
}

fn cell_ring(size: f64, radius: f64) -> Vec<[f64; 2]> {
    round_rect(size, size, radius, [6; 4])
}

/// A Gridfinity base plate. With `magnets` it gets a floor with holes for
/// magnets of 6 x 2 mm.
pub fn gridfinity_plate(columns: u32, rows: u32, magnets: bool) -> Result<Solid> {
    gridfinity_field(columns, rows, magnets, [0.0; 4])
}

/// The same with plain strips at the left, right, front and back, mm. The
/// middle of the cells is the origin.
pub fn gridfinity_field(columns: u32, rows: u32, magnets: bool, strips: [f64; 4]) -> Result<Solid> {
    cells(columns, rows)?;
    // The top edge between two cells would be sharp as a knife; a quarter
    // of a millimetre is left off.
    let (floor, top) = (if magnets { 3.4 } else { 0.0 }, 4.4);
    let (w, d) = (f64::from(columns) * GRIDFINITY, f64::from(rows) * GRIDFINITY);
    let [left, right, front, back] = strips;
    let middle = Vec3::new((right - left) / 2.0, (back - front) / 2.0, 0.0);
    let (w, d) = (w + left + right, d + front + back);
    let plate = pull(&CrossSection::new(vec![round_rect(w, d, 4.0, [8; 4]).iter().map(|p| Vec2::new(p[0], p[1])).collect()]), 0.0, floor + top).translate(middle);
    let at = |up: f64, x: f64| (floor + up, cell_ring(GRIDFINITY - 2.0 * (2.85 - x), 4.0 - (2.85 - x)));
    let mut rings = vec![at(0.0, 0.0), at(0.7, 0.7), at(2.5, 0.7), at(4.5, 2.7)];
    if !magnets {
        rings.insert(0, (-1.0, cell_ring(GRIDFINITY - 5.7, 1.15)));
    }
    let mut hollow = loft(&rings)?;
    if magnets {
        hollow = hollow.union(&pull(&at_corners(&disc(6.5), 13.0, 13.0), floor - 2.4, floor + 0.1)).union(&rod(16.0, -1.0, floor + 0.1));
    }
    Solid::checked(plate.difference(&everywhere(&hollow, columns, rows, GRIDFINITY)))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bin {
    pub columns: u32,
    pub rows: u32,
    /// In units of 7 mm, with the foot, without the lip.
    pub units: u32,
    pub wall: f64,
    /// Compartments along X and Y.
    pub across: u32,
    pub along: u32,
    /// The edge that the next bin stands in.
    pub lip: bool,
    pub label: bool,
    pub scoop: bool,
    /// Holes in the foot for magnets of 6 x 2 mm.
    pub magnets: bool,
}

impl Bin {
    pub fn size(&self) -> [f64; 3] {
        [f64::from(self.columns) * GRIDFINITY - 0.5, f64::from(self.rows) * GRIDFINITY - 0.5, f64::from(self.units) * GRIDFINITY_HEIGHT]
    }

    /// The bin, and the room inside.
    pub fn build(&self) -> Result<(Solid, [f64; 3])> {
        cells(self.columns, self.rows)?;
        if !(2..=30).contains(&self.units) {
            return bad("`units` is 2 to 30, of 7 mm each");
        }
        if !(0.8..=2.6).contains(&self.wall) {
            return bad("`wall` is 0.8 to 2.6 mm");
        }
        if !(1..=20).contains(&self.across) || !(1..=20).contains(&self.along) {
            return bad("`across` and `along` are 1 to 20 compartments");
        }
        let [w, d, h] = self.size();
        let t = self.wall;
        let (iw, id) = (w - 2.0 * t, d - 2.0 * t);
        let room = |all: f64, n: u32| (all - f64::from(n - 1) * 1.2) / f64::from(n);
        if room(iw, self.across) < 8.0 || room(id, self.along) < 8.0 {
            return bad("the compartments would be narrower than 8 mm: use fewer, or a larger bin");
        }
        let foot = [(0.0, 0.0), (0.8, 0.8), (2.6, 0.8), (4.75, 2.95)].map(|(z, x)| (z, cell_ring(35.6 + 2.0 * x, 0.8 + x)));
        let mut feet = everywhere(&loft(&foot)?, self.columns, self.rows, GRIDFINITY);
        if self.magnets {
            feet = feet.difference(&everywhere(&pull(&at_corners(&disc(6.5), 13.0, 13.0), -1.0, 2.4), self.columns, self.rows, GRIDFINITY));
        }
        // The lip ends 0.35 mm early, where it would be sharp.
        let ring = |inset: f64| round_rect(w - 2.0 * inset, d - 2.0 * inset, (3.75 - inset).max(0.3), [8; 4]);
        let lip = 4.05;
        let top = if self.lip { h + lip } else { h };
        let floor = GRIDFINITY_HEIGHT;
        let mut inner = vec![(floor, ring(t))];
        if self.lip {
            let under = h - 1.2 - (2.6 - t);
            if under > floor + 0.5 && t < 2.55 {
                inner.push((under, ring(t)));
            } else {
                inner[0].1 = ring(2.6);
            }
            inner.extend([(h - 1.2, ring(2.6)), (h, ring(2.6)), (h + 0.7, ring(1.9)), (h + 2.5, ring(1.9)), (h + 4.4, ring(0.0)), (h + 4.6, ring(-0.2))]);
        } else {
            inner.push((h + 1.0, ring(t)));
        }
        let shell = loft(&[(4.7, ring(0.0)), (top, ring(0.0))])?;
        let hollow = loft(&inner)?;
        let mut body = shell.difference(&hollow);
        let mut within = Vec::new();
        let (dx, dy) = (room(iw, self.across) + 1.2, room(id, self.along) + 1.2);
        for i in 1..self.across {
            let x = -iw / 2.0 + dx * f64::from(i) - 0.6;
            within.push(block([x - 0.6, -d, floor - 0.2], [x + 0.6, d, h - 0.4]));
        }
        for i in 1..self.along {
            let y = -id / 2.0 + dy * f64::from(i) - 0.6;
            within.push(block([-w, y - 0.6, floor - 0.2], [w, y + 0.6, h - 0.4]));
        }
        for i in 0..self.along {
            let front = -id / 2.0 + dy * f64::from(i);
            let deep = dy - 1.2;
            let top = h - 0.4;
            let bar = |pts: [[f64; 2]; 3]| crate::containers::along(&CrossSection::new(vec![crate::profile::ccw(pts.iter().map(|p| Vec2::new(p[0], p[1])).collect())]), 2.0 * w);
            if self.scoop {
                let s = (deep / 2.0).min((top - floor) * 0.6);
                within.push(bar([[front - 0.3, floor - 0.3], [front + s, floor - 0.3], [front - 0.3, floor + s]]));
            }
            if self.label {
                let s = (deep / 2.0).min(12.0).min(top - floor - 1.5);
                let back = front + deep + 0.3;
                within.push(bar([[back, top], [back - s, top], [back, top - s]]).union(&block([-w, back - s, top - 1.2], [w, back, top])));
            }
        }
        if let Some(all) = within.into_iter().reduce(|a, b| a.union(&b)) {
            body = body.union(&all.intersection(&loft(&[(floor - 0.3, ring(t * 0.6)), (h, ring(t * 0.6))])?));
        }
        Ok((Solid::checked(body.union(&feet))?, [iw, id, h - floor]))
    }
}
