//! What stands near something hot.

use gp_kernel::api::Session;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

fn wall(s: &mut Session, x: f64, material: Option<&str>) -> u64 {
    let id = call(s, "add_box", json!({"width": 2, "depth": 20, "height": 20, "position": [x, 0, 0]}))["id"].as_u64().unwrap();
    if let Some(m) = material {
        call(s, "set_material", json!({"ids": [id], "material": m}));
    }
    id
}

#[test]
fn only_what_is_near_and_soft_is_trouble() {
    let mut s = session();
    let hot = call(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10}))["id"].as_u64().unwrap();
    let near = wall(&mut s, 8.0, Some("pla")); // 2 mm away
    let stands = wall(&mut s, -8.0, Some("pc"));
    let far = wall(&mut s, 30.0, Some("pla"));
    let v = call(&mut s, "check_heat", json!({"part": hot, "temperature": 80}));
    let rows = v["near"].as_array().unwrap();
    assert_eq!((v["parts_checked"].as_u64(), rows.len(), v["trouble"].as_u64()), (Some(3), 2, Some(1)), "{v}");
    let row = |id: u64| rows.iter().find(|r| r["part"] == id);
    assert_eq!((&row(near).unwrap()["state"], row(near).unwrap()["gap_mm"].as_f64()), (&json!("softens"), Some(2.0)));
    assert_eq!(row(stands).unwrap()["state"], "holds");
    assert!(row(far).is_none());
    for m in v["materials_that_hold"].as_array().unwrap() {
        assert!(m["keeps_shape_to_c"].as_f64().unwrap() >= 95.0, "{m}");
    }
    // A smaller gap is enough for it.
    assert_eq!(call(&mut s, "check_heat", json!({"part": hot, "temperature": 80, "gap": 1}))["trouble"], 0);
}

#[test]
fn a_part_without_a_material_and_one_without_a_figure_are_said() {
    let mut s = session();
    let hot = call(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10}))["id"].as_u64().unwrap();
    wall(&mut s, 6.0, None);
    wall(&mut s, -6.0, Some("tpu-95a"));
    let v = call(&mut s, "check_heat", json!({"part": hot, "temperature": 50, "material": "pla"}));
    let rows = v["near"].as_array().unwrap();
    assert!(rows.iter().all(|r| r["touches"] == true), "{v}");
    assert!(rows.iter().any(|r| r["assumed"] == true && r["state"] == "near_limit"), "{v}");
    assert!(rows.iter().any(|r| r["state"] == "unknown"), "{v}");
}

#[test]
fn one_component_or_one_place_is_measured_from() {
    let mut s = session();
    let board = call(&mut s, "add_device", json!({"device": "esp32-devkitc-v4"}))["id"].as_u64().unwrap();
    let (lo, hi) = {
        let b = call(&mut s, "get_part", json!({"id": board}));
        let b = b["bounds"].clone();
        (b["min"].clone(), b["max"].clone())
    };
    let top = hi[2].as_f64().unwrap();
    call(&mut s, "add_box", json!({"width": 60, "depth": 80, "height": 2, "position": [(lo[0].as_f64().unwrap() + hi[0].as_f64().unwrap()) / 2.0, (lo[1].as_f64().unwrap() + hi[1].as_f64().unwrap()) / 2.0, top + 1.0]}));
    let gap = |s: &mut Session, more: Value| {
        let mut args = json!({"part": board, "temperature": 70, "gap": 50});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        call(s, "check_heat", args)["near"][0]["gap_mm"].as_f64().unwrap()
    };
    let whole = gap(&mut s, json!({}));
    let chip = gap(&mut s, json!({"component": "Boot"}));
    assert!((whole - 1.0).abs() < 0.02 && chip > whole + 1.0, "{whole} {chip}");
    let spot = gap(&mut s, json!({"point": [lo[0], lo[1], top - 9.0]}));
    assert!((spot - 10.0).abs() < 0.02, "{spot}");
    assert!(s.call("check_heat", &json!({"part": board, "temperature": 70, "component": "Kettle"})).is_err());
    assert!(s.call("check_heat", &json!({"part": board, "temperature": 20})).is_err());
}
