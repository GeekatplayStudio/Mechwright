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

#[test]
fn a_bolt_cuts_a_thread_it_fits_and_the_plate_can_be_checked_for_strength() {
    let mut s = session();
    let plate = ok(&mut s, "add_box", json!({"width": 80, "depth": 20, "height": 8, "name": "plate"}));
    let solid = plate["volume_mm3"].as_f64().unwrap();
    let bolt = ok(&mut s, "add_fastener", json!({"size": "M4", "length": 12, "position": [0, 0, 8]}));
    assert_eq!(bolt["print_ready"], true);

    // With no targets given, the plate is found because the bolt passes through it.
    let cut = ok(&mut s, "cut_fastener_holes", json!({"bolt": bolt["id"]}));
    let id = cut["cut"][0].clone();
    let threaded = ok(&mut s, "get_part", json!({"id": id}));
    assert_eq!(threaded["print_ready"], true);
    assert!(threaded["volume_mm3"].as_f64().unwrap() < solid - 50.0, "the hole removed material");
    // The bolt sits in its thread without touching it.
    assert_eq!(ok(&mut s, "check_fit", json!({}))["collisions"], json!([]));

    assert!(s.call("set_material", &json!({"ids": [id], "material": "unobtainium"})).is_err());
    ok(&mut s, "set_material", json!({"ids": [id], "material": "petg"}));
    let weak = ok(&mut s, "estimate_strength", json!({"id": id, "load": "cantilever", "force_n": 200, "axis": "x"}));
    assert_eq!(weak["material"], "petg");
    assert_eq!(weak["verdict"], "Fails");
    assert!(!weak["suggestions"].as_array().unwrap().is_empty());
    let fine = ok(&mut s, "estimate_strength", json!({"id": id, "load": "cantilever", "force_n": 2, "axis": "x"}));
    assert_eq!(fine["verdict"], "Ok");

    // A nut cuts nothing.
    let nut = ok(&mut s, "add_fastener", json!({"size": "M4", "kind": "nut"}));
    assert!(s.call("cut_fastener_holes", &json!({"bolt": nut["id"], "targets": [id]})).is_err());
}

#[test]
fn edges_and_faces_of_a_part_can_be_listed_and_edited() {
    let mut s = session();
    let cube = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10}));
    let id = cube["id"].clone();
    let edges = ok(&mut s, "list_elements", json!({"id": id}));
    assert_eq!(edges["count"], 12);
    let first = edges["elements"][0]["id"].clone();

    let chamfered = ok(&mut s, "chamfer_edges", json!({"id": id, "edges": [first], "distance": 2}));
    assert_eq!(chamfered["kind"], "mesh");
    assert_eq!(chamfered["print_ready"], true);
    assert!((chamfered["volume_mm3"].as_f64().unwrap() - 980.0).abs() < 1e-6);

    // Too big a round is refused with a sentence and changes nothing.
    assert!(s.call("fillet_edges", &json!({"id": id, "edges": [0], "radius": 50})).is_err());
    let faces = ok(&mut s, "list_elements", json!({"id": id, "kind": "face"}));
    assert_eq!(faces["count"], 7);
    let top = faces["elements"].as_array().unwrap().iter().find(|f| f["normal"][2].as_f64().unwrap() > 0.99).unwrap()["id"].clone();
    let taller = ok(&mut s, "move_elements", json!({"id": id, "faces": [top], "delta": [0, 0, 5]}));
    assert_eq!(taller["size"][2], 15.0);
    let split = ok(&mut s, "split_edge", json!({"id": id, "edge": 0}));
    assert!(split["vertex"].as_u64().unwrap() > 0);
}

#[test]
fn a_device_fits_into_a_box_and_gets_a_case() {
    let mut s = session();
    assert!(ok(&mut s, "list_devices", json!({}))["count"].as_u64().unwrap() >= 60);
    let found = ok(&mut s, "list_devices", json!({"search": "pi 5"}));
    assert_eq!(found["devices"][0]["id"], "raspberry-pi-5");

    // A plain solid box becomes a tray of the right size with posts and openings.
    let b = ok(&mut s, "add_box", json!({"width": 30, "depth": 30, "height": 10, "name": "tray"}));
    let fit = ok(&mut s, "fit_device", json!({"id": b["id"], "device": "raspberry-pi-4b", "resize": true}));
    let tray = ok(&mut s, "get_part", json!({"id": fit["id"]}));
    assert_eq!(tray["print_ready"], true);
    assert_eq!(tray["name"], "tray");
    assert!(tray["size"][0].as_f64().unwrap() > 85.0 && tray["size"][1].as_f64().unwrap() > 56.0);
    assert_eq!(fit["layout"]["posts"].as_array().unwrap().len(), 4);
    assert!(!fit["layout"]["cutouts"].as_array().unwrap().is_empty());
    // The board sits on its posts without cutting into the tray.
    assert_eq!(ok(&mut s, "check_fit", json!({}))["collisions"], json!([]));

    // A solid part that is not a plain box is refused, and nothing changes.
    let c = ok(&mut s, "add_cylinder", json!({"diameter": 80, "height": 20}));
    assert!(s.call("fit_device", &json!({"id": c["id"], "device": "arduino-uno-r3"})).is_err());

    let case = ok(&mut s, "add_enclosure", json!({"device": "arduino uno r3", "position": [200, 0, 0]}));
    assert_eq!(case["parts"].as_array().unwrap().len(), 2);
    for id in case["parts"].as_array().unwrap() {
        assert_eq!(ok(&mut s, "get_part", json!({"id": id}))["print_ready"], true);
    }
}
