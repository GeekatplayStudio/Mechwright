use gp_kernel::api::{Session, tools};
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} failed: {e}"))
}

#[test]
fn every_tool_has_a_valid_schema_and_a_unique_name() {
    let all = tools();
    let mut names: Vec<_> = all.iter().map(|t| t.name).collect();
    names.sort_unstable();
    let before = names.len();
    names.dedup();
    assert_eq!(before, names.len(), "duplicate tool names");
    for t in &all {
        assert_eq!(t.input_schema["type"], "object", "{}", t.name);
        assert!(t.description.len() > 20, "{} needs a real description", t.name);
        let props = t.input_schema["properties"].as_object().unwrap();
        for r in t.input_schema["required"].as_array().unwrap() {
            assert!(props.contains_key(r.as_str().unwrap()), "{}: required `{r}` is not a property", t.name);
        }
        for (name, p) in props {
            assert!(p["description"].as_str().is_some_and(|d| !d.is_empty()), "{}.{name} has no description", t.name);
        }
    }
}

#[test]
fn a_container_with_a_lid_can_be_built_checked_and_exported() {
    let mut s = session();
    let tray = ok(&mut s, "add_extrusion", json!({"rect": [60, 40], "corner_radius": 6, "height": 20, "wall": 2, "name": "tray"}));
    assert_eq!(tray["print_ready"], true);
    assert_eq!(tray["size"], json!([60.0, 40.0, 20.0]));
    let lid = ok(&mut s, "add_box", json!({"width": 60, "depth": 40, "height": 2, "position": [0, 0, 20], "name": "lid"}));
    let (tray_id, lid_id) = (tray["id"].as_u64().unwrap(), lid["id"].as_u64().unwrap());

    let gap = ok(&mut s, "measure_gap", json!({"a": tray_id, "b": lid_id}));
    assert_eq!(gap["gap_mm"], 0.0, "the lid rests on the tray");
    assert_eq!(ok(&mut s, "check_fit", json!({}))["collisions"], json!([]));

    // Hinge the lid on its back edge and sweep it. By the right-hand rule
    // about +X, negative angles lift the lid; positive ones push it into the
    // tray, and only those may collide.
    let joint = ok(&mut s, "add_joint", json!({"part": lid_id, "kind": "hinge", "pivot": [0, 20, 20], "axis": [1, 0, 0], "min": -100, "max": 30}))["joint"].as_u64().unwrap();
    let fit = ok(&mut s, "check_fit", json!({"sweep_joint": joint, "steps": 13}));
    let hits = fit["sweep"]["positions_with_collisions"].as_array().unwrap();
    assert!(!hits.is_empty(), "pushing the lid into the tray must be reported");
    assert!(hits.iter().all(|h| h["value"].as_f64().unwrap() > 0.0), "only closing past flat collides: {hits:?}");
    assert_eq!(ok(&mut s, "list_joints", json!({}))["joints"][0]["value"], 0.0, "a check must not move anything");

    let dir = std::env::temp_dir().join(format!("gp_api_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = ok(&mut s, "export", json!({"path": dir.join("box.3mf")}));
    assert_eq!(out["parts"], 2);
    ok(&mut s, "save_project", json!({"path": dir.join("box.gpb")}));
    ok(&mut s, "new_project", json!({}));
    assert_eq!(ok(&mut s, "open_project", json!({"path": dir.join("box.gpb")}))["parts"], 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn cutting_a_hole_gives_the_exact_volume() {
    let mut s = session();
    let a = ok(&mut s, "add_box", json!({"width": 20, "depth": 20, "height": 10}))["id"].as_u64().unwrap();
    let b = ok(&mut s, "add_extrusion", json!({"rect": [10, 10], "height": 30, "position": [0, 0, -5]}))["id"].as_u64().unwrap();
    let cut = ok(&mut s, "combine", json!({"ids": [a, b], "operation": "cut"}));
    assert_eq!(cut["volume_mm3"], 3000.0);
    let back = ok(&mut s, "separate", json!({"id": cut["id"]}));
    assert_eq!(back["ids"].as_array().unwrap().len(), 2);
}

#[test]
fn a_gear_pair_meshes_and_turns_together() {
    let mut s = session();
    let info = ok(&mut s, "gear_info", json!({"teeth": 20, "module": 2, "mate_teeth": 40}));
    assert_eq!(info["center_distance"], 60.0);
    assert_eq!(info["pitch_diameter"], 40.0);
    let pair = ok(&mut s, "add_gear_pair", json!({"teeth": 20, "module": 2, "mate_teeth": 40}));
    let moved = ok(&mut s, "set_joint", json!({"joint": pair["driver_joint"], "value": 90}));
    assert_eq!(moved["collisions"], json!([]));
    let joints = ok(&mut s, "list_joints", json!({}));
    assert_eq!(joints["joints"][1]["value"], -45.0, "40 teeth turn half as far, the other way");
    let fit = ok(&mut s, "check_fit", json!({"sweep_joint": pair["driver_joint"], "steps": 20}));
    assert_eq!(fit["sweep"]["positions_with_collisions"], json!([]));
}

#[test]
fn errors_explain_themselves_and_change_nothing() {
    let mut s = session();
    ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10}));
    let before = s.doc.clone();
    for (tool, args, expect) in [
        ("add_box", json!({"width": 10, "depth": 10}), "height"),
        ("add_box", json!({"width": -1, "depth": 10, "height": 10}), "greater than 0"),
        ("get_part", json!({"id": 99}), "list_parts"),
        ("combine", json!({"ids": [1], "operation": "join"}), "two"),
        ("combine", json!({"ids": [1, 1], "operation": "melt"}), "join, cut or intersect"),
        ("add_gear", json!({"teeth": 20, "kind": "cycloid"}), "spur"),
        ("add_text", json!({"text": "hi"}), "font"),
        ("export", json!({"path": "x.obj"}), ".3mf"),
        ("update_part", json!({"id": 1, "shape": {"Box": {"size": [0, 1, 1]}}}), "greater than 0"),
        ("no_such_tool", json!({}), "unknown tool"),
    ] {
        let err = s.call(tool, &args).expect_err(tool).to_string();
        assert!(err.contains(expect), "{tool}: `{err}` should mention `{expect}`");
        assert_eq!(s.doc, before, "{tool} changed the project although it failed");
    }
}
