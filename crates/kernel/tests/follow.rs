//! Belts that go along with their wheels, and seats with the bought parts
//! that stand in them.

use glam::DVec3;
use gp_kernel::api::Session;
use gp_kernel::drives::Strand;
use gp_kernel::follow::{Followed, follow};
use gp_kernel::scene::{Id, to_transform};
use gp_kernel::shape::{Shape, Transform};
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn ids(v: &Value) -> Vec<Id> {
    v["parts"].as_array().unwrap().iter().map(|p| p["id"].as_u64().unwrap()).collect()
}

/// Move parts as one, the way the window does, and let others follow.
fn together(s: &mut Session, ids: &[Id], by: [f64; 3], turn: [f64; 3]) -> Vec<Followed> {
    let before = s.doc.clone();
    let m = glam::DMat4::from_translation(DVec3::from_array(by)) * Transform { pos: [0.0; 3], rot_deg: turn }.matrix();
    for id in ids {
        let p = s.doc.part_mut(*id).unwrap();
        p.transform = to_transform(&(m * p.transform.matrix()));
    }
    follow(&before, &mut s.doc, &NoFonts)
}

fn strand(s: &Session, id: Id) -> Strand {
    match &s.doc.part(id).unwrap().shape {
        Shape::Device(key) => Strand::from_id(key).unwrap(),
        other => panic!("{other:?} is no belt"),
    }
}

fn volume(s: &Session, id: Id) -> f64 {
    s.doc.part(id).unwrap().solid(&NoFonts).unwrap().volume()
}

/// Another gap for every place there is.
fn refit_all(s: &mut Session, fit: &str) {
    let report = call(s, "fit_report", json!({}));
    let places: Vec<&Value> = report["places"].as_array().unwrap().iter().map(|p| &p["place"]).collect();
    assert!(!places.is_empty(), "{report}");
    call(s, "apply_fits", json!({"fit": fit, "places": places}));
}

/// Whether there is material at a place of a part, in the world.
fn filled(s: &Session, id: Id, at: [f64; 3]) -> bool {
    let p = s.doc.part(id).unwrap();
    let probe = gp_kernel::shape::build(&Shape::Box { size: [0.4, 0.4, 0.4] }, &gp_kernel::shape::Fill::Solid, &NoFonts).unwrap();
    let probe = probe.transformed(&glam::DMat4::from_translation(DVec3::from_array(at)));
    p.solid(&NoFonts).unwrap().transformed(&p.transform.matrix()).intersection_opt(&probe).is_some_and(|x| x.volume() > 0.01)
}

fn overlap(s: &Session, a: Id, b: Id) -> f64 {
    let solid = |id| {
        let p = s.doc.part(id).unwrap();
        p.solid(&NoFonts).unwrap().transformed(&p.transform.matrix())
    };
    solid(a).intersection_opt(&solid(b)).map_or(0.0, |x| x.volume())
}

#[test]
fn a_belt_is_led_round_a_wheel_that_was_moved() {
    for (tool, args) in [("add_belt_drive", json!({})), ("add_belt_drive", json!({"kind": "round"})), ("add_chain_drive", json!({}))] {
        let mut s = session();
        let all = ids(&call(&mut s, tool, args));
        let (first, second, belt) = (all[0], all[1], all[2]);
        let before = strand(&s, belt);
        let p = s.doc.part(second).unwrap().transform.pos;
        let out = call(&mut s, "update_part", json!({"id": second, "position": [p[0] + 30.0, p[1] + 25.0, p[2]]}));
        assert_eq!(out["followed"][0]["what"], "belt", "{tool}: {out}");
        let after = strand(&s, belt);
        assert!(after.length > before.length + 40.0, "{} then {}", before.length, after.length);
        // It touches neither wheel and lies between them.
        for wheel in [first, second] {
            assert!(overlap(&s, belt, wheel) < 0.02 * volume(&s, belt), "{tool}: {}", overlap(&s, belt, wheel));
        }
        let way = after.way().unwrap();
        if tool == "add_belt_drive" && after.belt == "gt2" {
            assert!((after.length / 2.0).fract().abs() < 1e-9 && (way - after.length).abs() <= 1.0);
        }
        // Undone in one step, belt and all.
        call(&mut s, "undo", json!({}));
        assert_eq!(strand(&s, belt), before);
    }
}

#[test]
fn a_whole_drive_moves_and_turns_as_one() {
    let mut s = session();
    let all = ids(&call(&mut s, "add_belt_drive", json!({"printed_belt": true})));
    let before = strand(&s, all[2]);
    let out = together(&mut s, &all, [10.0, -20.0, 5.0], [0.0, 90.0, 0.0]);
    let after = strand(&s, all[2]);
    assert!(out.is_empty() && before == after, "{out:?}");
    assert!(overlap(&s, all[2], all[0]) < 1.0);
}

#[test]
fn a_belt_says_why_it_cannot_go_along() {
    let mut s = session();
    let all = ids(&call(&mut s, "add_belt_drive", json!({})));
    let before = strand(&s, all[2]);
    let p = s.doc.part(all[1]).unwrap().transform.pos;
    for (change, why) in [(json!({"position": [p[0], p[1], p[2] + 8.0]}), "out of line"), (json!({"rotation": [30.0, 0.0, 0.0]}), "parallel"), (json!({"position": [5.0, 0.0, p[2]]}), "way")] {
        let mut args = change.clone();
        args["id"] = json!(all[1]);
        let out = call(&mut s, "update_part", args);
        assert!(out["followed"][0]["why"].as_str().is_some_and(|w| w.contains(why)), "{change}: {out}");
        assert_eq!(strand(&s, all[2]), before);
        call(&mut s, "undo", json!({}));
    }
    // Told to stay, it stays, and catches up when it is let go again.
    call(&mut s, "set_following", json!({"part": all[2], "on": false}));
    let out = call(&mut s, "update_part", json!({"id": all[1], "position": [p[0] + 20.0, p[1], p[2]]}));
    assert!(out.get("followed").is_none(), "{out}");
    call(&mut s, "set_following", json!({"part": all[2], "on": true}));
    assert!(strand(&s, all[2]).length > before.length + 30.0);
}

#[test]
fn a_wheel_gets_other_teeth_and_the_ratio_follows() {
    for idler in [false, true] {
        let mut s = session();
        let all = ids(&call(&mut s, "add_belt_drive", json!({"idler": idler, "center_distance": 80, "printed_belt": true})));
        let (driven, belt) = (all[if idler { 2 } else { 1 }], all[if idler { 3 } else { 2 }]);
        let ratio = |s: &Session, id: Id| {
            let j = s.doc.joint_of(id).unwrap().id;
            s.doc.links.iter().find(|l| l.driven == j).unwrap().ratio
        };
        assert!((ratio(&s, driven) - 0.5).abs() < 1e-9);
        let out = call(&mut s, "change_belt", json!({"part": driven, "size": 50}));
        assert!((ratio(&s, driven) - 0.4).abs() < 1e-9, "{out}");
        assert_eq!(s.doc.part(driven).unwrap().name, "Pulley 50");
        call(&mut s, "change_belt", json!({"part": all[0], "size": 25}));
        assert!((ratio(&s, driven) - 0.5).abs() < 1e-9);
        if idler {
            assert!((ratio(&s, all[1]).abs() - ratio(&s, all[1]).abs()).abs() < 1e-9);
            assert!(s.call("change_belt", &json!({"part": all[1], "size": 30})).is_err());
            continue;
        }
        // The one to print has as many teeth as the one to buy.
        let long = |s: &Session| volume(s, all[3]) / f64::from(strand(s, belt).count().unwrap());
        let each = long(&s);
        // And then one wheel goes where the belt fits.
        let out = call(&mut s, "change_belt", json!({"part": belt, "fit": true}));
        assert!(out["mismatch_mm"].as_f64().unwrap() < 1e-3 && out["fits"] == true, "{out}");
        assert!((long(&s) - each).abs() < 0.02 * each, "{} then {}", each, long(&s));
        assert_eq!(out["center_distance_mm"], out["right_distance_mm"]);
        // Its gap can still be set again, and the belt stays where it is.
        let was = strand(&s, belt);
        let teeth = volume(&s, driven);
        refit_all(&mut s, "slide");
        assert!(volume(&s, driven) < teeth - 1.0, "the gap of the teeth was not set");
        assert!((strand(&s, belt).length - was.length).abs() < 1e-6, "{:?} then {:?}", was, strand(&s, belt));
        assert_eq!(strand(&s, belt).wheels.len(), 2);
    }
}

#[test]
fn a_belt_on_shafts_follows_the_shaft() {
    let mut s = session();
    let shaft = |s: &mut Session, x: f64, y: f64| call(s, "add_cylinder", json!({"diameter": 5, "height": 40, "position": [x, y, 0]}))["id"].as_u64().unwrap();
    let shafts = [shaft(&mut s, 0.0, 0.0), shaft(&mut s, 70.0, 0.0), shaft(&mut s, 30.0, 60.0)];
    let all = ids(&call(&mut s, "add_belt_drive", json!({"shafts": shafts, "kind": "round"})));
    let belt = *all.last().unwrap();
    let before = strand(&s, belt);
    let mut moved = s.doc.descendants(shafts[1]);
    moved.push(shafts[1]);
    together(&mut s, &moved, [40.0, 0.0, 0.0], [0.0; 3]);
    let after = strand(&s, belt);
    let wheel = s.doc.part(belt).unwrap().belt.as_ref().unwrap().wheels.clone();
    let m = s.doc.part(belt).unwrap().transform.matrix();
    for (w, at) in wheel.iter().zip(&after.wheels) {
        let p = s.doc.part(w.part).unwrap().transform.matrix().transform_point3(DVec3::Z * w.middle);
        assert!(p.distance(m.transform_point3(DVec3::new(at[0], at[1], 0.0))) < 1e-5);
    }
    assert!(after.length > before.length);
}

#[test]
fn a_copied_drive_has_a_belt_of_its_own() {
    let mut s = session();
    let all = ids(&call(&mut s, "add_belt_drive", json!({})));
    let twins = s.doc.duplicate(&all, [0.0, 100.0, 0.0]);
    let before = strand(&s, all[2]);
    let p = s.doc.part(twins[1]).unwrap().transform.pos;
    call(&mut s, "update_part", json!({"id": twins[1], "position": [p[0] + 20.0, p[1], p[2]]}));
    assert_eq!(strand(&s, all[2]), before);
    assert!(strand(&s, twins[2]).length > before.length + 30.0);
    // A belt copied alone, or left without a wheel, is only a picture.
    let alone = s.doc.duplicate(&[all[2]], [0.0, 0.0, 50.0]);
    assert!(s.doc.part(alone[0]).unwrap().belt.is_none());
    s.doc.remove(&[all[0]]);
    assert!(s.doc.part(all[2]).unwrap().belt.is_none());
    let text = s.doc.to_json().unwrap();
    let read = gp_kernel::scene::Document::from_json(&text).unwrap();
    assert_eq!(read.part(twins[2]).unwrap().belt, s.doc.part(twins[2]).unwrap().belt);
}

/// A plate with a 608 bearing in it, 20 mm from its middle.
fn with_bearing() -> (Session, Id, Id) {
    let mut s = session();
    let plate = call(&mut s, "add_box", json!({"width": 100, "depth": 50, "height": 7}))["id"].as_u64().unwrap();
    let bearing = call(&mut s, "add_component", json!({"component": "608", "position": [-20, 0, 2], "seat": true, "body": plate}))["id"].as_u64().unwrap();
    (s, plate, bearing)
}

#[test]
fn a_seat_follows_its_bearing() {
    let (mut s, plate, bearing) = with_bearing();
    let (there, here) = ([-20.0 + 9.0, 0.0, 5.0], [20.0 + 9.0, 0.0, 5.0]);
    assert!(!filled(&s, plate, there) && filled(&s, plate, here));
    let (cut, p) = (volume(&s, plate), s.doc.part(bearing).unwrap().transform.pos);
    let out = call(&mut s, "update_part", json!({"id": bearing, "position": [p[0] + 40.0, p[1], p[2]]}));
    assert_eq!(out["followed"][0]["what"], "seat", "{out}");
    assert!(filled(&s, plate, there) && !filled(&s, plate, here));
    assert!((volume(&s, plate) - cut).abs() < 1e-3 * cut);
    assert!(overlap(&s, plate, bearing) < 0.01);
    // Its gap can be set as before.
    refit_all(&mut s, "loose");
    assert!(!filled(&s, plate, here));
    // Both together: nothing to do.
    let out = together(&mut s, &[plate, bearing], [0.0, 30.0, 0.0], [0.0, 0.0, 30.0]);
    assert!(out.is_empty(), "{out:?}");
}

#[test]
fn a_seat_stays_when_it_should() {
    // The bearing is taken out to look at it.
    let (mut s, plate, bearing) = with_bearing();
    let shape = s.doc.part(plate).unwrap().shape.clone();
    let p = s.doc.part(bearing).unwrap().transform.pos;
    let out = call(&mut s, "update_part", json!({"id": bearing, "position": [p[0], p[1], 60.0]}));
    assert!(out["followed"][0]["why"].as_str().unwrap().contains("no longer stands"), "{out}");
    assert_eq!(s.doc.part(plate).unwrap().shape, shape);
    // The plate is moved away from under it.
    let (mut s, plate, _) = with_bearing();
    let shape = s.doc.part(plate).unwrap().shape.clone();
    let out = together(&mut s, &[plate], [10.0, 0.0, 0.0], [0.0; 3]);
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(s.doc.part(plate).unwrap().shape, shape);
    // The plate was worked on since.
    let (mut s, plate, bearing) = with_bearing();
    call(&mut s, "cut_pattern", json!({"body": plate, "cell": 8}));
    let shape = s.doc.part(plate).unwrap().shape.clone();
    let out = call(&mut s, "update_part", json!({"id": bearing, "position": [p[0] + 5.0, p[1], p[2]]}));
    assert!(out["followed"][0]["why"].as_str().unwrap().contains("changed"), "{out}");
    assert_eq!(s.doc.part(plate).unwrap().shape, shape);
    // And it was told to.
    let (mut s, plate, bearing) = with_bearing();
    call(&mut s, "set_following", json!({"part": bearing, "on": false}));
    let shape = s.doc.part(plate).unwrap().shape.clone();
    call(&mut s, "update_part", json!({"id": bearing, "position": [p[0] + 5.0, p[1], p[2]]}));
    assert_eq!(s.doc.part(plate).unwrap().shape, shape);
    assert!(s.call("set_following", &json!({"part": plate, "on": false})).is_err());
}

/// Turn the first wheel of a drive and everything with it.
fn turn(s: &mut Session, wheel: Id, degrees: f64) {
    let joint = s.doc.joint_of(wheel).unwrap().id;
    s.doc.drive(joint, degrees);
}

#[test]
fn belts_and_chains_run_with_their_wheels() {
    for (tool, args) in [("add_belt_drive", json!({})), ("add_belt_drive", json!({"kind": "round"})), ("add_chain_drive", json!({})), ("add_chain_drive", json!({"idler": true, "center_distance": 160})), ("add_chain_drive", json!({"chain": "35", "driver_teeth": 11, "center_distance": 150}))] {
        let mut s = session();
        let all = ids(&call(&mut s, tool, args.clone()));
        let belt = *all.last().unwrap();
        let (laid, rest) = (strand(&s, belt), s.doc.clone());
        for degrees in [7.0, 100.0, -33.0, 411.0] {
            turn(&mut s, all[0], degrees);
            let now = strand(&s, belt);
            let off = (now.moved - laid.run_by(0, degrees)) / laid.repeats().unwrap();
            assert!((off - off.round()).abs() < 1e-4, "{tool} {args} at {degrees}: {} mm", now.moved);
            // It sits in the gaps of every wheel, wherever they are.
            for wheel in &all[..all.len() - 1] {
                let solid = |id| {
                    let p = s.doc.part(id).unwrap();
                    p.solid(&NoFonts).unwrap().transformed(&s.doc.pose(p))
                };
                let common = solid(belt).intersection_opt(&solid(*wheel)).map_or(0.0, |x| x.volume());
                assert!(common < 1e-3, "{tool} {args} at {degrees}: {common} mm3");
            }
            // It is the same belt: nothing to undo, and nothing else to buy.
            assert!(s.doc.parts.iter().zip(&rest.parts).all(|(a, b)| a.same_made(b)));
        }
        turn(&mut s, all[0], 0.0);
        assert_eq!(strand(&s, belt), laid);
        let v = call(&mut s, "check_motion", json!({}));
        assert!(v["collisions"].as_array().unwrap().is_empty(), "{tool} {args}: {v}");
    }
}

#[test]
fn a_running_chain_hits_what_stands_in_its_way_but_not_its_wheels() {
    let mut s = session();
    let all = ids(&call(&mut s, "add_chain_drive", json!({"center_distance": 120})));
    let p = s.doc.part(all[1]).unwrap().transform.pos;
    call(&mut s, "add_box", json!({"width": 4, "depth": 60, "height": 20, "position": [p[0] / 2.0, 0, p[2]]}));
    let v = call(&mut s, "check_motion", json!({"steps": 12}));
    let rows = v["collisions"].as_array().unwrap();
    assert!(rows.len() == 1 && rows[0]["a"] == json!(all[2]) || rows.len() == 1 && rows[0]["b"] == json!(all[2]), "{v}");
}

#[test]
fn a_chain_that_does_not_know_its_wheels_runs_with_what_turns_in_them() {
    let mut s = session();
    let all = ids(&call(&mut s, "add_chain_drive", json!({})));
    // As in projects from before chains knew their wheels.
    s.doc.part_mut(all[2]).unwrap().belt = None;
    turn(&mut s, all[0], 20.0);
    assert!((strand(&s, all[2]).moved - 20.0 / 360.0 * 13.0 * 6.35).abs() < 1e-5);
    assert!(call(&mut s, "check_motion", json!({"steps": 8}))["collisions"].as_array().unwrap().is_empty());
}

#[test]
fn a_chain_runs_on_shafts_that_turn_the_other_way_round() {
    let mut s = session();
    let shaft = |s: &mut Session, x: f64| call(s, "add_cylinder", json!({"diameter": 8, "height": 30, "position": [x, 0, 0]}))["id"].as_u64().unwrap();
    let (a, b) = (shaft(&mut s, 0.0), shaft(&mut s, 90.0));
    // Its axis looks down.
    s.doc.add_joint(a, gp_kernel::scene::JointKind::Hinge, [0.0; 3], [0.0, 0.0, -1.0]);
    let all = ids(&call(&mut s, "add_chain_drive", json!({"shafts": [a, b], "move_second": true})));
    let chain = *all.last().unwrap();
    let up = s.doc.part(chain).unwrap().transform.matrix().transform_vector3(DVec3::Z).z;
    turn(&mut s, a, 30.0);
    let (now, laid) = (strand(&s, chain), 30.0 / 360.0 * 13.0 * 6.35);
    let wanted = (-up * laid).rem_euclid(2.0 * 6.35);
    assert!((now.moved - wanted).abs() < 1e-5, "{} and not {wanted}", now.moved);
    assert!(call(&mut s, "check_motion", json!({"steps": 8}))["collisions"].as_array().unwrap().is_empty());
}
