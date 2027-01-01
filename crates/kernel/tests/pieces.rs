//! The pieces of a combined part: changed, left out and taken out again.

use gp_kernel::api::Session;
use serde_json::{Value, json};

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn volume(s: &mut Session, id: u64) -> f64 {
    call(s, "get_part", json!({"id": id}))["volume_mm3"].as_f64().unwrap()
}

/// A plate of 40 x 30 x 5 with a hole of 10 mm, and a block joined on top.
fn plate(s: &mut Session) -> u64 {
    let plate = call(s, "add_extrusion", json!({"rect": [40, 30], "height": 5, "name": "plate", "position": [100, 0, 0]}))["id"].clone();
    let pin = call(s, "add_cylinder", json!({"diameter": 10, "height": 20, "segments": 360, "name": "hole", "color": "#112233", "position": [110, 0, -5]}))["id"].clone();
    let cut = call(s, "combine", json!({"ids": [plate, pin], "operation": "cut"}))["id"].clone();
    let block = call(s, "add_box", json!({"width": 8, "depth": 8, "height": 10, "name": "block", "position": [88, 0, 5]}))["id"].clone();
    call(s, "combine", json!({"ids": [cut, block], "operation": "join"}))["id"].as_u64().unwrap()
}

#[test]
fn a_hole_can_be_made_larger_and_moved_after_it_was_cut() {
    let mut s = Session::new(Box::new(gp_kernel::text::NoFonts), Vec::new());
    let id = plate(&mut s);
    let hole = |d: f64| std::f64::consts::PI * d * d / 4.0 * 5.0;
    let near = |a: f64, b: f64| assert!((a - b).abs() < 0.2, "{a} is not {b}");
    near(volume(&mut s, id), 6000.0 - hole(10.0) + 640.0);

    let all = call(&mut s, "list_pieces", json!({"id": id}))["pieces"].clone();
    let seen: Vec<(Value, &str, &str)> = all.as_array().unwrap().iter().map(|p| (p["piece"].clone(), p["role"].as_str().unwrap(), p["name"].as_str().unwrap())).collect();
    assert_eq!(seen, [(json!([0]), "joined", "plate"), (json!([0, 0]), "body", "plate"), (json!([0, 1]), "cut", "hole"), (json!([1]), "joined", "block")]);
    // Places are counted from the zero point of the part.
    assert_eq!(all[2]["position"], json!([10.0, 0.0, -5.0]));
    assert_eq!(all[3]["position"], json!([-12.0, 0.0, 5.0]));

    let mut shape = all[2]["shape"].clone();
    shape["Cylinder"]["radius"] = json!(7.0);
    shape["Cylinder"]["top_radius"] = json!(7.0);
    call(&mut s, "change_piece", json!({"id": id, "piece": [0, 1], "shape": shape}));
    near(volume(&mut s, id), 6000.0 - hole(14.0) + 640.0);
    // Half over the edge now.
    call(&mut s, "change_piece", json!({"id": id, "piece": [0, 1], "position": [20, 0, -5]}));
    near(volume(&mut s, id), 6000.0 - hole(14.0) / 2.0 + 640.0);
    call(&mut s, "change_piece", json!({"id": id, "piece": [0, 1], "left_out": true}));
    near(volume(&mut s, id), 6640.0);
    call(&mut s, "change_piece", json!({"id": id, "piece": [0, 1], "left_out": false}));
    near(volume(&mut s, id), 6000.0 - hole(14.0) / 2.0 + 640.0);

    // The body is needed, and nothing changes when a change is refused.
    let before = call(&mut s, "list_pieces", json!({"id": id}));
    for args in [json!({"piece": [0, 0], "left_out": true}), json!({"piece": [5], "position": [0, 0, 0]}), json!({"piece": [], "name": "x"}), json!({"piece": [1], "shape": {"Box": {"size": [0, 1, 1]}}})] {
        let mut args = args;
        args["id"] = json!(id);
        assert!(s.call("change_piece", &args).is_err(), "{args}");
    }
    assert_eq!(before, call(&mut s, "list_pieces", json!({"id": id})));
}

#[test]
fn a_piece_taken_out_stands_where_it_was_with_its_name_and_colour() {
    let mut s = Session::new(Box::new(gp_kernel::text::NoFonts), Vec::new());
    let id = plate(&mut s);
    call(&mut s, "update_part", json!({"id": id, "position": [0, 50, 0], "rotation": [0, 0, 90]}));
    assert!(s.call("take_out_piece", &json!({"id": id, "piece": [0, 0]})).is_err());
    let out = call(&mut s, "take_out_piece", json!({"id": id, "piece": [0, 1]}));
    let pin = &out["taken_out"];
    assert_eq!((pin["name"].as_str(), pin["color"].as_str()), (Some("hole"), Some("#112233")));
    // 10 along X of the part is along Y now.
    let p: Vec<f64> = pin["position"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!((p[0]).abs() < 1e-6 && (p[1] - 60.0).abs() < 1e-6 && (p[2] + 5.0).abs() < 1e-6, "{p:?}");
    assert!((volume(&mut s, id) - 6640.0).abs() < 1e-3);
    // The last but one goes: what is left is a plain part with its sizes.
    call(&mut s, "take_out_piece", json!({"id": id, "piece": [1]}));
    let left = call(&mut s, "get_part", json!({"id": id}));
    assert!((left["volume_mm3"].as_f64().unwrap() - 6000.0).abs() < 1e-3);
    assert!((left["bounds"]["min"][1].as_f64().unwrap() - 30.0).abs() < 1e-3, "{}", left["bounds"]);
}

#[test]
fn what_is_taken_apart_keeps_its_names_and_an_outline_inside_can_be_changed() {
    let mut s = Session::new(Box::new(gp_kernel::text::NoFonts), Vec::new());
    let a = call(&mut s, "add_extrusion", json!({"rect": [40, 30], "height": 5, "name": "plate"}))["id"].clone();
    let b = call(&mut s, "add_extrusion", json!({"rect": [10, 10], "height": 9, "name": "window", "position": [0, 0, -2]}))["id"].clone();
    let id = call(&mut s, "combine", json!({"ids": [a, b], "operation": "cut"}))["id"].as_u64().unwrap();
    assert_eq!(call(&mut s, "sketch_info", json!({"id": id, "piece": [1]}))["lines"][0]["length"], json!(10.0));
    call(&mut s, "change_sketch", json!({"id": id, "piece": [1], "rules": [{"rule": "length", "line": 0, "mm": 20}]}));
    assert!((volume(&mut s, id) - 5.0 * (1200.0 - 200.0)).abs() < 1e-3);
    assert!(s.call("sketch_info", &json!({"id": id})).is_err());
    let ids = call(&mut s, "separate", json!({"id": id}))["ids"].clone();
    let names: Vec<Value> = ids.as_array().unwrap().iter().map(|id| call(&mut s, "get_part", json!({"id": id}))["name"].clone()).collect();
    assert_eq!(names, [json!("plate"), json!("window")]);
}

/// Where a part stands: the corners of its box.
fn stands(s: &mut Session, id: &Value) -> [[f64; 3]; 2] {
    let b = call(s, "get_part", json!({"id": id}))["bounds"].clone();
    ["min", "max"].map(|k| serde_json::from_value(b[k].clone()).unwrap())
}

#[test]
fn parts_are_turned_to_save_a_plate_and_keep_their_joints() {
    let mut s = Session::new(Box::new(gp_kernel::text::NoFonts), Vec::new());
    for _ in 0..2 {
        call(&mut s, "add_box", json!({"width": 180, "depth": 60, "height": 5}));
    }
    let tall = call(&mut s, "add_box", json!({"width": 40, "depth": 180, "height": 5, "position": [300, 0, 0]}))["id"].clone();
    call(&mut s, "add_joint", json!({"part": tall, "kind": "hinge", "pivot": [320, 0, 0], "axis": [0, 1, 0]}));
    let args = json!({"plate_width": 200, "plate_depth": 200, "plate_edge": 5});
    assert_eq!(call(&mut s, "arrange_plate", args.clone())["plates"], json!(2));
    let mut turning = args;
    turning["turn"] = json!(true);
    let out = call(&mut s, "arrange_plate", turning.clone());
    assert_eq!((&out["plates"], &out["turned"]), (&json!(1), &json!([tall])));
    let [lo, hi] = stands(&mut s, &tall);
    assert!((hi[0] - lo[0] - 180.0).abs() < 1e-6 && (hi[1] - lo[1] - 40.0).abs() < 1e-6 && lo[2].abs() < 1e-6, "{lo:?} {hi:?}");
    // The hinge ran along the long right edge, and does so still.
    let j = s.doc.joints[0].clone();
    assert!(j.axis[0].abs() > 0.999 && (j.origin[1] - hi[1]).abs() < 1e-6, "{j:?} {hi:?}");
    // Room for the tower: the back left corner is free on every plate.
    turning["tower"] = json!(50);
    let plates = call(&mut s, "arrange_plate", turning)["plates"].as_u64().unwrap();
    assert!(plates >= 2);
    let ids: Vec<Value> = s.doc.parts.iter().map(|p| json!(p.id)).collect();
    for id in ids {
        let [lo, hi] = stands(&mut s, &id);
        let left = 240.0 * ((lo[0] + hi[0]) / 480.0).round() - 100.0;
        assert!(lo[0] > left + 50.0 || hi[1] < 50.0, "{lo:?} {hi:?}");
    }
}

#[test]
fn what_sits_on_a_turned_joint_is_laid_beside_it() {
    let mut s = Session::new(Box::new(gp_kernel::text::NoFonts), Vec::new());
    let arm = call(&mut s, "add_box", json!({"width": 60, "depth": 10, "height": 10}))["id"].clone();
    let hand = call(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [35, 0, 10]}))["id"].clone();
    call(&mut s, "set_parent", json!({"ids": [hand], "parent": arm}));
    call(&mut s, "add_joint", json!({"part": arm, "kind": "hinge", "pivot": [-30, 0, 0], "axis": [0, 0, 1]}));
    let joint = json!(s.doc.joints[0].id);
    call(&mut s, "set_joint", json!({"joint": joint, "value": 40}));
    call(&mut s, "arrange_plate", json!({"plate_width": 200, "plate_depth": 200}));
    let ([a, b], [c, d]) = (stands(&mut s, &arm), stands(&mut s, &hand));
    assert!(a[2].abs() < 1e-6 && c[2].abs() < 1e-6, "{a:?} {c:?}");
    let apart = (c[0] - b[0]).max(a[0] - d[0]).max(c[1] - b[1]).max(a[1] - d[1]);
    assert!((apart - 5.0).abs() < 1e-6, "{apart} apart: {a:?} {b:?} {c:?} {d:?}");
}

#[test]
fn a_piece_is_copied_within_its_part() {
    let mut s = Session::new(Box::new(gp_kernel::text::NoFonts), Vec::new());
    let id = plate(&mut s);
    let one = std::f64::consts::PI * 25.0 * 5.0;
    let near = |a: f64, b: f64| assert!((a - b).abs() < 0.2, "{a} is not {b}");
    call(&mut s, "set_variable", json!({"name": "gap", "value": "10"}));
    call(&mut s, "set_formula", json!({"id": id, "piece": [0, 1], "field": "x", "formula": "gap"}));
    let out = call(&mut s, "copy_piece", json!({"id": id, "piece": [0, 1], "offset": [0, 9.0, 0]}));
    assert_eq!(out["copy"], json!([0, 2]));
    assert_eq!(out["pieces"][3]["position"], json!([10.0, 9.0, -5.0]));
    assert_eq!((&out["pieces"][3]["role"], &out["pieces"][3]["name"]), (&json!("cut"), &json!("hole")));
    // The first hole goes on following, the copy stands where it was put.
    call(&mut s, "set_variable", json!({"name": "gap", "value": "-2"}));
    let all = call(&mut s, "list_pieces", json!({"id": id}))["pieces"].clone();
    assert_eq!((&all[2]["position"][0], &all[3]["position"][0]), (&json!(-2.0), &json!(10.0)));
    near(volume(&mut s, id), 6640.0 - 2.0 * one);
    let why = s.call("copy_piece", &json!({"id": id, "piece": [0, 0], "offset": [1, 0, 0]})).unwrap_err().to_string();
    assert!(why.contains("cut out"), "{why}");
    assert!(s.call("copy_piece", &json!({"id": id, "piece": [7], "offset": [1, 0, 0]})).is_err());
    assert_eq!(call(&mut s, "list_pieces", json!({"id": id}))["pieces"].as_array().unwrap().len(), 5);
}
