//! Caps for the buttons of a board and light pipes for its lamps: loose
//! parts that reach from the board through round holes in the lid of a case.
//!
//! A collar under the lid keeps them from falling out. All of them print
//! standing on the end that points at the board, without supports.

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::{Vec2, Vec3};
use manifold_rust::manifold::Manifold;

use crate::Result;
use crate::devices::{ComponentKind, CutoutPlan, Device, EnclosureOptions, Exit, Side};
use crate::mesh::Solid;
use crate::profile::Profile;

/// Height of the collar.
const COLLAR: f64 = 1.0;
/// How far a cap stands out of the lid.
const PROUD: f64 = 1.0;
/// Between a cap and the button under it, and between its collar and the lid.
const LOOSE: f64 = 0.2;
/// Beside a cap in its hole, and beside a light pipe, which is pushed in.
const PLAY: f64 = 0.25;
const TIGHT: f64 = 0.05;
/// To whatever stands beside it.
const AWAY: f64 = 0.3;
/// Of the lid, between two holes in it.
const LAND: f64 = 0.8;
/// The thinnest end that still presses or prints.
const STEM: f64 = 1.0;

/// One loose part, as it prints: on Z = 0, round the Z axis.
pub(crate) struct Cap {
    pub name: String,
    pub solid: Solid,
    /// Its place, measured from the middle of the inner floor.
    pub at: [f64; 3],
    /// Half the width of its collar.
    pub collar: f64,
}

/// A shape that is round about Z, as radii at heights.
fn turned(line: &[(f64, f64)]) -> Manifold {
    let mut points = vec![Vec2::new(0.0, line[0].1)];
    points.extend(line.iter().map(|(r, z)| Vec2::new(*r, *z)));
    points.push(Vec2::new(0.0, line[line.len() - 1].1));
    Manifold::revolve(&CrossSection::new(vec![points]).to_polygons(), 48, 360.0)
}

/// The caps and light pipes of a case. The openings they go through become
/// round; an opening without room for one stays as it is, and a sentence
/// says why. `inner` is the cavity, `section` its outline.
pub(crate) fn plan(dev: &Device, o: &EnclosureOptions, board: [f64; 3], inner: [f64; 3], section: &CrossSection, openings: &mut [CutoutPlan], warnings: &mut Vec<String>) -> Result<Vec<Cap>> {
    let [_, _, roof] = inner;
    let top_of = |c: &crate::devices::Component| board[2] + dev.board.thickness + c.z + c.h;
    let wanted: Vec<(usize, &crate::devices::Component, [f64; 2])> = openings.iter().enumerate().filter(|(_, p)| p.face == Exit::Up && matches!(p.kind, ComponentKind::Button | ComponentKind::Led)).filter_map(|(i, p)| {
        let at = [(p.min[0] + p.max[0]) / 2.0, (p.min[1] + p.max[1]) / 2.0];
        let c = dev.components.iter().find(|c| c.name == p.component && (board[0] + c.x + c.w / 2.0 - at[0]).abs() + (board[1] + c.y + c.d / 2.0 - at[1]).abs() < 1e-6)?;
        Some((i, c, at))
    }).collect();
    let mut made: Vec<Cap> = Vec::new();
    for (i, c, at) in &wanted {
        let light = c.kind == ComponentKind::Led;
        let low = top_of(c) + if light { AWAY } else { LOOSE };
        let under = roof - if light { TIGHT } else { LOOSE };
        let collar = under - COLLAR;
        let no = |why: &str| format!("\"{}\" keeps a plain opening: {why}.", c.name);
        if collar < low + if light { 0.0 } else { LOOSE } {
            warnings.push(no(&format!("there is no room for a collar under the lid; leave {:.1} mm above the tallest part", COLLAR + 3.0 * LOOSE)));
            continue;
        }
        // What stands beside it, higher than where it starts, and how far
        // away that is.
        let beside: Vec<(f64, f64)> = dev.components.iter().filter(|b| !std::ptr::eq(*b, *c) && b.side == Side::Top && top_of(b) > low - AWAY).map(|b| {
            let [x, y] = [at[0] - board[0], at[1] - board[1]];
            let gap = (x.clamp(b.x, b.x + b.w) - x).hypot(y.clamp(b.y, b.y + b.d) - y);
            (gap - AWAY, top_of(b))
        }).collect();
        let stem = beside.iter().map(|b| b.0).fold(f64::INFINITY, f64::min);
        // Half the way to the next of its kind is its own.
        let share = wanted.iter().filter(|w| w.0 != *i).map(|w| ((w.2[0] - at[0]).hypot(w.2[1] - at[1]) - AWAY) / 2.0).fold(f64::INFINITY, f64::min);
        let wall = (inner[0] / 2.0 - at[0].abs()).min(inner[1] / 2.0 - at[1].abs());
        let (sizes, rim, play): (&[f64], f64, f64) = if light { (&[1.5, 1.25, 1.0], 0.6, TIGHT) } else { (&[3.0, 2.5, 2.0, 1.5, 1.25], 1.0, PLAY) };
        let found = sizes.iter().map(|r| (*r, r + rim)).find_map(|(r, wide)| {
            let foot = stem.min(wide);
            let flare = collar - (wide - foot);
            let at_height = |z: f64| (foot + (z - flare).max(0.0)).min(wide);
            let fits = foot >= STEM && wide <= share && r + play + AWAY <= wall && beside.iter().all(|(gap, high)| at_height(*high) <= *gap + 1e-9);
            // The hole keeps clear of the openings that stay.
            let clear = openings.iter().enumerate().filter(|(j, p)| p.face == Exit::Up && !wanted.iter().any(|w| w.0 == *j)).all(|(_, p)| {
                (at[0].clamp(p.min[0], p.max[0]) - at[0]).hypot(at[1].clamp(p.min[1], p.max[1]) - at[1]) >= r + play + LAND
            });
            (fits && clear).then_some((r, wide, foot, flare))
        });
        let Some((r, wide, foot, flare)) = found else {
            warnings.push(no("what is beside it leaves no room for one"));
            continue;
        };
        let end = roof + o.floor + if light { 0.0 } else { PROUD };
        let mut line = vec![(if flare < low { foot + low - flare } else { foot }, low)];
        if flare > low + 1e-6 && wide > foot + 1e-6 {
            line.push((foot, flare));
        }
        if wide > foot + 1e-6 || flare <= low {
            line.push((wide, collar));
        }
        line.push((wide, under));
        line.push((r, under));
        // A finger finds no sharp edge on top of a cap.
        if light {
            line.push((r, end));
        } else {
            line.extend([(r, end - 0.4), (r - 0.4, end)]);
        }
        line.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
        let mut body = turned(&line);
        // Flat where a wall is in the way of the collar.
        if wide + AWAY > wall {
            let room = crate::profile::offset(section, -AWAY).translate(Vec2::new(-at[0], -at[1]));
            body = body.intersection(&Manifold::extrude(&room.to_polygons(), end - low + 2.0, 0, 0.0, Vec2::new(1.0, 1.0)).translate(Vec3::new(0.0, 0.0, low - 1.0)));
        }
        made.push(Cap {
            name: format!("{} {}", if light { "light pipe" } else { "button cap" }, c.name),
            solid: Solid::checked(body.translate(Vec3::new(0.0, 0.0, -low)))?,
            at: [at[0], at[1], low],
            collar: wide,
        });
        let opening = &mut openings[*i];
        for k in 0..2 {
            (opening.min[k], opening.max[k]) = (at[k] - r - play, at[k] + r + play);
        }
        opening.round = true;
    }
    Ok(made)
}

/// The hole a collar and its play need in what reaches down from the lid.
pub(crate) fn collar_room(cap: &Cap) -> Result<CrossSection> {
    Ok(Profile::circle(cap.collar + AWAY).section(48)?.translate(Vec2::new(cap.at[0], cap.at[1])))
}
