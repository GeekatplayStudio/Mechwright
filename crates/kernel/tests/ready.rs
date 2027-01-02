//! The last look before printing, movement by curves and several joints,
//! and files that come back as they went out.

use gp_kernel::api::Session;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} failed: {e}"))
}

fn no(s: &mut Session, tool: &str, args: Value) -> String {
    s.call(tool, &args).expect_err("it should be refused").to_string()
}

fn cube(s: &mut Session, size: [f64; 3], at: [f64; 3], name: &str) -> u64 {
    let v = ok(s, "add_box", json!({"width": size[0], "depth": size[1], "height": size[2], "position": at, "name": name}));
    v["id"].as_u64().unwrap_or_else(|| panic!("{v}"))
}

fn joint(s: &mut Session, args: Value) -> u64 {
    let v = ok(s, "add_joint", args);
    v["joint"].as_u64().or(v["id"].as_u64()).unwrap_or_else(|| panic!("{v}"))
}

fn problems<'a>(v: &'a Value, check: &str) -> Vec<&'a Value> {
    v["problems"].as_array().unwrap().iter().filter(|p| p["check"] == check).collect()
}

fn value(s: &Session, id: u64) -> f64 {
    s.doc.joints.iter().find(|j| j.id == id).unwrap().value
}

/// An arm that sweeps over a block standing in its way at 90°.
fn arm_and_block(s: &mut Session) -> (u64, u64, u64) {
    let arm = cube(s, [30.0, 6.0, 5.0], [15.0, 0.0, 0.0], "Arm");
    let block = cube(s, [6.0, 6.0, 5.0], [0.0, 24.0, 0.0], "Block");
    let turn = joint(s, json!({"part": arm, "kind": "hinge", "pivot": [0, 0, 0], "min": 0, "max": 180}));
    (arm, block, turn)
}

#[test]
fn a_collision_on_the_way_is_found_and_nothing_is_left_moved() {
    let mut s = session();
    let (arm, block, turn) = arm_and_block(&mut s);
    assert_eq!(ok(&mut s, "check_fit", json!({}))["collisions"], json!([]));
    let before = s.doc.clone();
    let v = ok(&mut s, "check_motion", json!({}));
    let c = &v["collisions"][0];
    assert_eq!(v["collisions"].as_array().unwrap().len(), 1, "{v}");
    assert_eq!((c["a"].as_u64(), c["b"].as_u64(), c["joint"].as_u64()), (Some(arm), Some(block), Some(turn)));
    let at = c["at_value"].as_f64().unwrap();
    assert!((75.0..=105.0).contains(&at) && c["begins_at"].as_f64().unwrap() < at, "{c}");
    assert!(c.get("clears_when").is_none());
    assert!(s.doc == before);
    // What is meant to touch can be named, either way round.
    assert_eq!(ok(&mut s, "check_motion", json!({"ignore": [[block, arm]]}))["collisions"], json!([]));
    // A shorter way is clear.
    ok(&mut s, "add_joint", json!({"part": arm, "kind": "hinge", "pivot": [0, 0, 0], "min": 0, "max": 40}));
    assert_eq!(ok(&mut s, "check_motion", json!({}))["collisions"], json!([]));
    assert!(no(&mut s, "check_motion", json!({"joints": [9999]})).contains("list_joints"));
    assert!(no(&mut s, "check_motion", json!({"steps": 1})).contains("steps"));
}

#[test]
fn a_stop_that_can_be_drawn_is_a_note_and_a_wall_is_not() {
    let mut s = session();
    let (_, block, _) = arm_and_block(&mut s);
    let v = ok(&mut s, "ready_to_print", json!({}));
    assert_eq!(v["verdict"], "not_ready", "{v}");
    assert_eq!(v["problems"][0]["level"], "stops");
    let pull = joint(&mut s, json!({"part": block, "kind": "slider", "axis": [0, 0, 1], "min": 0, "max": 9}));
    let v = ok(&mut s, "check_motion", json!({}));
    assert_eq!(v["collisions"][0]["clears_when"], json!({"joint": pull, "at_value": 9.0}), "{v}");
    let v = ok(&mut s, "ready_to_print", json!({}));
    assert_eq!(v["verdict"], "ready_with_notes", "{v}");
    // Drawn only half way it still blocks.
    ok(&mut s, "add_joint", json!({"part": block, "kind": "slider", "axis": [0, 0, 1], "min": 0, "max": 4}));
    assert_eq!(ok(&mut s, "ready_to_print", json!({}))["verdict"], "not_ready");
}

#[test]
fn a_good_design_is_ready_and_the_worst_comes_first() {
    let mut s = session();
    cube(&mut s, [20.0; 3], [0.0; 3], "Cube");
    let v = ok(&mut s, "ready_to_print", json!({"printer": [200, 200, 200]}));
    assert_eq!((v["verdict"].as_str(), v["problems"].as_array().map(Vec::len)), (Some("ready"), Some(0)), "{v}");
    // Two equal lids in the air are one line; too large for the printer is worse.
    cube(&mut s, [20.0, 20.0, 5.0], [40.0, 0.0, 24.0], "Lid 1");
    cube(&mut s, [20.0, 20.0, 5.0], [80.0, 0.0, 24.0], "Lid 2");
    let v = ok(&mut s, "ready_to_print", json!({"printer": [60, 60, 60]}));
    assert_eq!(v["problems"][0]["check"], "size", "{v}");
    let air = problems(&v, "mid_air");
    assert_eq!(air.len(), 1);
    assert_eq!(air[0]["parts"].as_array().unwrap().len(), 2);
    assert!(air[0]["what"].as_str().unwrap().contains("Lid 1 and Lid 2 stand nowhere on the plate"));
    assert!(v["passed"].as_array().unwrap().contains(&json!("closed")));
    assert!(no(&mut session(), "ready_to_print", json!({})).contains("nothing to print"));
}

#[test]
fn a_bump_of_a_layer_is_not_a_place_in_mid_air_but_a_leg_is() {
    let hang = |drop: f64| {
        let mut s = session();
        let post = cube(&mut s, [10.0, 10.0, 30.0], [0.0; 3], "Post");
        let arm = cube(&mut s, [40.0, 10.0, 5.0], [15.0, 0.0, 25.0], "Arm");
        let tip = cube(&mut s, [5.0, 10.0, drop + 1.0], [30.0, 0.0, 25.0 - drop], "Tip");
        ok(&mut s, "combine", json!({"operation": "join", "ids": [post, arm, tip]}));
        ok(&mut s, "check_overhangs", json!({}))
    };
    let bump = hang(0.3);
    assert_eq!((bump["floating"].as_u64(), bump["shallow_bumps"].as_u64()), (Some(0), Some(1)), "{bump}");
    let leg = hang(8.0);
    assert_eq!(leg["floating"], 1, "{leg}");
    assert!((leg["parts"][0]["starts"][0]["hangs_mm"].as_f64().unwrap() - 8.0).abs() < 1e-3);
}

#[test]
fn a_drawn_curve_is_followed_dwells_and_all_every_turn() {
    let mut s = session();
    let cam = cube(&mut s, [10.0; 3], [0.0; 3], "Cam");
    let rod = cube(&mut s, [5.0; 3], [30.0, 0.0, 0.0], "Rod");
    let turn = joint(&mut s, json!({"part": cam, "kind": "hinge"}));
    let rise = joint(&mut s, json!({"part": rod, "kind": "slider"}));
    // Up over a quarter turn, stay for a quarter, down, stay.
    let points = json!([[0, 0], [90, 8], [180, 8], [270, 0]]);
    ok(&mut s, "set_cam_curve", json!({"driver": turn, "driven": rise, "points": points}));
    for (angle, want) in [(0.0, 0.0), (45.0, 4.0), (90.0, 8.0), (120.0, 8.0), (179.0, 8.0), (225.0, 4.0), (300.0, 0.0), (450.0, 8.0)] {
        ok(&mut s, "set_joint", json!({"joint": turn, "value": angle}));
        assert!((value(&s, rise) - want).abs() < 0.02, "at {angle}°: {} instead of {want}", value(&s, rise));
    }
    // It never goes past what was asked for.
    for a in 0..72 {
        ok(&mut s, "set_joint", json!({"joint": turn, "value": a * 5}));
        assert!((-1e-9..=8.0 + 1e-9).contains(&value(&s, rise)));
    }
    ok(&mut s, "set_cam_curve", json!({"driver": turn, "driven": rise, "points": [[0, 0], [180, 6]], "between": "straight"}));
    ok(&mut s, "set_joint", json!({"joint": turn, "value": 60}));
    assert!((value(&s, rise) - 2.0).abs() < 0.02);
    assert_eq!(s.doc.links.len(), 1, "the new curve takes the place of the old");
    // The project keeps it.
    let again = gp_kernel::scene::Document::from_json(&s.doc.to_json().unwrap()).unwrap();
    assert!(again == s.doc);
    for wrong in [json!([[0, 0]]), json!([[0, 0], [0, 5]]), json!([[0, 0], [400, 5]])] {
        no(&mut s, "set_cam_curve", json!({"driver": turn, "driven": rise, "points": wrong}));
    }
}

#[test]
fn a_key_turns_and_slides_at_once() {
    let mut s = session();
    let key = cube(&mut s, [10.0, 2.0, 2.0], [5.0, 0.0, 0.0], "Key");
    let turn = joint(&mut s, json!({"part": key, "kind": "hinge", "pivot": [0, 0, 0]}));
    let slide = joint(&mut s, json!({"part": key, "kind": "slider", "axis": [0, 0, 1], "keep": true}));
    assert_eq!(s.doc.joints.len(), 2);
    ok(&mut s, "set_joint", json!({"joint": turn, "value": 90}));
    ok(&mut s, "set_joint", json!({"joint": slide, "value": 7}));
    let p = s.doc.pose(s.doc.part(key).unwrap()).transform_point3(gp_kernel::glam::DVec3::ZERO);
    assert!((p - gp_kernel::glam::DVec3::new(0.0, 5.0, 7.0)).length() < 1e-6, "{p}");
    // Without `keep` the new joint takes the place of all.
    joint(&mut s, json!({"part": key, "kind": "hinge", "pivot": [0, 0, 0]}));
    assert_eq!(s.doc.joints.len(), 1);
}

#[test]
fn every_format_comes_back_closed_even_when_parts_touch() {
    let dir = std::env::temp_dir().join(format!("mechwright-ready-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session();
    // Side by side, one on a corner of the other, and a gear on a cube.
    cube(&mut s, [10.0; 3], [0.0; 3], "A");
    cube(&mut s, [10.0; 3], [10.0, 0.0, 0.0], "B");
    cube(&mut s, [10.0; 3], [20.0, 10.0, 0.0], "C");
    ok(&mut s, "add_gear", json!({"module": 1, "teeth": 17, "thickness": 5, "position": [0, 0, 10]}));
    let volume = |s: &Session| -> f64 { s.doc.parts.iter().map(|p| p.solid(&NoFonts).unwrap().volume()).sum() };
    let sent = volume(&s);
    for format in ["stl", "3mf", "obj"] {
        let path = dir.join(format!("all.{format}"));
        ok(&mut s, "export", json!({"path": path}));
        let mut t = session();
        let v = ok(&mut t, "import_mesh", json!({"path": path}));
        let parts = ok(&mut t, "list_parts", json!({}));
        let rows = parts["parts"].as_array().unwrap();
        assert!(!rows.is_empty(), "{format}: {v}");
        assert!(rows.iter().all(|p| p["print_ready"] != json!(false)), "{format}: {parts}");
        let back = volume(&t);
        assert!((back - sent).abs() < sent * 1e-3, "{format}: {back} instead of {sent}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_chamfer_is_no_thin_wall_and_a_fin_is() {
    let mut s = session();
    let block = cube(&mut s, [20.0, 20.0, 10.0], [0.0; 3], "Block");
    let e = ok(&mut s, "list_elements", json!({"id": block}));
    let edges: Vec<u64> = e["elements"].as_array().unwrap().iter().map(|e| e["id"].as_u64().unwrap()).take(4).collect();
    ok(&mut s, "chamfer_edges", json!({"id": block, "edges": edges, "distance": 3}));
    assert_eq!(ok(&mut s, "check_thin_walls", json!({"min_wall": 0.8}))["parts"], json!([]));
    cube(&mut s, [20.0, 0.5, 10.0], [0.0, 30.0, 0.0], "Fin");
    let v = ok(&mut s, "check_thin_walls", json!({"min_wall": 0.8}));
    assert_eq!(v["parts"].as_array().unwrap().len(), 1, "{v}");
    assert!((v["parts"][0]["thinnest_mm"].as_f64().unwrap() - 0.5).abs() < 0.01);
}

/// Away from the middle the corners of a mesh are a little beside their
/// place: a wall as thick as was asked for is no thin one.
#[test]
fn a_wall_of_just_the_least_thickness_is_thick_enough() {
    let mut s = session();
    for x in [25.0, -47.3, 101.7] {
        let id = ok(&mut s, "add_box", json!({"width": 40, "depth": 30, "height": 25, "position": [x, 0, 0], "wall": 0.8}))["id"].clone();
        let v = ok(&mut s, "check_thin_walls", json!({"ids": [id], "min_wall": 0.8}));
        assert_eq!(v["parts"], json!([]), "at {x}");
        let v = ok(&mut s, "check_thin_walls", json!({"ids": [id], "min_wall": 0.81}));
        assert_eq!(v["thin_parts"], 1, "at {x}");
    }
}
