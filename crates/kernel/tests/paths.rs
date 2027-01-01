//! Paths through the command API: drawn, given a shape, sliced and changed.

use gp_kernel::api::Session;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn go(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn refused(s: &mut Session, tool: &str, args: Value) -> String {
    s.call(tool, &args).map(|v| panic!("{tool}: {v}")).unwrap_err().to_string()
}

fn near(v: &Value, want: f64) -> bool {
    (v.as_f64().unwrap() - want).abs() < 0.02
}

#[test]
fn a_path_becomes_a_pipe_and_stands_on_the_plate() {
    let mut s = session();
    let line = go(&mut s, "add_path", json!({"points": [[0, 0, 0], [60, 0, 0], [60, 40, 0]]}));
    assert!(line["shape"] == "line" && line["printed"] == false && near(&line["length"], 100.0) && line["kind"] == "path");
    let id = line["id"].clone();
    // A line is nothing to print.
    assert!(!s.doc.parts[0].shape.is_printed() && s.doc.parts[0].shape.is_line());
    let pipe = go(&mut s, "shape_path", json!({"id": id, "shape": "round", "width": 12, "wall": 1.5}));
    assert!(pipe["wall"] == 1.5 && pipe["open_ends"] == true && near(&pipe["height"], 12.0), "{pipe}");
    let part = go(&mut s, "get_part", json!({"id": id}));
    assert!(near(&part["bounds"]["min"][2], 0.0) && near(&part["bounds"]["max"][2], 12.0), "{part}");
    assert!(part["print_ready"] == true);
    // Thicker, and it still stands there.
    go(&mut s, "shape_path", json!({"id": id, "shape": "polygon", "corners": 8, "width": 20}));
    let part = go(&mut s, "get_part", json!({"id": id}));
    assert!(near(&part["bounds"]["min"][2], 0.0), "{part}");
    let whole = part["volume_mm3"].as_f64().unwrap();
    go(&mut s, "shape_path", json!({"id": id, "wall": 0}));
    assert!(go(&mut s, "get_part", json!({"id": id}))["volume_mm3"].as_f64().unwrap() > whole * 1.5);
    // And back to a line, where it was drawn.
    let back = go(&mut s, "shape_path", json!({"id": id, "shape": "line"}));
    assert!(back["points"][1]["at"] == json!([60.0, 0.0, 0.0]), "{back}");
}

#[test]
fn slices_are_added_changed_moved_and_taken_away() {
    let mut s = session();
    let id = go(&mut s, "add_path", json!({"points": [[0, 0, 0], [40, 30, 0], [80, 0, 0]], "smooth_points": true, "shape": "round", "width": 10, "wall": 1}))["id"].clone();
    let one = go(&mut s, "add_path_slice", json!({"id": id, "at": 50, "width": 24}));
    assert!(one["slice"] == 1 && near(&one["slices"][0]["height"], 24.0), "{one}");
    let two = go(&mut s, "add_path_slice", json!({"id": id, "at": 20, "shape": "star", "corners": 7, "shift": [0, 4]}));
    assert!(two["slice"] == 1 && two["slices"][0]["shape"] == "star" && two["slices"][0]["corners"] == 7 && near(&two["slices"][1]["width"], 24.0), "{two}");
    let moved = go(&mut s, "change_path_slice", json!({"id": id, "slice": 1, "at": 90, "shape": "same", "turn": 30}));
    assert!(moved["slices"][0]["at"].as_f64().unwrap() < 50.0 && moved["slices"][0].get("shape").is_none() && moved["print_ready"] == true, "{moved}");
    let left = go(&mut s, "change_path_slice", json!({"id": id, "slice": 1, "remove": true}));
    assert_eq!(left["slices"].as_array().unwrap().len(), 1);
    assert!(refused(&mut s, "change_path_slice", json!({"id": id, "slice": 2})).contains("1 slices"));
    assert!(refused(&mut s, "add_path_slice", json!({"id": id, "at": 120})).contains("percent"));
}

#[test]
fn an_outline_goes_along_and_a_path_goes_round_one() {
    let mut s = session();
    let drawn = go(&mut s, "add_extrusion", json!({"polygon": [[0, 0], [12, 0], [12, 3], [3, 3], [3, 8], [0, 8]], "height": 5}))["id"].clone();
    let bar = go(&mut s, "add_path", json!({"points": [[0, 50, 0], [70, 50, 0]], "shape": "outline", "outline_of": drawn}));
    assert!(near(&bar["width"], 12.0) && near(&bar["height"], 8.0), "{bar}");
    let part = go(&mut s, "get_part", json!({"id": bar["id"]}));
    assert!(near(&part["volume_mm3"], (36.0 + 15.0) * 70.0), "{part}");
    let round = go(&mut s, "path_from_outline", json!({"id": drawn, "raise": 5}));
    assert!(round["closed"] == true && near(&round["length"], 40.0) && round["points"][0]["at"][2] == 5.0, "{round}");
    let filled = go(&mut s, "shape_path", json!({"id": round["id"], "shape": "filled", "height": 2}));
    assert!(filled["print_ready"] == true);
}

#[test]
fn a_path_is_changed_and_refusals_change_nothing() {
    let mut s = session();
    let id = go(&mut s, "add_path", json!({"points": [[0, 0, 0], [50, 0, 0], [50, 50, 0]], "shape": "wall"}))["id"].clone();
    let closed = go(&mut s, "change_path", json!({"id": id, "closed": true}));
    assert!(near(&closed["length"], 100.0 + 50.0 * 2f64.sqrt()) && near(&closed["width"], 2.0) && near(&closed["height"], 20.0), "{closed}");
    let bent = go(&mut s, "change_path", json!({"id": id, "points": [[0, 0, 0], [50, 0, 0]], "handles": [[0, 20, 0], [0, -20, 0]]}));
    assert!(bent["points"][0]["ahead"] == json!([0.0, 20.0, 0.0]) && bent["points"][0]["back"] == json!([0.0, -20.0, 0.0]), "{bent}");
    go(&mut s, "change_path", json!({"id": id, "closed": false, "reverse": true}));
    let before = s.doc.clone();
    assert!(refused(&mut s, "shape_path", json!({"id": id, "shape": "filled"})).contains("close the loop"));
    assert!(refused(&mut s, "shape_path", json!({"id": id, "shape": "polygon", "corners": 2})).contains("3 to 64"));
    assert!(refused(&mut s, "change_path", json!({"id": id, "points": [[0, 0, 0]]})).contains("two points"));
    assert!(before == s.doc);
    let cube = go(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5}))["id"].clone();
    assert!(refused(&mut s, "path_info", json!({"id": cube})).contains("not a path"));
}

#[test]
fn a_path_is_saved_and_opened_with_everything_it_has() {
    let mut s = session();
    let id = go(&mut s, "add_path", json!({"points": [[0, 0, 0], [40, 0, 20]], "handles": [[20, 0, 0], [20, 0, 0]], "shape": "star", "inner": 60, "wall": 1, "width": 20, "round_corners": 1}))["id"].clone();
    go(&mut s, "add_path_slice", json!({"id": id, "at": 100, "width": 30, "turn": 45}));
    let text = serde_json::to_string(&s.doc).unwrap();
    let back: gp_kernel::scene::Document = serde_json::from_str(&text).unwrap();
    assert!(back == s.doc);
    assert!(s.doc.parts[0].solid(&NoFonts).unwrap().mesh().report().is_printable());
}

/// Pulling a point of a long pipe has to keep up with the hand.
#[test]
fn a_long_curved_pipe_is_built_quickly() {
    let mut s = session();
    let points: Vec<[f64; 3]> = (0..12).map(|i| [f64::from(i) * 25.0, if i % 2 == 0 { 0.0 } else { 40.0 }, 0.0]).collect();
    let id = go(&mut s, "add_path", json!({"points": points, "smooth_points": true, "shape": "round", "wall": 1.2}))["id"].clone();
    go(&mut s, "add_path_slice", json!({"id": id, "at": 50, "width": 18}));
    let began = std::time::Instant::now();
    s.doc.parts[0].solid(&NoFonts).unwrap();
    let took = began.elapsed().as_millis();
    println!("{took} ms");
    assert!(took < 1500, "{took} ms");
}
