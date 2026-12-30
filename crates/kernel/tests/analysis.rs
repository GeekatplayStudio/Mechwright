//! The checks by calculation as commands.

use gp_kernel::api::Session;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

/// A shelf 60 long, 10 wide and 6 high, held at one end, wherever it stands.
#[test]
fn a_shelf_bends_as_the_formula_says_wherever_it_stands() {
    let mut s = session();
    let ask = |s: &mut Session, turn: f64| {
        let id = call(s, "add_box", json!({"width": 60, "depth": 10, "height": 6, "position": [100, 0, 0], "rotation": [0, 0, turn]}))["id"].as_u64().unwrap();
        let end = |x: f64| { let a = turn.to_radians(); json!([[100.0 + x * a.cos(), x * a.sin(), 3.0]]) };
        call(s, "stress_analysis", json!({"id": id, "held": end(-30.0), "pushed": end(30.0), "force": 20, "direction": [0, 0, -1], "material": "pla", "infill_percent": 100}))
    };
    let (a, b) = (ask(&mut s, 0.0), ask(&mut s, 90.0));
    let e = gp_kernel::materials::find("pla").unwrap().tensile_modulus_mpa;
    let sag = 20.0 * 60f64.powi(3) / (3.0 * e * 10.0 * 6f64.powi(3) / 12.0);
    let got = a["largest_movement_mm"].as_f64().unwrap();
    assert!((got / sag - 1.0).abs() < 0.03, "{got} {sag}");
    assert_eq!(a["largest_movement_mm"], b["largest_movement_mm"], "turning the part changes nothing");
    assert_eq!(b["total_force_n"][2], -20.0);
    assert!(b["moves_most_at"][1].as_f64().unwrap() > 29.0, "the far end is where the part stands: {b}");
    for (args, piece) in [(json!({"id": 1, "held": []}), "pushed"), (json!({"id": 1, "held": [[70, 0, 3]], "pushed": [[130, 0, 3]], "load": "heat"}), "heat"), (json!({"id": 99, "held": []}), "99")] {
        let e = s.call("stress_analysis", &args).unwrap_err().to_string();
        assert!(e.contains(piece), "{e}");
    }
}

#[test]
fn a_chain_of_sizes_gets_the_usual_limits_of_the_printer() {
    let mut s = session();
    let v = call(&mut s, "tolerance_stack", json!({"sizes": [{"name": "Housing", "size": 40, "plus": 0.1, "minus": 0.1}, {"name": "Gear", "size": -39.6}], "nozzle": 0.4}));
    assert_eq!((v["gap_mm"].as_f64(), v["worst_mm"][0].as_f64(), v["verdict"].as_str(), v["widest"].as_str()), (Some(0.4), Some(0.1), Some("always"), Some("Gear")));
    assert!(s.call("tolerance_stack", &json!({"sizes": [{"name": "Housing"}]})).is_err());
}

#[test]
fn the_parts_list_says_what_it_costs() {
    let mut s = session();
    call(&mut s, "add_box", json!({"width": 50, "depth": 50, "height": 20}));
    let v = call(&mut s, "parts_list", json!({"prices": {"per_kg": {"pla": 25}, "per_kwh": 0.4, "watts": 100}}));
    let grams = v["total_weight_g"].as_f64().unwrap();
    assert!((v["costs"]["plastic"].as_f64().unwrap() - grams * 0.025).abs() < 0.006, "{v}");
    assert!(v["costs"]["electricity"].is_number());
    assert!(s.call("parts_list", &json!({"prices": {"per_kg": {"pla": -1}}})).is_err());
    // A part without a material is made of what the printer has.
    s.printer.material = "abs".into();
    let lighter = call(&mut s, "parts_list", json!({}))["total_weight_g"].as_f64().unwrap();
    assert!(lighter < grams);
    let path = std::env::temp_dir().join(format!("mechwright-parts-{}.csv", std::process::id()));
    call(&mut s, "export_parts_list", json!({"path": path}));
    assert!(std::fs::read_to_string(&path).unwrap().contains("Total,,,,,,,"));
    let _ = std::fs::remove_file(path);
    assert!(s.call("export_parts_list", &json!({"path": "list.csv"})).is_err());
}

#[test]
fn step_is_exported_with_true_round_parts() {
    let mut s = session();
    call(&mut s, "add_cylinder", json!({"diameter": 20, "height": 10}));
    call(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [30, 0, 0]}));
    let dir = std::env::temp_dir().join(format!("mechwright-step-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    call(&mut s, "export", json!({"path": dir.join("one.step")}));
    let text = std::fs::read_to_string(dir.join("one.step")).unwrap();
    assert!(text.contains("CYLINDRICAL_SURFACE") && text.contains("NEXT_ASSEMBLY_USAGE_OCCURRENCE"));
    let files = call(&mut s, "export", json!({"path": dir.join("each.stp"), "separate": true}));
    assert_eq!(files["files"].as_array().unwrap().len(), 2);
    call(&mut s, "export", json!({"path": dir.join("pack.zip"), "format": "step"}));
    let _ = std::fs::remove_dir_all(dir);
}

/// Belts, boards and metal springs cost what one costs, not their volume in
/// plastic, and their price stays with them when they are moved.
#[test]
fn bought_parts_are_in_the_one_list_with_their_prices() {
    let mut s = session();
    call(&mut s, "add_belt_drive", json!({"kind": "gt2"}));
    call(&mut s, "add_coil_spring", json!({"material": "spring-steel"}));
    call(&mut s, "add_coil_spring", json!({"material": "spring-steel", "position": [80, 0, 0]}));
    call(&mut s, "add_coil_spring", json!({"position": [120, 0, 0]}));
    let list = call(&mut s, "parts_list", json!({}));
    let buy = list["to_buy"].as_array().unwrap().clone();
    assert_eq!(buy.len(), 2, "{list}");
    assert_eq!((buy[0]["count"].as_u64(), buy[1]["count"].as_u64()), (Some(1), Some(2)));
    let printed = list["parts"].as_array().unwrap();
    assert!(printed.iter().all(|p| buy.iter().all(|b| !b["ids"].as_array().unwrap().contains(&p["id"]))));
    let bought: serde_json::Map<String, Value> = buy.iter().map(|b| (gp_kernel::prices::key(b).unwrap(), json!(3))).collect();
    let belt = buy[0]["ids"][0].clone();
    s.call("move_part", &json!({"id": belt, "by": [0, 0, 5]})).ok();
    let list = call(&mut s, "parts_list", json!({"prices": {"bought": bought}}));
    assert_eq!(list["costs"]["bought"], 9.0, "{list}");
    let e = s.call("stress_analysis", &json!({"id": belt, "held": [[0, 0, 0]]})).unwrap_err().to_string();
    assert!(e.contains("bought"), "{e}");
}
