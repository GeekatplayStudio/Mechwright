//! Outlines that go along with those of other parts.

use gp_kernel::api::Session;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(gp_kernel::text::NoFonts), Vec::new())
}

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

fn no(s: &mut Session, tool: &str, args: Value) -> String {
    s.call(tool, &args).expect_err(tool).to_string()
}

/// A plate of 60 × 40 with two screw holes, its rules set.
fn base(s: &mut Session) -> Value {
    ok(s, "add_sketch", json!({"points": [[0, 0], [60, 0], [60, 40], [0, 40]], "height": 20, "name": "Base", "holes": [[5, 5, 3], [55, 35, 3]],
        "rules": [{"rule": "level", "line": 0}, {"rule": "upright", "line": 1}, {"rule": "level", "line": 2}, {"rule": "upright", "line": 3}, {"rule": "place", "corner": 0, "at": [0, 0]}, {"rule": "length", "line": 0, "mm": 60}, {"rule": "length", "line": 1, "mm": 40},
            {"rule": "offset", "corner": 5, "line": 1, "mm": 5}, {"rule": "offset", "corner": 5, "line": 2, "mm": 5}]}))["id"].clone()
}

fn corners(s: &mut Session, id: &Value) -> Vec<[f64; 2]> {
    ok(s, "sketch_info", json!({"id": id}))["corners"].as_array().unwrap().iter().map(|c| serde_json::from_value(c["at"].clone()).unwrap()).collect()
}

fn near(a: &[[f64; 2]], b: &[[f64; 2]]) {
    assert!(a.len() == b.len() && a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 2e-3), "{a:?} is not {b:?}");
}

fn volume(s: &mut Session, id: &Value) -> f64 {
    ok(s, "get_part", json!({"id": id}))["volume_mm3"].as_f64().unwrap()
}

#[test]
fn a_lid_and_its_rim_go_along_with_the_box() {
    let mut s = session();
    let id = base(&mut s);
    let lid = ok(&mut s, "add_following_plate", json!({"of": id, "height": 2, "name": "Lid"}))["id"].clone();
    let rim = ok(&mut s, "add_following_plate", json!({"of": id, "height": 4, "offset": -2.2, "at": "inside", "width": 1.6}))["id"].clone();
    near(&corners(&mut s, &lid), &[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]]);
    near(&corners(&mut s, &rim), &[[3.0, 3.0], [57.0, 3.0], [57.0, 37.0], [3.0, 37.0]]);
    let info = ok(&mut s, "sketch_info", json!({"id": lid}));
    assert_eq!((info["holes"].as_array().unwrap().len(), &info["sizes_still_free"], info["rules"].as_array().unwrap().len()), (2, &json!(0), 0), "{info}");
    assert_eq!(info["follows"], json!([{"part": id, "all_round": true, "offset": 0.0, "holes": true, "cutouts": false}]));
    let place = |s: &Session, id: &Value| s.doc.part(id.as_u64().unwrap()).unwrap().transform.pos;
    assert_eq!((place(&s, &lid)[2], place(&s, &rim)[2]), (20.0, 16.0));

    // Moved away to print it, the lid still goes along.
    ok(&mut s, "update_part", json!({"id": lid, "position": [100, 0, 0]}));
    near(&corners(&mut s, &lid), &[[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]]);
    let more = ok(&mut s, "change_sketch", json!({"id": id, "rules": [{"rule": "length", "line": 0, "mm": 90}]}));
    assert!(more["followed"].as_array().unwrap().iter().filter(|f| f["what"] == "outline").count() == 2, "{more}");
    near(&corners(&mut s, &lid), &[[0.0, 0.0], [90.0, 0.0], [90.0, 40.0], [0.0, 40.0]]);
    near(&corners(&mut s, &rim), &[[3.0, 3.0], [87.0, 3.0], [87.0, 37.0], [3.0, 37.0]]);
    let holes = ok(&mut s, "sketch_info", json!({"id": lid}))["holes"].clone();
    assert_eq!(holes[1]["at"], json!([85.0, 35.0]));

    // More corners, a rounded one, an arc, and another hole.
    ok(&mut s, "change_sketch", json!({"id": id, "split_line": 2, "rounds": [[1, 5]], "holes": [[40, 20, 6]], "bores": [[0, 4]]}));
    let info = ok(&mut s, "sketch_info", json!({"id": lid}));
    assert_eq!((info["corners"].as_array().unwrap().len(), info["holes"].as_array().unwrap().len(), &info["corners"][1]["radius"], &info["holes"][0]["diameter"]), (5, 3, &json!(5.0), &json!(4.0)), "{info}");
    assert_eq!(ok(&mut s, "sketch_info", json!({"id": rim}))["corners"][1]["radius"], json!(2.0));
    ok(&mut s, "change_sketch", json!({"id": id, "bends": [[4, 90]]}));
    let (a, b) = (ok(&mut s, "sketch_info", json!({"id": id})), ok(&mut s, "sketch_info", json!({"id": rim})));
    let radius = |v: &Value| v["lines"][4]["radius"].as_f64().unwrap();
    assert!((radius(&a) - radius(&b) - 3.0).abs() < 1e-2, "{} {}", radius(&a), radius(&b));

    // Undone in one step, and kept in the file.
    ok(&mut s, "undo", json!({}));
    assert!(ok(&mut s, "sketch_info", json!({"id": rim}))["lines"][4]["radius"].is_null());
    let text = serde_json::to_string(&s.doc).unwrap();
    assert_eq!(serde_json::from_str::<gp_kernel::scene::Document>(&text).unwrap(), s.doc);
}

#[test]
fn what_is_the_lids_own_stays_and_what_is_not_is_refused() {
    let mut s = session();
    let id = base(&mut s);
    let lid = ok(&mut s, "add_following_plate", json!({"of": id, "height": 2, "offset": 1}))["id"].clone();
    // A window 10 mm from the left side of the lid, and a hole of its own.
    let info = ok(&mut s, "change_sketch", json!({"id": lid, "cutouts": [[[20, 12], [40, 12], [40, 28], [20, 28]]], "holes": [[50, 10, 2]]}));
    assert_eq!(info["sketch"]["lines"].as_array().unwrap().len(), 8);
    ok(&mut s, "change_sketch", json!({"id": lid, "rules": [{"rule": "offset", "corner": 5, "line": 1, "mm": 10}, {"rule": "level", "line": 4}, {"rule": "upright", "line": 5}]}));
    ok(&mut s, "change_sketch", json!({"id": id, "rules": [{"rule": "length", "line": 0, "mm": 100}]}));
    let at = corners(&mut s, &lid);
    near(&at[..4], &[[-1.0, -1.0], [101.0, -1.0], [101.0, 41.0], [-1.0, 41.0]]);
    assert!((at[5][0] - 91.0).abs() < 1e-3, "{at:?}");
    let holes = ok(&mut s, "sketch_info", json!({"id": lid}))["holes"].clone();
    assert_eq!((holes.as_array().unwrap().len(), &holes[2]["at"], &holes[2]["diameter"]), (3, &json!([50.0, 10.0]), &json!(2.0)));
    // A hole fewer in the box, a corner more.
    ok(&mut s, "change_sketch", json!({"id": id, "remove_hole": 0, "split_line": 0}));
    let info = ok(&mut s, "sketch_info", json!({"id": lid}));
    assert_eq!((info["holes"].as_array().unwrap().len(), info["holes"][1]["diameter"].clone(), info["corners"].as_array().unwrap().len()), (2, json!(2.0), 9), "{info}");

    for args in [json!({"split_line": 1}), json!({"remove_corner": 1}), json!({"remove_hole": 0}), json!({"bores": [[0, 9]]}), json!({"bends": [[1, 30]]}), json!({"rounds": [[1, 3]]}), json!({"rules": [{"rule": "over", "corner": 0, "part": id, "of": 1}]})] {
        let mut args = args;
        args["id"] = lid.clone();
        let why = no(&mut s, "change_sketch", args);
        assert!(why.contains("change it there"), "{why}");
    }
    ok(&mut s, "follow_outline", json!({"id": lid, "on": false}));
    ok(&mut s, "change_sketch", json!({"id": lid, "split_line": 1}));
    let before = corners(&mut s, &lid);
    ok(&mut s, "change_sketch", json!({"id": id, "rules": [{"rule": "length", "line": 2, "mm": 70}]}));
    near(&corners(&mut s, &lid), &before);
    assert!(no(&mut s, "follow_outline", json!({"id": lid, "on": false})).contains("follows no other"));
}

#[test]
fn boxes_cylinders_and_slots_are_followed_too() {
    let mut s = session();
    let cube = ok(&mut s, "add_box", json!({"width": 30, "depth": 20, "height": 10, "wall": 2, "position": [50, 0, 5]}))["id"].clone();
    let lid = ok(&mut s, "add_following_plate", json!({"of": cube, "height": 3, "offset": 2}))["id"].clone();
    near(&corners(&mut s, &lid), &[[-17.0, -12.0], [17.0, -12.0], [17.0, 12.0], [-17.0, 12.0]]);
    assert_eq!(s.doc.part(lid.as_u64().unwrap()).unwrap().transform.pos, [50.0, 0.0, 15.0]);

    // A closed wall is followed along its outside.
    let frame = ok(&mut s, "add_sketch", json!({"points": [[0, 0], [30, 0], [30, 20], [0, 20]], "height": 4, "width": 2, "rounds": [[0, 4]]}))["id"].clone();
    let floor = ok(&mut s, "add_following_plate", json!({"of": frame, "height": 1, "at": "below"}))["id"].clone();
    near(&corners(&mut s, &floor), &[[-1.0, -1.0], [31.0, -1.0], [31.0, 21.0], [-1.0, 21.0]]);
    assert_eq!(ok(&mut s, "sketch_info", json!({"id": floor}))["corners"][0]["radius"], json!(5.0));
    let seal = ok(&mut s, "add_following_plate", json!({"of": floor, "height": 1, "width": 2}))["id"].clone();
    let info = ok(&mut s, "sketch_info", json!({"id": seal}));
    assert_eq!((&info["follows"][0]["offset"], &info["corners"][0]["at"]), (&json!(0.0), &json!([0.0, 0.0])));

    let can = ok(&mut s, "add_cylinder", json!({"diameter": 40, "height": 30, "segments": 96}))["id"].clone();
    let cap = ok(&mut s, "add_following_plate", json!({"of": can, "height": 2, "offset": 3, "at": "below"}))["id"].clone();
    let round = std::f64::consts::PI * 23.0 * 23.0 * 2.0;
    assert!((volume(&mut s, &cap) / round - 1.0).abs() < 0.005, "{}", volume(&mut s, &cap));
    let cone = ok(&mut s, "add_cylinder", json!({"diameter": 40, "top_diameter": 20, "height": 30}))["id"].clone();
    assert!(no(&mut s, "add_following_plate", json!({"of": cone, "height": 2})).contains("straight up"));

    // A slot, whose arcs run into its lines: 3 mm larger all round, then the
    // other way round on its back.
    let slot = ok(&mut s, "add_sketch", json!({"points": [[0, 0], [40, 0], [40, 20], [0, 20]], "height": 4, "bends": [[1, 180], [3, 180]]}))["id"].clone();
    let more = ok(&mut s, "add_following_plate", json!({"of": slot, "height": 4, "offset": 3}))["id"].clone();
    let area = |r: f64| 40.0 * 2.0 * r + std::f64::consts::PI * r * r;
    assert!((volume(&mut s, &more) / 4.0 / area(13.0) - 1.0).abs() < 0.005, "{} {}", volume(&mut s, &more) / 4.0, area(13.0));
    let back = ok(&mut s, "add_sketch", json!({"points": [[0, 0], [9, 0], [9, 9], [0, 9]], "height": 4, "rotation": [180, 0, 90], "position": [7, 3, 20]}))["id"].clone();
    ok(&mut s, "follow_outline", json!({"id": back, "of": slot, "offset": -2}));
    assert!((volume(&mut s, &back) / 4.0 / area(8.0) - 1.0).abs() < 0.005);
    ok(&mut s, "change_sketch", json!({"id": slot, "move": [{"corner": 1, "to": [70, 0]}, {"corner": 2, "to": [70, 20]}]}));
    let long = 70.0 * 16.0 + std::f64::consts::PI * 64.0;
    assert!((volume(&mut s, &back) / 4.0 / long - 1.0).abs() < 0.005, "{} {long}", volume(&mut s, &back) / 4.0);
    // Both lie over each other where they stand.
    let middle = |s: &mut Session, id: &Value| -> Vec<f64> {
        let b = ok(s, "get_part", json!({"id": id}));
        let [lo, hi]: [[f64; 3]; 2] = [&b["bounds"]["min"], &b["bounds"]["max"]].map(|v| serde_json::from_value(v.clone()).unwrap());
        (0..2).map(|k| (lo[k] + hi[k]) / 2.0).collect()
    };
    let (a, b) = (middle(&mut s, &slot), middle(&mut s, &back));
    assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 0.01), "{a:?} {b:?}");

    // Too far in, and standing on its side.
    assert!(no(&mut s, "add_following_plate", json!({"of": cube, "height": 2, "offset": -11})).contains("that far"));
    assert!(no(&mut s, "add_following_plate", json!({"of": slot, "height": 2, "offset": -10.5})).contains("that far"));
    let side = ok(&mut s, "add_sketch", json!({"points": [[0, 0], [9, 0], [9, 9]], "height": 4, "rotation": [90, 0, 0]}))["id"].clone();
    assert!(no(&mut s, "follow_outline", json!({"id": side, "of": slot})).contains("same direction"));
}

#[test]
fn single_corners_and_lines_follow() {
    let mut s = session();
    let id = base(&mut s);
    let arm = ok(&mut s, "add_sketch", json!({"points": [[30, 42], [80, 43], [80, 60], [31, 60]], "height": 5, "name": "Arm"}))["id"].clone();
    let done = ok(&mut s, "change_sketch", json!({"id": arm, "rules": [{"rule": "along", "line": 0, "part": id, "of": 2, "mm": 1}, {"rule": "over", "corner": 2, "part": id, "of": 2, "mm": 20}, {"rule": "upright", "line": 1}]}));
    near(&corners(&mut s, &arm)[..3], &[[30.0, 41.0], [80.0, 41.0], [80.0, 60.0]]);
    assert_eq!(done["sketch"]["rules"].as_array().unwrap().len(), 3);
    ok(&mut s, "change_sketch", json!({"id": id, "rules": [{"rule": "length", "line": 0, "mm": 70}, {"rule": "length", "line": 1, "mm": 50}]}));
    near(&corners(&mut s, &arm)[1..3], &[[90.0, 51.0], [90.0, 70.0]]);
    // The line that is followed gets a corner: half of it is enough.
    ok(&mut s, "change_sketch", json!({"id": id, "split_line": 2}));
    assert_eq!(ok(&mut s, "sketch_info", json!({"id": arm}))["rules"].as_array().unwrap().len(), 3);
    // The corner that is followed goes: only its rule goes with it.
    let info = ok(&mut s, "change_sketch", json!({"id": id, "remove_corner": 2}));
    assert!(info["followed"].is_array());
    let left = ok(&mut s, "sketch_info", json!({"id": arm}))["rules"].clone();
    assert!(!left.as_array().unwrap().iter().any(|r| r["rule"] == "over"), "{left}");

    assert!(no(&mut s, "change_sketch", json!({"id": id, "rules": [{"rule": "over", "corner": 0, "part": arm, "of": 0}]})).contains("follows this one already"));
    assert!(no(&mut s, "change_sketch", json!({"id": arm, "rules": [{"rule": "over", "corner": 0, "part": arm, "of": 0}]})).contains("itself"));
    assert!(no(&mut s, "change_sketch", json!({"id": arm, "rules": [{"rule": "over", "corner": 0, "part": id, "of": 40}]})).contains("no corner 40"));
    assert!(no(&mut s, "add_sketch", json!({"points": [[0, 0], [9, 0], [9, 9]], "height": 1, "rules": [{"rule": "over", "corner": 0, "part": id, "of": 0}]})).contains("once it is there"));
}

#[test]
fn ties_last_through_joining_copying_and_linking() {
    let mut s = session();
    let id = base(&mut s);
    let lid = ok(&mut s, "add_following_plate", json!({"of": id, "height": 2}))["id"].clone();
    let rim = ok(&mut s, "add_following_plate", json!({"of": id, "height": 4, "offset": -2, "at": "inside"}))["id"].clone();
    // The rim is joined to the lid, and a hole is cut into the box.
    let lid = ok(&mut s, "combine", json!({"operation": "join", "ids": [lid, rim]}))["id"].clone();
    let drill = ok(&mut s, "add_cylinder", json!({"diameter": 8, "height": 50, "position": [30, 20, -5]}))["id"].clone();
    let id = ok(&mut s, "combine", json!({"operation": "cut", "ids": [id, drill]}))["id"].clone();
    ok(&mut s, "change_sketch", json!({"id": id, "piece": [0], "rules": [{"rule": "length", "line": 0, "mm": 80}]}));
    let size = ok(&mut s, "get_part", json!({"id": lid}))["size"].clone();
    assert_eq!(size, json!([80.0, 40.0, 6.0]));
    let inner = ok(&mut s, "sketch_info", json!({"id": lid, "piece": [1]}));
    assert_eq!(inner["lines"][0]["length"], json!(76.0));

    // Both copied: the copy of the lid follows the copy of the box. The lid
    // copied alone stays as it is.
    let twins = ok(&mut s, "duplicate_parts", json!({"ids": [id, lid], "offset": [0, 100, 0]}))["ids"].clone();
    let alone = ok(&mut s, "duplicate_parts", json!({"ids": [lid], "offset": [0, 200, 0]}))["ids"][0].clone();
    ok(&mut s, "change_sketch", json!({"id": twins[0], "piece": [0], "rules": [{"rule": "length", "line": 0, "mm": 50}]}));
    let wide = |s: &mut Session, id: &Value| ok(s, "get_part", json!({"id": id}))["size"][0].as_f64().unwrap();
    assert_eq!([&lid, &twins[1], &alone].map(|id| wide(&mut s, id)), [80.0, 50.0, 80.0]);
    ok(&mut s, "change_sketch", json!({"id": id, "piece": [0], "rules": [{"rule": "length", "line": 0, "mm": 65}]}));
    assert_eq!([&lid, &twins[1], &alone].map(|id| wide(&mut s, id)), [65.0, 50.0, 80.0]);

    // The box goes: the lid stays as it is.
    let gone = ok(&mut s, "delete_parts", json!({"ids": [id]}));
    assert!(gone["followed"][0]["why"].as_str().unwrap().contains("gone"), "{gone}");
    assert_eq!(wide(&mut s, &lid), 65.0);
    assert!(ok(&mut s, "sketch_info", json!({"id": lid, "piece": [1]}))["follows"].is_null());
}

#[test]
fn what_cannot_follow_stays_and_says_why() {
    let mut s = session();
    let id = base(&mut s);
    let rim = ok(&mut s, "add_following_plate", json!({"of": id, "height": 2, "offset": -8, "holes": false}))["id"].clone();
    let second = ok(&mut s, "add_following_plate", json!({"of": rim, "height": 2, "offset": -1}))["id"].clone();
    let small = ok(&mut s, "change_sketch", json!({"id": id, "remove_hole": 1, "rules": [{"rule": "length", "line": 1, "mm": 15}]}));
    assert!(small["followed"][0]["why"].as_str().unwrap().contains("that far"), "{small}");
    near(&corners(&mut s, &rim), &[[8.0, 8.0], [52.0, 8.0], [52.0, 32.0], [8.0, 32.0]]);
    // Something else is changed: nothing is said again.
    assert!(ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5}))["followed"].is_null());
    // With room again all go along, one after the other.
    ok(&mut s, "change_sketch", json!({"id": id, "rules": [{"rule": "length", "line": 1, "mm": 30}]}));
    near(&corners(&mut s, &second), &[[9.0, 9.0], [51.0, 9.0], [51.0, 21.0], [9.0, 21.0]]);
}

#[test]
fn linked_lids_change_together_and_a_side_that_is_pulled_takes_the_lid_along() {
    let mut s = session();
    let id = base(&mut s);
    let lid = ok(&mut s, "add_following_plate", json!({"of": id, "height": 2}))["id"].clone();
    let twin = ok(&mut s, "duplicate_parts", json!({"ids": [lid], "offset": [0, 90, 0], "linked": true}))["ids"][0].clone();
    ok(&mut s, "update_part", json!({"id": twin, "rotation": [0, 0, 90]}));
    ok(&mut s, "change_sketch", json!({"id": id, "rules": [{"rule": "length", "line": 0, "mm": 75}]}));
    for id in [&lid, &twin] {
        near(&corners(&mut s, id), &[[0.0, 0.0], [75.0, 0.0], [75.0, 40.0], [0.0, 40.0]]);
    }
    assert_eq!(s.doc.linked_with(lid.as_u64().unwrap()), [twin.as_u64().unwrap()]);

    // A box that grows by 10 mm to the right, as its handle does it.
    let cube = ok(&mut s, "add_box", json!({"width": 30, "depth": 20, "height": 10}))["id"].clone();
    let lid = ok(&mut s, "add_following_plate", json!({"of": cube, "height": 2}))["id"].clone();
    ok(&mut s, "update_part", json!({"id": lid, "position": [0, 60, 2], "rotation": [180, 0, 0]}));
    let before = s.doc.clone();
    let part = s.doc.part_mut(cube.as_u64().unwrap()).unwrap();
    part.shape = gp_kernel::shape::Shape::Box { size: [40.0, 20.0, 10.0] };
    part.transform.pos[0] += 5.0;
    let did = gp_kernel::follow::follow(&before, &mut s.doc, &gp_kernel::text::NoFonts);
    assert_eq!(did.len(), 1);
    let at = s.doc.part(lid.as_u64().unwrap()).unwrap().transform.pos;
    assert!(at.iter().zip([5.0, 60.0, 2.0]).all(|(a, b)| (a - b).abs() < 1e-9), "{at:?}");
    near(&corners(&mut s, &lid), &[[-20.0, -10.0], [20.0, -10.0], [20.0, 10.0], [-20.0, 10.0]]);
}
