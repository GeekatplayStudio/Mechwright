//! Named numbers, and the sizes and places that follow them.

use gp_kernel::api::Session;
use gp_kernel::scene::Document;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn refused(s: &mut Session, tool: &str, args: Value) -> String {
    let before = s.doc.clone();
    let why = s.call(tool, &args).expect_err(&format!("{tool} {args}")).to_string();
    assert!(s.doc == before, "{tool} changed something");
    why
}

fn follow(s: &mut Session, id: u64, field: &str, formula: &str) -> Value {
    call(s, "set_formula", json!({"id": id, "field": field, "formula": formula}))
}

/// Two boxes and a cylinder that share `wall`.
fn shared() -> Session {
    let mut s = session();
    call(&mut s, "set_variable", json!({"name": "wall", "value": 2}));
    call(&mut s, "set_variable", json!({"name": "rim", "value": "wall*2 + 1"}));
    call(&mut s, "add_box", json!({"width": 40, "depth": 30, "height": 10, "name": "base"}));
    call(&mut s, "add_box", json!({"width": 40, "depth": 2, "height": 20, "name": "side"}));
    call(&mut s, "add_cylinder", json!({"diameter": 8, "height": 20, "name": "pin"}));
    follow(&mut s, 3, "height", "wall");
    follow(&mut s, 4, "depth", "wall");
    follow(&mut s, 5, "diameter", "rim*2");
    follow(&mut s, 5, "z", "wall");
    s
}

fn size(s: &Session, id: u64) -> [f64; 3] {
    let b = s.doc.part(id).unwrap().solid(&NoFonts).unwrap().bounds();
    (b.1 - b.0).to_array().map(|v| (v * 100.0).round() / 100.0)
}

#[test]
fn sizes_in_several_parts_follow_one_variable() {
    let mut s = shared();
    assert_eq!((size(&s, 3)[2], size(&s, 4)[1], size(&s, 5)[0], s.doc.part(5).unwrap().transform.pos[2]), (2.0, 2.0, 10.0, 2.0));
    let out = call(&mut s, "set_variable", json!({"name": "Wall", "value": "3 mm"}));
    assert_eq!((out["value"].as_f64(), out["changed_parts"].clone()), (Some(3.0), json!([3, 4, 5])));
    assert_eq!((size(&s, 3)[2], size(&s, 4)[1], size(&s, 5)[0], s.doc.part(5).unwrap().transform.pos[2]), (3.0, 3.0, 14.0, 3.0));
    let all = call(&mut s, "list_variables", json!({}));
    assert_eq!(all["variables"][0]["followed_by"].as_array().unwrap().len(), 3);
    assert_eq!((all["variables"][1]["value"].as_f64(), all["variables"][0]["variables_that_need_it"].clone()), (Some(7.0), json!(["rim"])));
    call(&mut s, "undo", json!({}));
    assert_eq!((size(&s, 3)[2], s.doc.values().get("wall")), (2.0, Some(2.0)));
    // And through a file.
    let text = serde_json::to_string(&s.doc).unwrap();
    let mut again = Document::from_json(&text).unwrap();
    assert!(again == s.doc && again.settle().is_empty() && again == s.doc);
}

#[test]
fn what_is_changed_by_hand_follows_no_longer() {
    let mut s = shared();
    let out = call(&mut s, "update_part", json!({"id": 5, "position": [0, 0, 9]}));
    assert_eq!((out["no_longer_follow"][0]["field"].as_str(), out["no_longer_follow"].as_array().unwrap().len()), (Some("z"), 1));
    call(&mut s, "set_variable", json!({"name": "wall", "value": 4}));
    assert_eq!((s.doc.part(5).unwrap().transform.pos[2], size(&s, 5)[0]), (9.0, 18.0));
    // A copy follows too; where it stands is its own.
    let new = call(&mut s, "duplicate_parts", json!({"ids": [3]}))["ids"][0].as_u64().unwrap();
    call(&mut s, "set_variable", json!({"name": "wall", "value": 5}));
    assert_eq!((size(&s, new)[2], size(&s, 3)[2]), (5.0, 5.0));
    // Let go on purpose.
    follow(&mut s, 3, "height", "");
    call(&mut s, "set_variable", json!({"name": "wall", "value": 6}));
    assert_eq!((size(&s, new)[2], size(&s, 3)[2]), (6.0, 5.0));
}

#[test]
fn what_cannot_be_is_refused_with_the_reason() {
    let mut s = shared();
    let say = |s: &mut Session, name: &str, value: &str| refused(s, "set_variable", json!({"name": name, "value": value}));
    assert!(say(&mut s, "wall", "-1").contains("side") || say(&mut s, "wall", "-1").contains("base"));
    assert!(say(&mut s, "wall", "rim").contains("need itself"));
    assert!(say(&mut s, "wall", "wall+1").contains("need itself"));
    assert!(say(&mut s, "wall", "thick").contains("no variable `thick`"));
    assert!(say(&mut s, "wall", "2 2").contains("no number"));
    for name in ["mm", "2a", "a b", "", "in"] {
        assert!(say(&mut s, name, "1").contains("cannot be a name"), "{name}");
    }
    call(&mut s, "set_variable", json!({"name": "part", "value": "10/(wall-1)"}));
    assert!(say(&mut s, "wall", "1").contains("part ="), "another variable would divide by nothing");
    for (args, why) in [
        (json!({"id": 3, "field": "width", "formula": "nothing"}), "no variable"),
        (json!({"id": 3, "field": "width", "formula": "wall-2"}), "has to be from"),
        (json!({"id": 3, "field": "diameter", "formula": "wall"}), "no such size"),
        (json!({"id": 3, "field": "wall", "formula": "wall"}), "no such size"),
        (json!({"id": 3, "field": "colour", "formula": "wall"}), "use one of"),
        (json!({"id": 3, "piece": [4], "field": "width", "formula": "wall"}), "no such size"),
    ] {
        let said = refused(&mut s, "set_formula", args.clone());
        assert!(said.contains(why), "{args}: {said}");
    }
    assert!(refused(&mut s, "set_variable", json!({"name": "wall", "new_name": "rim"})).contains("already"));
}

#[test]
fn a_variable_is_renamed_and_deleted() {
    let mut s = shared();
    call(&mut s, "set_variable", json!({"name": "wall", "new_name": "стенка"}));
    call(&mut s, "set_variable", json!({"name": "стенка", "value": 3}));
    assert_eq!((size(&s, 3)[2], size(&s, 5)[0]), (3.0, 14.0));
    let out = call(&mut s, "delete_variable", json!({"name": "стенка"}));
    assert_eq!(out["no_longer_follow"], 3);
    assert_eq!((size(&s, 3)[2], size(&s, 5)[0], s.doc.variable("rim").unwrap().text.as_str()), (3.0, 14.0, "3*2 + 1"));
    call(&mut s, "set_variable", json!({"name": "rim", "value": 4}));
    assert_eq!((size(&s, 3)[2], size(&s, 5)[0]), (3.0, 8.0));
}

#[test]
fn pieces_of_a_combined_part_keep_following() {
    let mut s = session();
    call(&mut s, "set_variable", json!({"name": "hole", "value": 6}));
    call(&mut s, "add_box", json!({"width": 40, "depth": 30, "height": 10}));
    call(&mut s, "add_cylinder", json!({"diameter": 5, "height": 30}));
    follow(&mut s, 3, "diameter", "hole");
    follow(&mut s, 2, "x", "hole*2");
    let id = call(&mut s, "combine", json!({"ids": [2, 3], "operation": "cut"}))["id"].as_u64().unwrap();
    let volume = |s: &Session| s.doc.part(id).unwrap().solid(&NoFonts).unwrap().volume();
    let before = volume(&s);
    let out = call(&mut s, "set_variable", json!({"name": "hole", "value": 8}));
    assert_eq!(out["changed_parts"], json!([id]));
    assert!(volume(&s) < before - 200.0);
    assert_eq!(s.doc.part(id).unwrap().transform.pos[0], 16.0);
    // Nothing would be left of the box.
    assert!(refused(&mut s, "set_variable", json!({"name": "hole", "value": 300})).contains("cannot be built"));
    // A piece follows with its place as well, from the zero point of the part.
    let out = call(&mut s, "set_formula", json!({"id": id, "piece": [1], "field": "y", "formula": "hole/2"}));
    assert_eq!(out["value"], 4.0);
    let listed = call(&mut s, "list_pieces", json!({"id": id}));
    assert_eq!(listed["pieces"][1]["formulas"], json!({"diameter": "hole", "y": "hole/2"}));
    // Taken out it follows with its size, but stands where it is.
    let new = call(&mut s, "take_out_piece", json!({"id": id, "piece": [1]}))["taken_out"]["id"].as_u64().unwrap();
    let at = s.doc.part(new).unwrap().transform.pos;
    call(&mut s, "set_variable", json!({"name": "hole", "value": 10}));
    assert_eq!((size(&s, new)[0], s.doc.part(new).unwrap().transform.pos), (10.0, at));
}

#[test]
fn walls_gears_and_counts_follow() {
    let mut s = session();
    call(&mut s, "set_variable", json!({"name": "shaft", "value": 5}));
    call(&mut s, "set_variable", json!({"name": "n", "value": 6}));
    let gear = call(&mut s, "add_gear", json!({"module": 1, "teeth": 20, "thickness": 6, "bore": 4}))["id"].as_u64().unwrap();
    let cup = call(&mut s, "add_box", json!({"width": 30, "depth": 30, "height": 30, "wall": 2}))["id"].as_u64().unwrap();
    let hex = call(&mut s, "add_pyramid", json!({"diameter": 20, "height": 10, "sides": 4, "top_scale": 1}))["id"].as_u64().unwrap();
    follow(&mut s, gear, "bore", "shaft");
    follow(&mut s, gear, "thickness", "shaft*2");
    follow(&mut s, cup, "wall", "shaft/2");
    follow(&mut s, cup, "turn_z", "360/n");
    follow(&mut s, hex, "sides", "n");
    call(&mut s, "set_variable", json!({"name": "n", "value": "8"}));
    call(&mut s, "set_variable", json!({"name": "shaft", "value": "6"}));
    let text = serde_json::to_string(&s.doc).unwrap();
    assert!(text.contains("\"bore\":6.0") && text.contains("\"sides\":8") && text.contains("\"wall\":3.0"), "{text}");
    assert_eq!((size(&s, gear)[2], s.doc.part(cup).unwrap().transform.rot_deg[2]), (12.0, 45.0));
    // Solid again: nothing is left that could follow.
    call(&mut s, "update_part", json!({"id": cup, "wall": 0}));
    assert_eq!(s.doc.part(cup).unwrap().formulas.len(), 1);
}

#[test]
fn one_step_is_taken_back_alone_only_when_nothing_needs_it() {
    use gp_kernel::history::{Why, without};
    let mut s = session();
    call(&mut s, "add_box", json!({"width": 40, "depth": 30, "height": 10}));
    let plain = s.doc.clone();
    call(&mut s, "set_variable", json!({"name": "a", "value": 5}));
    let with = s.doc.clone();
    follow(&mut s, 1, "height", "a");
    let bound = s.doc.clone();
    call(&mut s, "set_variable", json!({"name": "a", "value": 7}));
    assert_eq!(without(&plain, &with, &s.doc, &NoFonts).unwrap_err(), Why::Changed);
    assert_eq!(without(&plain, &with, &bound, &NoFonts).unwrap_err(), Why::Needed);
    call(&mut s, "update_part", json!({"id": 1, "name": "box"}));
    let back = without(&bound, &{ let mut d = bound.clone(); d.set_variable("a", "7", &NoFonts).unwrap(); d }, &s.doc, &NoFonts).unwrap();
    assert_eq!((back.values().get("a"), back.part(1).unwrap().name.as_str()), (Some(5.0), "box"));
    assert_eq!(gp_kernel::sizes::Field::from_name("height").unwrap().of(back.part(1).unwrap(), &[]), Some(5.0));
}
