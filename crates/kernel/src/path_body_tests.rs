use super::*;
use crate::paths::Knot;

fn knots(points: &[[f64; 3]]) -> Vec<Knot> {
    points.iter().map(|p| Knot::corner(DVec3::from_array(*p))).collect()
}

fn with(section: Section, points: &[[f64; 3]], closed: bool, width: f64, height: f64) -> PathShape {
    PathShape { section, width, height, ..PathShape::new(knots(points), closed) }
}

fn made(p: &PathShape) -> Solid {
    let s = Solid::checked(p.solid().unwrap()).unwrap();
    let report = s.mesh().report();
    assert!(report.is_printable(), "{report:?} {p:?}");
    s
}

fn hollow(p: &PathShape, wall: f64, open: bool) -> Solid {
    let s = Solid::checked(p.solid().unwrap().difference(&p.cavity(wall, open).unwrap().unwrap())).unwrap();
    let report = s.mesh().report();
    assert!(report.is_printable(), "{report:?} {p:?}");
    s
}

const BAR: [[f64; 3]; 2] = [[0.0, 0.0, 0.0], [50.0, 0.0, 0.0]];

fn regular(n: u32, d: f64) -> f64 {
    f64::from(n) / 2.0 * (d / 2.0).powi(2) * (TAU / f64::from(n)).sin()
}

#[test]
fn every_shape_has_its_area() {
    for (section, area) in [
        (Section::Round, regular(ROUND, 10.0)),
        (Section::Rectangle, 60.0),
        (Section::Polygon { corners: 3 }, regular(3, 10.0)),
        (Section::Polygon { corners: 64 }, regular(64, 10.0)),
        (Section::Star { points: 5, inner: 0.5 }, 10.0 / 2.0 * 5.0 * 2.5 * (TAU / 10.0).sin()),
        (Section::Own { points: vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 0.0], [0.0, 0.0], [0.0, 1.0], [-1.0, 1.0]] }, 45.0),
    ] {
        let p = with(section.clone(), &BAR, false, 10.0, if area == 60.0 || area == 45.0 { 6.0 } else { 10.0 });
        let want = if let Section::Own { .. } = section { 60.0 * 0.75 } else { area };
        let s = made(&p);
        assert!((s.volume() - want * 50.0).abs() < 1e-6, "{section:?}: {} {}", s.volume(), want * 50.0);
    }
    // A wall stands on the path.
    let (lo, hi) = made(&with(Section::Wall, &BAR, false, 2.0, 20.0)).bounds();
    assert!((lo - DVec3::new(0.0, -1.0, 0.0)).length() < 1e-9 && (hi - DVec3::new(50.0, 1.0, 20.0)).length() < 1e-9, "{lo} {hi}");
}

#[test]
fn hollow_keeps_its_wall_and_its_ends() {
    for section in [Section::Round, Section::Rectangle, Section::Polygon { corners: 6 }, Section::Star { points: 5, inner: 0.6 }] {
        let p = with(section, &BAR, false, 12.0, 12.0);
        let whole = made(&p).volume();
        let pipe = hollow(&p, 1.5, true).volume();
        assert!(pipe < whole * 0.75 && pipe > whole * 0.3, "{pipe} {whole}");
        let shut = hollow(&p, 1.5, false).volume();
        assert!(shut > pipe, "{shut} {pipe}");
    }
    let p = with(Section::Rectangle, &BAR, false, 12.0, 12.0);
    assert!((hollow(&p, 1.0, true).volume() - 50.0 * 44.0).abs() < 1e-6);
    assert!((hollow(&p, 1.0, false).volume() - (50.0 * 144.0 - 48.0 * 100.0)).abs() < 1e-6);
    assert!(p.cavity(6.5, true).unwrap().is_none());
    // Rounded corners narrower than the wall leave a sharp one inside.
    let soft = PathShape { round: 2.0, ..p };
    assert!(hollow(&soft, 3.0, true).volume() < 50.0 * 108.0);
}

#[test]
fn corners_curves_and_closed_ones() {
    let square = [[0.0, 0.0, 0.0], [60.0, 0.0, 0.0], [60.0, 40.0, 0.0], [0.0, 40.0, 0.0]];
    for section in [Section::Round, Section::Rectangle, Section::Wall, Section::Star { points: 6, inner: 0.5 }] {
        let p = with(section, &square, true, 6.0, 6.0);
        let area = made(&with(p.section.clone(), &BAR, false, 6.0, 6.0)).volume() / 50.0;
        let s = made(&p);
        assert!((s.volume() - area * 200.0).abs() < area * 2.0, "{:?} {} {}", p.section, s.volume(), area * 200.0);
        made(&PathShape { closed: false, ..p.clone() });
        hollow(&p, 1.0, true);
    }
    let filled = made(&with(Section::Filled, &square, true, 6.0, 6.0));
    assert!((filled.volume() - 60.0 * 40.0 * 6.0).abs() < 1e-6);
    let round = PathShape { section: Section::Round, ..PathShape::new(vec![Knot::smooth(DVec3::ZERO, DVec3::Y * 20.0), Knot::smooth(DVec3::X * 60.0, DVec3::Y * -20.0)], true) };
    made(&round);
    hollow(&round, 1.2, true);
}

#[test]
fn bends_tighter_than_the_shape_are_filled() {
    // Handles that turn within a few millimetres, and a way back on itself.
    let tight = vec![Knot::corner(DVec3::ZERO), Knot::smooth(DVec3::new(40.0, 0.0, 0.0), DVec3::new(0.0, 3.0, 0.0)), Knot::corner(DVec3::new(0.0, 6.0, 0.0))];
    let back = knots(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [5.0, 3.0, 0.0], [5.0, 40.0, 0.0]]);
    for list in [tight, back] {
        for section in [Section::Round, Section::Rectangle, Section::Star { points: 5, inner: 0.5 }] {
            let p = PathShape { section, width: 14.0, height: 14.0, ..PathShape::new(list.clone(), false) };
            let s = made(&p);
            assert!(s.volume() > 2000.0, "{}", s.volume());
            hollow(&p, 1.6, true);
        }
    }
}

#[test]
fn slices_swell_turn_shift_and_change_the_shape() {
    let mut p = with(Section::Round, &[[0.0, 0.0, 0.0], [50.0, 0.0, 0.0], [90.0, 30.0, 10.0]], false, 10.0, 10.0);
    let plain = made(&p).volume();
    p.add_slice(Slice { width: 24.0, height: 24.0, ..p.slice_at(0.5) });
    let swollen = made(&p);
    assert!(swollen.volume() > plain * 1.8);
    assert!((p.sizes_at(0.5)[0] - 24.0).abs() < 1e-9 && (p.sizes_at(0.0)[0] - 10.0).abs() < 1e-9);
    // Never wider than was asked for.
    assert!((0..=100).all(|k| (10.0..=24.0 + 1e-9).contains(&p.sizes_at(f64::from(k) / 100.0)[0])));
    hollow(&p, 1.2, true);
    p.slices[0].section = Some(Section::Star { points: 7, inner: 0.6 });
    p.slices[0].turn = 90.0;
    p.slices[0].shift = [0.0, 8.0];
    made(&p);
    hollow(&p, 1.0, true);
    p.slices[0].section = Some(Section::Polygon { corners: 3 });
    p.smooth = false;
    made(&p);
    // At an end it is a horn.
    p.slide(0, 1.0);
    made(&p);
    let mut ring = with(Section::Rectangle, &[[0.0, 0.0, 0.0], [60.0, 0.0, 0.0], [60.0, 40.0, 0.0], [0.0, 40.0, 0.0]], true, 6.0, 6.0);
    ring.add_slice(Slice { width: 12.0, height: 12.0, ..ring.slice_at(0.25) });
    ring.add_slice(Slice { width: 9.0, turn: 45.0, ..ring.slice_at(0.6) });
    made(&ring);
    hollow(&ring, 1.0, true);
}

#[test]
fn a_room_ends_where_the_body_is_too_thin_for_it() {
    let mut p = with(Section::Round, &BAR, false, 12.0, 12.0);
    p.add_slice(Slice { width: 1.0, height: 1.0, ..p.slice_at(1.0) });
    p.smooth = false;
    let (_, hi) = Solid::checked(p.cavity(1.5, true).unwrap().unwrap()).unwrap().bounds();
    // 12 to 1 over 50 mm: 3 mm are reached at 40.9.
    assert!(hi.x > 36.0 && hi.x < 41.0, "{hi}");
    hollow(&p, 1.5, true);
}

#[test]
fn a_path_may_cross_itself() {
    let eight = [[0.0, 0.0, 0.0], [60.0, 40.0, 0.0], [60.0, 0.0, 0.0], [0.0, 40.0, 0.0]];
    for closed in [false, true] {
        let p = with(Section::Round, &eight, closed, 8.0, 8.0);
        let s = made(&p);
        assert!(s.volume() < p.length() * regular(ROUND, 8.0) - 100.0);
        // The pipes open into each other where they cross.
        assert_eq!(hollow(&p, 1.0, true).0.genus().signum(), 1);
    }
}

#[test]
fn a_ring_lies_on_the_body() {
    let mut p = with(Section::Round, &BAR, false, 10.0, 10.0);
    p.add_slice(Slice { shift: [3.0, 0.0], ..p.slice_at(0.5) });
    let ring = p.ring(0.5);
    assert_eq!(ring.len(), ROUND as usize);
    assert!(ring.iter().all(|q| (q.x - 25.0).abs() < 1e-9 && ((q.y - 3.0).hypot(q.z) - 5.0).abs() < 1e-9));
    let f = p.frame(0.5).unwrap();
    assert!(f.up == DVec3::Z && f.left == DVec3::Y && f.way == DVec3::X);
}

/// With a crease the body is what the pieces beside it are together.
#[test]
fn a_crease_leaves_out_nothing() {
    for (radius, width) in [(4.0, 16.0), (8.0, 20.0), (2.0, 12.0)] {
        for section in [Section::Round, Section::Rectangle, Section::Star { points: 5, inner: 0.5 }] {
            let hand = radius * 0.5523;
            let list = vec![
                Knot::corner(DVec3::ZERO),
                Knot { at: [50.0 - radius, 0.0, 0.0], ahead: [hand, 0.0, 0.0], ..Knot::default() },
                Knot { at: [50.0, radius, 0.0], back: [0.0, -hand, 0.0], ..Knot::default() },
                Knot::corner(DVec3::new(50.0, 50.0, 0.0)),
            ];
            let p = PathShape { section: section.clone(), width, height: width, ..PathShape::new(list, false) };
            let s = made(&p);
            // Two arms, halved where they meet, and the round outside.
            let apart = |from: usize, to: usize| {
                let knots = p.knots[from..=to].iter().map(|k| Knot { ahead: [0.0; 3], back: [0.0; 3], ..*k }).collect();
                Solid::checked(PathShape { knots, ..p.clone() }.solid().unwrap()).unwrap()
            };
            let arms = apart(0, 1).boolean(&apart(2, 3), crate::mesh::BoolOp::Add).unwrap();
            let missing = arms.boolean(&s, crate::mesh::BoolOp::Subtract).map_or(0.0, |r| r.volume());
            assert!(missing < 0.01 * arms.volume(), "{section:?} {radius} {width}: {missing} of {}", arms.volume());
            assert!(s.volume() < arms.volume() + width * width * (radius * 2.0 + width * 0.3), "{} {}", s.volume(), arms.volume());
        }
    }
}
