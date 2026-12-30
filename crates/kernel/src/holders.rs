//! Things that hold other things: hooks, pegs, racks, pockets, rings,
//! cradles, housings for instruments and channels for light strips.
//!
//! Each is built the way it prints without supports, on Z = 0.

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::Result;
use crate::components::{boxy, circle_of, disc, pull, rod, rounded};
use crate::containers::{Mount, along, bad, block, check, r};
use crate::mesh::Solid;
use crate::profile::{Profile, ccw};

#[derive(Clone, Debug, PartialEq)]
pub enum Holder {
    /// A round hook; `size` is the room inside it.
    Hook { size: f64, width: f64, thick: f64 },
    /// Straight arms with a raised tip, side by side.
    Pegs { count: u32, gap: f64, reach: f64, width: f64, thick: f64, lip: f64 },
    /// A shelf with holes; `slot` opens each hole to the front.
    Rack { hole: f64, count: u32, rows: u32, thick: f64, slot: f64, spacing: f64 },
    /// A block with pockets, `size` across.
    Pockets { size: f64, hex: bool, depth: f64, count: u32, rows: u32, spacing: f64 },
    /// A ring; `ledge` keeps things from falling through, `mouth` opens the
    /// front.
    Ring { size: f64, height: f64, wall: f64, ledge: f64, mouth: f64 },
    /// A pocket open at the top for a device; with `border` the front is a
    /// window with a frame that wide.
    Cradle { size: [f64; 3], wall: f64, border: f64, cable: f64 },
    /// A box with a hole in its face for a gauge or a display; `round` is
    /// the diameter, or 0 for a rectangle.
    Housing { round: f64, opening: [f64; 2], frame: f64, depth: f64, wall: f64 },
}

fn poly(points: &[(f64, f64)]) -> CrossSection {
    CrossSection::new(vec![ccw(points.iter().map(|p| Vec2::new(p.0, p.1)).collect())])
}

/// The back with what holds it to the wall cut out. Its front is at
/// Y = -thickness.
fn back(mount: Mount, w: f64, h: f64) -> Manifold {
    let t = mount.thickness();
    block([-w / 2.0, -t, 0.0], [w / 2.0, 0.0, h])
}

fn count_in(name: &str, n: u32, most: u32) -> Result<()> {
    if (1..=most).contains(&n) { Ok(()) } else { bad(format!("`{name}` is 1 to {most}")) }
}

impl Holder {
    /// Build it. `gap` is the space around what is held, mm per side.
    pub fn build(&self, mount: Mount, gap: f64) -> Result<Solid> {
        check("clearance", gap, 0.0, 2.0)?;
        let t = mount.thickness();
        let (least_w, least_h) = mount.least();
        let mounted = mount != Mount::Loose;
        // The cut goes in last, so that nothing fills it again.
        // `reach` is how far from the wall the body stands in front of the
        // screws, so that they can still be driven in; 0 when nothing does.
        let hang = |body: Manifold, w: f64, h: f64, reach: f64| -> Result<Manifold> { Ok(match mount.cutter_through(w, h, reach)? {
            Some(cut) => body.difference(&cut),
            None => body,
        }) };
        let made = match *self {
            Holder::Hook { size, width, thick } => {
                check("size", size, 4.0, 200.0)?;
                check("thickness", thick, 2.0, 30.0)?;
                check("width", width, 5.0, 200.0)?;
                let width = width.max(least_w);
                let ring = size / 2.0 + thick / 2.0;
                let (cu, cz) = (-t - size / 2.0, size / 2.0 + thick);
                let mut path: Vec<[f64; 2]> = (0..=24).map(|i| {
                    let a = std::f64::consts::PI * f64::from(i) / 24.0;
                    [cu + ring * a.cos(), cz - ring * a.sin()]
                }).collect();
                path.insert(0, [cu + ring, cz + 1.0]);
                let tip = [cu - ring, cz + size * 0.3];
                path.push(tip);
                let arm = Profile::Path { points: path, width: thick, closed: false }.section(48)?;
                let height = (cz + size / 2.0 + 18.0).max(least_h + 6.0);
                let plate = boxy(t, height).translate(Vec2::new(-t / 2.0, height / 2.0));
                // Filled in where the arm leaves the back.
                let foot = poly(&[(-t + 0.5, 0.0), (-t - size / 2.0, 0.0), (-t - size / 2.0, thick * 0.6), (-t + 0.5, cz)]);
                let foot = foot.difference(&disc(size).translate(Vec2::new(cu, cz)));
                let section = plate.union(&arm).union(&disc(thick).translate(Vec2::new(tip[0], tip[1]))).union(&foot);
                // On its side, so that no layer line crosses the arm.
                hang(along(&section, width), width, height, 0.0)?.rotate(0.0, 90.0, 0.0)
            }
            Holder::Pegs { count, gap: apart, reach, width, thick, lip } => {
                count_in("count", count, 12)?;
                check("reach", reach, 8.0, 250.0)?;
                check("width", width, 3.0, 60.0)?;
                check("thickness", thick, 3.0, 40.0)?;
                check("lip", lip, 0.0, 40.0)?;
                if count > 1 {
                    check("gap", apart, 2.0, 300.0)?;
                }
                let step = width + apart;
                let all = width + step * f64::from(count - 1);
                let w = (all + 8.0).max(least_w);
                let h = (thick + 24.0).max(least_h + 4.0);
                let end = -t - reach;
                let g = (reach / 3.0).min(8.0);
                let nose = 3.0f64.min(reach / 4.0);
                let mut side = vec![(-t + 0.5, 0.0), (end, 0.0)];
                if lip > 0.0 {
                    side.extend([(end, thick + lip), (end + nose, thick + lip), (end + nose + lip.min(reach / 4.0), thick)]);
                } else {
                    side.push((end, thick));
                }
                side.extend([(-t - g, thick), (-t, thick + g), (-t + 0.5, thick + g)]);
                let arm = along(&poly(&side), width);
                let arms = (0..count).map(|i| arm.translate(Vec3::new(step * (f64::from(i) - f64::from(count - 1) / 2.0), 0.0, 0.0)));
                hang(arms.fold(back(mount, w, h), |a, b| a.union(&b)), w, h, 0.0)?
            }
            Holder::Rack { hole, count, rows, thick, slot, spacing } => {
                count_in("count", count, 30)?;
                count_in("rows", rows, 8)?;
                check("size", hole, 2.0, 120.0)?;
                check("thickness", thick, 3.0, 40.0)?;
                check("spacing", spacing, 1.6, 60.0)?;
                let d = hole + 2.0 * gap;
                if slot > 0.0 {
                    check("slot", slot, 1.0, d)?;
                    if rows > 1 {
                        return bad("holes that are open at the front need one row: set `rows` to 1, or `slot` to 0");
                    }
                }
                let step = d + spacing;
                let w = (f64::from(count) * step + spacing + 6.0).max(least_w);
                let deep = f64::from(rows) * step + spacing;
                let h = (thick + 25.0).max(least_h + 4.0);
                let mut shelf = back(mount, w, h).union(&block([-w / 2.0, -t - deep, 0.0], [w / 2.0, -t + 0.5, thick]));
                // A rib at each end keeps the shelf from bending down.
                let s = (h - thick - 1.0).min(deep * 0.8);
                let rib = along(&poly(&[(-t + 0.5, thick - 0.5), (-t - s, thick - 0.5), (-t - s, thick), (-t, thick + s), (-t + 0.5, thick + s)]), 2.4);
                for side in [-1.0, 1.0] {
                    shelf = shelf.union(&rib.translate(Vec3::new(side * (w / 2.0 - 1.2), 0.0, 0.0)));
                }
                let mut one = rod(d, -1.0, thick + 1.0);
                if slot > 0.0 {
                    one = one.union(&block([-slot / 2.0, -step, -1.0], [slot / 2.0, 0.0, thick + 1.0]));
                }
                for row in 0..rows {
                    for i in 0..count {
                        let x = step * (f64::from(i) - f64::from(count - 1) / 2.0);
                        let y = -t - spacing - d / 2.0 - step * f64::from(row);
                        shelf = shelf.difference(&one.translate(Vec3::new(x, y, 0.0)));
                    }
                }
                hang(shelf, w, h, 0.0)?
            }
            Holder::Pockets { size, hex, depth, count, rows, spacing } => {
                count_in("count", count, 30)?;
                count_in("rows", rows, 20)?;
                check("size", size, 2.0, 120.0)?;
                check("depth", depth, 2.0, 200.0)?;
                check("spacing", spacing, 0.8, 60.0)?;
                let d = size + 2.0 * gap;
                let floor = 2.0;
                let wide = if hex { d / (std::f64::consts::PI / 6.0).cos() } else { d };
                let (sx, sy) = (wide + spacing, d + spacing);
                let (w, deep) = ((f64::from(count) * sx + spacing).max(least_w), f64::from(rows) * sy + spacing);
                let tall = depth + floor;
                let h = if mounted { tall.max(least_h) } else { tall };
                let middle = -t - deep / 2.0;
                let around = if mounted {
                    back(mount, w, h).union(&block([-w / 2.0, -t - deep, 0.0], [w / 2.0, -t + 0.5, tall]))
                } else {
                    pull(&rounded(w, deep, 2.0f64.min(spacing)), 0.0, tall).translate(Vec3::new(0.0, middle, 0.0))
                };
                let hole = if hex { CrossSection::circle(wide / 2.0, 6) } else { disc(d) };
                let hole = pull(&hole, floor, tall + 1.0);
                let mut cuts = Vec::new();
                for row in 0..rows {
                    for i in 0..count {
                        cuts.push(hole.translate(Vec3::new(sx * (f64::from(i) - f64::from(count - 1) / 2.0), middle + sy * (f64::from(row) - f64::from(rows - 1) / 2.0), 0.0)));
                    }
                }
                hang(around.difference(&Manifold::compose(&cuts)), w, h, t + deep)?
            }
            Holder::Ring { size, height, wall, ledge, mouth } => {
                check("size", size, 5.0, 300.0)?;
                check("height", height, 4.0, 200.0)?;
                check("wall", wall, 1.2, 15.0)?;
                check("ledge", ledge, 0.0, size / 2.0 - 1.0)?;
                check("mouth", mouth, 0.0, size * 0.95)?;
                let d = size + 2.0 * gap;
                let out = d + 2.0 * wall;
                let y = -t - out / 2.0 + wall * 0.5;
                let w = (out * 0.6).max(least_w).max(12.0);
                let h = height.max(least_h);
                let mut ring = rod(out, 0.0, height).translate(Vec3::new(0.0, y, 0.0));
                ring = ring.union(&back(mount, w, h)).union(&block([-(w.min(out * 0.6)) / 2.0, y, 0.0], [w.min(out * 0.6) / 2.0, -t + 0.5, height]));
                let bore = rod(d, if ledge > 0.0 { 2.0 } else { -1.0 }, h + 1.0).translate(Vec3::new(0.0, y, 0.0));
                ring = ring.difference(&bore);
                if ledge > 0.0 {
                    ring = ring.difference(&rod(size - 2.0 * ledge, -1.0, 3.0).translate(Vec3::new(0.0, y, 0.0)));
                }
                if mouth > 0.0 {
                    // Widens outwards, so that a tube finds its way in.
                    let gate = poly(&[(-mouth / 2.0, 0.0), (-mouth / 2.0, -d / 2.0), (-mouth / 2.0 - wall, -out / 2.0 - 1.0), (mouth / 2.0 + wall, -out / 2.0 - 1.0), (mouth / 2.0, -d / 2.0), (mouth / 2.0, 0.0)]);
                    ring = ring.difference(&pull(&gate, -1.0, h + 1.0).translate(Vec3::new(0.0, y, 0.0)));
                }
                hang(ring, w, h, t + out - wall * 0.5)?
            }
            Holder::Cradle { size: [w, d, h], wall, border, cable } => {
                check("width", w, 8.0, 500.0)?;
                check("depth", d, 3.0, 300.0)?;
                check("height", h, 10.0, 500.0)?;
                check("wall", wall, 1.2, 10.0)?;
                check("border", border, 0.0, w.min(h * 2.0) / 2.0 - 2.0)?;
                check("cable", cable, 0.0, w - 2.0)?;
                let (iw, id) = (w + 2.0 * gap, d + 2.0 * gap);
                let ow = (iw + 2.0 * wall).max(least_w);
                let tall = h + wall;
                let bh = tall.max(least_h);
                let front = -t - id - wall;
                let mut body = back(mount, ow, bh).union(&block([-ow / 2.0, front, 0.0], [ow / 2.0, -t + 0.5, tall]));
                body = body.difference(&block([-iw / 2.0, -t - id, wall], [iw / 2.0, -t, bh + 1.0]));
                if border > 0.0 {
                    body = body.difference(&block([border - w / 2.0, front - 1.0, wall + border], [w / 2.0 - border, -t - id + 0.5, tall + 1.0]));
                }
                if cable > 0.0 {
                    body = body.difference(&block([-cable / 2.0, front - 1.0, -1.0], [cable / 2.0, -t - 0.8, wall + 0.5]));
                }
                hang(body, ow, bh, 0.0)?
            }
            Holder::Housing { round, opening, frame, depth, wall } => {
                if mounted {
                    return bad("a housing for a gauge stands or is stuck on: set `mount` to none");
                }
                check("frame", frame, 2.0, 100.0)?;
                check("wall", wall, 1.0, 10.0)?;
                check("depth", depth, 3.0, 300.0)?;
                let (hole, w, h) = if round > 0.0 {
                    check("size", round, 5.0, 300.0)?;
                    let d = round + 2.0 * gap;
                    (disc(d), d + 2.0 * frame, d + 2.0 * frame)
                } else {
                    let (a, b) = (check("width", opening[0], 5.0, 400.0)? + 2.0 * gap, check("height", opening[1], 5.0, 400.0)? + 2.0 * gap);
                    (boxy(a, b), a + 2.0 * frame, b + 2.0 * frame)
                };
                if frame < wall + 0.5 {
                    return bad(format!("`frame` is at least {} mm: it holds the walls", r(wall + 0.5)));
                }
                let r = 3.0f64.min(frame);
                // The face lies on the plate; the back stays open.
                pull(&rounded(w, h, r).difference(&hole), 0.0, wall.max(2.0)).union(&pull(&rounded(w, h, r).difference(&rounded(w - 2.0 * wall, h - 2.0 * wall, (r - wall).max(0.4))), 0.0, depth + wall.max(2.0)))
            }
        };
        centred(made)
    }
}

/// With the middle of its underside at the origin.
fn centred(m: Manifold) -> Result<Solid> {
    let s = Solid::checked(m)?;
    let (lo, hi) = s.bounds();
    Ok(s.translated(glam::DVec3::new(-(lo.x + hi.x) / 2.0, -(lo.y + hi.y) / 2.0, -lo.z)))
}

/// A channel for a light strip, and the cover that slides in and spreads
/// the light. `corner` turns the light 45 degrees out of a corner.
pub fn light_channel(strip: f64, length: f64, corner: bool, screws: bool, gap: f64) -> Result<(Solid, Solid)> {
    check("strip", strip, 3.0, 60.0)?;
    check("length", length, 10.0, 1000.0)?;
    check("clearance", gap, 0.0, 0.5)?;
    const WALL: f64 = 2.4;
    const FLOOR: f64 = 1.8;
    const DEEP: f64 = 8.5;
    const COVER: f64 = 1.2;
    const BITE: f64 = 1.0;
    let inside = strip + 1.0;
    let groove = COVER + 2.0 * gap;
    // Drawn with the light going up, the opening at 0.
    let room = boxy(inside, DEEP - FLOOR + 1.0).translate(Vec2::new(0.0, (1.0 - DEEP + FLOOR) / 2.0)).union(&boxy(inside + 2.0 * BITE, groove).translate(Vec2::new(0.0, -1.0 - groove / 2.0)));
    let wide = inside + 2.0 * WALL;
    let body = if corner {
        // A bar with two square sides, the light going out of the third.
        let side = (wide + 2.0 * DEEP) / 2f64.sqrt();
        let half = side / 2f64.sqrt();
        let turned = room.rotate(45.0).translate(Vec2::new(-half / 2f64.sqrt(), half / 2f64.sqrt()));
        along(&poly(&[(0.0, 0.0), (-side, 0.0), (0.0, side)]).difference(&turned), length)
    } else {
        along(&boxy(wide, DEEP).translate(Vec2::new(0.0, -DEEP / 2.0)).difference(&room), length)
    };
    let mut body = body;
    if screws && !corner {
        if inside < 7.0 {
            return bad("the channel is too narrow for screws: use a wider strip, or tape");
        }
        let n = ((length / 120.0).ceil() as u32 + 1).min(12);
        let hole = rod(3.4, -DEEP - 1.0, 0.0).union(&Manifold::cylinder(1.55, 1.7, 3.2, 24).translate(Vec3::new(0.0, 0.0, FLOOR - DEEP - 1.54)));
        for i in 0..n {
            let x = (length - 16.0).max(0.0) * (f64::from(i) / f64::from(n - 1) - 0.5);
            body = body.difference(&hole.translate(Vec3::new(x, 0.0, 0.0)));
        }
    }
    let cover = pull(&boxy(length, inside + 2.0 * BITE - 2.0 * gap), 0.0, COVER);
    Ok((centred(body)?, centred(cover)?))
}

/// A foot-long roll of anything needs a bar with ends: a spool holder.
/// The bar stands on one of its ends, with a hole through it.
pub fn spool(bar: f64, length: f64, rim: f64, bore: f64) -> Result<Solid> {
    check("size", bar, 6.0, 150.0)?;
    check("length", length, 10.0, 300.0)?;
    check("lip", rim, 0.0, 60.0)?;
    check("bore", bore, 0.0, bar - 3.0)?;
    let end = bar + 2.0 * rim;
    let mut m = rod(end, 0.0, 3.0).union(&rod(bar, 0.0, length + 3.0));
    if rim > 0.0 {
        // Hollows in the rim give the fingers a hold.
        m = m.difference(&pull(&circle_of(&disc(rim.min(12.0)), end, 6), -1.0, 4.0));
        m = m.union(&rod(bar, 0.0, 3.0));
    }
    if bore > 0.0 {
        m = m.difference(&rod(bore, -1.0, length + 4.0));
    }
    centred(m)
}
