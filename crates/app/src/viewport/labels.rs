//! Where the size labels of the selection go: outside its outline, clear of
//! the handles and of each other, and steady while the camera turns.

use eframe::egui::{Pos2, Rect, Vec2};

use super::segment_distance;

/// Pixels between a label and what it stands beside.
const GAP: f32 = 6.0;
/// Room a label needs around it in a new place, and the room it may be
/// squeezed to before it leaves a place it already has. The difference
/// keeps labels from jumping to and fro.
const CLEAR_NEW: f32 = 4.0;
const CLEAR_KEPT: f32 = 1.0;
/// How many pixels nearer to its edge a new place must be to be worth a jump.
const WORTH: f32 = 24.0;
/// Fixed directions tried besides straight off the edge.
const COMPASS: u8 = 16;
/// Rows tried outward: at the part, at the handles, then further out.
const ROWS: u8 = 4;

/// A place for a label. Its position follows the part smoothly; only a
/// change of place makes a label jump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// Which of the label's edges it stands at.
    pub edge: usize,
    /// 0 and 1 are the two sides of the edge, the rest the compass.
    side: u8,
    row: u8,
}

/// A label to place.
pub struct Label {
    pub size: Vec2,
    /// The edges of the box it can stand for, on screen.
    pub edges: [[Pos2; 2]; 4],
    /// Where it was in the last frame.
    pub was: Option<Place>,
}

/// The convex outline around some points.
pub fn hull(points: &[Pos2]) -> Vec<Pos2> {
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let half = |pts: &mut dyn Iterator<Item = Pos2>| {
        let mut out: Vec<Pos2> = Vec::new();
        for p in pts {
            while let [.., a, b] = out[..] {
                if (b - a).x * (p - a).y - (b - a).y * (p - a).x > 0.0 {
                    break;
                }
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut out = half(&mut pts.iter().copied());
    out.extend(half(&mut pts.iter().rev().copied()));
    out
}

fn corners(r: Rect) -> [Pos2; 4] {
    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()]
}

/// How far some points reach in a direction.
fn reach(points: &[Pos2], dir: Vec2) -> f32 {
    points.iter().map(|p| p.to_vec2().dot(dir)).fold(f32::MIN, f32::max)
}

/// Pixels between a rectangle and a convex outline; 0 when they touch.
fn distance(r: Rect, outline: &[Pos2]) -> f32 {
    let c = corners(r);
    let sides = || (0..outline.len()).map(|i| (outline[i], outline[(i + 1) % outline.len()]));
    let apart = |n: Vec2| reach(&c, n) < -reach(outline, -n) || reach(outline, n) < -reach(&c, -n);
    if !(apart(Vec2::X) || apart(Vec2::Y) || sides().any(|(a, b)| apart((b - a).rot90()))) {
        return 0.0;
    }
    let from_corners = sides().flat_map(|(a, b)| c.map(|p| segment_distance(p, a, b)));
    let from_outline = outline.iter().map(|p| r.distance_to_pos(*p));
    from_corners.chain(from_outline).fold(f32::MAX, f32::min)
}

/// Place labels, the most important first. `outline` is the convex outline
/// of the part, `handles` the pieces of the move and turn handles, `taken`
/// whatever else is drawn in the view. A label without room gets no place.
pub fn place(area: Rect, outline: &[Pos2], handles: &[Rect], taken: &[Rect], labels: &[Label]) -> Vec<Option<(Rect, Place)>> {
    let mut out: Vec<Option<(Rect, Place)>> = Vec::new();
    if outline.is_empty() || !outline.iter().all(|p| p.is_finite()) {
        return labels.iter().map(|_| None).collect();
    }
    let mut around = outline.to_vec();
    around.extend(handles.iter().flat_map(|r| corners(*r)));
    let around = hull(&around);
    for label in labels {
        // Where a place is now, and how far that is from its edge.
        let locate = |place: Place| -> Option<(Rect, f32)> {
            let [a, b] = *label.edges.get(place.edge)?;
            let dir = match place.side {
                0 | 1 => {
                    // An edge seen end-on has no sides.
                    if a.distance(b) < 8.0 {
                        return None;
                    }
                    (b - a).normalized().rot90() * if place.side == 0 { 1.0 } else { -1.0 }
                }
                n => Vec2::angled(std::f32::consts::TAU * f32::from(n - 2) / f32::from(COMPASS)),
            };
            let anchor = a + (b - a) / 2.0;
            let half = (dir.x.abs() * label.size.x + dir.y.abs() * label.size.y) / 2.0;
            let edge = if place.row == 0 { reach(outline, dir) } else { reach(&around, dir) };
            let further = f32::from(place.row.saturating_sub(1)) * (half * 2.0 + GAP);
            let centre = anchor + dir * (edge - anchor.to_vec2().dot(dir) + GAP + half + further);
            let room = area.shrink2(label.size / 2.0);
            if room.is_negative() || !centre.is_finite() {
                return None;
            }
            let r = Rect::from_center_size(centre.clamp(room.min, room.max), label.size);
            Some((r, r.distance_to_pos(anchor)))
        };
        let free = |r: Rect, clear: f32| {
            let wide = r.expand(clear);
            let hit = |o: &Rect| wide.intersects(*o);
            !handles.iter().any(hit) && !taken.iter().any(hit) && !out.iter().flatten().any(|(o, _)| hit(o)) && distance(r, outline) >= clear
        };
        let mut best = None;
        let mut limit = f32::MAX;
        if let Some(was) = label.was {
            if let Some((r, far)) = locate(was).filter(|(r, _)| free(*r, CLEAR_KEPT)) {
                best = Some((r, was));
                limit = far - WORTH;
            }
        }
        for row in 0..ROWS {
            for edge in 0..label.edges.len() {
                for side in 0..COMPASS + 2 {
                    let place = Place { edge, side, row };
                    if let Some((r, far)) = locate(place) {
                        if far < limit && free(r, CLEAR_NEW) {
                            best = Some((r, place));
                            limit = far;
                        }
                    }
                }
            }
        }
        out.push(best);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, ViewKind};
    use crate::viewport::{box_on_screen, handle_rects, label_area};
    use gp_kernel::glam::DVec3;

    const LABEL: Vec2 = Vec2::new(62.0, 20.0);

    fn view(w: f32, h: f32) -> Rect {
        Rect::from_min_size(Pos2::new(40.0, 30.0), Vec2::new(w, h))
    }

    /// Place the three labels of a box, check that nothing overlaps, and
    /// return the places.
    fn check(what: &str, cam: &Camera, rect: Rect, size: DVec3, at: DVec3, was: [Option<Place>; 3]) -> Vec<Option<(Rect, Place)>> {
        let (edges, outline) = box_on_screen(cam, rect, at - size / 2.0, at + size / 2.0).unwrap();
        let handles = handle_rects(cam, rect, at, cam.mm_per_pixel(rect) * 78.0, None);
        let (area, taken) = label_area(rect);
        let labels: Vec<Label> = (0..3).map(|i| Label { size: LABEL, edges: edges[i], was: was[i] }).collect();
        let got = place(area, &outline, &handles, &taken, &labels);
        let placed: Vec<Rect> = got.iter().flatten().map(|g| g.0).collect();
        for (i, r) in placed.iter().enumerate() {
            assert!(rect.contains_rect(*r), "{what}: outside the view");
            assert!(distance(*r, &outline) > 0.0, "{what}: on the part");
            assert!(!handles.iter().chain(&taken).any(|o| o.intersects(*r)), "{what}: on a handle");
            assert!(!placed[..i].iter().any(|o| o.intersects(*r)), "{what}: on another label");
        }
        got
    }

    #[test]
    fn labels_of_any_size_stay_apart_in_every_view() {
        for kind in ViewKind::ALL {
            let cam = Camera::new(kind);
            for rect in [view(900.0, 640.0), view(460.0, 330.0)] {
                for size in [[0.2, 0.2, 0.2], [2.0, 3.0, 1.0], [24.0, 50.0, 12.0], [60.0, 1.0, 1.0], [70.0, 60.0, 50.0]] {
                    let what = format!("{kind:?} {rect:?} {size:?}");
                    let got = check(&what, &cam, rect, DVec3::from_array(size), cam.target, [None; 3]);
                    assert!(got.iter().all(Option::is_some), "{what}: a label is missing");
                }
            }
        }
    }

    #[test]
    fn labels_stay_inside_when_the_part_is_in_a_corner() {
        let rect = view(900.0, 640.0);
        for kind in ViewKind::ALL {
            let cam = Camera::new(kind);
            let (right, up) = cam.axes();
            let mm = cam.mm_per_pixel(rect);
            for (x, y) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                let at = cam.target + (right * x * 440.0 + up * y * 310.0) * mm;
                let what = format!("{kind:?} corner {x} {y}");
                let got = check(&what, &cam, rect, DVec3::new(24.0, 50.0, 12.0), at, [None; 3]);
                assert!(got.iter().all(Option::is_some), "{what}: a label is missing");
            }
        }
    }

    #[test]
    fn the_least_important_label_goes_when_there_is_no_room() {
        let area = view(80.0, 100.0);
        let part = Rect::from_min_max(area.min, Pos2::new(area.right(), area.top() + 40.0));
        let c = corners(part);
        let labels: Vec<Label> = (0..3).map(|_| Label { size: LABEL, edges: [[c[2], c[3]]; 4], was: None }).collect();
        let got = place(area, &c, &[], &[], &labels);
        assert_eq!(got.iter().map(Option::is_some).collect::<Vec<_>>(), [true, true, false]);
        // A part that fills the view leaves no room at all.
        let got = place(area, &corners(area.expand(50.0)), &[], &[], &labels);
        assert!(got.iter().all(Option::is_none));
    }

    #[test]
    fn a_part_out_of_sight_has_no_labels() {
        let cam = Camera::new(ViewKind::Top);
        let at = cam.target + DVec3::X * 1000.0;
        assert!(box_on_screen(&cam, view(900.0, 640.0), at - 5.0, at + 5.0).is_none());
        assert!(box_on_screen(&cam, view(900.0, 640.0), cam.target - 5.0, cam.target + 5.0).is_some());
    }

    #[test]
    fn labels_do_not_jitter_while_the_camera_turns() {
        let rect = view(900.0, 640.0);
        for size in [[2.0, 3.0, 1.0], [24.0, 50.0, 12.0], [70.0, 60.0, 50.0]] {
            let size = DVec3::from_array(size);
            let mut cam = Camera::new(ViewKind::Perspective);
            let places = |got: &[Option<(Rect, Place)>]| [0, 1, 2].map(|i| got[i].map(|g| g.1));
            let mut last = check("start", &cam, rect, size, cam.target, [None; 3]);
            let mut jumps = 0;
            // A whole turn in steps of a fifth of a degree.
            for step in 0..1800 {
                cam.yaw += std::f64::consts::TAU / 1800.0;
                let now = check(&format!("{size} step {step}"), &cam, rect, size, cam.target, places(&last));
                for (a, b) in last.iter().zip(&now) {
                    match (a, b) {
                        (Some(a), Some(b)) if a.1 == b.1 => assert!(a.0.center().distance(b.0.center()) < 6.0, "{size} step {step}: {a:?} to {b:?}"),
                        _ => jumps += 1,
                    }
                }
                // With the camera still, nothing moves.
                assert_eq!(now, check("still", &cam, rect, size, cam.target, places(&now)));
                last = now;
            }
            assert!(jumps <= 40, "{size}: {jumps} jumps in one turn");
        }
    }
}
