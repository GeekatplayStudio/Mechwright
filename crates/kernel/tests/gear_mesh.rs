//! Matched gears proved with solids: turned through more than a tooth in
//! small steps they never cut into each other, and never stand further
//! apart than their play explains.

use gp_kernel::gear_train::{self, Change, MatchOptions, MatchReport, Situation};
use gp_kernel::gears::{GearKind, GearSpec};
use gp_kernel::glam::{DMat4, DQuat, DVec3};
use gp_kernel::mesh::Solid;
use gp_kernel::scene::{Document, Id, JointKind, to_transform};
use gp_kernel::shape::{Fill, Shape, Transform};

/// With smooth flanks, so that what is measured is the tooth form and not
/// the few straight pieces it is printed in.
fn gear(kind: GearKind, teeth: u32) -> GearSpec {
    GearSpec { kind, teeth, flank_points: 12, ..Default::default() }
}

fn put(doc: &mut Document, spec: GearSpec, pos: [f64; 3], rot: [f64; 3]) -> Id {
    doc.add(Shape::Gear(spec), Fill::Solid, Transform { pos, rot_deg: rot })
}

fn solid(doc: &Document, id: Id) -> Solid {
    let Shape::Gear(spec) = &doc.part(id).unwrap().shape else { panic!("not a gear") };
    spec.build().unwrap_or_else(|e| panic!("{spec:?}: {e}"))
}

fn spec(doc: &Document, id: Id) -> GearSpec {
    let Shape::Gear(spec) = &doc.part(id).unwrap().shape else { panic!("not a gear") };
    spec.clone()
}

/// Turn everything somewhere in space, joints and all.
fn tilt(doc: &mut Document, m: DMat4) {
    for p in &mut doc.parts {
        p.transform = to_transform(&(m * p.transform.matrix()));
    }
    for j in &mut doc.joints {
        j.origin = m.transform_point3(DVec3::from_array(j.origin)).to_array();
        j.axis = m.transform_vector3(DVec3::from_array(j.axis)).to_array();
    }
}

/// Drive the main gear over a tooth and a bit and look at every pair:
/// (largest overlap in mm3, largest gap in mm).
fn run(doc: &mut Document, report: &MatchReport, steps: u32) -> (f64, f64) {
    let main = report.gears[0].joint.unwrap();
    let first = spec(doc, report.gears[0].id);
    let whole = if first.kind == GearKind::Rack { 1.1 * std::f64::consts::PI * first.module } else { 1.1 * 360.0 / f64::from(first.teeth) };
    let base: Vec<(Id, Solid)> = report.gears.iter().filter(|g| g.status != "skipped").map(|g| (g.id, solid(doc, g.id))).collect();
    let start = doc.joints.iter().find(|j| j.id == main).unwrap().value;
    let (mut cut, mut gap) = (0.0f64, 0.0f64);
    for step in 0..=steps {
        doc.drive(main, start + whole * f64::from(step) / f64::from(steps));
        let at = |id: Id| base.iter().find(|b| b.0 == id).unwrap().1.transformed(&doc.pose(doc.part(id).unwrap()));
        for g in report.gears.iter().filter(|g| g.driver.is_some() && g.situation != Some(Situation::Shaft)) {
            let (a, b) = (at(g.driver.unwrap()), at(g.id));
            cut = cut.max(a.intersection_opt(&b).map_or(0.0, |c| c.volume()));
            gap = gap.max(a.min_gap(&b, 3.0));
        }
    }
    (cut, gap)
}

/// Match, check that all were matched, and prove it with solids.
fn proves(name: &str, doc: &mut Document, ids: &[Id], how: &[Situation]) -> MatchReport {
    let report = doc.match_gears(ids, &MatchOptions::default()).unwrap();
    let got: Vec<_> = report.gears.iter().skip(1).map(|g| g.situation).collect();
    assert_eq!(got, how.iter().map(|h| Some(*h)).collect::<Vec<_>>(), "{name}: {report:#?}");
    let play = ids.iter().map(|id| spec(doc, *id).backlash).fold(0.0, f64::max);
    let (cut, gap) = run(doc, &report, 14);
    eprintln!("{name}: overlap {cut:.5} mm3, gap {gap:.4} mm");
    assert!(cut < 0.002, "{name}: the teeth cut into each other by {cut} mm3");
    // Teeth in the middle of their gap have half the play on each side.
    assert!(gap < play / 2.0 + 0.03, "{name}: the teeth stand {gap} mm apart");
    for p in gear_train::pairs(doc) {
        assert!(gear_train::fits(doc, &p), "{name}: {p:?} is not seen as a pair that fits");
    }
    report
}

fn tilts() -> [DMat4; 3] {
    [
        DMat4::IDENTITY,
        DMat4::from_rotation_translation(DQuat::from_rotation_x(std::f64::consts::FRAC_PI_2), DVec3::new(10.0, -5.0, 30.0)),
        DMat4::from_rotation_translation(DQuat::from_euler(gp_kernel::glam::EulerRot::ZYX, 0.7, -0.9, 1.3), DVec3::new(-20.0, 40.0, 15.0)),
    ]
}

#[test]
fn spur_helical_and_herringbone_pairs() {
    for (kind, a, b, x) in [
        (GearKind::Spur, 20, 20, 42.0),
        (GearKind::Spur, 12, 40, 55.0),
        (GearKind::Spur, 8, 9, 20.0),
        (GearKind::Spur, 6, 60, 70.0),
        (GearKind::Spur, 6, 6, 14.0),
        (GearKind::Helical { helix_deg: 20.0 }, 14, 30, 48.0),
        (GearKind::Helical { helix_deg: -35.0 }, 20, 20, 50.0),
        (GearKind::Herringbone { helix_deg: 25.0 }, 16, 24, 45.0),
    ] {
        for (i, m) in tilts().into_iter().enumerate() {
            let mut doc = Document::default();
            let bore = if a < 9 { 2.0 } else { 5.0 };
            let p = put(&mut doc, GearSpec { bore, ..gear(kind, a) }, [0.0; 3], [0.0, 0.0, 7.0]);
            let turned = if i == 1 { [180.0, 0.0, 31.0] } else { [0.0, 0.0, 31.0] };
            let lift = if i == 1 { 8.0 } else { 1.0 };
            let q = put(&mut doc, GearSpec { bore, ..gear(GearKind::Spur, b) }, [x * 0.8, x * 0.6, lift], turned);
            tilt(&mut doc, m);
            proves(&format!("{kind:?} {a}:{b} placed {i}"), &mut doc, &[p, q], &[Situation::Outside]);
            assert!(spec(&doc, q).teeth.abs_diff(b) <= 4);
        }
    }
}

#[test]
fn the_usual_coarse_flanks_only_add_a_little_play() {
    for (a, b) in [(12, 40), (20, 20), (17, 50)] {
        let mut doc = Document::default();
        let p = put(&mut doc, GearSpec { teeth: a, ..Default::default() }, [0.0; 3], [0.0; 3]);
        let q = put(&mut doc, GearSpec { teeth: b, ..Default::default() }, [f64::from(a + b), 0.0, 0.0], [0.0; 3]);
        let r = doc.match_gears(&[p, q], &MatchOptions::default()).unwrap();
        let (cut, gap) = run(&mut doc, &r, 14);
        // Straight pieces lie inside the curve, by less than 0.05 mm each.
        assert!(cut < 0.002 && gap < 0.15, "{a}:{b}: {cut} {gap}");
    }
}

#[test]
fn rings_with_a_gear_inside() {
    for (ring, inner) in [(48, 20), (40, 12), (48, 40), (24, 12), (90, 30), (36, 24)] {
        for (i, m) in tilts().into_iter().enumerate() {
            for ring_leads in [true, false] {
                let mut doc = Document::default();
                let r = put(&mut doc, gear(GearKind::Ring { rim: 4.0, smallest_mate: 12 }, ring), [0.0; 3], [0.0, 0.0, 4.0]);
                let p = put(&mut doc, gear(GearKind::Spur, inner), [0.0, f64::from(ring - inner) + 1.0, 0.5], [0.0, 0.0, 11.0]);
                tilt(&mut doc, m);
                let order = if ring_leads { [r, p] } else { [p, r] };
                let report = proves(&format!("ring {ring} with {inner}, placed {i}, ring leads {ring_leads}"), &mut doc, &order, &[Situation::Inside]);
                assert_eq!(report.gears[1].turns, "same");
                assert_eq!((spec(&doc, r).teeth, spec(&doc, p).teeth), (ring, inner));
            }
        }
    }
}

#[test]
fn racks_drive_and_are_driven() {
    for helix in [0.0, 20.0, -30.0] {
        for teeth in [10, 17, 30] {
            for (i, m) in tilts().into_iter().enumerate() {
                for rack_leads in [true, false] {
                    let mut doc = Document::default();
                    let kind = if helix == 0.0 { GearKind::Spur } else { GearKind::Helical { helix_deg: helix } };
                    let g = put(&mut doc, GearSpec { module: 1.5, bore: 3.0, ..gear(kind, teeth) }, [3.0, 0.75 * f64::from(teeth) + 2.0, 0.0], [0.0, 0.0, 5.0]);
                    let r = put(&mut doc, GearSpec { module: 1.5, slant_deg: if rack_leads { -helix } else { 0.0 }, ..gear(GearKind::Rack, 20) }, [0.0; 3], [0.0; 3]);
                    tilt(&mut doc, m);
                    let order = if rack_leads { [r, g] } else { [g, r] };
                    proves(&format!("rack with {teeth} teeth at {helix}, placed {i}, rack leads {rack_leads}"), &mut doc, &order, &[Situation::Rack]);
                }
            }
        }
    }
}

#[test]
fn worms_turn_their_wheels() {
    for (starts, q, teeth, left_hand) in [(1, 10.0, 20, false), (1, 10.0, 40, true), (2, 10.0, 30, false), (4, 8.0, 24, true), (1, 16.0, 30, false)] {
        for (i, m) in tilts().into_iter().enumerate() {
            let mut doc = Document::default();
            let worm = GearSpec { left_hand, ..gear(GearKind::Worm { diameter_factor: q, length: 40.0 }, starts) };
            // The worm lies along X beside a plain gear.
            let w = put(&mut doc, worm, [-20.0, 0.0, 4.0], [0.0, 90.0, 0.0]);
            let g = put(&mut doc, gear(GearKind::Spur, teeth), [2.0, -f64::from(teeth) - q - 1.0, 0.0], [0.0, 0.0, 13.0]);
            tilt(&mut doc, m);
            let name = format!("worm {starts} q {q} with {teeth}, left {left_hand}, placed {i}");
            let report = proves(&name, &mut doc, &[w, g], &[Situation::Worm]);
            assert!((report.gears[1].ratio - f64::from(starts) / f64::from(teeth)).abs() < 1e-9);
            assert_eq!(report.gears[1].new.as_ref().unwrap().hand, Some(if left_hand { "left" } else { "right" }));
            // And a fresh worm on that wheel, with the wheel leading.
            let mut doc2 = Document::default();
            let g2 = put(&mut doc2, spec(&doc, g), [0.0; 3], [0.0, 0.0, 9.0]);
            let w2 = put(&mut doc2, gear(GearKind::Worm { diameter_factor: 12.0, length: 40.0 }, 1), [f64::from(teeth) + 11.0, 20.0, 5.0], [90.0, 0.0, 0.0]);
            tilt(&mut doc2, m);
            proves(&format!("{name}, wheel first"), &mut doc2, &[g2, w2], &[Situation::Worm]);
        }
    }
}

#[test]
fn bevel_pairs_share_their_cone_tip() {
    for (a, b) in [(20, 20), (12, 24), (24, 12), (16, 40), (30, 17)] {
        for (i, m) in tilts().into_iter().enumerate() {
            let mut doc = Document::default();
            let p = put(&mut doc, gear(GearKind::Bevel { mate_teeth: b }, a), [0.0; 3], [0.0, 0.0, 3.0]);
            // A plain gear standing beside it, roughly where it should be.
            let q = put(&mut doc, gear(GearKind::Spur, 18), [f64::from(a) + 1.0, 2.0, f64::from(b)], [0.0, -90.0, 0.0]);
            tilt(&mut doc, m);
            let report = proves(&format!("bevel {a}:{b} placed {i}"), &mut doc, &[p, q], &[Situation::Bevel]);
            assert_eq!(report.gears[1].turns, "across");
            assert_eq!(spec(&doc, q).teeth, b);
        }
    }
}

#[test]
fn spiral_bevel_pairs_fit_like_straight_ones() {
    for (a, b, spiral_deg, axes_deg) in [(20, 20, 35.0, 90.0), (12, 24, -35.0, 90.0), (24, 12, 25.0, 90.0), (16, 40, 45.0, 90.0), (18, 22, 30.0, 60.0), (18, 22, -30.0, 110.0)] {
        for (i, m) in tilts().into_iter().enumerate() {
            let mut doc = Document::default();
            let p = put(&mut doc, GearSpec { spiral_deg, axes_deg, ..gear(GearKind::Bevel { mate_teeth: b }, a) }, [0.0; 3], [0.0, 0.0, 3.0]);
            let q = put(&mut doc, gear(GearKind::Spur, 18), [f64::from(a) + 1.0, 2.0, f64::from(b)], [0.0, -axes_deg, 0.0]);
            tilt(&mut doc, m);
            proves(&format!("spiral {spiral_deg} bevel {a}:{b} at {axes_deg} placed {i}"), &mut doc, &[p, q], &[Situation::Bevel]);
            assert_eq!((spec(&doc, q).teeth, spec(&doc, q).spiral_deg), (b, -spiral_deg), "the other hand");
        }
    }
}

#[test]
fn a_crown_gear_runs_with_the_spur_gear_across_it() {
    for (pinion, crown, module, pressure_angle_deg) in [(12, 40, 2.0, 20.0), (18, 45, 2.0, 20.0), (8, 40, 1.5, 20.0), (17, 90, 1.0, 20.0), (24, 60, 1.5, 25.0), (12, 120, 1.0, 20.0), (20, 20, 2.0, 20.0)] {
        for (i, m) in tilts().into_iter().enumerate() {
            let wheel = GearSpec { module, pressure_angle_deg, bore: 3.0, ..gear(GearKind::Crown { mate_teeth: pinion }, crown) };
            let small = GearSpec { module, pressure_angle_deg, bore: 3.0, ..gear(GearKind::Spur, pinion) };
            let (r, high) = (wheel.pitch_radius(), 8.0 + small.pitch_radius());
            // The crown gear leads, and another gear becomes its pinion.
            let mut doc = Document::default();
            let p = put(&mut doc, wheel.clone(), [0.0; 3], [0.0, 0.0, 3.0]);
            let q = put(&mut doc, GearSpec { bore: 3.0, ..gear(GearKind::Spur, 11) }, [r, 1.0, high + 1.0], [0.0, if i == 1 { -90.0 } else { 90.0 }, 0.0]);
            tilt(&mut doc, m);
            let name = format!("crown {crown} with {pinion}, module {module}, placed {i}");
            let report = proves(&name, &mut doc, &[p, q], &[Situation::Crown]);
            assert_eq!((spec(&doc, q).teeth, report.gears[1].turns), (pinion, "across"));
            assert!((report.gears[1].ratio - f64::from(crown) / f64::from(pinion)).abs() < 1e-9);
            // The spur gear leads, and the crown gear is cut for it.
            let mut doc = Document::default();
            let q = put(&mut doc, small, [r, 0.0, high], [0.0, 90.0, 0.0]);
            let p = put(&mut doc, GearSpec { module: 1.7, ..gear(GearKind::Crown { mate_teeth: 9 }, (2.0 * r / 1.7) as u32) }, [1.0, 0.0, 0.0], [0.0; 3]);
            tilt(&mut doc, m);
            proves(&format!("{name}, the pinion leads"), &mut doc, &[q, p], &[Situation::Crown]);
            assert_eq!(spec(&doc, p).kind, GearKind::Crown { mate_teeth: pinion });
        }
    }
}

#[test]
fn a_crown_gear_says_what_it_needs() {
    // Every size named in a refusal works.
    for (pinion, crown) in [(12, 12), (15, 14), (8, 9), (40, 30)] {
        let g = gear(GearKind::Crown { mate_teeth: pinion }, crown);
        let said = g.build().err().map(|e| e.to_string()).unwrap_or_default();
        let need: u32 = said.rsplit(' ').next().unwrap().parse().unwrap_or_else(|_| panic!("{pinion}:{crown} says {said}"));
        eprintln!("a pinion of {pinion} needs {need}");
        assert!(GearSpec { teeth: need, ..g.clone() }.build().is_ok() && GearSpec { teeth: need - 1, ..g }.build().is_err());
    }
    let thin = GearSpec { thickness: 3.0, ..gear(GearKind::Crown { mate_teeth: 12 }, 40) };
    let said = thin.build().err().unwrap().to_string();
    let least: f64 = said.split(' ').rev().nth(2).unwrap().parse().unwrap();
    assert!(GearSpec { thickness: least, ..thin }.build().is_ok(), "{said}");
    // Leaning teeth cannot lead it, and it does not run on a shaft beside.
    for (kind, rot, code) in [(GearKind::Helical { helix_deg: 20.0 }, [0.0, 90.0, 0.0], "crown-spur"), (GearKind::Spur, [0.0; 3], "")] {
        let mut doc = Document::default();
        let q = put(&mut doc, gear(kind, 12), [40.0, 0.0, 20.0], rot);
        let p = put(&mut doc, gear(GearKind::Crown { mate_teeth: 12 }, 40), [0.0; 3], [0.0; 3]);
        let r = doc.match_gears(&[q, p], &MatchOptions::default()).unwrap();
        assert_eq!(r.gears[1].notes.first().map_or("", |n| n.code), code);
    }
}

#[test]
fn a_compound_train_of_five() {
    // 1 drives 2; 3 stands on the shaft of 2 and drives 4, 4 drives 5.
    let mut doc = Document::default();
    let one = put(&mut doc, gear(GearKind::Spur, 15), [0.0; 3], [0.0; 3]);
    let two = put(&mut doc, GearSpec { module: 1.6, ..gear(GearKind::Spur, 50) }, [56.0, 0.0, 0.0], [0.0; 3]);
    let three = put(&mut doc, GearSpec { module: 3.0, ..gear(GearKind::Spur, 10) }, [55.0, 1.0, 8.5], [0.0; 3]);
    let four = put(&mut doc, gear(GearKind::Spur, 30), [56.0, 47.0, 8.0], [0.0; 3]);
    let five = put(&mut doc, GearSpec { module: 1.0, ..gear(GearKind::Spur, 40) }, [10.0, 60.0, 9.0], [0.0; 3]);
    use Situation::*;
    let report = proves("five gears", &mut doc, &[one, two, three, four, five], &[Outside, Shaft, Outside, Outside]);
    assert!(report.trouble.is_empty(), "{:?}", report.trouble);
    assert_eq!(report.gears[2].driver, Some(two));
    assert_eq!(report.gears[3].driver, Some(three));
    let z = |id| f64::from(spec(&doc, id).teeth);
    let whole = z(one) / z(two) * z(three) / z(four) * z(four) / z(five);
    assert!((report.gears[4].ratio_to_main - whole).abs() < 1e-9);
    // 2 turns against 1, 3 with 2, 4 against 3, 5 against 4.
    assert_eq!(report.gears.iter().map(|g| g.turns).collect::<Vec<_>>(), ["same", "opposite", "opposite", "same", "opposite"]);
    // Three stays on the shaft of two.
    assert!((doc.part(three).unwrap().transform.pos[0] - doc.part(two).unwrap().transform.pos[0]).abs() < 1e-9);
    // Matching once more changes nothing.
    let before = doc.clone();
    let again = doc.match_gears(&[one, two, three, four, five], &MatchOptions::default()).unwrap();
    assert!(again.gears.iter().all(|g| g.moved_mm < 1e-6), "{again:#?}");
    for (a, b) in before.parts.iter().zip(&doc.parts) {
        assert_eq!(a.shape, b.shape);
        for k in 0..3 {
            assert!((a.transform.rot_deg[k] - b.transform.rot_deg[k]).abs() < 1e-4 && (a.transform.pos[k] - b.transform.pos[k]).abs() < 1e-6);
        }
    }
    assert_eq!(doc.links.len(), 4);
}

#[test]
fn gears_with_joints_values_and_attached_parts_stay_whole() {
    let mut doc = Document::default();
    let one = put(&mut doc, gear(GearKind::Spur, 20), [0.0; 3], [0.0; 3]);
    let two = put(&mut doc, gear(GearKind::Spur, 24), [46.0, 0.0, 3.0], [0.0; 3]);
    let j1 = doc.add_joint(one, JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]);
    let j2 = doc.add_joint(two, JointKind::Hinge, [46.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
    // A pointer fixed to the second gear, and a door that swings on it.
    let pointer = doc.add(Shape::Box { size: [4.0, 4.0, 10.0] }, Fill::Solid, Transform::at([56.0, 0.0, 11.0]));
    let door = doc.add(Shape::Box { size: [2.0, 9.0, 2.0] }, Fill::Solid, Transform::at([56.0, 5.0, 22.0]));
    doc.set_parent(pointer, Some(two)).unwrap();
    doc.set_parent(door, Some(pointer)).unwrap();
    let j3 = doc.add_joint(door, JointKind::Hinge, [56.0, 0.0, 22.0], [1.0, 0.0, 0.0]);
    doc.drive(j1, 13.0);
    doc.drive(j2, -77.0);
    doc.drive(j3, 30.0);
    let pose = |doc: &Document, id: Id| doc.pose(doc.part(id).unwrap());
    let main = pose(&doc, one);
    let seen = |doc: &Document| [pointer, door].map(|id| pose(doc, two).inverse() * pose(doc, id));
    let before = seen(&doc);
    proves("with joints", &mut doc, &[one, two], &[Situation::Outside]);
    assert_eq!(doc.joints.len(), 3);
    assert!(doc.joints.iter().any(|j| j.id == j2), "the gear keeps its joint");
    let _ = main;
    for (a, b) in before.iter().zip(seen(&doc)) {
        assert!(a.abs_diff_eq(b, 1e-5), "{a} {b}");
    }
}

#[test]
fn a_gear_on_a_shaft_takes_its_shaft_along() {
    let mut doc = Document::default();
    let one = put(&mut doc, gear(GearKind::Spur, 20), [0.0; 3], [0.0; 3]);
    let shaft = doc.add(Shape::Cylinder { radius: 2.4, top_radius: 2.4, height: 40.0, segments: 24 }, Fill::Solid, Transform::at([43.0, 0.0, -10.0]));
    let two = put(&mut doc, gear(GearKind::Spur, 20), [43.0, 0.0, 0.0], [0.0; 3]);
    let j = doc.add_joint(shaft, JointKind::Hinge, [43.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    doc.set_parent(two, Some(shaft)).unwrap();
    let r = proves("on a shaft", &mut doc, &[one, two], &[Situation::Outside]);
    assert_eq!(r.gears[1].joint, Some(j));
    assert!((doc.part(shaft).unwrap().transform.pos[0] - 40.0).abs() < 1e-6);
    assert_eq!(doc.part(two).unwrap().parent, Some(shaft));
}

#[test]
fn a_gear_attached_to_its_driver_is_freed() {
    let mut doc = Document::default();
    let one = put(&mut doc, gear(GearKind::Spur, 20), [0.0; 3], [0.0; 3]);
    let two = put(&mut doc, gear(GearKind::Spur, 20), [41.0, 0.0, 0.0], [0.0; 3]);
    let j = doc.add_joint(one, JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]);
    doc.set_parent(two, Some(one)).unwrap();
    doc.drive(j, 40.0);
    let r = proves("attached", &mut doc, &[one, two], &[Situation::Outside]);
    assert!(r.gears[1].notes.iter().any(|n| n.code == "detached"));
    assert_eq!(doc.part(two).unwrap().parent, None);
}

#[test]
fn what_cannot_be_matched_is_named_and_the_rest_go_on() {
    let mut doc = Document::default();
    let one = put(&mut doc, gear(GearKind::Spur, 20), [0.0; 3], [0.0; 3]);
    let block = doc.add(Shape::Box { size: [10.0; 3] }, Fill::Solid, Transform::at([-40.0, 0.0, 0.0]));
    let locked = put(&mut doc, gear(GearKind::Spur, 20), [0.0, 41.0, 0.0], [0.0; 3]);
    doc.part_mut(locked).unwrap().locked = true;
    let slanted = put(&mut doc, gear(GearKind::Spur, 20), [0.0, -41.0, 0.0], [45.0, 0.0, 0.0]);
    let worm = put(&mut doc, gear(GearKind::Worm { diameter_factor: 10.0, length: 30.0 }, 1), [-30.0, 15.0, 4.0], [90.0, 0.0, 0.0]);
    let fine = put(&mut doc, gear(GearKind::Spur, 20), [41.0, 0.0, 0.0], [0.0; 3]);
    let before = doc.clone();
    let r = doc.match_gears(&[one, block, locked, slanted, worm, fine], &MatchOptions::default()).unwrap();
    let codes: Vec<&str> = r.gears.iter().map(|g| g.notes.first().map_or("", |n| n.code)).collect();
    assert_eq!(codes, ["", "not-gear", "locked", "angle", "worm-main", ""]);
    assert_eq!(r.matched(), 1);
    for id in [one, block, locked, slanted, worm] {
        assert_eq!(before.part(id), doc.part(id), "left as it was");
    }
    // Nothing happens at all without a gear to start from.
    let whole = doc.clone();
    assert!(doc.match_gears(&[block, one], &MatchOptions::default()).is_err());
    assert!(doc.match_gears(&[one], &MatchOptions::default()).is_err());
    assert_eq!(whole, doc);
}

#[test]
fn a_ratio_can_be_asked_for() {
    let mut doc = Document::default();
    let one = put(&mut doc, gear(GearKind::Spur, 16), [0.0; 3], [0.0; 3]);
    let two = put(&mut doc, gear(GearKind::Spur, 20), [37.0, 0.0, 0.0], [0.0; 3]);
    let r = doc.match_gears(&[one, two], &MatchOptions { ratio: Some(2.5), ..Default::default() }).unwrap();
    assert_eq!(spec(&doc, two).teeth, 40);
    assert!((r.gears[1].ratio - 0.4).abs() < 1e-12);
    assert!((doc.part(two).unwrap().transform.pos[0] - 56.0).abs() < 0.2);
}

#[test]
fn a_loop_that_cannot_turn_is_named() {
    // Three gears, each touching the other two.
    let mut doc = Document::default();
    let one = put(&mut doc, gear(GearKind::Spur, 20), [0.0; 3], [0.0; 3]);
    let two = put(&mut doc, gear(GearKind::Spur, 20), [40.0, 0.0, 0.0], [0.0; 3]);
    let three = put(&mut doc, gear(GearKind::Spur, 20), [20.0, 34.7, 0.0], [0.0; 3]);
    let r = doc.match_gears(&[one, two, three], &MatchOptions::default()).unwrap();
    assert_eq!(r.trouble.len(), 1, "{:?}", r.trouble);
    assert_eq!(r.trouble[0].kind, "locked");
    // Four in a square turn freely.
    let mut doc = Document::default();
    let ids: Vec<Id> = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]].iter().map(|p| put(&mut doc, gear(GearKind::Spur, 20), [p[0], p[1], 0.0], [0.0; 3])).collect();
    let r = doc.match_gears(&ids, &MatchOptions::default()).unwrap();
    assert!(r.trouble.is_empty(), "{:?}", r.trouble);
}

#[test]
fn forty_gears_in_a_row() {
    let mut doc = Document::default();
    let mut ids = Vec::new();
    let mut x = 0.0;
    for i in 0..40u32 {
        let z = 12 + (i * 7) % 23;
        let r = f64::from(z);
        x += if i == 0 { 0.0 } else { r + 0.7 };
        ids.push(put(&mut doc, GearSpec { module: if i % 3 == 0 { 2.0 } else { 1.0 }, ..gear(GearKind::Spur, if i % 3 == 0 { z } else { 2 * z }) }, [x, f64::from(i % 2) * 3.0, f64::from(i % 4)], [0.0, 0.0, f64::from(i) * 11.0]));
        x += r;
    }
    let clock = std::time::Instant::now();
    let r = doc.match_gears(&ids, &MatchOptions::default()).unwrap();
    eprintln!("40 gears in {:?}", clock.elapsed());
    assert_eq!(r.matched(), 39);
    assert!(r.gears.windows(2).all(|w| w[1].driver == Some(w[0].id)));
    let (cut, gap) = run(&mut doc, &r, 5);
    assert!(cut < 0.002 && gap < 0.08, "{cut} {gap}");
}

#[test]
fn changed_teeth_are_noticed_and_matched_again() {
    let mut doc = Document::default();
    let ids: Vec<Id> = [0.0, 41.0, 81.0].iter().map(|x| put(&mut doc, gear(GearKind::Spur, 20), [*x, 0.0, 0.0], [0.0; 3])).collect();
    doc.match_gears(&ids, &MatchOptions::default()).unwrap();
    assert!(gear_train::pairs(&doc).iter().all(|p| gear_train::fits(&doc, p)));
    assert_eq!(gear_train::train_of(&doc, ids[2]), ids);
    let Shape::Gear(s) = &mut doc.part_mut(ids[1]).unwrap().shape else { unreachable!() };
    s.teeth = 30;
    assert!(gear_train::pairs(&doc).iter().all(|p| !gear_train::fits(&doc, p)));
    let order = gear_train::train_of(&doc, ids[1]);
    doc.match_gears(&order, &MatchOptions { as_linked: true, ..Default::default() }).unwrap();
    assert_eq!(spec(&doc, ids[1]).teeth, 30, "the new teeth stay");
    assert!(gear_train::pairs(&doc).iter().all(|p| gear_train::fits(&doc, p)));
    assert_eq!(doc.links.len(), 2);
    assert!((doc.part(ids[2]).unwrap().transform.pos[0] - 100.0).abs() < 0.01);
}

/// Match with a change of teeth, and prove the pair with solids.
fn changes(name: &str, doc: &mut Document, ids: &[Id], change: Change, how: &[Situation]) -> MatchReport {
    let plain = doc.clone().match_gears(ids, &MatchOptions::default()).unwrap();
    assert!(plain.gears.iter().any(|g| g.could_become.contains(&change)), "{name}: {change:?} is not offered: {plain:#?}");
    let report = doc.match_gears(ids, &MatchOptions { change: Some(change), ..Default::default() }).unwrap();
    let got: Vec<_> = report.gears.iter().skip(1).map(|g| g.situation).collect();
    assert_eq!(got, how.iter().map(|h| Some(*h)).collect::<Vec<_>>(), "{name}: {report:#?}");
    let (cut, gap) = run(doc, &report, 14);
    eprintln!("{name}: overlap {cut:.5} mm3, gap {gap:.4} mm, moved {:.2}", report.gears[1].moved_mm);
    assert!(cut < 0.002, "{name}: the teeth cut into each other by {cut} mm3");
    assert!(gap < 0.08, "{name}: the teeth stand {gap} mm apart");
    for p in gear_train::pairs(doc) {
        assert!(gear_train::fits(doc, &p), "{name}: {p:?} is not seen as a pair that fits");
    }
    report
}

/// The angle between two axes as lines.
fn between(doc: &Document, a: Id, b: Id) -> f64 {
    let axis = |id: Id| doc.pose(doc.part(id).unwrap()).z_axis.truncate().normalize();
    axis(a).dot(axis(b)).abs().min(1.0).acos().to_degrees()
}

#[test]
fn a_tilted_gear_becomes_a_bevel_gear_for_its_angle() {
    // The second gear leans towards the first or away from it.
    for (lean, a, b) in [(40.0, 20, 30), (-40.0, 20, 20), (60.0, 16, 24), (90.0, 20, 20), (-75.0, 30, 18), (25.0, 24, 24)] {
        for (i, m) in tilts().into_iter().enumerate() {
            let mut doc = Document::default();
            let p = put(&mut doc, gear(GearKind::Spur, a), [0.0; 3], [0.0, 0.0, 5.0]);
            let r = f64::from(b) * f64::to_radians(lean).cos();
            let q = put(&mut doc, gear(GearKind::Spur, b), [f64::from(a) + r + 1.0, 0.0, 3.0], [0.0, lean, 0.0]);
            tilt(&mut doc, m);
            let place = doc.pose(doc.part(p).unwrap());
            let report = changes(&format!("bevel at {lean} with {a}:{b} placed {i}"), &mut doc, &[p, q], Change::Bevel, &[Situation::Bevel]);
            assert!((between(&doc, p, q) - lean.abs()).abs() < 1e-6, "it leans as it did");
            assert_eq!(report.gears[0].new.as_ref().unwrap().kind, "bevel");
            assert_eq!(spec(&doc, p).teeth, a);
            // The main gear stays where it is, and may be turned over.
            let now = doc.pose(doc.part(p).unwrap());
            assert!(now.z_axis.truncate().dot(place.z_axis.truncate()).abs() > 1.0 - 1e-9);
        }
    }
}

#[test]
fn a_gear_turned_about_the_line_between_them_gets_slanted_teeth() {
    for (turn, a, b, free) in [(30.0, 20, 30, true), (-28.0, 20, 20, false), (-40.0, 20, 40, true), (70.0, 18, 24, true), (90.0, 20, 20, true), (-90.0, 24, 16, true)] {
        for (i, m) in tilts().into_iter().enumerate() {
            let mut doc = Document::default();
            let p = put(&mut doc, gear(GearKind::Spur, a), [0.0, 0.0, -4.0], [0.0, 0.0, 5.0]);
            let q = put(&mut doc, gear(GearKind::Spur, b), [f64::from(a + b) + 0.5, 0.0, 0.0], [turn, 0.0, 0.0]);
            doc.part_mut(p).unwrap().locked = !free;
            tilt(&mut doc, m);
            let name = format!("crossed at {turn} with {a}:{b} placed {i}");
            let report = changes(&name, &mut doc, &[p, q], Change::Crossed, &[Situation::Crossed]);
            assert!((between(&doc, p, q) - f64::abs(turn)).abs() < 1e-6, "it stays turned");
            assert!((report.gears[1].ratio - f64::from(spec(&doc, p).teeth) / f64::from(spec(&doc, q).teeth)).abs() < 1e-9);
            // A slant of up to 30 degrees leaves the main gear as it was.
            assert_eq!(spec(&doc, p).kind == GearKind::Spur, f64::abs(turn) <= 30.0);
        }
    }
}

#[test]
fn a_gear_that_leans_a_little_keeps_its_direction() {
    let keep = MatchOptions { keep_direction: true, ..Default::default() };
    for (rot, change, how) in [([0.0, 4.0, 0.0], Change::Bevel, Situation::Bevel), ([0.0, -12.0, 0.0], Change::Bevel, Situation::Bevel), ([3.0, 0.0, 0.0], Change::Crossed, Situation::Crossed), ([-12.0, 0.0, 0.0], Change::Crossed, Situation::Crossed)] {
        for (i, m) in tilts().into_iter().enumerate() {
            let name = format!("a lean of {rot:?} placed {i}");
            let mut doc = Document::default();
            let p = put(&mut doc, gear(GearKind::Spur, 20), [0.0; 3], [0.0, 0.0, 5.0]);
            let q = put(&mut doc, gear(GearKind::Spur, 30), [50.6, 0.0, 0.0], rot);
            tilt(&mut doc, m);
            let was = doc.pose(doc.part(q).unwrap()).z_axis.truncate();
            // Not asked to keep it, the gear is turned level as before.
            let level = doc.clone().match_gears(&[p, q], &MatchOptions::default()).unwrap();
            assert!(level.gears[1].status == "matched" && level.gears[1].turned_deg > 2.9, "{name}: {level:#?}");
            let plain = doc.clone().match_gears(&[p, q], &keep).unwrap();
            assert!(plain.gears[1].could_become.first() == Some(&change), "{name}: {plain:#?}");
            let r = doc.match_gears(&[p, q], &MatchOptions { change: Some(change), ..keep }).unwrap();
            assert_eq!(r.gears[1].situation, Some(how), "{name}: {r:#?}");
            let now = doc.pose(doc.part(q).unwrap()).z_axis.truncate();
            assert!(now.dot(was).abs() > 1.0 - 1e-6 && r.gears[1].turned_deg < 0.1, "{name}: it was turned");
            let (cut, gap) = run(&mut doc, &r, 14);
            eprintln!("{name}: overlap {cut:.5}, gap {gap:.4}, moved {:.2}", r.gears[1].moved_mm);
            assert!(cut < 0.002 && gap < 0.08, "{name}: overlap {cut}, gap {gap}");
            for pair in gear_train::pairs(&doc) {
                assert!(gear_train::fits(&doc, &pair), "{name}: not seen as a pair that fits");
            }
            // Matched again, nothing changes.
            let again = doc.match_gears(&[p, q], &keep).unwrap();
            assert!(again.gears[1].status == "matched" && again.gears[1].moved_mm < 1e-3 && again.gears[1].old == again.gears[1].new, "{name}: {again:#?}");
        }
    }
    // Turned level when that is what was chosen.
    let mut doc = Document::default();
    let p = put(&mut doc, gear(GearKind::Spur, 20), [0.0; 3], [0.0; 3]);
    let q = put(&mut doc, gear(GearKind::Spur, 30), [50.6, 0.0, 0.0], [0.0, 6.0, 0.0]);
    let r = doc.match_gears(&[p, q], &MatchOptions { change: Some(Change::Parallel), ..keep }).unwrap();
    assert!(r.gears[1].situation == Some(Situation::Outside) && (r.gears[1].turned_deg - 6.0).abs() < 1e-6);
}

#[test]
fn gears_square_to_each_other_become_a_worm_drive() {
    for (a, b) in [(20, 40), (40, 20), (20, 20)] {
        for (i, m) in tilts().into_iter().enumerate() {
            let mut doc = Document::default();
            let p = put(&mut doc, gear(GearKind::Spur, a), [0.0; 3], [0.0; 3]);
            let q = put(&mut doc, gear(GearKind::Spur, b), [f64::from(a + b), 0.0, 4.0], [85.0, 0.0, 0.0]);
            tilt(&mut doc, m);
            let r = changes(&format!("worm from {a}:{b} placed {i}"), &mut doc, &[p, q], Change::Worm, &[Situation::Worm]);
            // The smaller one is the worm.
            assert_eq!(matches!(spec(&doc, q).kind, GearKind::Worm { .. }), b < a);
            assert_eq!(r.gears[1].could_become, []);
        }
    }
}

#[test]
fn the_best_change_is_the_one_that_brings_the_most_gears_together() {
    // A tilted main gear and two more in line, as in a train that was drawn
    // flat before the first was turned.
    let mut doc = Document::default();
    let one = put(&mut doc, gear(GearKind::Spur, 30), [0.0; 3], [50.0, 0.0, 0.0]);
    let two = put(&mut doc, gear(GearKind::Spur, 20), [50.5, 0.0, 0.0], [0.0; 3]);
    let three = put(&mut doc, gear(GearKind::Spur, 20), [91.0, 0.0, 0.0], [0.0; 3]);
    let ids = [one, two, three];
    let ways = doc.suggest_changes(&ids, &MatchOptions::default()).unwrap();
    assert_eq!(ways[0], Change::Crossed, "{ways:?}");
    let r = doc.match_gears(&ids, &MatchOptions { change: Some(ways[0]), ..Default::default() }).unwrap();
    assert_eq!(r.matched(), 2);
    assert_eq!(r.gears[2].situation, Some(Situation::Outside));
    // Turned level again, everything runs with straight teeth.
    let mut doc = Document::default();
    let one = put(&mut doc, gear(GearKind::Spur, 30), [0.0; 3], [0.0; 3]);
    let two = put(&mut doc, gear(GearKind::Spur, 20), [50.5, 0.0, 0.0], [0.0, 35.0, 0.0]);
    changes("level again", &mut doc, &[one, two], Change::Parallel, &[Situation::Outside]);
    assert_eq!(spec(&doc, two).kind, GearKind::Spur);
    // Nothing is offered for gears that fit, and the main gear of another
    // pair keeps its teeth.
    assert!(doc.suggest_changes(&[one, two], &MatchOptions::default()).unwrap().is_empty());
    let four = put(&mut doc, gear(GearKind::Spur, 20), [-50.0, 0.0, 0.0], [0.0, 80.0, 0.0]);
    let ways = doc.suggest_changes(&[one, two, four], &MatchOptions::default()).unwrap();
    assert_eq!(ways, [Change::Parallel]);
}

/// A bevel gear cut for shafts that lean by only 5 degrees.
fn slight_bevel(doc: &mut Document) -> Id {
    put(doc, GearSpec { axes_deg: 5.0, ..gear(GearKind::Bevel { mate_teeth: 20 }, 20) }, [0.0; 3], [0.0; 3])
}

#[test]
fn a_gear_under_a_slight_bevel_stands_on_its_shaft() {
    let mut doc = Document::default();
    let bevel = slight_bevel(&mut doc);
    let spur = put(&mut doc, gear(GearKind::Spur, 12), [0.0, 0.0, -12.0], [0.0; 3]);
    let r = doc.match_gears(&[bevel, spur], &MatchOptions::default()).unwrap();
    assert_eq!(r.gears[1].situation, Some(Situation::Shaft), "{r:#?}");
    assert_eq!(spec(&doc, spur).kind, GearKind::Spur);
    let at = doc.pose(doc.part(spur).unwrap()).transform_point3(DVec3::ZERO);
    assert!(at.distance(DVec3::new(0.0, 0.0, -12.0)) < 1e-6, "moved to {at}");
}

#[test]
fn a_parallel_neighbour_of_a_slight_bevel_is_told_what_is_wrong() {
    let beside = [41.0, 0.0, 0.0];
    for (kind, teeth, code) in [(GearKind::Spur, 20, "bevel-angle"), (GearKind::Worm { diameter_factor: 10.0, length: 30.0 }, 1, "worm-parallel")] {
        let mut doc = Document::default();
        let bevel = slight_bevel(&mut doc);
        let other = put(&mut doc, gear(kind, teeth), beside, [0.0; 3]);
        let r = doc.match_gears(&[bevel, other], &MatchOptions::default()).unwrap();
        assert_eq!(r.gears[1].notes.first().map(|n| n.code), Some(code), "{r:#?}");
    }
}

#[test]
fn a_shaft_that_leans_a_little_keeps_its_hole_through_the_frame() {
    use serde_json::json;
    let mut s = gp_kernel::api::Session::new(Box::new(gp_kernel::text::NoFonts), Vec::new());
    for args in [
        json!({"teeth": 20, "kind": "bevel", "bevel_mate_teeth": 30, "shaft_angle": 2}),
        json!({"teeth": 30, "kind": "bevel", "bevel_mate_teeth": 20, "shaft_angle": 2, "position": [50, 0, 0], "rotation": [0, 2, 0]}),
    ] {
        s.call("add_gear", &args).unwrap();
    }
    let ids: Vec<Id> = s.doc.parts.iter().map(|p| p.id).collect();
    let matched = s.call("match_gears", &json!({"ids": ids})).unwrap();
    assert_eq!(matched["matched"], json!(1), "{matched:#}");
    let out = s.call("mount_gears", &json!({"gears": ids})).unwrap();
    assert_eq!(out["mounted"], json!(2), "{out:#}");
    // The bar of the frame passes under the leaning pin, and not through it.
    assert_eq!(out["touching"], json!([]), "{out:#}");
}

#[test]
fn worms_with_too_much_thread_are_refused_at_once() {
    let fine = |length: f64, starts: u32| GearSpec { module: 0.3, bore: 0.0, ..gear(GearKind::Worm { diameter_factor: 10.0, length }, starts) };
    assert!(fine(30.0, 1).build().is_ok());
    for length in [5000.0, 200_000.0, f64::INFINITY] {
        assert!(fine(length, 1).build().is_err(), "{length} mm of thread 0.94 mm apart");
    }
    // More threads than the outline of a worm can show.
    assert!(gear(GearKind::Worm { diameter_factor: 8.0, length: 30.0 }, 4).build().is_ok());
    assert!(gear(GearKind::Worm { diameter_factor: 10.0, length: 30.0 }, 9).build().is_err());
    assert!(gear(GearKind::WormWheel { starts: 9, diameter_factor: 10.0 }, 30).build().is_err());
}

#[test]
fn a_rack_with_steep_flanks_ends_where_its_teeth_end() {
    for angle in [20.0, 32.0, 35.0] {
        let rack = GearSpec { pressure_angle_deg: angle, ..gear(GearKind::Rack, 10) };
        let (lo, hi) = rack.build().unwrap().bounds();
        let half = 10.0 * std::f64::consts::PI * rack.module / 2.0;
        assert!((hi.x - half).abs() < 1e-6 && (lo.x + half).abs() < 1e-6, "{angle}°: from {} to {}", lo.x, hi.x);
    }
}

#[test]
fn widening_counts_only_what_is_made() {
    let hub = Some(gp_kernel::shaft_bore::Hub { diameter: 14.0, height: 8.0, screw: 0.0 });
    // A ring and a rack have no hub to keep out of it.
    for kind in [GearKind::Ring { rim: 4.0, smallest_mate: 12 }, GearKind::Rack] {
        let wide = GearSpec { hub, ..gear(kind, 40) }.widened(2.0).unwrap();
        assert!((wide.thickness - 16.0).abs() < 1e-9, "{kind:?}: {}", wide.thickness);
    }
    let spur = GearSpec { hub, ..gear(GearKind::Spur, 40) }.widened(2.0).unwrap();
    assert!((spur.thickness - 24.0).abs() < 1e-9, "{}", spur.thickness);
    // A worm wheel is no wider than its worm reaches: 13.6 mm here.
    let wheel = gear(GearKind::WormWheel { starts: 1, diameter_factor: 10.0 }, 30);
    let wide = wheel.widened(3.0).unwrap();
    assert!((wide.thickness - 13.6).abs() < 1e-9 && wide.widened(2.0).unwrap() == wide, "{}", wide.thickness);
    let narrow = GearSpec { thickness: 40.0, ..wheel }.widened(0.5).unwrap();
    assert!((narrow.thickness - 6.8).abs() < 1e-9, "{}", narrow.thickness);
}

/// The two end gears of a train stay as they are; what stands between is
/// laid out again.
mod laid_out_again {
    use gp_kernel::api::Session;
    use gp_kernel::text::NoFonts;
    use serde_json::{Value, json};

    fn gear(s: &mut Session, teeth: u32, at: [f64; 3]) -> u64 {
        s.call("add_gear", &json!({"teeth": teeth, "module": 2, "position": at})).unwrap()["id"].as_u64().unwrap()
    }

    fn place(s: &mut Session, id: u64) -> Value {
        let p = s.call("get_part", &json!({"id": id})).unwrap();
        // About its own shaft it turns until its teeth meet the gaps.
        json!([p["position"], p["rotation"][0], p["rotation"][1], p["parameters"]])
    }

    #[test]
    fn one_idler_keeps_the_direction_and_two_turn_it_back() {
        let mut s = Session::new(Box::new(NoFonts), Vec::new());
        let a = gear(&mut s, 20, [0.0, 0.0, 0.0]);
        let b = gear(&mut s, 40, [130.0, 0.0, 0.0]);
        let mids = [gear(&mut s, 15, [50.0, 30.0, 0.0]), gear(&mut s, 33, [80.0, -20.0, 0.0])];
        let (was_a, was_b) = (place(&mut s, a), place(&mut s, b));
        let out = s.call("optimize_gear_train", &json!({"input": a, "output": b, "between": mids, "same_direction": true})).unwrap();
        assert_eq!(out["order"].as_array().unwrap().len(), 3, "{out}");
        assert_eq!(out["spare"].as_array().unwrap().len(), 1);
        assert!((out["ratio"].as_f64().unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(out["same_direction"], true);
        assert_eq!((place(&mut s, a), place(&mut s, b)), (was_a.clone(), was_b.clone()));
        // The other way round takes both, or none: none do not reach.
        let out = s.call("optimize_gear_train", &json!({"input": a, "output": b, "between": mids, "same_direction": false})).unwrap();
        assert_eq!(out["order"].as_array().unwrap().len(), 4, "{out}");
        assert_eq!(out["same_direction"], false);
        assert_eq!((place(&mut s, a), place(&mut s, b)), (was_a, was_b));
        // Asked again, nothing moves: the layout is the one it would choose.
        let again = s.call("optimize_gear_train", &json!({"input": a, "output": b, "between": mids})).unwrap();
        assert_eq!(again["same_direction"], false);
        assert!(again["gears"].as_array().unwrap().iter().all(|g| g["moved_mm"].as_f64().unwrap() < 0.01), "{again}");
    }

    #[test]
    fn what_cannot_be_kept_is_refused_in_words() {
        let mut s = Session::new(Box::new(NoFonts), Vec::new());
        let a = gear(&mut s, 20, [0.0, 0.0, 0.0]);
        let b = gear(&mut s, 40, [130.0, 0.0, 0.0]);
        let m = gear(&mut s, 15, [60.0, 0.0, 0.0]);
        let before = s.doc.clone();
        let e = s.call("optimize_gear_train", &json!({"input": a, "output": b, "between": [m], "ratio": 3})).unwrap_err().to_string();
        assert!(e.contains("ratio"), "{e}");
        let e = s.call("optimize_gear_train", &json!({"input": a, "output": b, "between": [m], "same_direction": false})).unwrap_err().to_string();
        assert!(e.contains("even number"), "{e}");
        assert!(s.doc == before);
    }

    #[test]
    fn two_gears_on_one_shaft_change_the_rate_between_two_levels() {
        let mut s = Session::new(Box::new(NoFonts), Vec::new());
        let a = gear(&mut s, 20, [0.0, 0.0, 0.0]);
        let b = gear(&mut s, 40, [90.0, 0.0, 12.0]);
        let mids = [gear(&mut s, 30, [40.0, 30.0, 0.0]), gear(&mut s, 30, [40.0, 30.0, 12.0])];
        let (was_a, was_b) = (place(&mut s, a), place(&mut s, b));
        let out = s.call("optimize_gear_train", &json!({"input": a, "output": b, "between": mids, "ratio": 0.25})).unwrap();
        assert!((out["ratio"].as_f64().unwrap() - 0.25).abs() < 1e-9, "{out}");
        assert_eq!(out["same_direction"], true);
        assert_eq!((place(&mut s, a), place(&mut s, b)), (was_a, was_b));
    }
}
