//! Where the parts of something go when it is pulled apart to be looked at.
//! Things that touch belong together. What the others stand on or in stays;
//! they leave it along the axis they stand off on, one after the other,
//! until all are clear of each other.

use glam::DVec3;

/// What is known of one part: its box, and the way a bolt is pulled out.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub lo: DVec3,
    pub hi: DVec3,
    pub out: Option<DVec3>,
}

impl Piece {
    fn middle(&self) -> DVec3 {
        (self.lo + self.hi) / 2.0
    }

    fn half(&self) -> DVec3 {
        (self.hi - self.lo) / 2.0
    }

    fn touches(&self, o: &Piece, room: f64) -> bool {
        (0..3).all(|k| self.lo[k] <= o.hi[k] + room && o.lo[k] <= self.hi[k] + room)
    }
}

/// Room between parts that were pulled apart, as a share of the whole.
const GAP: f64 = 0.05;
/// How far parts also move away from the middle, as a share of the way.
const SPREAD: f64 = 0.3;

/// How far each part moves when all is pulled wide apart.
pub fn shifts(pieces: &[Piece]) -> Vec<DVec3> {
    let mut out = vec![DVec3::ZERO; pieces.len()];
    let mut left: Vec<usize> = (0..pieces.len()).collect();
    while let Some(first) = left.pop() {
        // All that hangs together with this one.
        let mut near = vec![first];
        let mut i = 0;
        while let Some(at) = near.get(i).copied() {
            i += 1;
            left.retain(|o| {
                let joins = pieces[at].touches(&pieces[*o], 0.5);
                if joins {
                    near.push(*o);
                }
                !joins
            });
        }
        near.sort_unstable();
        one(pieces, &near, &mut out);
    }
    out
}

/// The axis a part leaves on, and which way.
fn way(p: &Piece, base: &Piece) -> (usize, f64) {
    let of = |v: DVec3| {
        let k = (0..3).max_by(|a, b| v[*a].abs().total_cmp(&v[*b].abs())).unwrap_or(2);
        (k, if v[k] < 0.0 { -1.0 } else { 1.0 })
    };
    if let Some(v) = p.out {
        return of(v);
    }
    // What is inside comes out at the top.
    if (0..3).all(|k| p.lo[k] >= base.lo[k] - 0.5 && p.hi[k] <= base.hi[k] + 0.5) {
        return (2, 1.0);
    }
    let v = (p.middle() - base.middle()) / (p.half() + base.half()).max(DVec3::splat(1e-6));
    if v.abs().max_element() < 0.02 { (2, 1.0) } else { of(v) }
}

fn one(pieces: &[Piece], ids: &[usize], out: &mut [DVec3]) {
    // Of the wide parts, the lowest is what the others stand on or in.
    let ground = |i: &usize| {
        let d = pieces[*i].hi - pieces[*i].lo;
        d.x * d.y
    };
    let widest = ids.iter().map(ground).fold(0.0, f64::max);
    let Some(base) = ids.iter().copied().filter(|i| ground(i) >= widest * 0.8).min_by(|a, b| pieces[*a].lo.z.total_cmp(&pieces[*b].lo.z).then(a.cmp(b))) else { return };
    let (lo, hi) = ids.iter().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), i| (lo.min(pieces[*i].lo), hi.max(pieces[*i].hi)));
    let middle = (lo + hi) / 2.0;
    let gap = ((hi - lo).length() * GAP).max(1.0);
    let ways: Vec<(usize, (usize, f64))> = ids.iter().filter(|i| **i != base).map(|i| (*i, way(&pieces[*i], &pieces[base]))).collect();
    for axis in 0..3 {
        for sign in [1.0, -1.0] {
            // Where a part begins and ends on its way out.
            let ends = |i: usize| {
                let p = &pieces[i];
                if sign > 0.0 { (p.lo[axis], p.hi[axis]) } else { (-p.hi[axis], -p.lo[axis]) }
            };
            let beside = |a: usize, b: usize| (0..3).filter(|k| *k != axis).any(|k| pieces[a].lo[k] >= pieces[b].hi[k] - 1e-3 || pieces[b].lo[k] >= pieces[a].hi[k] - 1e-3);
            let holds = |a: usize, b: usize| (0..3).filter(|k| *k != axis).all(|k| (pieces[a].middle()[k] - pieces[b].middle()[k]).abs() < pieces[a].half()[k].min(pieces[b].half()[k]));
            let mut row: Vec<usize> = ways.iter().filter(|w| w.1 == (axis, sign)).map(|w| w.0).collect();
            // What lies deepest goes least far. A shaft that looks out of a
            // cover is under it all the same; a bolt leaves before the lid.
            let deep = |i: usize| if pieces[i].out.is_some() { ends(i).1 } else { ends(i).0 };
            row.sort_by(|a, b| deep(*a).total_cmp(&deep(*b)).then(ends(*b).1.total_cmp(&ends(*a).1)).then(a.cmp(b)));
            // Parts at one height, such as wheels in mesh, stay at one.
            let mut gone: Vec<(usize, f64)> = vec![(base, ends(base).1)];
            let mut at = 0;
            while at < row.len() {
                let mut level = vec![row[at]];
                while let Some(next) = row.get(at + level.len()).copied().filter(|n| (ends(*n).0 - ends(row[at]).0).abs() < 0.5 && (ends(*n).1 - ends(row[at]).1).abs() < 0.5 && level.iter().all(|l| !holds(*l, *n))) {
                    level.push(next);
                }
                at += level.len();
                let far = |i: usize| gone.iter().filter(|(g, _)| !beside(*g, i)).map(|(_, end)| end + gap - ends(i).0).fold(0.0, f64::max);
                let by = level.iter().map(|i| far(*i)).fold(0.0, f64::max);
                for i in level {
                    out[i][axis] += sign * by;
                    gone.push((i, ends(i).1 + by));
                }
            }
        }
    }
    let spread = |i: usize| (pieces[i].middle() - middle) * SPREAD;
    for i in ids {
        let v = spread(*i) - spread(base);
        out[*i] += v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(lo: [f64; 3], hi: [f64; 3]) -> Piece {
        Piece { lo: lo.into(), hi: hi.into(), out: None }
    }

    /// The boxes after the move, and whether no two of them meet.
    fn clear(p: &[Piece]) -> (Vec<DVec3>, bool) {
        let s = shifts(p);
        let moved: Vec<Piece> = p.iter().zip(&s).map(|(p, s)| Piece { lo: p.lo + *s, hi: p.hi + *s, out: None }).collect();
        let free = moved.iter().enumerate().all(|(i, a)| moved[i + 1..].iter().all(|b| !a.touches(b, 0.0)));
        (s, free)
    }

    #[test]
    fn a_box_with_a_board_a_lid_and_bolts_comes_apart_in_order() {
        let mut parts = vec![
            piece([0.0, 0.0, 0.0], [80.0, 60.0, 30.0]),
            piece([5.0, 5.0, 4.0], [75.0, 55.0, 8.0]),
            piece([0.0, 0.0, 28.0], [80.0, 60.0, 33.0]),
        ];
        for at in [[4.0, 4.0], [76.0, 56.0]] {
            parts.push(Piece { out: Some(DVec3::Z), ..piece([at[0] - 2.0, at[1] - 2.0, 20.0], [at[0] + 2.0, at[1] + 2.0, 36.0]) });
        }
        let (s, free) = clear(&parts);
        assert!(free, "{s:?}");
        assert_eq!(s[0], DVec3::ZERO, "what they stand in stays");
        assert!(4.0 + s[1].z > 30.0 && 28.0 + s[2].z > 8.0 + s[1].z && 20.0 + s[3].z > 33.0 + s[2].z, "board, lid, bolts: {s:?}");
        assert!((s[3].z - s[4].z).abs() < 1e-9);
    }

    #[test]
    fn pieces_of_one_part_leave_in_all_directions_and_far_things_stay() {
        let mut parts = Vec::new();
        for x in [0.0, 100.0] {
            for y in [0.0, 100.0] {
                parts.push(piece([x, y, 0.0], [x + 100.0, y + 100.0, 40.0]));
            }
        }
        let (s, free) = clear(&parts);
        assert!(free, "{s:?}");
        assert!(s.iter().all(|v| v.z == 0.0));
        // Something that stands by itself does not move at all.
        parts.push(piece([500.0, 0.0, 0.0], [520.0, 20.0, 20.0]));
        assert_eq!(shifts(&parts)[4], DVec3::ZERO);
        assert!(shifts(&[]).is_empty());
    }

    #[test]
    fn wheels_in_mesh_stay_at_one_height() {
        // A ring with a sun, two planets that reach into its box, and a cover.
        let (s, _) = clear(&[
            piece([-40.0, -40.0, 0.0], [40.0, 40.0, 14.0]),
            piece([-8.0, -8.0, 2.0], [8.0, 8.0, 12.0]),
            piece([5.0, -10.0, 2.0], [28.0, 10.0, 12.0]),
            piece([-28.0, -10.0, 2.0], [-5.0, 10.0, 12.0]),
            piece([-40.0, -40.0, 14.0], [40.0, 40.0, 17.0]),
            // A carrier whose shaft looks out through the cover.
            piece([-30.0, -30.0, 12.5], [30.0, 30.0, 30.0]),
        ]);
        assert!(14.0 + s[4].z > 30.0 + s[5].z, "{s:?}");
        assert!(s[1].z == s[2].z && s[2].z == s[3].z && 2.0 + s[1].z > 14.0, "{s:?}");
        assert!(14.0 + s[4].z > 12.0 + s[1].z, "{s:?}");
    }
}
