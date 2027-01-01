//! Linked copies: one shape in several places.

use gp_kernel::api::Session;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} failed: {e}"))
}

fn size(s: &mut Session, id: &Value) -> Vec<f64> {
    ok(s, "get_part", json!({"id": id}))["size"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
}

fn at(s: &mut Session, id: &Value) -> Vec<f64> {
    ok(s, "get_part", json!({"id": id}))["position"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
}

/// A plate and two linked copies of it, 50 mm apart along X.
fn three(s: &mut Session) -> [Value; 3] {
    let a = ok(s, "add_box", json!({"width": 20, "depth": 10, "height": 5}))["id"].clone();
    let b = ok(s, "duplicate_parts", json!({"ids": [a], "offset": [50, 0, 0], "linked": true}))["ids"][0].clone();
    // A copy of a linked part is linked as well.
    let c = ok(s, "duplicate_parts", json!({"ids": [b], "offset": [50, 0, 0]}))["ids"][0].clone();
    [a, b, c]
}

#[test]
fn what_is_done_to_one_is_done_to_all() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    let all = three(&mut s);
    assert_eq!(ok(&mut s, "get_part", json!({"id": all[0]}))["linked_with"], json!([all[1], all[2]]));
    let out = ok(&mut s, "update_part", json!({"id": all[1], "shape": {"Box": {"size": [30, 10, 5]}}}));
    assert_eq!(out["followed"][0]["count"], json!(2), "{out}");
    for id in &all {
        assert_eq!(size(&mut s, id), [30.0, 10.0, 5.0]);
    }
    // A place is each part's own, also when it is given with a shape.
    ok(&mut s, "update_part", json!({"id": all[1], "position": [50, 40, 0], "shape": {"Box": {"size": [32, 10, 5]}}}));
    assert_eq!((at(&mut s, &all[0]), at(&mut s, &all[1]), at(&mut s, &all[2])), (vec![0.0; 3], vec![50.0, 40.0, 0.0], vec![100.0, 0.0, 0.0]));
    assert_eq!(size(&mut s, &all[2])[0], 32.0);
    // So are colour and name.
    ok(&mut s, "update_part", json!({"id": all[0], "color": "#ff0000", "name": "Red"}));
    assert_ne!(s.doc.parts[0].color, s.doc.parts[1].color);
    // It is kept in the file.
    let text = s.doc.to_json().unwrap();
    assert_eq!(gp_kernel::scene::Document::from_json(&text).unwrap(), s.doc);
}

#[test]
fn a_hole_in_one_is_a_hole_in_all_however_they_stand() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    let [a, b, c] = three(&mut s);
    ok(&mut s, "update_part", json!({"id": c, "rotation": [0, 0, 90]}));
    // A hole near the right end of the first.
    let tool = ok(&mut s, "add_cylinder", json!({"diameter": 4, "height": 20, "position": [7, 0, -5]}))["id"].clone();
    let made = ok(&mut s, "combine", json!({"ids": [a, tool], "operation": "cut"}))["id"].clone();
    assert_eq!(s.doc.parts.len(), 3);
    let full = 20.0 * 10.0 * 5.0;
    for id in [&made, &b, &c] {
        let v = ok(&mut s, "get_part", json!({"id": id}))["volume_mm3"].as_f64().unwrap();
        assert!(v < full - 55.0 && v > full - 65.0, "{v}");
    }
    // In the one that is turned the hole lies at its own right end: up.
    let inside = |s: &Session, id: &Value, p: [f64; 3]| {
        let part = s.doc.part(id.as_u64().unwrap()).unwrap();
        let solid = part.solid(&NoFonts).unwrap().transformed(&part.transform.matrix());
        let probe = gp_kernel::shape::build(&gp_kernel::shape::Shape::Box { size: [1.0; 3] }, &gp_kernel::shape::Fill::Solid, &NoFonts).unwrap().transformed(&glam::DMat4::from_translation(glam::DVec3::from_array(p)));
        solid.boolean(&probe, gp_kernel::mesh::BoolOp::Intersect).is_ok_and(|s| s.volume() > 0.5)
    };
    assert!(!inside(&s, &b, [57.0, 0.0, 2.0]) && inside(&s, &b, [43.0, 0.0, 2.0]));
    assert!(!inside(&s, &c, [100.0, 7.0, 2.0]) && inside(&s, &c, [100.0, -7.0, 2.0]));
}

#[test]
fn a_part_can_go_its_own_way() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    let [a, b, c] = three(&mut s);
    ok(&mut s, "unlink_parts", json!({"ids": [c]}));
    ok(&mut s, "update_part", json!({"id": a, "shape": {"Box": {"size": [25, 10, 5]}}}));
    assert_eq!((size(&mut s, &b)[0], size(&mut s, &c)[0]), (25.0, 20.0));
    assert!(s.call("unlink_parts", &json!({"ids": [c]})).is_err());
    // Cut in two it is half of what it was, and the other stays whole.
    ok(&mut s, "cut_plane", json!({"part": a, "normal": [1, 0, 0], "offset": 0}));
    assert_eq!(size(&mut s, &b)[0], 25.0);
    assert!(s.doc.parts.iter().all(|p| p.alike.is_none()), "the last one is linked with nothing");
    // The last of a set is no copy of anything once the others are deleted.
    let [x, y, z] = three(&mut s);
    ok(&mut s, "delete_parts", json!({"ids": [x, y]}));
    assert!(s.doc.part(z.as_u64().unwrap()).unwrap().alike.is_none());
}

#[test]
fn variables_and_rings_of_copies_work_with_links() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    let leg = ok(&mut s, "add_box", json!({"width": 20, "depth": 10, "height": 5, "position": [40, 0, 0]}))["id"].clone();
    ok(&mut s, "set_variable", json!({"name": "wide", "value": "20"}));
    ok(&mut s, "circular_copy", json!({"ids": [leg], "count": 3, "linked": true}));
    ok(&mut s, "set_formula", json!({"id": leg, "field": "width", "formula": "wide"}));
    assert_eq!(s.doc.followers().len(), 4, "the copies follow the name too");
    let places: Vec<_> = s.doc.parts.iter().map(|p| p.transform).collect();
    ok(&mut s, "set_variable", json!({"name": "wide", "value": "26"}));
    let wide: Vec<String> = s.doc.parts.iter().map(|p| serde_json::to_string(&p.shape).unwrap()).collect();
    assert!(wide.iter().all(|w| w == &wide[0] && w.contains("26")), "{wide:?}");
    assert_eq!(s.doc.parts.iter().map(|p| p.transform).collect::<Vec<_>>(), places, "nothing is moved twice");
}

/// A side pulled by hand changes the size and moves the middle. The copies
/// grow at the same side of their own.
#[test]
fn a_pulled_side_is_the_same_side_in_every_copy() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    let leg = ok(&mut s, "add_box", json!({"width": 20, "depth": 10, "height": 5, "position": [40, 0, 0]}))["id"].clone();
    ok(&mut s, "circular_copy", json!({"ids": [leg], "count": 3, "linked": true}));
    let before = s.doc.clone();
    let first = &mut s.doc.parts[0];
    first.shape = gp_kernel::shape::Shape::Box { size: [26.0, 10.0, 5.0] };
    first.transform.pos[0] += 3.0;
    assert_eq!(gp_kernel::linked::follow(&before, &mut s.doc), [(leg.as_u64().unwrap(), 3)]);
    for (p, want) in s.doc.parts.iter().zip([[43.0, 0.0], [0.0, 43.0], [-43.0, 0.0], [0.0, -43.0]]) {
        assert!((p.transform.pos[0] - want[0]).abs() < 1e-9 && (p.transform.pos[1] - want[1]).abs() < 1e-9, "{:?}", p.transform);
    }
}
