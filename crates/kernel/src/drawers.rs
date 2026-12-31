//! A drawer filled with bins, or with a Gridfinity base from edge to edge.
//!
//! The bins of a drawer are rectangles that share walls. Moving a wall
//! changes the bins on both sides of it, so the drawer stays full.

use crate::containers::{Container, Lid, Mount, Outline};
use crate::KernelError;
use crate::grids::{GRIDFINITY, gridfinity_field};
use crate::mesh::Solid;
use crate::Result;

/// Bins are at least this wide, mm.
pub const LEAST: f64 = 20.0;
/// The most bins in one drawer.
pub const MOST: usize = 100;
/// Two edges closer than this are the same edge.
const SAME: f64 = 0.01;

fn bad(s: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(s.into())
}

/// Bins in a drawer, each as [x, y, width, depth] from the front left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub width: f64,
    pub depth: f64,
    pub bins: Vec<[f64; 4]>,
}

/// A wall that can be moved: the bins that end at it and those that begin.
#[derive(Clone, Debug, PartialEq)]
pub struct Wall {
    /// 0: it moves along X, 1: along Y.
    pub axis: usize,
    pub at: f64,
    /// Where it begins and ends, along the other axis.
    pub from: f64,
    pub to: f64,
    pub before: Vec<usize>,
    pub after: Vec<usize>,
}

impl Layout {
    /// Bins of the same size, in columns and rows.
    pub fn even(width: f64, depth: f64, columns: u32, rows: u32) -> Layout {
        let (w, d) = (width / f64::from(columns.max(1)), depth / f64::from(rows.max(1)));
        let bins = (0..rows.max(1)).flat_map(|r| (0..columns.max(1)).map(move |c| [f64::from(c) * w, f64::from(r) * d, w, d])).collect();
        Layout { width, depth, bins }
    }

    pub fn check(&self) -> Result<()> {
        for (name, v) in [("width", self.width), ("depth", self.depth)] {
            if !(LEAST * 2.0..=2000.0).contains(&v) {
                return Err(bad(format!("`{name}` of the drawer is {} to 2000 mm", LEAST * 2.0)));
            }
        }
        if self.bins.is_empty() || self.bins.len() > MOST {
            return Err(bad(format!("`bins` are 1 to {MOST}")));
        }
        for (i, b) in self.bins.iter().enumerate() {
            let n = i + 1;
            if b.iter().any(|v| !v.is_finite()) || b[2] < LEAST - SAME || b[3] < LEAST - SAME {
                return Err(bad(format!("`bins`: bin {n} is smaller than {LEAST} mm")));
            }
            if b[0] < -SAME || b[1] < -SAME || b[0] + b[2] > self.width + SAME || b[1] + b[3] > self.depth + SAME {
                return Err(bad(format!("`bins`: bin {n} reaches out of the drawer")));
            }
            for (j, o) in self.bins[..i].iter().enumerate() {
                let over = |a: usize| (b[a] + b[a + 2]).min(o[a] + o[a + 2]) - b[a].max(o[a]);
                if over(0) > SAME && over(1) > SAME {
                    return Err(bad(format!("`bins`: bins {} and {n} overlap", j + 1)));
                }
            }
        }
        Ok(())
    }

    /// Every wall between bins.
    pub fn walls(&self) -> Vec<Wall> {
        let mut walls = Vec::new();
        for axis in 0..2 {
            let across = 1 - axis;
            let (starts, ends) = (|i: usize| self.bins[i][axis], |i: usize| self.bins[i][axis] + self.bins[i][axis + 2]);
            let meet = |i: usize, j: usize| {
                let (a, b) = (self.bins[i], self.bins[j]);
                (ends(i) - starts(j)).abs() < SAME && (a[across] + a[across + 2]).min(b[across] + b[across + 2]) - a[across].max(b[across]) > SAME
            };
            let mut done = vec![false; self.bins.len()];
            for first in 0..self.bins.len() {
                if done[first] {
                    continue;
                }
                let (mut before, mut after) = (vec![first], Vec::new());
                // Everything that must move along, on both sides in turn.
                loop {
                    let more: Vec<usize> = (0..self.bins.len()).filter(|j| !after.contains(j) && before.iter().any(|i| meet(*i, *j))).collect();
                    after.extend(&more);
                    let back: Vec<usize> = (0..self.bins.len()).filter(|i| !before.contains(i) && after.iter().any(|j| meet(*i, *j))).collect();
                    before.extend(&back);
                    if more.is_empty() && back.is_empty() {
                        break;
                    }
                }
                before.iter().for_each(|i| done[*i] = true);
                if after.is_empty() {
                    continue;
                }
                let all = || before.iter().chain(&after).map(|i| self.bins[*i]);
                walls.push(Wall {
                    axis,
                    at: ends(first),
                    from: all().map(|b| b[across]).fold(f64::MAX, f64::min),
                    to: all().map(|b| b[across] + b[across + 2]).fold(f64::MIN, f64::max),
                    before,
                    after,
                });
            }
        }
        walls
    }

    /// How far a wall can go before a bin gets too small.
    pub fn room(&self, wall: &Wall) -> (f64, f64) {
        let a = wall.axis;
        let from = wall.before.iter().map(|i| self.bins[*i][a] + LEAST).fold(f64::MIN, f64::max);
        let to = wall.after.iter().map(|i| self.bins[*i][a] + self.bins[*i][a + 2] - LEAST).fold(f64::MAX, f64::min);
        (from, to.max(from))
    }

    /// Move a wall, as far as there is room.
    pub fn slide(&mut self, wall: &Wall, to: f64) {
        let (from, most) = self.room(wall);
        let (a, to) = (wall.axis, to.clamp(from, most));
        for i in &wall.before {
            self.bins[*i][a + 2] = to - self.bins[*i][a];
        }
        for i in &wall.after {
            let end = self.bins[*i][a] + self.bins[*i][a + 2];
            self.bins[*i][a] = to;
            self.bins[*i][a + 2] = end - to;
        }
    }

    /// Give a bin a width (axis 0) or depth (axis 1), by moving the wall
    /// behind it, or the one before it at the edge of the drawer.
    pub fn resize(&mut self, bin: usize, axis: usize, size: f64) {
        let walls = self.walls();
        let b = self.bins[bin];
        if let Some(w) = walls.iter().find(|w| w.axis == axis && w.before.contains(&bin)) {
            self.slide(w, b[axis] + size);
        } else if let Some(w) = walls.iter().find(|w| w.axis == axis && w.after.contains(&bin)) {
            self.slide(w, b[axis] + b[axis + 2] - size);
        }
    }

    /// Whether a bin is large enough to become two.
    pub fn can_split(&self, bin: usize, axis: usize) -> bool {
        self.bins.len() < MOST && self.bins.get(bin).is_some_and(|b| b[axis + 2] >= 2.0 * LEAST)
    }

    /// Put a wall through the middle of a bin.
    pub fn split(&mut self, bin: usize, axis: usize) -> bool {
        if !self.can_split(bin, axis) {
            return false;
        }
        let half = self.bins[bin][axis + 2] / 2.0;
        let mut other = self.bins[bin];
        self.bins[bin][axis + 2] = half;
        other[axis] += half;
        other[axis + 2] = half;
        self.bins.insert(bin + 1, other);
        true
    }

    /// The rectangle that these bins make together, if they do.
    pub fn joined(&self, bins: &[usize]) -> Option<[f64; 4]> {
        let of: Vec<_> = bins.iter().filter_map(|i| self.bins.get(*i)).collect();
        if of.len() < 2 {
            return None;
        }
        let least = |a: usize| of.iter().map(|b| b[a]).fold(f64::MAX, f64::min);
        let most = |a: usize| of.iter().map(|b| b[a] + b[a + 2]).fold(f64::MIN, f64::max);
        let all = [least(0), least(1), most(0) - least(0), most(1) - least(1)];
        let area: f64 = of.iter().map(|b| b[2] * b[3]).sum();
        ((all[2] * all[3] - area).abs() < 1.0).then_some(all)
    }

    /// Take the walls between bins away. Returns the place of the new bin.
    pub fn merge(&mut self, bins: &[usize]) -> Option<usize> {
        let all = self.joined(bins)?;
        let first = *bins.iter().min()?;
        self.bins[first] = all;
        let mut n = 0;
        self.bins.retain(|_| {
            n += 1;
            n - 1 == first || !bins.contains(&(n - 1))
        });
        Some(first)
    }

    /// The same bins in a drawer of another size.
    pub fn fitted(&self, width: f64, depth: f64) -> Layout {
        let (x, y) = (width / self.width.max(1.0), depth / self.depth.max(1.0));
        Layout { width, depth, bins: self.bins.iter().map(|b| [b[0] * x, b[1] * y, b[2] * x, b[3] * y]).collect() }
    }
}

/// What the bins of a drawer have in common.
#[derive(Clone, Debug, PartialEq)]
pub struct Bins {
    pub height: f64,
    pub wall: f64,
    pub radius: f64,
    /// Left free around each bin, mm.
    pub gap: f64,
    pub scoop: bool,
    pub label: bool,
}

/// A piece in the drawer, whose middle is the origin.
pub struct Placed {
    pub solid: Solid,
    pub at: [f64; 2],
    pub size: [f64; 2],
    /// Room inside a bin.
    pub inside: [f64; 3],
}

/// Build the bins. Those of the same size are worked out once.
pub fn bins(layout: &Layout, of: &Bins) -> Result<Vec<Placed>> {
    layout.check()?;
    if !(0.0..=5.0).contains(&of.gap) {
        return Err(bad("`gap` is 0 to 5 mm"));
    }
    let mut made: Vec<([f64; 2], Solid, [f64; 3])> = Vec::new();
    let mut out = Vec::new();
    for b in &layout.bins {
        let size = [b[2] - 2.0 * of.gap, b[3] - 2.0 * of.gap];
        let known = made.iter().position(|m| (m.0[0] - size[0]).abs() < SAME && (m.0[1] - size[1]).abs() < SAME);
        let i = match known {
            Some(i) => i,
            None => {
                let one = Container {
                    outline: Outline::Rect,
                    width: size[0],
                    depth: size[1],
                    height: of.height,
                    wall: of.wall,
                    radius: of.radius.min(size[0].min(size[1]) / 2.0 - of.wall - 1.0).max(0.0),
                    lid: Lid::None,
                    columns: 1,
                    rows: 1,
                    stack: false,
                    scoop: of.scoop,
                    label: of.label,
                    front: 0.0,
                    mount: Mount::Loose,
                    gap: 0.2,
                }
                .build()?;
                made.push((size, one.body, one.inside));
                made.len() - 1
            }
        };
        let (_, solid, inside) = &made[i];
        out.push(Placed { solid: solid.clone(), at: [b[0] + b[2] / 2.0 - layout.width / 2.0, b[1] + b[3] / 2.0 - layout.depth / 2.0], size, inside: *inside });
    }
    Ok(out)
}

/// A Gridfinity base from edge to edge of a drawer.
#[derive(Clone, Debug, PartialEq)]
pub struct Base {
    pub width: f64,
    pub depth: f64,
    /// Left free to each side of the drawer, mm.
    pub gap: f64,
    pub magnets: bool,
    /// Fill what is left over with plain strips.
    pub strips: bool,
    /// The cells stand in the middle; otherwise at the front left.
    pub middle: bool,
    /// What the printer has room for, mm.
    pub room: [f64; 2],
}

/// The plates, how many cells there are, and how wide the strips are at the
/// left, right, front and back.
pub struct Floor {
    pub plates: Vec<Placed>,
    pub cells: [u32; 2],
    pub strips: [f64; 4],
}

/// The least a printer must have room for: a cell and the widest strip.
pub const LEAST_ROOM: f64 = 90.0;

impl Base {
    pub fn build(&self) -> Result<Floor> {
        if !(0.0..=5.0).contains(&self.gap) {
            return Err(bad("`gap` is 0 to 5 mm"));
        }
        if self.room.iter().any(|r| !r.is_finite() || *r < LEAST_ROOM - 6.0) {
            return Err(bad(format!("`printer` is at least {LEAST_ROOM} mm each way")));
        }
        let mut cells = [0; 2];
        let mut spare = [0.0; 2];
        for (a, (name, all)) in [("width", self.width), ("depth", self.depth)].into_iter().enumerate() {
            let free = all - 2.0 * self.gap;
            if !(free >= GRIDFINITY && all <= 2000.0) {
                return Err(bad(format!("`{name}` is {} to 2000 mm: a cell is {GRIDFINITY} mm", (GRIDFINITY + 2.0 * self.gap).ceil())));
            }
            cells[a] = (free / GRIDFINITY + 1e-9).floor() as u32;
            spare[a] = free - f64::from(cells[a]) * GRIDFINITY;
        }
        if cells[0] * cells[1] > 900 {
            return Err(bad("the drawer is too large: at most 900 cells"));
        }
        let ends = |a: usize| {
            if !self.strips {
                [0.0; 2]
            } else if self.middle {
                [spare[a] / 2.0; 2]
            } else {
                [0.0, spare[a]]
            }
        };
        let (sx, sy) = (ends(0), ends(1));
        let (columns, rows) = (shares(cells[0], sx, self.room[0]), shares(cells[1], sy, self.room[1]));
        let edge = |a: usize| -(f64::from(cells[a]) * GRIDFINITY) / 2.0 + if self.strips && !self.middle { -spare[a] / 2.0 } else { 0.0 };
        let mut plates: Vec<Placed> = Vec::new();
        let mut known: Vec<([u32; 2], [f64; 4], Solid)> = Vec::new();
        let mut row0 = 0;
        for (r, n) in rows.iter().enumerate() {
            let mut col0 = 0;
            for (c, m) in columns.iter().enumerate() {
                let strips = [
                    if c == 0 { sx[0] } else { 0.0 },
                    if c + 1 == columns.len() { sx[1] } else { 0.0 },
                    if r == 0 { sy[0] } else { 0.0 },
                    if r + 1 == rows.len() { sy[1] } else { 0.0 },
                ];
                let solid = match known.iter().find(|k| k.0 == [*m, *n] && k.1 == strips) {
                    Some(k) => k.2.clone(),
                    None => {
                        let s = gridfinity_field(*m, *n, self.magnets, strips)?;
                        known.push(([*m, *n], strips, s.clone()));
                        s
                    }
                };
                let at = [edge(0) + (f64::from(col0) + f64::from(*m) / 2.0) * GRIDFINITY, edge(1) + (f64::from(row0) + f64::from(*n) / 2.0) * GRIDFINITY];
                let size = [f64::from(*m) * GRIDFINITY + strips[0] + strips[1], f64::from(*n) * GRIDFINITY + strips[2] + strips[3]];
                plates.push(Placed { solid, at, size, inside: [0.0; 3] });
                col0 += m;
            }
            row0 += n;
        }
        Ok(Floor { plates, cells, strips: [sx[0], sx[1], sy[0], sy[1]] })
    }
}

/// Cells for each plate along one side, as evenly as the printer allows.
fn shares(cells: u32, ends: [f64; 2], room: f64) -> Vec<u32> {
    for plates in 1..=cells {
        let list: Vec<u32> = (0..plates).map(|i| cells * (i + 1) / plates - cells * i / plates).collect();
        let fits = list.iter().enumerate().all(|(i, n)| {
            let strip = if i == 0 { ends[0] } else { 0.0 } + if i + 1 == list.len() { ends[1] } else { 0.0 };
            *n <= 20 && f64::from(*n) * GRIDFINITY + strip <= room + 1e-6
        });
        if fits {
            return list;
        }
    }
    vec![1; cells as usize]
}
