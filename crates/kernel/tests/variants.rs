//! One design in several sizes: sets of values for the variables.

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
    let e = s.call(tool, &args).expect_err(&format!("{tool} {args}")).to_string();
    assert!(s.doc == before, "{tool} {args} changed something");
    e
}

fn width(s: &mut Session, id: &Value) -> f64 {
    call(s, "get_part", json!({"id": id}))["size"][0].as_f64().unwrap()
}

/// A box as wide as `wide`, and a tray made by one call that follows it too.
fn design() -> (Session, Value, Value) {
    let mut s = session();
    call(&mut s, "set_variable", json!({"name": "wide", "value": 40}));
    call(&mut s, "set_variable", json!({"name": "deep", "value": "wide/2"}));
    let a = call(&mut s, "add_box", json!({"width": 40, "depth": 20, "height": 10}))["id"].clone();
    call(&mut s, "set_formula", json!({"id": a, "field": "width", "formula": "wide"}));
    call(&mut s, "set_formula", json!({"id": a, "field": "depth", "formula": "deep"}));
    let b = call(&mut s, "add_container", json!({"width": 60, "depth": 40, "height": 20, "position": [100, 0, 0]}))["parts"][0]["id"].clone();
    call(&mut s, "change_made", json!({"id": b, "formulas": {"width": "wide+20"}}));
    (s, a, b)
}

#[test]
fn a_design_switches_between_its_sizes() {
    let (mut s, a, b) = design();
    call(&mut s, "save_variant", json!({"name": "Medium"}));
    call(&mut s, "save_variant", json!({"name": "Large", "values": {"wide": 80}}));
    assert_eq!(width(&mut s, &a), 40.0, "saving changes nothing");
    let list = call(&mut s, "list_variables", json!({}));
    assert_eq!((list["variants"][0]["in_use"].as_bool(), list["variants"][1]["in_use"].as_bool()), (Some(true), Some(false)));
    assert_eq!(list["variants"][1]["values"], json!({"wide": "80", "deep": "wide/2"}));
    let out = call(&mut s, "use_variant", json!({"name": "large"}));
    assert_eq!((out["in_use"].as_str(), out["values"]["deep"].as_f64()), (Some("Large"), Some(40.0)));
    assert_eq!((width(&mut s, &a), width(&mut s, &b)), (80.0, 100.0));
    // As it was typed, not only as a number.
    assert_eq!(s.doc.variable("deep").unwrap().text, "wide/2");
    // The file keeps them.
    s.doc = Document::from_json(&s.doc.to_json().unwrap()).unwrap();
    assert_eq!(s.doc.variant_in_use().unwrap().name, "Large");
    call(&mut s, "set_variable", json!({"name": "wide", "value": 81}));
    assert!(s.doc.variant_in_use().is_none());
    // The same name again keeps the values of now.
    call(&mut s, "save_variant", json!({"name": "LARGE"}));
    assert_eq!((s.doc.variants.len(), s.doc.variant_in_use().unwrap().name.as_str()), (2, "LARGE"));
    call(&mut s, "use_variant", json!({"name": "medium"}));
    assert_eq!((width(&mut s, &a), width(&mut s, &b)), (40.0, 60.0));
}

#[test]
fn variants_go_along_with_the_names_of_variables() {
    let (mut s, a, _) = design();
    call(&mut s, "save_variant", json!({"name": "one"}));
    call(&mut s, "save_variant", json!({"name": "two", "values": {"wide": 50, "deep": "wide-10"}}));
    call(&mut s, "set_variable", json!({"name": "wide", "new_name": "w"}));
    call(&mut s, "use_variant", json!({"name": "two"}));
    assert_eq!((width(&mut s, &a), s.doc.variable("deep").unwrap().text.as_str()), (50.0, "w-10"));
    // One that was made later stays as it is.
    call(&mut s, "set_variable", json!({"name": "late", "value": 7}));
    call(&mut s, "use_variant", json!({"name": "one"}));
    assert_eq!((width(&mut s, &a), s.doc.values().get("late")), (40.0, Some(7.0)));
    call(&mut s, "delete_variable", json!({"name": "w"}));
    assert_eq!(s.doc.variant("two").unwrap().values, [("deep".to_owned(), "40-10".to_owned())]);
    call(&mut s, "delete_variable", json!({"name": "deep"}));
    assert!(s.doc.variants.is_empty(), "nothing is left in them");
}

#[test]
fn what_cannot_be_is_refused_and_changes_nothing() {
    let mut s = session();
    assert!(refused(&mut s, "save_variant", json!({"name": "one"})).contains("there are none yet"));
    let (mut s, _, _) = design();
    assert!(refused(&mut s, "save_variant", json!({"name": "  "})).contains("cannot be the name"));
    assert!(refused(&mut s, "save_variant", json!({"name": "x", "values": {"wid": 3}})).contains("no variable `wid`"));
    assert!(refused(&mut s, "save_variant", json!({"name": "x", "values": {"wide": -3}})).contains("has to be from"));
    assert!(refused(&mut s, "save_variant", json!({"name": "x", "values": {"wide": "deep*2"}})).contains("no number or sum"));
    assert!(refused(&mut s, "use_variant", json!({"name": "x"})).contains("no variant `x`"));
    call(&mut s, "save_variant", json!({"name": "x"}));
    call(&mut s, "save_variant", json!({"name": "y"}));
    assert!(refused(&mut s, "save_variant", json!({"name": "x", "new_name": "Y"})).contains("already"));
    call(&mut s, "save_variant", json!({"name": "x", "new_name": "X"}));
    call(&mut s, "delete_variant", json!({"name": "y"}));
    assert_eq!(s.doc.variants.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["X"]);
    // A design that has changed since may not suit a variant any more.
    call(&mut s, "save_variant", json!({"name": "thin", "values": {"wide": 5}}));
    call(&mut s, "set_variable", json!({"name": "room", "value": "wide-10"}));
    let c = call(&mut s, "add_box", json!({"width": 30, "depth": 20, "height": 10}))["id"].clone();
    call(&mut s, "set_formula", json!({"id": c, "field": "width", "formula": "room"}));
    assert!(refused(&mut s, "use_variant", json!({"name": "thin"})).contains("has to be from"));
}

#[test]
fn every_variant_gets_a_file_of_its_own() {
    let (mut s, _, _) = design();
    let folder = std::env::temp_dir().join(format!("mechwright-variants-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    assert!(refused(&mut s, "export_variants", json!({"folder": folder})).contains("no variants"));
    for (name, wide) in [("S", 30), ("M", 40), ("1/2", 50), ("1-2", 55), ("1_2", 60)] {
        call(&mut s, "save_variant", json!({"name": name, "values": {"wide": wide}}));
    }
    let before = s.doc.clone();
    let out = call(&mut s, "export_variants", json!({"folder": folder, "format": "stl", "title": "My box"}));
    assert!(s.doc == before);
    let files: Vec<&str> = out["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap()).collect();
    let names: Vec<String> = files.iter().map(|f| std::path::Path::new(f).file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["My_box-S.stl", "My_box-M.stl", "My_box-1_2.stl", "My_box-1-2.stl", "My_box-1_2_2.stl"]);
    for (file, wide) in files.iter().zip([30.0, 40.0, 50.0, 55.0, 60.0]) {
        let mut t = session();
        call(&mut t, "import_mesh", json!({"path": file}));
        // The box at 0 and the container of `wide + 20` around 100.
        let to = t.doc.parts.iter().map(|p| t.doc.pose(p).transform_point3(p.solid(&NoFonts).unwrap().bounds().1).x).fold(f64::MIN, f64::max);
        let from = t.doc.parts.iter().map(|p| t.doc.pose(p).transform_point3(p.solid(&NoFonts).unwrap().bounds().0).x).fold(f64::MAX, f64::min);
        assert!((to - from - (100.0 + wide / 2.0 + (wide + 20.0) / 2.0)).abs() < 1e-3, "{file}: {from} to {to}");
    }
    // None is written when one of them cannot be made.
    std::fs::remove_dir_all(&folder).unwrap();
    call(&mut s, "set_variable", json!({"name": "room", "value": "wide-45"}));
    let c = call(&mut s, "add_box", json!({"width": 30, "depth": 20, "height": 10}))["id"].clone();
    call(&mut s, "set_variable", json!({"name": "wide", "value": 60}));
    call(&mut s, "set_formula", json!({"id": c, "field": "width", "formula": "room"}));
    assert!(refused(&mut s, "export_variants", json!({"folder": folder})).contains("the variant \"S\" cannot be made"));
    assert!(!folder.exists());
}
