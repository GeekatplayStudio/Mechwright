//! Belt and chain drives: lengths and sizes against the makers' formulas
//! and tables, tooth forms, and a full turn without overlap.

use glam::{DMat4, DVec2, DVec3};
use gp_kernel::Solid;
use gp_kernel::drives::*;

fn setup(kind: Kind, a: f64, b: f64, distance: f64) -> Setup {
    Setup { kind, sizes: vec![a, b], shafts: vec![DVec2::ZERO, DVec2::new(distance, 0.0)], fixed: false, idler: false, bores: vec![5.0, 5.0], width: 6.0, rims: true, play: 0.1, printed: false }
}

const GT: Kind = Kind::Toothed(&GT2);
const HTD: Kind = Kind::Toothed(&HTD5M);
const C25: Kind = Kind::Chain(&ANSI25);
const C35: Kind = Kind::Chain(&ANSI35);

fn standing(w: &Placed, turn_deg: f64) -> Solid {
    let z = -w.wheel.middle;
    w.wheel.solid.transformed(&(DMat4::from_translation(DVec3::new(w.at.x, w.at.y, z)) * DMat4::from_rotation_z((w.turn_deg + turn_deg).to_radians())))
}

fn overlap(a: &Solid, b: &Solid) -> f64 {
    a.intersection_opt(b).map_or(0.0, |s| s.volume())
}

#[test]
fn sizes_are_those_of_the_makers_tables() {
    // Outside diameters of catalogue pulleys and pitch circles of sprockets.
    for (b, teeth, wide) in [(&GT2, 20, 12.22), (&GT2, 36, 22.41), (&GT2, 60, 37.69), (&HTD5M, 20, 30.69), (&HTD5M, 40, 62.52)] {
        assert!((2.0 * pulley_radius(b, teeth) - wide).abs() < 0.011, "{} {teeth}: {}", b.name, 2.0 * pulley_radius(b, teeth));
    }
    for (c, teeth, wide) in [(&ANSI25, 20, 40.59), (&ANSI35, 17, 51.84), (&ANSI35, 9, 27.85)] {
        assert!((2.0 * sprocket_sizes(c, teeth).pitch_radius - wide).abs() < 0.011, "{} {teeth}", c.name);
    }
}

#[test]
fn lengths_and_distances_follow_the_makers_formula() {
    // Two equal pulleys: twice the distance and once round.
    let d = drive(&setup(GT, 20.0, 20.0, 80.3)).unwrap();
    assert_eq!((d.count, d.length), (Some(100), 200.0));
    assert!((d.distance - 80.0).abs() < 1e-6, "{}", d.distance);
    for (kind, a, b, c) in [(GT, 20.0, 60.0, 90.0), (GT, 16.0, 80.0, 140.0), (HTD, 18.0, 48.0, 180.0), (C25, 11.0, 32.0, 120.0), (C35, 13.0, 26.0, 200.0)] {
        let d = drive(&setup(kind, a, b, c)).unwrap();
        let step = match kind {
            Kind::Toothed(b) => b.pitch,
            Kind::Chain(c) => 2.0 * c.pitch,
            Kind::Round(_) => unreachable!(),
        };
        assert!((d.length / step - (d.length / step).round()).abs() < 1e-9, "{} is not whole", d.length);
        assert!((d.distance - c).abs() < step / 2.0 + 0.2, "{} is far from {c}", d.distance);
        let book = makers_length(kind, a, b, d.distance);
        assert!((book - d.length).abs() < 0.12, "book {book}, made {}", d.length);
        assert!((d.way - d.length).abs() < 1e-6);
        assert!((d.wheels[1].ratio - a / b).abs() < 1e-12);
    }
}

#[test]
fn a_belt_tooth_fits_its_groove_and_fills_it() {
    for b in [&GT2, &HTD5M] {
        for teeth in [b.min_teeth, 40, 120] {
            let one = pulley(b, teeth, 6.0, 0.0, false, 0.0).unwrap();
            let roomy = pulley(b, teeth, 6.0, 0.0, false, 0.1).unwrap();
            assert!(roomy.solid.volume() < one.solid.volume());
            // What is missing from the full disc is one belt tooth per groove.
            let outer = pulley_radius(b, teeth);
            let disc = gp_kernel::shape::build(&gp_kernel::shape::Shape::Cylinder { radius: outer, top_radius: outer, height: 6.6, segments: teeth * 6 }, &gp_kernel::shape::Fill::Solid, &gp_kernel::text::NoFonts).unwrap();
            let form = belt_tooth(b);
            let area: f64 = form.windows(2).map(|p| (p[1].x - p[0].x) * (p[0].y + p[1].y) / 2.0).sum::<f64>().abs();
            let missing = (disc.volume() - one.solid.volume()) / 6.6 / f64::from(teeth);
            // The rim is round and the land of the belt is straight, so a little less.
            assert!(missing < area + 1e-6 && missing > area * 0.93, "{} {teeth}: groove {missing}, tooth {area}", b.name);
            assert!((form.iter().map(|p| p.y).fold(0.0, f64::max) - b.tooth_depth).abs() < 1e-9);
        }
    }
}

/// HTD 5M in the table of a maker: 14° between the sides, 3.05 mm wide.
#[test]
fn the_sides_of_an_htd_tooth_lean_as_in_the_makers_table() {
    let form = belt_tooth(&HTD5M);
    // The long straight piece of the one side.
    let side = form.windows(2).filter(|p| p[0].x > 0.0).max_by(|a, b| a[0].distance(a[1]).total_cmp(&b[0].distance(b[1]))).unwrap();
    let way = side[1] - side[0];
    let lean = (-way.x).atan2(way.y).to_degrees();
    assert!((lean - 7.0).abs() < 0.01, "{lean}° from {side:?}");
    let wide = 2.0 * (side[0].x + side[0].y * lean.to_radians().tan());
    assert!((wide - 3.05).abs() < 0.1, "{wide} mm at the land");
    // The pieces follow each other without a corner.
    for p in form.windows(3) {
        assert!((p[1] - p[0]).angle_to(p[2] - p[1]).abs() < 0.5, "a corner at {}", p[1]);
    }
}

#[test]
fn rollers_sit_in_the_gaps_of_a_sprocket() {
    for c in [&ANSI25, &ANSI35] {
        for teeth in [9, 11, 17, 40] {
            let w = sprocket(c, teeth, 0.0, 0.05).unwrap();
            let s = sprocket_sizes(c, teeth);
            let roller = |x: f64| gp_kernel::shape::build(&gp_kernel::shape::Shape::Cylinder { radius: c.roller / 2.0, top_radius: c.roller / 2.0, height: s.width, segments: 32 }, &gp_kernel::shape::Fill::Solid, &gp_kernel::text::NoFonts).unwrap().translated(DVec3::new(x, 0.0, 0.0));
            assert!(overlap(&w.solid, &roller(s.pitch_radius)) < 1e-6, "{} {teeth}: the roller does not fit by {}, {s:?}", c.name, overlap(&w.solid, &roller(s.pitch_radius)));
            assert!(overlap(&w.solid, &roller(s.pitch_radius - 0.2)) > 0.01, "{} {teeth}: the seat is too deep", c.name);
            // It can leave straight outwards.
            for out in 1..20 {
                assert!(overlap(&w.solid, &roller(s.pitch_radius + f64::from(out) * 0.3)) < 1e-6);
            }
        }
    }
}

/// Pins or belt teeth stand in the gaps of every wheel.
#[test]
fn every_wheel_is_turned_to_the_belt() {
    let mut s = setup(C25, 12.0, 25.0, 110.0);
    s.idler = true;
    let d = drive(&s).unwrap();
    assert_eq!(d.wheels.len(), 3);
    let turns: Vec<Turn> = d.wheels.iter().map(|w| {
        let r = sprocket_sizes(&ANSI25, w.size as u32).pitch_radius;
        Turn { at: w.at, radius: if w.idler { -r } else { r }, around: 6.35 * w.size }
    }).collect();
    let r = route(&turns).unwrap();
    assert!((r.length - d.length).abs() < 1e-6);
    let mut seated = 0;
    for k in 0..d.count.unwrap() {
        let p = r.at(f64::from(k) * 6.35).0;
        for w in &d.wheels {
            let z = w.size;
            let radius = sprocket_sizes(&ANSI25, z as u32).pitch_radius;
            if (p.distance(w.at) - radius).abs() < 1e-6 {
                let teeth = ((p - w.at).to_angle().to_degrees() - w.turn_deg) / (360.0 / z);
                assert!((teeth - teeth.round()).abs() < 1e-6, "off by {} of a tooth", teeth - teeth.round());
                seated += 1;
            }
        }
    }
    assert!(seated > 14, "{seated}");
}

#[test]
fn a_full_turn_touches_nothing() {
    let round = Kind::Round(4.0);
    std::thread::scope(|scope| {
        for (kind, a, b, c, idler) in [(GT, 16.0, 40.0, 60.0, false), (GT, 20.0, 20.0, 90.0, true), (HTD, 16.0, 30.0, 120.0, false), (C25, 11.0, 24.0, 90.0, true), (C35, 12.0, 20.0, 130.0, false), (round, 24.0, 60.0, 100.0, false), (round, 24.0, 40.0, 130.0, true)] {
            scope.spawn(move || {
                let mut s = setup(kind, a, b, c);
                s.idler = idler;
                let d = drive(&s).unwrap();
                assert!(d.run.mesh().report().is_printable(), "the belt is not a closed solid");
                assert_eq!(d.wheels.len(), if idler { 3 } else { 2 });
                for step in 0..24 {
                    let turn = f64::from(step) * 15.0;
                    // The belt runs along with the wheels.
                    let run = d.strand.moved_to(d.strand.run_by(0, turn)).unwrap().solid().unwrap();
                    let solids: Vec<Solid> = d.wheels.iter().map(|w| standing(w, turn * w.ratio)).collect();
                    for (i, w) in solids.iter().enumerate() {
                        let common = overlap(w, &run);
                        assert!(common < 1e-6, "{a} {b}: the belt is {common} mm3 inside wheel {i} at {turn}");
                        assert!(solids[i + 1..].iter().all(|o| overlap(w, o) < 1e-9));
                    }
                }
                if idler {
                    assert!(d.wheels[1].ratio < 0.0, "a wheel on the back turns the other way");
                    assert!((d.distance - c).abs() < 1e-9, "with an idler the shafts stay");
                }
            });
        }
    });
}

#[test]
fn wheels_and_belts_are_printable_over_the_whole_range() {
    let fine = |s: &Solid, what: String| assert!(s.mesh().report().is_printable() && s.pieces().len() == 1, "{what}");
    for b in [&GT2, &HTD5M] {
        for teeth in [b.min_teeth, b.min_teeth + 1, 25, 73, 200] {
            for rims in [true, false] {
                for play in [0.0, 0.1, 0.2] {
                    fine(&pulley(b, teeth, 6.0, 2.0, rims, play).unwrap().solid, format!("{} {teeth} {rims} {play}", b.name));
                }
            }
        }
        for teeth in [40, 101, 250] {
            fine(&printed_belt(b, teeth, 6.0).unwrap(), format!("belt {teeth}"));
        }
    }
    for c in [&ANSI25, &ANSI35] {
        for teeth in [9, 10, 19, 60, 150] {
            fine(&sprocket(c, teeth, 3.0, 0.1).unwrap().solid, format!("{} {teeth}", c.name));
        }
    }
    for (cord, wide) in [(2.0, 8.0), (4.0, 30.0), (8.0, 200.0)] {
        fine(&round_pulley(cord, wide, 2.0).unwrap().solid, format!("round {cord}"));
    }
    assert!(pulley(&GT2, 8, 6.0, 3.0, true, 0.1).is_err());
    assert!(pulley(&GT2, 12, 6.0, 7.0, true, 0.1).is_err(), "no room for the shaft");
}

#[test]
fn a_printed_belt_has_its_length_at_the_cord() {
    // Its volume is the band and the teeth: the band is as long as the loop
    // in its own middle.
    let b = &GT2;
    let s = printed_belt(b, 100, 6.0).unwrap();
    let form = belt_tooth(b);
    let area: f64 = form.windows(2).map(|p| (p[1].x - p[0].x) * (p[0].y + p[1].y) / 2.0).sum::<f64>().abs();
    let thick = b.height - b.tooth_depth;
    let middle = 200.0 + std::f64::consts::TAU * ((b.height - b.tooth_depth - b.cord) - b.cord) / 2.0;
    let whole = 6.0 * (middle * thick + 100.0 * area);
    assert!((s.volume() / whole - 1.0).abs() < 0.01, "{} instead of {whole}", s.volume());
}

#[test]
fn more_than_two_shafts_and_what_cannot_be_done() {
    let s = Setup { sizes: vec![20.0, 30.0, 20.0], shafts: vec![DVec2::ZERO, DVec2::new(100.0, 0.0), DVec2::new(40.0, 70.0)], fixed: true, ..setup(GT, 20.0, 30.0, 100.0) };
    let d = drive(&s).unwrap();
    assert_eq!(d.wheels.len(), 3);
    assert!((d.wheels.iter().map(|w| w.wrap_deg).sum::<f64>() - 360.0).abs() < 1e-6);
    assert!((d.way - d.length).abs() <= 1.0 + 1e-9);
    assert_eq!(order(&[DVec2::ZERO, DVec2::new(40.0, 70.0), DVec2::new(100.0, 0.0)]), vec![0, 2, 1]);
    // A shaft in the middle of the others is not reached.
    let inside = Setup { sizes: vec![20.0; 4], shafts: vec![DVec2::ZERO, DVec2::new(200.0, 0.0), DVec2::new(100.0, 40.0), DVec2::new(100.0, 180.0)], fixed: true, ..setup(GT, 20.0, 20.0, 100.0) };
    assert!(drive(&inside).is_err());
    assert!(drive(&setup(GT, 20.0, 60.0, 20.0)).is_err());
}

#[test]
fn a_chain_has_every_link_and_roller_also_on_the_wheels() {
    for (kind, c, a, b, distance) in [(C25, &ANSI25, 9.0, 31.0, 90.0), (C35, &ANSI35, 12.0, 20.0, 130.0)] {
        let d = drive(&setup(kind, a, b, distance)).unwrap();
        let links = d.count.unwrap() as usize;
        for mm in [0.0, 0.3 * c.pitch, 1.9 * c.pitch] {
            let run = d.strand.moved_to(mm).unwrap().solid().unwrap();
            assert!(run.mesh().report().is_printable());
            // Cut through the middle there is nothing but rollers.
            let thin = gp_kernel::shape::build(&gp_kernel::shape::Shape::Box { size: [1000.0, 1000.0, 0.1] }, &gp_kernel::shape::Fill::Solid, &gp_kernel::text::NoFonts).unwrap();
            let rollers = run.intersection_opt(&thin).unwrap();
            let one = 10.0 / 2.0 * (c.roller / 2.0).powi(2) * (std::f64::consts::TAU / 10.0).sin() * 0.1;
            assert!((rollers.volume() / one - links as f64).abs() < 0.01, "{} rollers of {links}", rollers.volume() / one);
        }
    }
}

#[test]
fn a_belt_that_has_run_one_tooth_looks_the_same() {
    for (kind, by) in [(GT, 1.0), (HTD, 1.0), (C25, 2.0)] {
        let d = drive(&setup(kind, 16.0, 30.0, 120.0)).unwrap();
        let pitch = match kind {
            Kind::Toothed(b) => b.pitch,
            Kind::Chain(c) => c.pitch,
            Kind::Round(_) => unreachable!(),
        };
        assert_eq!(d.strand.moved_to(7.0 * by * pitch).unwrap(), d.strand);
        assert_ne!(d.strand.moved_to(7.0 * by * pitch + 0.5).unwrap().solid().unwrap().mesh(), d.run.mesh());
    }
    // A full turn of a wheel of 16 teeth is 16 teeth of belt.
    let d = drive(&setup(GT, 16.0, 30.0, 120.0)).unwrap();
    assert!((d.strand.run_by(0, 360.0) - 32.0).abs() < 1e-9 && (d.strand.run_by(1, 360.0) - 60.0).abs() < 1e-9);
}

#[test]
fn what_is_drawn_of_a_belt_is_its_solid_with_the_edges_of_that() {
    // Each edge with its ends in order, and the edges in order.
    let sorted = |edges: &[[[f64; 3]; 2]]| {
        let less = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x.total_cmp(y)).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal);
        let mut edges: Vec<[[f64; 3]; 2]> = edges.iter().map(|e| if less(&e[0], &e[1]).is_gt() { [e[1], e[0]] } else { *e }).collect();
        edges.sort_by(|a, b| less(a.as_flattened(), b.as_flattened()));
        edges
    };
    for (kind, a, b, c, idler) in [(GT, 12.0, 40.0, 60.0, false), (GT, 20.0, 20.0, 90.0, true), (HTD, 14.0, 30.0, 120.0, false), (C25, 11.0, 24.0, 90.0, true), (C35, 12.0, 20.0, 130.0, false), (Kind::Round(4.0), 24.0, 60.0, 100.0, false), (Kind::Round(3.0), 24.0, 40.0, 130.0, true)] {
        let mut s = setup(kind, a, b, c);
        s.idler = idler;
        s.bores = vec![3.0, 3.0];
        let d = drive(&s).unwrap();
        for part in [0.0, 0.23, 0.61] {
            let strand = d.strand.moved_to(part * d.strand.repeats().unwrap()).unwrap();
            let looks = strand.looks().unwrap();
            let what = format!("{} {a} {b} at {part}", strand.name());
            assert!(looks.mesh.report().is_printable(), "{what}: {:?}", looks.mesh.report());
            assert!(!looks.edges.is_empty() && sorted(&looks.edges) == sorted(&looks.mesh.feature_edges(28.0)), "{what}: other edges than the mesh has");
            // The solid has the same surface, point for point.
            let solid = strand.solid().unwrap();
            let (mesh, report) = (solid.mesh(), looks.mesh.report());
            assert_eq!((mesh.positions.len(), mesh.tris.len()), (looks.mesh.positions.len(), looks.mesh.tris.len()), "{what}");
            assert!((solid.volume() / report.volume - 1.0).abs() < 1e-9, "{what}");
            let (lo, hi) = solid.bounds();
            assert!(((hi - lo) - DVec3::from_array(report.size)).abs().max_element() < 1e-9, "{what}");
            assert_eq!(sorted(&mesh.feature_edges(28.0)), sorted(&looks.edges), "{what}");
        }
    }
    // What cannot be made is refused by both alike.
    let mut odd = drive(&setup(GT, 20.0, 20.0, 90.0)).unwrap().strand;
    odd.wheels[1][3] = 0.0;
    assert_eq!(odd.looks().err(), odd.solid().err());
    assert!(odd.looks().is_err());
}
