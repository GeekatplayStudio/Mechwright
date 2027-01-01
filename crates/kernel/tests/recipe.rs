//! Sets of parts that are made again with other numbers, in their place.

use gp_kernel::api::Session;
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::scene::{Document, Id, to_transform};
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn ids(s: &Session) -> Vec<Id> {
    s.doc.parts.iter().map(|p| p.id).collect()
}

/// Bounds of a part as it stands.
fn bounds(doc: &Document, id: Id) -> (DVec3, DVec3) {
    let p = doc.part(id).unwrap();
    p.solid(&NoFonts).unwrap().transformed(&doc.pose(p)).bounds()
}

fn size(doc: &Document, id: Id) -> DVec3 {
    let (lo, hi) = bounds(doc, id);
    hi - lo
}

fn near(a: DVec3, b: DVec3) -> bool {
    a.distance(b) < 1e-3
}

/// The same set made at once with these numbers, to compare with.
fn at_once(tool: &str, args: Value) -> Document {
    let mut s = session();
    call(&mut s, tool, args);
    s.doc
}

/// Move and turn everything, joints too.
fn carry_off(doc: &mut Document, m: DMat4) {
    for p in &mut doc.parts {
        p.transform = to_transform(&(m * p.transform.matrix()));
    }
    for j in &mut doc.joints {
        j.origin = m.transform_point3(DVec3::from_array(j.origin)).to_array();
        j.axis = m.transform_vector3(DVec3::from_array(j.axis)).to_array();
    }
}

#[test]
fn a_container_gets_other_sizes_and_stays_where_it_is() {
    let mut s = session();
    call(&mut s, "add_container", json!({"width": 80, "depth": 60, "height": 40, "lid": "slide", "position": [10, 20, 0], "color": "#ff0000"}));
    let all = ids(&s);
    assert!(all.len() > 1, "a box and its lid");
    s.doc.part_mut(all[0]).unwrap().name = "My box".into();
    s.doc.part_mut(all[1]).unwrap().color = [1, 2, 3];
    let m = DMat4::from_translation(DVec3::new(100.0, -30.0, 5.0)) * DMat4::from_rotation_z(0.5);
    carry_off(&mut s.doc, m);
    let out = call(&mut s, "change_made", json!({"id": all[1], "args": {"width": 110, "height": 30}}));
    assert_eq!(out["parts"].as_array().unwrap().len(), all.len());
    assert_eq!(ids(&s), all);
    let p = s.doc.part(all[0]).unwrap();
    assert_eq!((p.name.as_str(), p.color, s.doc.part(all[1]).unwrap().color), ("My box", [255, 0, 0], [1, 2, 3]));
    // Just as if it had been made so and then moved.
    let mut want = at_once("add_container", json!({"width": 110, "depth": 60, "height": 30, "lid": "slide", "position": [10, 20, 0]}));
    carry_off(&mut want, m);
    for (id, w) in all.iter().zip(ids_of(&want)) {
        let (a, b) = (bounds(&s.doc, *id), bounds(&want, w));
        assert!(near(a.0, b.0) && near(a.1, b.1), "{a:?} {b:?}");
    }
    // And once more, and back: nothing adds up.
    call(&mut s, "change_made", json!({"id": all[0], "args": {"width": 80}}));
    call(&mut s, "change_made", json!({"id": all[0], "args": {"width": 110}}));
    let b = bounds(&want, ids_of(&want)[0]);
    assert!(near(bounds(&s.doc, all[0]).0, b.0));
    call(&mut s, "undo", json!({}));
    assert!(!near(bounds(&s.doc, all[0]).1, b.1));
    // The part tells how it was made.
    let told = call(&mut s, "get_part", json!({"id": all[0]}));
    assert_eq!((told["made_by"]["tool"].as_str(), told["made_by"]["args"]["width"].as_f64()), (Some("add_container"), Some(80.0)));
    // A file keeps it.
    let back = Document::from_json(&serde_json::to_string(&s.doc).unwrap()).unwrap();
    assert_eq!(back.recipes, s.doc.recipes);
}

fn ids_of(d: &Document) -> Vec<Id> {
    d.parts.iter().map(|p| p.id).collect()
}

#[test]
fn a_mechanism_keeps_its_joints_and_what_was_set_by_hand() {
    let mut s = session();
    call(&mut s, "add_geneva", json!({"slots": 4, "crank_radius": 20, "position": [0, 0, 0]}));
    let all = ids(&s);
    let joints: Vec<Id> = s.doc.joints.iter().map(|j| j.id).collect();
    assert_eq!((joints.len(), s.doc.links.len()), (2, 1));
    // Something else is driven by it.
    let other = call(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5, "position": [200, 0, 0]}))["id"].as_u64().unwrap();
    let outside = call(&mut s, "add_joint", json!({"part": other, "kind": "hinge", "origin": [200, 0, 0], "axis": [0, 0, 1]}))["joint"].as_u64().unwrap();
    let wheel = s.doc.links[0].driven;
    call(&mut s, "link_joints", json!({"driver": wheel, "driven": outside, "ratio": 2}));
    let m = DMat4::from_translation(DVec3::new(0.0, 0.0, 40.0)) * DMat4::from_rotation_x(1.0);
    carry_off(&mut s.doc, m);
    call(&mut s, "change_made", json!({"id": all[0], "args": {"slots": 6}}));
    assert_eq!(s.doc.joints.iter().take(2).map(|j| j.id).collect::<Vec<_>>(), joints);
    assert_eq!(s.doc.links.len(), 2, "the one to the outside stays");
    let inner = s.doc.links.iter().find(|l| l.driven != outside).unwrap();
    assert!((inner.ratio + 1.0 / 6.0).abs() < 1e-9, "{}", inner.ratio);
    let mut want = at_once("add_geneva", json!({"slots": 6, "crank_radius": 20, "position": [0, 0, 0]}));
    carry_off(&mut want, m);
    for (a, b) in s.doc.joints.iter().zip(&want.joints) {
        assert!(near(DVec3::from_array(a.origin), DVec3::from_array(b.origin)) && near(DVec3::from_array(a.axis), DVec3::from_array(b.axis)));
    }
    // A link that was taken away does not come back.
    let driven = inner.driven;
    call(&mut s, "unlink_joint", json!({"joint": driven}));
    call(&mut s, "change_made", json!({"id": all[0], "args": {"slots": 5}}));
    assert!(s.doc.links.iter().all(|l| l.driven != driven));
}

#[test]
fn parts_come_and_go_with_the_numbers() {
    let mut s = session();
    call(&mut s, "add_planetary_gears", json!({"module": 1, "planets": 3, "sun_teeth": 12, "planet_teeth": 18}));
    let before = ids(&s);
    let names: Vec<String> = s.doc.parts.iter().map(|p| p.name.clone()).collect();
    let out = call(&mut s, "change_made", json!({"id": before[0], "args": {"planets": 4}}));
    assert_eq!(out["added"].as_array().unwrap().len(), 1, "{out}");
    for (id, name) in before.iter().zip(&names) {
        assert_eq!(&s.doc.part(*id).unwrap().name, name, "each is still what it was");
    }
    let want = at_once("add_planetary_gears", json!({"module": 1, "planets": 4, "sun_teeth": 12, "planet_teeth": 18}));
    assert_eq!((s.doc.joints.len(), s.doc.links.len()), (want.joints.len(), want.links.len()));
    let out = call(&mut s, "change_made", json!({"id": before[0], "args": {"planets": 3}}));
    assert_eq!(out["removed"].as_array().unwrap().len(), 1);
    assert_eq!(ids(&s), before);
    // One that was deleted stays away.
    let mut s = session();
    call(&mut s, "add_container", json!({"width": 80, "lid": "slide"}));
    let all = ids(&s);
    call(&mut s, "delete_parts", json!({"ids": [all[1]]}));
    call(&mut s, "change_made", json!({"id": all[0], "args": {"width": 90}}));
    assert_eq!(ids(&s), [all[0]]);
    call(&mut s, "delete_parts", json!({"ids": [all[0]]}));
    assert!(s.doc.recipes.is_empty());
}

#[test]
fn what_was_changed_by_hand_is_not_lost_unasked() {
    let mut s = session();
    call(&mut s, "add_container", json!({"width": 80, "depth": 60, "height": 40, "lid": "none"}));
    let id = ids(&s)[0];
    let plain = size(&s.doc, id);
    // An opening that was cut with its own tool is cut again.
    call(&mut s, "cut_connector", json!({"body": id, "kind": "usb-c", "position": [0, -30, 20], "direction": [0, 1, 0]}));
    let with = |s: &Session| s.doc.part(id).unwrap().solid(&NoFonts).unwrap().volume();
    call(&mut s, "change_made", json!({"id": id, "args": {"width": 100}}));
    let whole = at_once("add_container", json!({"width": 100, "depth": 60, "height": 40, "lid": "none"}));
    let full = whole.parts[0].solid(&NoFonts).unwrap().volume();
    assert!(with(&s) < full - 20.0, "the opening is there: {} {full}", with(&s));
    assert!((size(&s.doc, id).x - plain.x - 20.0).abs() < 1e-6);
    // Anything else is asked about.
    call(&mut s, "chamfer_edges", json!({"id": id, "distance": 1, "edges": [0]}));
    let e = s.call("change_made", &json!({"id": id, "args": {"width": 120}})).unwrap_err().to_string();
    assert!(e.contains("anyway"), "{e}");
    assert!(call(&mut s, "get_part", json!({"id": id}))["made_by"]["changed_by_hand"].is_array());
    call(&mut s, "change_made", json!({"id": id, "args": {"width": 120}, "anyway": true}));
    assert!((size(&s.doc, id).x - plain.x - 40.0).abs() < 1e-6);
}

#[test]
fn a_piece_of_a_combined_part_is_made_again_in_it() {
    let mut s = session();
    call(&mut s, "add_container", json!({"width": 80, "depth": 60, "height": 40, "lid": "none", "position": [5, 0, 0]}));
    let id = ids(&s)[0];
    let hole = call(&mut s, "add_cylinder", json!({"diameter": 10, "height": 100, "position": [5, 0, -20]}))["id"].as_u64().unwrap();
    let whole = call(&mut s, "combine", json!({"ids": [id, hole], "operation": "cut"}))["id"].as_u64().unwrap();
    call(&mut s, "update_part", json!({"id": whole, "position": [50, 0, 0], "rotation": [0, 0, 90]}));
    let was = size(&s.doc, whole);
    call(&mut s, "change_made", json!({"id": whole, "args": {"width": 120}}));
    let now = size(&s.doc, whole);
    assert!((now.y - was.y - 40.0).abs() < 1e-6 && (now.x - was.x).abs() < 1e-6, "{was} {now}");
    assert_eq!(s.doc.parts.len(), 1);
}

#[test]
fn copies_go_their_own_way_and_linked_ones_along() {
    let mut s = session();
    call(&mut s, "add_pulley", json!({"teeth": 20}));
    let id = ids(&s)[0];
    let twin = call(&mut s, "duplicate_parts", json!({"ids": [id], "offset": [50, 0, 0]}))["ids"][0].as_u64().unwrap();
    let was = size(&s.doc, id).x;
    call(&mut s, "change_made", json!({"id": twin, "args": {"teeth": 40}}));
    assert!(size(&s.doc, twin).x > was + 5.0 && (size(&s.doc, id).x - was).abs() < 1e-9);
    assert!(s.doc.joints_of(twin).next().is_none(), "a copy has no joints");
    let linked = call(&mut s, "duplicate_parts", json!({"ids": [id], "offset": [0, 80, 0], "linked": true}))["ids"][0].as_u64().unwrap();
    call(&mut s, "change_made", json!({"id": linked, "args": {"teeth": 30}}));
    assert!((size(&s.doc, id).x - size(&s.doc, linked).x).abs() < 1e-6 && size(&s.doc, id).x > was + 2.0);
    call(&mut s, "unlink_parts", json!({"ids": [linked]}));
    call(&mut s, "change_made", json!({"id": linked, "args": {"teeth": 60}}));
    assert!(size(&s.doc, linked).x > size(&s.doc, id).x + 5.0, "it took the recipe along");
}

#[test]
fn numbers_of_a_recipe_follow_variables() {
    let mut s = session();
    call(&mut s, "set_variable", json!({"name": "box", "value": "40"}));
    call(&mut s, "add_container", json!({"width": 80, "depth": 60, "height": 40, "columns": 2, "lid": "slide"}));
    let id = ids(&s)[0];
    call(&mut s, "change_made", json!({"id": id, "formulas": {"width": "box*3", "columns": "box/20"}}));
    let wide = size(&s.doc, id).x;
    let list = call(&mut s, "list_variables", json!({}));
    assert_eq!(list["variables"][0]["followed_by"].as_array().unwrap().len(), 2, "{list}");
    let out = call(&mut s, "set_variable", json!({"name": "box", "value": "60"}));
    assert!(out["changed_parts"].as_array().unwrap().len() >= 2, "{out}");
    assert!((size(&s.doc, id).x - wide - 60.0).abs() < 1e-6);
    assert_eq!(s.doc.recipes[0].args["columns"], json!(3));
    // What the tool refuses, the variable is refused.
    let before = s.doc.clone();
    assert!(s.call("set_variable", &json!({"name": "box", "value": "50"})).is_err(), "two and a half columns");
    assert_eq!(s.doc, before);
    call(&mut s, "set_variable", json!({"name": "box", "new_name": "base"}));
    assert_eq!(s.doc.recipes[0].formulas[1].text, "base*3");
    // A number of its own again.
    call(&mut s, "change_made", json!({"id": id, "args": {"columns": 2}}));
    assert_eq!(s.doc.recipes[0].formulas.len(), 1);
    assert_eq!(call(&mut s, "delete_variable", json!({"name": "base"}))["no_longer_follow"], json!(1));
    assert!(s.doc.recipes[0].formulas.is_empty() && (size(&s.doc, id).x - wide - 60.0).abs() < 1e-6);
}

#[test]
fn a_gap_that_was_set_again_is_known_to_the_recipe() {
    let mut s = session();
    call(&mut s, "add_pin_hinge", json!({"length": 40}));
    let all = ids(&s);
    let place = call(&mut s, "fit_report", json!({}))["places"][0]["place"].as_str().unwrap().to_owned();
    call(&mut s, "apply_fits", json!({"places": [place], "gap": 0.45}));
    assert_eq!(s.doc.recipes[0].args["clearance"], json!(0.45));
    assert!(s.doc.changed_since(&s.doc.recipes[0]).is_empty());
    call(&mut s, "change_made", json!({"id": all[0], "args": {"length": 60}}));
    let gap = call(&mut s, "fit_report", json!({}))["places"][0]["gap_mm"].as_f64().unwrap();
    assert!((gap - 0.45).abs() < 1e-9);
}

#[test]
fn nonsense_changes_nothing() {
    let mut s = session();
    call(&mut s, "add_knob", json!({}));
    let id = ids(&s)[0];
    let plain = call(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5, "position": [90, 0, 0]}))["id"].as_u64().unwrap();
    let before = s.doc.clone();
    for args in [
        json!({"id": id, "args": {"diameter": -4}}),
        json!({"id": id, "args": {"no_such": 4}}),
        json!({"id": id, "args": {"position": [1, 2, 3]}}),
        json!({"id": id, "formulas": {"diameter": "nobody"}}),
        json!({"id": plain, "args": {"width": 4}}),
        json!({"id": 9999, "args": {"width": 4}}),
    ] {
        assert!(s.call("change_made", &args).is_err(), "{args}");
        assert_eq!(s.doc, before);
    }
    // A file of somebody else's cannot make the program run another tool.
    s.doc.recipes[0].tool = "save_project".into();
    assert!(s.call("change_made", &json!({"id": id, "args": {"path": "x.gpb"}})).is_err());
}
