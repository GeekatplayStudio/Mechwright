//! Cycloidal and strain-wave drives and the gearbox helper: ratios, no
//! overlap while they turn, printable over the whole range.

use glam::{DMat4, DVec3};
use gp_kernel::Solid;
use gp_kernel::reducers::*;

fn turn(deg: f64) -> DMat4 {
    DMat4::from_rotation_z(deg.to_radians())
}

/// The parts when the input has turned: a carried part turns round its own
/// middle and goes along with what carries it.
fn standing(parts: &[Part], input_deg: f64) -> Vec<Solid> {
    parts.iter().map(|p| {
        let place = DMat4::from_translation(DVec3::from_array(p.at));
        let own = place * turn(p.turn_deg + input_deg * p.ratio.unwrap_or(0.0));
        let carried = p.parent.map_or(DMat4::IDENTITY, |i| turn(input_deg * parts[i].ratio.unwrap_or(0.0)));
        p.solid.transformed(&(carried * own))
    }).collect()
}

fn overlap(a: &Solid, b: &Solid) -> f64 {
    a.intersection_opt(b).map_or(0.0, |s| s.volume())
}

fn printable(s: &Solid) -> bool {
    s.mesh().report().is_printable() && s.pieces().len() == 1
}

#[test]
fn a_cycloidal_reducer_runs_a_full_turn_without_touching_too_deep() {
    std::thread::scope(|scope| {
        for (ratio, wide, discs) in [(11, 70.0, 2), (6, 60.0, 1), (20, 90.0, 2), (15, 80.0, 1)] {
            scope.spawn(move || {
                let c = Cycloid::plan(ratio, wide, discs, 6.0, 5.0, 0.15).unwrap();
                let parts = c.parts().unwrap();
                assert_eq!(parts.len(), 3 + discs as usize);
                assert!(parts.iter().all(|p| printable(&p.solid)));
                for step in 0..=60 {
                    let deg = f64::from(step) * 6.0;
                    let s = standing(&parts, deg);
                    for i in 0..s.len() {
                        for j in i + 1..s.len() {
                            let common = overlap(&s[i], &s[j]);
                            assert!(common < 1e-4, "{ratio}: {} is {common} mm3 inside {} at {deg}", parts[i].name, parts[j].name);
                        }
                    }
                }
            });
        }
    });
}

#[test]
fn the_disc_stays_in_touch_with_the_ring_and_the_output() {
    let c = Cycloid::plan(11, 70.0, 2, 6.0, 5.0, 0.15).unwrap();
    let parts = c.parts().unwrap();
    for deg in [0.0, 37.0, 180.0, 305.0] {
        let s = standing(&parts, deg);
        for disc in [2, 3] {
            // The gap is the play that was asked for: not less, not more.
            let ring = s[1].min_gap(&s[disc], 2.0);
            assert!((ring - 0.15).abs() < 0.04, "gap to the ring {ring} at {deg}");
            let pins = s[4].min_gap(&s[disc], 2.0);
            assert!((pins - 0.15).abs() < 0.04, "gap to the output pins {pins} at {deg}");
        }
    }
    // One turn of the input: the disc is back in the middle of its orbit
    // and has turned back by one lobe.
    let rel = parts[2].ratio.unwrap() * 360.0 + 360.0;
    assert!((rel + 360.0 / 11.0).abs() < 1e-9 && (parts[4].ratio.unwrap() + 1.0 / 11.0).abs() < 1e-12);
    assert!(c.backlash_deg() > 0.2 && c.backlash_deg() < 3.0, "{}", c.backlash_deg());
}

#[test]
fn cycloidal_reducers_are_printable_over_the_range_or_refused() {
    let (mut made, mut refused) = (0, 0);
    for ratio in [5, 7, 10, 13, 25, 40, 60] {
        for wide in [40.0, 60.0, 100.0, 200.0] {
            for discs in [1, 2] {
                match Cycloid::plan(ratio, wide, discs, 5.0, 5.0, 0.2) {
                    Ok(c) => {
                        made += 1;
                        for p in c.parts().unwrap() {
                            assert!(printable(&p.solid), "{} of {ratio} {wide} {discs}", p.name);
                        }
                    }
                    Err(_) => refused += 1,
                }
            }
        }
    }
    assert!(made > 25, "{made} made, {refused} refused");
    assert!(Cycloid::plan(60, 40.0, 2, 5.0, 5.0, 0.2).is_err());
}

#[test]
fn a_strain_wave_drive_runs_without_overlap() {
    std::thread::scope(|scope| {
        for (ratio, wide) in [(30, 70.0), (20, 60.0), (50, 110.0)] {
            scope.spawn(move || {
                let s = strain_wave(ratio, wide, 8.0, 0.8, 5.0, 0.1).unwrap();
                assert_eq!(s.cup.teeth, 2 * ratio);
                assert!(printable(&s.ring) && printable(&s.plug) && printable(&s.cup.build().unwrap()));
                assert!(printable(&FlexCup { bent: false, ..s.cup }.build().unwrap()));
                let up = DVec3::new(0.0, 0.0, s.band_at);
                let ring = s.ring.translated(up);
                let mut closest = f64::MAX;
                for step in 0..=72 {
                    let input = f64::from(step) * 5.0;
                    let output = -input / f64::from(ratio);
                    let cup = FlexCup { wave_deg: input - output, ..s.cup }.build().unwrap().transformed(&turn(output));
                    let plug = s.plug.translated(up).transformed(&turn(input));
                    assert!(overlap(&cup, &ring) < 1e-4, "{ratio}: teeth overlap by {} at {input}", overlap(&cup, &ring));
                    assert!(overlap(&cup, &plug) < 1e-4, "{ratio}: the plug is {} inside at {input}", overlap(&cup, &plug));
                    if step % 9 == 0 {
                        closest = closest.min(cup.min_gap(&ring, 2.0));
                    }
                }
                assert!(closest > 0.05 && closest < 0.2, "the teeth are {closest} apart");
                assert!(s.cup.strain() < 0.01, "{}", s.cup.strain());
            });
        }
    });
}

#[test]
fn strain_wave_drives_are_printable_over_the_range_or_refused() {
    for ratio in [15, 25, 40, 80] {
        for wide in [40.0, 70.0, 150.0, 220.0] {
            for wall in [0.6, 1.2] {
                if let Ok(s) = strain_wave(ratio, wide, 8.0, wall, 5.0, 0.1) {
                    let ring = s.ring.pieces().len();
                    assert!(printable(&s.ring) && printable(&s.plug) && printable(&s.cup.build().unwrap()), "{ratio} {wide} {wall}: {ring}");
                    assert!(printable(&FlexCup { bent: false, ..s.cup }.build().unwrap()), "{ratio} {wide} {wall}");
                } else {
                    assert!(wide < 150.0 || ratio == 80 && wide < 220.0, "{ratio} {wide} {wall} refused");
                }
            }
        }
    }
    assert!(strain_wave(60, 40.0, 8.0, 0.8, 5.0, 0.1).is_err());
}

#[test]
fn a_gearbox_is_planned_from_speeds_and_a_torque() {
    let w = Wanted { motor_rpm: 3000.0, out_rpm: 60.0, torque: 2.0, strength: 48.0, bore: 5.0, printer: Default::default() };
    let plans = plan_gearbox(&w).unwrap();
    assert!(plans[0].stages.len() <= plans[1].stages.len().max(plans[2].stages.len()));
    for p in &plans {
        assert!((p.ratio() / 50.0 - 1.0).abs() < 0.02, "{}", p.ratio());
        // Work it out again by hand, from the motor to the output.
        let (mut torque, mut rpm) = (p.motor_torque, 3000.0);
        for s in &p.stages {
            let (a, b) = s.gears(true, &w);
            let stress = gp_kernel::gear_loads::pair_stress(&a, &b, 1000.0 * torque, rpm);
            assert!((48.0 / stress - s.safety).abs() < 1e-6 && s.safety >= SAFETY);
            // The plain Lewis formula of the books is close to it.
            let plain = 2000.0 * torque / (s.module * f64::from(s.pinion)) / (s.width * s.module * (0.484 - 2.87 / f64::from(s.pinion)));
            assert!((0.8..2.2).contains(&(stress / plain)), "{}", stress / plain);
            torque *= f64::from(s.wheel) / f64::from(s.pinion) * STAGE_EFFICIENCY;
            rpm *= f64::from(s.pinion) / f64::from(s.wheel);
        }
        assert!((torque - 2.0).abs() < 1e-9);
    }
    assert!(plan_gearbox(&Wanted { out_rpm: 4000.0, ..w.clone() }).is_err());
    assert!(plan_gearbox(&Wanted { torque: 1e6, ..w }).is_err());
}

#[test]
fn a_bent_cup_is_ready_fast_enough_to_be_shown_moving() {
    let s = strain_wave(30, 70.0, 8.0, 0.8, 5.0, 0.1).unwrap();
    s.cup.build().unwrap();
    let start = std::time::Instant::now();
    for i in 0..10 {
        FlexCup { wave_deg: f64::from(i) * 7.0, ..s.cup }.build().unwrap();
    }
    let each = start.elapsed().as_secs_f64() / 10.0;
    println!("{:.1} ms", each * 1e3);
    assert!(each < 0.25, "{each} s");
}
