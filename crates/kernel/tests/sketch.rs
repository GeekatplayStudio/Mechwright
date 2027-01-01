//! Outlines with rules, through the command API.

use gp_kernel::api::Session;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} failed: {e}"))
}

#[test]
fn a_rough_drawing_becomes_exact_and_stays_so_when_a_size_changes() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    let plate = ok(&mut s, "add_sketch", json!({"points": [[0, 1], [52, -2], [49, 33], [2, 29]], "height": 5, "name": "Plate",
        "rules": [{"rule": "place", "corner": 0, "at": [0, 0]}, {"rule": "level", "line": 0}, {"rule": "square", "line": 1, "to": 0}, {"rule": "parallel", "line": 2, "to": 0}, {"rule": "square", "line": 3, "to": 0},
            {"rule": "length", "line": 0, "mm": 50}, {"rule": "length", "line": 1, "mm": 30}],
        "rounds": [[2, 6]]}));
    assert_eq!((&plate["size"], &plate["sketch"]["sizes_still_free"], &plate["print_ready"]), (&json!([50.0, 30.0, 5.0]), &json!(0), &json!(true)));
    let id = plate["id"].clone();
    let wider = ok(&mut s, "change_sketch", json!({"id": id, "rules": [{"rule": "length", "line": 0, "mm": 80}]}));
    assert_eq!(wider["size"], json!([80.0, 30.0, 5.0]));
    // What cannot be is refused and nothing has changed.
    let why = s.call("change_sketch", &json!({"id": id, "rules": [{"rule": "angle", "line": 0, "to": 1, "degrees": 45}, {"rule": "upright", "line": 1}]})).unwrap_err().to_string();
    assert!(why.contains("cannot all be kept"), "{why}");
    let info = ok(&mut s, "sketch_info", json!({"id": id}));
    assert_eq!((info["rules"].as_array().unwrap().len(), &info["corners"][2]["radius"], &info["corners"][1]["angle"]), (7, &json!(6.0), &json!(90.0)));
    // Without its two sizes a corner can be moved, and it stays a rectangle.
    let freed = ok(&mut s, "change_sketch", json!({"id": id, "remove_rules": [5, 6], "move": [{"corner": 2, "to": [60, 40]}]}));
    assert_eq!((&freed["size"], &freed["sketch"]["sizes_still_free"]), (&json!([60.0, 40.0, 5.0]), &json!(2)));
}

#[test]
fn drawn_parts_take_rules_later_and_survive_being_saved() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    let wall = ok(&mut s, "add_extrusion", json!({"path": [[0, 0], [40, 2], [41, 30]], "path_width": 3, "height": 10}));
    let id = wall["id"].clone();
    let done = ok(&mut s, "change_sketch", json!({"id": id, "rules": [{"rule": "angle", "line": 0, "to": 1, "degrees": 90}, {"rule": "length", "line": 0, "mm": 40}], "rounds": [[1, 8]], "width": 2}));
    assert_eq!((&done["kind"], &done["sketch"]["width"], &done["print_ready"]), (&json!("wall"), &json!(2.0), &json!(true)));
    let text = serde_json::to_string(&s.doc).unwrap();
    let back: gp_kernel::scene::Document = serde_json::from_str(&text).unwrap();
    assert_eq!(back.parts[0].shape, s.doc.parts[0].shape);
    // A rectangle brings its right angles along; a box has no outline.
    let plate = ok(&mut s, "add_extrusion", json!({"rect": [40, 20], "corner_radius": 3, "height": 4}));
    let info = ok(&mut s, "sketch_info", json!({"id": plate["id"]}));
    assert_eq!((info["rules"].as_array().unwrap().len(), &info["corners"][0]["radius"]), (4, &json!(3.0)));
    let split = ok(&mut s, "change_sketch", json!({"id": plate["id"], "split_line": 0, "move": [{"corner": 3, "to": [25, 10]}]}));
    assert_eq!(split["size"], json!([45.0, 20.0, 4.0]));
    let cube = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10}));
    assert!(s.call("sketch_info", &json!({"id": cube["id"]})).is_err());
    assert!(s.call("add_sketch", &json!({"points": [[0, 0], [9, 0]], "closed": false, "height": 5})).is_err());
}

#[test]
fn arcs_run_smoothly_into_lines_and_sides_mirror_each_other() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    // A slot of 30 by 12: two lines and two half circles that touch them.
    let slot = ok(&mut s, "add_sketch", json!({"points": [[0, 0], [38, 1], [40, 19], [1, 21]], "height": 4, "bends": [[1, 120], [3, 120]],
        "rules": [{"rule": "place", "corner": 0, "at": [0, 0]}, {"rule": "level", "line": 0}, {"rule": "level", "line": 2},
            {"rule": "smooth", "line": 0, "to": 1}, {"rule": "smooth", "line": 1, "to": 2}, {"rule": "smooth", "line": 2, "to": 3}, {"rule": "smooth", "line": 3, "to": 0},
            {"rule": "radius", "line": 1, "mm": 6}, {"rule": "length", "line": 0, "mm": 30}]}));
    let id = slot["id"].clone();
    let size: Vec<f64> = serde_json::from_value(slot["size"].clone()).unwrap();
    assert!((size[0] - 42.0).abs() < 0.03 && (size[1] - 12.0).abs() < 0.01 && slot["print_ready"] == json!(true), "{slot}");
    let info = ok(&mut s, "sketch_info", json!({"id": id}));
    assert!((info["lines"][1]["bend"].as_f64().unwrap() - 180.0).abs() < 0.01 && info["lines"][1]["radius"] == json!(6.0) && info["lines"][0].get("bend").is_none(), "{info}");
    let text = serde_json::to_string(&s.doc).unwrap();
    let back: gp_kernel::scene::Document = serde_json::from_str(&text).unwrap();
    assert_eq!(back.parts[0].shape, s.doc.parts[0].shape);
    // A shield: its sides follow each other.
    let shield = ok(&mut s, "add_sketch", json!({"points": [[0, 0], [22, 18], [20, 40], [-19, 41], [-20, 20]], "height": 4,
        "rules": [{"rule": "mirror", "corner": 1, "to": 4, "across": "y"}, {"rule": "mirror", "corner": 2, "to": 3, "across": "y"}, {"rule": "mirror", "corner": 0, "to": 0, "across": "y"}]}));
    let moved = ok(&mut s, "change_sketch", json!({"id": shield["id"], "move": [{"corner": 2, "to": [30, 44]}], "bends": [[2, 60]]}));
    let corners = moved["sketch"]["corners"].as_array().unwrap();
    let at = |c: usize, k: usize| corners[c]["at"][k].as_f64().unwrap();
    assert!((at(2, 0) + at(3, 0) - 2.0 * at(0, 0)).abs() < 0.01 && (at(2, 1) - at(3, 1)).abs() < 0.01, "{moved}");
    // Two straight lines do not run into each other.
    let why = s.call("change_sketch", &json!({"id": shield["id"], "rules": [{"rule": "smooth", "line": 0, "to": 1}]})).unwrap_err().to_string();
    assert!(why.contains("bend one of them first"), "{why}");
}

#[test]
fn a_mounting_plate_keeps_its_holes_at_the_edges_when_it_grows() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    let plate = ok(&mut s, "add_sketch", json!({"points": [[0, 0], [60, 0], [60, 40], [0, 40]], "height": 4, "cutouts": [[[20, 12], [40, 12], [40, 28], [20, 28]]],
        "holes": [[6, 5, 3.4], [52, 7, 3.4]], "rounds": [[0, 4], [4, 2]],
        "rules": [{"rule": "place", "corner": 0, "at": [0, 0]}, {"rule": "level", "line": 0}, {"rule": "upright", "line": 1}, {"rule": "level", "line": 2}, {"rule": "upright", "line": 3}, {"rule": "length", "line": 0, "mm": 60}, {"rule": "length", "line": 1, "mm": 40},
            {"rule": "offset", "corner": 8, "line": 3, "mm": 5}, {"rule": "offset", "corner": 8, "line": 0, "mm": 5}, {"rule": "offset", "corner": 9, "line": 1, "mm": 5}, {"rule": "offset", "corner": 9, "line": 0, "mm": 5}]}));
    let id = plate["id"].clone();
    assert_eq!((&plate["sketch"]["holes"][1], &plate["print_ready"], &plate["sketch"]["corners"][4]["cutout"]), (&json!({"hole": 1, "corner": 9, "at": [55.0, 5.0], "diameter": 3.4}), &json!(true), &json!(0)));
    let volume = |v: &Value| v["volume_mm3"].as_f64().unwrap();
    let pi = std::f64::consts::PI;
    let want = 4.0 * (2400.0 - 320.0 - 2.0 * pi * 1.7 * 1.7 - (4.0 - pi) * 4.0 + (4.0 - pi));
    assert!((volume(&plate) - want).abs() < 2.0, "{} {want}", volume(&plate));
    let wide = ok(&mut s, "change_sketch", json!({"id": id, "rules": [{"rule": "length", "line": 0, "mm": 90}], "bores": [[0, 5]]}));
    assert_eq!((&wide["size"], &wide["sketch"]["holes"][1]["at"], &wide["sketch"]["holes"][0]["diameter"]), (&json!([90.0, 40.0, 4.0]), &json!([85.0, 5.0]), &json!(5.0)));
    let text = serde_json::to_string(&s.doc).unwrap();
    let back: gp_kernel::scene::Document = serde_json::from_str(&text).unwrap();
    assert_eq!(back.parts[0].shape, s.doc.parts[0].shape);
    let closed = ok(&mut s, "change_sketch", json!({"id": id, "remove_cutout": 0, "remove_hole": 0, "holes": [[45, 20, 10]]}));
    assert_eq!((closed["sketch"]["holes"].as_array().unwrap().len(), &closed["sketch"]["holes"][0]["at"], closed["sketch"]["corners"].as_array().unwrap().len()), (2, &json!([85.0, 5.0]), 4));
    // A wall is not filled, and so has nothing to make a hole in.
    assert!(s.call("add_sketch", &json!({"points": [[0, 0], [60, 0], [60, 40]], "height": 4, "width": 2, "holes": [[9, 9, 3]]})).is_err());
}
