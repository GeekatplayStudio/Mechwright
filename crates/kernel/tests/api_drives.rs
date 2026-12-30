//! Belts, chains, reducers and gear trains as commands: what they add, how
//! it is linked, and that it moves without parts running into each other.

use gp_kernel::api::Session;
use gp_kernel::glam::DVec3;
use gp_kernel::scene::{Document, Id, find_clashes};
use gp_kernel::shape::{Shape, build};
use gp_kernel::text::NoFonts;
use gp_kernel::{Solid, fits};
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} failed: {e}"))
}

fn refused(s: &mut Session, tool: &str, args: Value) -> String {
    s.call(tool, &args).expect_err("should be refused").to_string()
}

fn id(v: &Value) -> Id {
    v.as_u64().unwrap()
}

fn posed(s: &Session) -> Vec<(Id, Solid)> {
    s.doc.parts.iter().map(|p| (p.id, build(&p.shape, &p.fill, &NoFonts).unwrap().transformed(&s.doc.pose(p)))).collect()
}

/// Turn a joint a full turn in steps and look for parts inside each other.
fn runs_free(s: &mut Session, joint: Id, steps: u32) {
    for i in 0..=steps {
        let deg = 360.0 * f64::from(i) / f64::from(steps);
        s.doc.drive(joint, deg);
        let hits = find_clashes(&posed(s), 1e-3);
        assert!(hits.is_empty(), "at {deg}: {:?}", hits.iter().map(|c| (s.doc.part(c.a).unwrap().name.clone(), s.doc.part(c.b).unwrap().name.clone(), c.volume)).collect::<Vec<_>>());
    }
    s.doc.drive(joint, 0.0);
}

#[test]
fn a_belt_drive_is_added_linked_and_says_what_to_buy() {
    let mut s = session();
    let v = ok(&mut s, "add_belt_drive", json!({"driver_teeth": 20, "driven_teeth": 60, "center_distance": 80, "position": [10, 5, 0]}));
    assert_eq!(v["parts"].as_array().unwrap().len(), 3);
    assert!((v["driven_turns_per_driver_turn"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-3);
    let teeth = v["count"].as_u64().unwrap();
    assert!(v["to_buy"].as_str().unwrap().contains(&format!("{teeth} teeth")), "{}", v["to_buy"]);
    assert!((v["length_mm"].as_f64().unwrap() - 2.0 * teeth as f64).abs() < 1e-6);
    assert!((v["center_distance_mm"].as_f64().unwrap() - 80.0).abs() < 1.0);
    // The second wheel stands at that distance and turns the same way.
    let b = s.doc.part(id(&v["parts"][1]["id"])).unwrap().transform.pos;
    assert!((b[0] - 10.0 - v["center_distance_mm"].as_f64().unwrap()).abs() < 1e-3 && (b[1] - 5.0).abs() < 1e-9);
    s.doc.drive(id(&v["parts"][0]["joint"]), 90.0);
    assert!((s.doc.joints[1].value - 30.0).abs() < 1e-6);
    runs_free(&mut s, id(&v["parts"][0]["joint"]), 24);
    // The belt is left out of what is printed, but it is in the file.
    assert!(matches!(&s.doc.parts[2].shape, Shape::Device(_)));
    let list = ok(&mut s, "parts_list", json!({}));
    assert_eq!(list["parts"].as_array().unwrap().len(), 2);
    let back = Document::from_json(&s.doc.to_json().unwrap()).unwrap();
    assert_eq!(back.links, s.doc.links);
    assert_eq!(back.parts[2].shape, s.doc.parts[2].shape);
}

#[test]
fn wheels_go_on_shafts_that_are_there_and_turn_with_them() {
    let mut s = session();
    let rod = |s: &mut Session, x: f64, r: f64| id(&ok(s, "add_cylinder", json!({"diameter": 2.0 * r, "height": 40, "position": [x, 0, 0]}))["id"]);
    let (a, b) = (rod(&mut s, 0.0, 3.0), rod(&mut s, 70.0, 2.5));
    let why = refused(&mut s, "add_belt_drive", json!({"shafts": [a, b]}));
    assert!(why.contains("idler") && why.contains("move_second"), "{why}");
    assert_eq!(s.doc.parts.len(), 2);

    let v = ok(&mut s, "add_belt_drive", json!({"shafts": [a, b], "idler": true, "fit": "snug"}));
    assert_eq!(s.doc.part(id(&v["parts"][0]["id"])).unwrap().parent, Some(a));
    assert_eq!(s.doc.part(id(&v["parts"][2]["id"])).unwrap().parent, Some(b));
    assert_eq!(s.doc.part(b).unwrap().transform.pos, [70.0, 0.0, 0.0]);
    assert!(v["parts"][1]["turns_per_turn_of_first"].as_f64().unwrap() < 0.0, "the idler turns the other way");
    let lead = s.doc.joint_of(a).unwrap().id;
    runs_free(&mut s, lead, 12);
    s.doc.drive(lead, 180.0);
    assert!((s.doc.joint_of(b).unwrap().value - 90.0).abs() < 1e-6);

    // Moved until a belt fits, with what is attached to the shaft.
    let mut s = session();
    let (a, b) = (rod(&mut s, 0.0, 3.0), rod(&mut s, 70.0, 2.5));
    let knob = id(&ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5, "position": [70, 0, 40]}))["id"]);
    ok(&mut s, "set_parent", json!({"ids": [knob], "parent": b}));
    let v = ok(&mut s, "add_chain_drive", json!({"shafts": [a, b], "driver_teeth": 11, "driven_teeth": 15, "move_second": true}));
    let x = s.doc.part(b).unwrap().transform.pos[0];
    assert!((x - v["center_distance_mm"].as_f64().unwrap()).abs() < 1e-3 && (x - 70.0).abs() > 0.1);
    assert!((s.doc.part(knob).unwrap().transform.pos[0] - x).abs() < 1e-6);
    assert_eq!(v["count"].as_u64().unwrap() % 2, 0);
    // The other way round it would be a loop.
    let why = refused(&mut s, "add_belt_drive", json!({"shafts": [b, a], "idler": true, "driven_teeth": 20}));
    assert!(why.contains("loop"), "{why}");
}

#[test]
fn lying_and_opposite_shafts_work_and_crossed_ones_are_refused() {
    let mut s = session();
    let rod = |s: &mut Session, x: f64, way: [f64; 3]| {
        let id = id(&ok(s, "add_cylinder", json!({"diameter": 6, "height": 40, "center": [x, 0, 50], "direction": way}))["id"]);
        ok(s, "add_joint", json!({"part": id, "kind": "hinge", "origin": [x, 0, 50], "axis": way}));
        id
    };
    let a = rod(&mut s, 0.0, [0.0, 1.0, 0.0]);
    let b = rod(&mut s, 60.0, [0.0, -1.0, 0.0]);
    let c = rod(&mut s, 120.0, [1.0, 0.0, 0.0]);
    let v = ok(&mut s, "add_belt_drive", json!({"kind": "round", "shafts": [a, b]}));
    // The same way in space is the other way round an opposite hinge.
    assert!((v["parts"][1]["turns_per_turn_of_first"].as_f64().unwrap() + 0.5).abs() < 1e-6);
    let lead = s.doc.joint_of(a).unwrap().id;
    let mark = |s: &Session| s.doc.pose(s.doc.part(id(&v["parts"][1]["id"])).unwrap()).transform_vector3(DVec3::X);
    let before = mark(&s);
    s.doc.drive(lead, 40.0);
    // Turning about Y by 20 degrees, like the first wheel.
    let turned = before.cross(mark(&s));
    assert!(turned.y > 0.3 && turned.x.abs() < 1e-9, "{turned}");
    s.doc.drive(lead, 0.0);
    runs_free(&mut s, lead, 6);
    assert!(refused(&mut s, "add_belt_drive", json!({"shafts": [a, c]})).contains("parallel"));
    assert!(refused(&mut s, "add_belt_drive", json!({"shafts": [a, a]})).contains("two different"));
}

#[test]
fn three_shafts_share_one_belt() {
    let mut s = session();
    let at = [[0.0, 0.0], [90.0, 0.0], [40.0, 70.0]];
    let rods: Vec<Id> = at.iter().map(|p| id(&ok(&mut s, "add_cylinder", json!({"diameter": 5, "height": 20, "position": [p[0], p[1], 0]}))["id"])).collect();
    let v = ok(&mut s, "add_belt_drive", json!({"shafts": rods, "sizes": [[20, 0], [40, 0], [30, 0]], "idler": true}));
    let ratio = |s: &Session, rod: Id| s.doc.joint_of(rod).unwrap().value;
    let lead = s.doc.joint_of(rods[0]).unwrap().id;
    s.doc.drive(lead, 60.0);
    assert!((ratio(&s, rods[1]) - 30.0).abs() < 1e-6 && (ratio(&s, rods[2]) - 40.0).abs() < 1e-6, "{v}");
    runs_free(&mut s, lead, 8);
}

#[test]
fn reducers_move_as_linked_parts() {
    let mut s = session();
    let v = ok(&mut s, "add_cycloidal_drive", json!({"ratio": 9, "position": [30, -20, 4]}));
    let lead = id(&v["parts"][0]["joint"]);
    runs_free(&mut s, lead, 30);
    s.doc.drive(lead, 360.0);
    let out = s.doc.joint_of(id(&v["parts"][4]["id"])).unwrap().value;
    assert!((out + 40.0).abs() < 1e-6, "{out}");

    let mut s = session();
    let v = ok(&mut s, "add_strain_wave_drive", json!({"ratio": 25, "position": [30, -20, 4]}));
    let lead = id(&v["parts"][0]["joint"]);
    runs_free(&mut s, lead, 24);
    // The cup is bent where the plug is.
    s.doc.drive(lead, 90.0);
    let Shape::FlexCup(cup) = &s.doc.part(id(&v["parts"][1]["id"])).unwrap().shape else { panic!() };
    assert!((cup.wave_deg - 90.0 - 90.0 / 25.0).abs() < 1e-6, "{}", cup.wave_deg);
}

#[test]
fn laid_out_reducers_print_flat_and_apart() {
    for (tool, count) in [("add_cycloidal_drive", 5), ("add_strain_wave_drive", 3)] {
        let mut s = session();
        ok(&mut s, tool, json!({"assembled": false}));
        let all = posed(&s);
        assert_eq!(all.len(), count);
        assert!(s.doc.joints.is_empty() && find_clashes(&all, 1e-6).is_empty());
        for (_, solid) in &all {
            assert!(solid.bounds().0.z.abs() < 1e-6 && solid.mesh().report().is_printable());
        }
        let v = ok(&mut s, "check_overhangs", json!({}));
        assert!(v.to_string().contains("[]"), "{tool}: {v}");
    }
}

#[test]
fn a_gearbox_is_built_as_planned_and_turns() {
    let mut s = session();
    let ask = json!({"motor_rpm": 3000, "output_rpm": 60, "torque": 2, "plan": "small"});
    let mut only = ask.clone();
    only["only_plan"] = json!(true);
    let plans = ok(&mut s, "add_gearbox", only);
    assert_eq!(plans["plans"].as_array().unwrap().len(), 3);
    assert!(s.doc.parts.is_empty());
    let v = ok(&mut s, "add_gearbox", ask);
    let stages = v["plans"][1]["stages"].as_array().unwrap().len();
    assert_eq!(s.doc.parts.len(), stages + 1);
    let lead = id(&v["parts"][0]["joint"]);
    s.doc.drive(lead, 1000.0);
    let last = s.doc.joints.last().unwrap().value;
    assert!((last.abs() - 20.0).abs() < 0.4, "{last}");
    runs_free(&mut s, lead, 24);
    // As large as was said.
    let all = posed(&s);
    let (lo, hi) = all.iter().fold((DVec3::MAX, DVec3::MIN), |b, s| (b.0.min(s.1.bounds().0), b.1.max(s.1.bounds().1)));
    for i in 0..3 {
        let said = v["plans"][1]["size_mm"][i].as_f64().unwrap();
        assert!(((hi - lo)[i] - said).abs() < 1.2, "{i}: {} and {said}", (hi - lo)[i]);
    }
    assert!(all.iter().all(|s| s.1.mesh().report().is_printable()));
}

#[test]
fn the_play_of_a_drive_is_a_fit_that_can_be_set_again() {
    let coarse = fits::Conditions { nozzle: 0.6, ..Default::default() };
    for tool in ["add_belt_drive", "add_chain_drive", "add_cycloidal_drive", "add_strain_wave_drive"] {
        let mut s = session();
        let fit = if tool == "add_cycloidal_drive" { "slide" } else { "snug" };
        ok(&mut s, tool, json!({"fit": fit}));
        let before = posed(&s)[1].1.volume();
        let places = fits::report(&s.doc, None, &coarse, &NoFonts);
        assert_eq!(places.len(), 1, "{tool}: {places:?}");
        ok(&mut s, "apply_fits", json!({"nozzle": 0.6}));
        let after = fits::report(&s.doc, None, &coarse, &NoFonts);
        assert!((after[0].gap.unwrap() - after[0].wanted).abs() < 1e-9, "{tool}: {after:?}");
        assert!((posed(&s)[1].1.volume() - before).abs() > 1.0 || tool == "add_strain_wave_drive", "{tool}");
        let lead = s.doc.joints[0].id;
        runs_free(&mut s, lead, 8);
    }
}

#[test]
fn a_belt_to_print_is_a_loop_in_a_soft_material() {
    let mut s = session();
    let v = ok(&mut s, "add_belt_drive", json!({"kind": "htd5m", "center_distance": 100, "printed_belt": true}));
    let belt = s.doc.part(id(&v["parts"][3]["id"])).unwrap();
    assert_eq!(belt.material.as_deref(), Some("tpu-95a"));
    let all = posed(&s);
    assert!(find_clashes(&all, 1e-6).is_empty() && all[3].1.mesh().report().is_printable());
}

#[test]
fn the_load_check_goes_through_the_double_gears_of_a_gearbox() {
    let mut s = session();
    let made = ok(&mut s, "add_gearbox", json!({"motor_rpm": 3000, "output_rpm": 100, "torque": 1.0, "plan": "few", "material": "petg"}));
    let stages = made["plans"][0]["stages"].as_array().unwrap().clone();
    let motor = id(&made["parts"][0]["id"]);
    let torque = made["plans"][0]["motor_torque_nm"].as_f64().unwrap() * 1000.0;
    let v = ok(&mut s, "gear_train_info", json!({"gear": motor, "speed": 3000, "torque": torque, "material": "petg"}));
    let rows = v["gears"].as_array().unwrap();
    assert_eq!(rows.len(), 2 * stages.len(), "{v}");
    assert_eq!(v["not_checked"], json!([]));
    // The output gear carries the torque that was asked for, and the gearbox
    // is as safe as its plan says.
    let last = rows.iter().find(|r| r["name"] == "Output gear").unwrap();
    assert!((last["torque_nmm"].as_f64().unwrap() / 1000.0 - 1.0).abs() < 0.01, "{last}");
    let least = stages.iter().map(|s| s["safety"].as_f64().unwrap()).fold(f64::INFINITY, f64::min);
    assert!((v["lowest_safety"].as_f64().unwrap() / least - 1.0).abs() < 0.02, "{v} against {least}");
    // A gear whose teeth are no longer known is said, not passed over.
    let middle = id(&made["parts"][1]["id"]);
    let solid = gp_kernel::shape::build(&s.doc.part(middle).unwrap().shape, &gp_kernel::shape::Fill::Solid, &NoFonts).unwrap();
    s.doc.part_mut(middle).unwrap().shape = gp_kernel::shape::Shape::from_solid(&solid);
    let v = s.call("gear_train_info", &json!({"gear": motor, "speed": 3000, "torque": torque, "material": "petg"}));
    assert!(v.is_err() || v.unwrap()["not_checked"][0]["id"] == json!(middle));
}
