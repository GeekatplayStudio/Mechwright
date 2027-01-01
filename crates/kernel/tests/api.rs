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
fn linked_joints_follow_with_a_ratio_and_a_rocking_motion() {
    let mut s = session();
    let mut joints = Vec::new();
    for x in [0, 40, 80] {
        let part = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [x, 0, 0]}));
        joints.push(ok(&mut s, "add_joint", json!({"part": part["id"], "kind": "hinge"}))["joint"].clone());
    }
    ok(&mut s, "set_joint", json!({"joint": joints[1], "value": 7}));
    ok(&mut s, "link_joints", json!({"driver": joints[0], "driven": joints[1], "ratio": -2}));
    ok(&mut s, "link_joints", json!({"driver": joints[1], "driven": joints[2], "ratio": 0, "swing": 5, "cycles": 3}));
    let value = |s: &mut Session, i: usize| ok(s, "list_joints", json!({}))["joints"][i]["value"].as_f64().unwrap();
    assert_eq!(value(&mut s, 1), 7.0, "making a link moves nothing");
    ok(&mut s, "set_joint", json!({"joint": joints[0], "value": 15}));
    assert_eq!(value(&mut s, 1), -23.0, "7 - 2 x 15");
    let rock = 5.0 * ((3.0 * -23.0_f64).to_radians().sin() - (3.0 * 7.0_f64).to_radians().sin());
    assert!((value(&mut s, 2) - rock).abs() < 1e-3, "the third joint rocks three times per turn of the second");
    assert!(s.call("link_joints", &json!({"driver": joints[2], "driven": joints[0]})).is_err(), "a loop is refused");
    ok(&mut s, "unlink_joint", json!({"joint": joints[1]}));
    ok(&mut s, "set_joint", json!({"joint": joints[0], "value": 90}));
    assert_eq!(value(&mut s, 1), -23.0, "an unlinked joint stays put");
}

#[test]
fn a_model_is_checked_and_packaged_for_publishing() {
    let mut s = session();
    ok(&mut s, "add_box", json!({"width": 30, "depth": 20, "height": 10, "name": "Base"}));
    ok(&mut s, "add_cylinder", json!({"diameter": 8, "height": 12, "position": [0, 0, 10], "name": "Knob", "color": "#cc3322"}));
    let health = ok(&mut s, "check_mesh", json!({}));
    assert_eq!(health["ok"], true);
    assert_eq!(health["parts"][0]["open_edges"], 0);
    assert_eq!(health["parts"][0]["inside_out"], false);
    let folder = std::env::temp_dir().join(format!("mechwright_package_{}", std::process::id()));
    let made = ok(&mut s, "export_package", json!({"folder": folder, "title": "Test Knob", "summary": "A knob on a base.", "tags": ["knob", "test"], "price": "$3"}));
    assert_eq!(made["parts"], 2);
    for file in ["LISTING.md", "listing.json", "files/Test Knob.3mf", "images/01_iso.png", "images/05_top.png"] {
        let path = folder.join(file);
        let alt = folder.join(file.replace("Test Knob", "Test_Knob"));
        assert!(path.exists() || alt.exists(), "{file} is missing");
    }
    assert_eq!(std::fs::read_dir(folder.join("files").join("parts")).unwrap().count(), 2);
    let listing = std::fs::read_to_string(folder.join("LISTING.md")).unwrap();
    assert!(listing.contains("# Test Knob") && listing.contains("| Knob |") && listing.contains("$3"));
    assert!(listing.contains("- Filament: about ") && !listing.contains("You also need") && !listing.contains("at_work"), "{listing}");
    assert!(folder.join("images/turntable.gif").exists() && !folder.join("images/at_work.gif").exists());
    assert!(std::fs::read_to_string(folder.join("files/drawing.svg")).unwrap().contains("Test Knob"));
    std::fs::remove_dir_all(&folder).ok();

    // With joints it is shown at work, and what has to be bought is said.
    let mut s = session();
    let pair = ok(&mut s, "add_gear_pair", json!({"teeth": 20, "module": 2, "mate_teeth": 40}));
    ok(&mut s, "set_joint", json!({"joint": pair["driver_joint"], "value": 30}));
    for x in [60, 75] {
        ok(&mut s, "add_fastener", json!({"kind": "bolt", "size": "M3", "length": 12, "position": [x, 60, 0], "name": "Screw | long"}));
    }
    let before = s.doc.clone();
    let made = ok(&mut s, "export_package", json!({"folder": folder}));
    assert!(s.doc == before, "the joints are where they were");
    assert!(folder.join("images/at_work.gif").exists() && made["images"].as_array().unwrap().len() == 8, "{made}");
    let listing = std::fs::read_to_string(folder.join("LISTING.md")).unwrap();
    println!("{listing}");
    assert_eq!(made["parts"], 4, "a screw made here is printed");
    std::fs::remove_dir_all(&folder).ok();
    let made = ok(&mut s, "export_package", json!({"folder": folder, "moving": false, "drawing": false}));
    assert!(!folder.join("images/turntable.gif").exists() && !folder.join("files/drawing.svg").exists() && made["drawing"].is_null());
    std::fs::remove_dir_all(&folder).ok();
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
        ("export", json!({"path": "x.doc"}), ".3mf"),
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

#[test]
fn undo_checkpoints_batch_and_scripts() {
    let mut s = session();
    ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10}));
    ok(&mut s, "checkpoint", json!({"name": "one box"}));
    ok(&mut s, "add_cylinder", json!({"diameter": 6, "height": 20}));
    assert_eq!(ok(&mut s, "list_parts", json!({}))["parts"].as_array().unwrap().len(), 2);
    ok(&mut s, "undo", json!({}));
    assert_eq!(ok(&mut s, "list_parts", json!({}))["parts"].as_array().unwrap().len(), 1);
    ok(&mut s, "redo", json!({}));
    assert_eq!(ok(&mut s, "list_parts", json!({}))["parts"].as_array().unwrap().len(), 2);
    ok(&mut s, "restore_checkpoint", json!({"name": "one box"}));
    assert_eq!(ok(&mut s, "list_parts", json!({}))["parts"].as_array().unwrap().len(), 1);
    assert!(s.call("restore_checkpoint", &json!({"name": "nope"})).is_err());

    // A batch is all or nothing, and later calls can use earlier results.
    let failed = s.call("batch", &json!({"calls": [
        {"tool": "add_box", "args": {"width": 5, "depth": 5, "height": 5}},
        {"tool": "add_box", "args": {"width": -1, "depth": 5, "height": 5}},
    ]}));
    assert!(failed.unwrap_err().to_string().contains("call 1"));
    assert_eq!(ok(&mut s, "list_parts", json!({}))["parts"].as_array().unwrap().len(), 1);
    let done = ok(&mut s, "batch", json!({"calls": [
        {"tool": "add_box", "args": {"width": 30, "depth": 30, "height": 4, "name": "plate"}},
        {"tool": "add_cylinder", "args": {"diameter": 6, "height": 10, "position": [0, 0, -1]}},
        {"tool": "combine", "args": {"ids": ["$0.id", "$1.id"], "operation": "cut"}},
    ]}));
    assert_eq!(done["calls"], 3);
    ok(&mut s, "undo", json!({}));
    assert_eq!(ok(&mut s, "list_parts", json!({}))["parts"].as_array().unwrap().len(), 1, "undo takes the whole batch back");
    ok(&mut s, "redo", json!({}));

    // The recorded script rebuilds the same project from nothing.
    let script = ok(&mut s, "save_script", json!({}))["script"].as_str().unwrap().to_owned();
    let before = ok(&mut s, "list_parts", json!({}));
    let mut again = session();
    ok(&mut again, "run_script", json!({"text": script}));
    assert_eq!(ok(&mut again, "list_parts", json!({})), before);

    // A script with names and arithmetic; a failing line changes nothing.
    let mut t = session();
    let ran = ok(&mut t, "run_script", json!({"text": "wall = 2\nbox = add_box width=40 depth=30 height=wall*10 wall=wall name=\"tray\"\nset_material ids=[box.id] material=\"petg\"\n"}));
    assert_eq!(ran["calls"], 2);
    assert_eq!(ok(&mut t, "get_part", json!({"id": 1}))["size"], json!([40.0, 30.0, 20.0]));
    let bad = t.call("run_script", &json!({"text": "add_box width=5 depth=5 height=5\nadd_box width=0 depth=5 height=5\n"}));
    assert!(bad.unwrap_err().to_string().contains("line 2"));
    assert_eq!(ok(&mut t, "list_parts", json!({}))["parts"].as_array().unwrap().len(), 1);
}

#[test]
fn placement_by_centre_and_direction() {
    let mut s = session();
    let rod = ok(&mut s, "add_cylinder", json!({"diameter": 4, "height": 20, "center": [10, 0, 5], "direction": [1, 0, 0]}));
    let (lo, hi) = (&rod["bounds"]["min"], &rod["bounds"]["max"]);
    assert!((lo[0].as_f64().unwrap() - 0.0).abs() < 1e-6 && (hi[0].as_f64().unwrap() - 20.0).abs() < 1e-6, "lies along X, centred on x = 10");
    assert!((lo[2].as_f64().unwrap() - 3.0).abs() < 1e-6 && (hi[2].as_f64().unwrap() - 7.0).abs() < 1e-6);
    assert!(s.call("add_box", &json!({"width": 1, "depth": 1, "height": 1, "center": [0, 0, 0], "position": [0, 0, 0]})).is_err());
}

#[test]
fn attached_parts_follow_and_ball_joints_pose() {
    let mut s = session();
    let thigh = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 30, "name": "thigh"}));
    let foot = ok(&mut s, "add_box", json!({"width": 10, "depth": 20, "height": 5, "position": [0, 0, 40], "name": "foot"}));
    ok(&mut s, "set_parent", json!({"ids": [foot["id"]], "parent": thigh["id"]}));
    assert!(s.call("set_parent", &json!({"ids": [thigh["id"]], "parent": foot["id"]})).is_err(), "no loops");
    let hip = ok(&mut s, "add_joint", json!({"part": thigh["id"], "kind": "hinge", "pivot": [0, 0, 0], "axis": [1, 0, 0]}));
    let joint = hip["joint"].as_u64().or(hip["id"].as_u64()).unwrap();
    ok(&mut s, "set_joint", json!({"joint": joint, "value": 90}));
    let moved = ok(&mut s, "get_part", json!({"id": foot["id"]}));
    assert!(moved["bounds"]["max"][2].as_f64().unwrap() < 30.0, "the foot swung down with the thigh");

    // A ball joint between a body and a head.
    let mut b = session();
    let body = ok(&mut b, "add_box", json!({"width": 30, "depth": 30, "height": 20, "name": "body"}));
    let head = ok(&mut b, "add_sphere", json!({"diameter": 20, "position": [0, 0, 20], "name": "head"}));
    let made = ok(&mut b, "add_ball_joint", json!({"ball_part": head["id"], "socket_part": body["id"], "center": [0, 0, 14], "diameter": 8}));
    for key in ["ball_part", "socket_part"] {
        assert_eq!(ok(&mut b, "get_part", json!({"id": made[key]}))["print_ready"], true, "{key}");
    }
    assert!(made["snap_mm"].as_f64().unwrap() > 0.0);
    assert_eq!(ok(&mut b, "check_fit", json!({"ignore_attached": false}))["collisions"], json!([]), "the ball has clearance in its socket");
    ok(&mut b, "set_joint", json!({"joint": made["joint"], "axis": [1, 0, 0], "value": 15}));
}

#[test]
fn copies_shapes_and_pictures() {
    let mut s = session();
    let leg = ok(&mut s, "add_box", json!({"width": 4, "depth": 4, "height": 20, "position": [15, 0, 0]}));
    let legs = ok(&mut s, "circular_copy", json!({"ids": [leg["id"]], "count": 3}));
    assert_eq!(legs["ids"].as_array().unwrap().len(), 3);
    let last = ok(&mut s, "get_part", json!({"id": legs["ids"][1]}));
    assert!((last["position"][0].as_f64().unwrap() + 15.0).abs() < 1e-6, "the second copy is opposite the original");
    let mirrored = ok(&mut s, "mirror_parts", json!({"ids": [leg["id"]], "normal": [1, 0, 0]}));
    let m = ok(&mut s, "get_part", json!({"id": mirrored["ids"][0]}));
    assert_eq!(m["print_ready"], true);
    assert!(m["bounds"]["max"][0].as_f64().unwrap() < 0.0);

    let rock = ok(&mut s, "add_rock", json!({"width": 30, "depth": 20, "height": 15, "seed": 7, "position": [60, 0, 0]}));
    assert_eq!(rock["print_ready"], true);
    let same = ok(&mut s, "add_rock", json!({"width": 30, "depth": 20, "height": 15, "seed": 7, "position": [100, 0, 0]}));
    assert_eq!(rock["volume_mm3"], same["volume_mm3"], "a seed always gives the same rock");
    let wedge = ok(&mut s, "add_hull", json!({"points": [[0, 0, 0], [10, 0, 0], [0, 10, 0], [0, 0, 10]], "position": [0, 60, 0]}));
    assert!((wedge["volume_mm3"].as_f64().unwrap() - 1000.0 / 6.0).abs() < 1e-3);

    let shot = ok(&mut s, "snapshot", json!({"view": "iso", "width": 160, "height": 120, "cut_axis": "z", "cut_at": 5}));
    assert_eq!(shot["width"], 160);
    assert!(shot["image_png_base64"].as_str().unwrap().starts_with("iVBOR"), "a PNG, base64 encoded");
    ok(&mut s, "arrange_plate", json!({}));
    assert_eq!(ok(&mut s, "check_fit", json!({}))["collisions"], json!([]));
}

#[test]
fn exports_every_format_packs_and_splits() {
    let mut s = session();
    let a = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10}));
    let b = ok(&mut s, "add_box", json!({"width": 6, "depth": 6, "height": 6, "position": [40, 0, 0]}));
    let dir = std::env::temp_dir().join(format!("gp_api_formats_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    for (ext, magic) in [("3mf", &b"PK"[..]), ("stl", &b""[..]), ("obj", &b"# Mech"[..]), ("glb", &b"glTF"[..]), ("ply", &b"ply\n"[..])] {
        let path = dir.join(format!("two.{ext}"));
        let out = ok(&mut s, "export", json!({"path": path}));
        assert_eq!(out["parts"], 2, "{ext}");
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(magic) && bytes.len() > 80, "{ext} looks like {ext}");
    }
    // A GLB says how long it is, and its text part names both boxes.
    let glb = std::fs::read(dir.join("two.glb")).unwrap();
    assert_eq!(u32::from_le_bytes([glb[8], glb[9], glb[10], glb[11]]) as usize, glb.len());
    let text = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
    let doc: Value = serde_json::from_slice(&glb[20..20 + text]).unwrap();
    assert_eq!(doc["meshes"].as_array().unwrap().len(), 2);
    // An OBJ has every corner and every triangle of both boxes.
    let obj = String::from_utf8(std::fs::read(dir.join("two.obj")).unwrap()).unwrap();
    assert_eq!(obj.lines().filter(|l| l.starts_with("v ")).count(), 16);
    assert_eq!(obj.lines().filter(|l| l.starts_with("f ")).count(), 24);

    // A pack is a ZIP with one file a part; one id exports one part.
    let pack = dir.join("two.zip");
    let out = ok(&mut s, "export", json!({"path": pack, "format": "stl"}));
    assert_eq!(out["pack_of"], "stl");
    let zip = std::fs::read(&pack).unwrap();
    assert!(zip.starts_with(b"PK\x03\x04"));
    let end = zip.len() - 22;
    assert_eq!(&zip[end..end + 4], b"PK\x05\x06");
    assert_eq!(u16::from_le_bytes([zip[end + 10], zip[end + 11]]), 2, "two files in the pack");
    let one = ok(&mut s, "export", json!({"path": dir.join("one.obj"), "ids": [a["id"]]}));
    assert_eq!(one["parts"], 1);
    assert!(s.call("export", &json!({"path": dir.join("x.stl"), "format": "obj"})).is_err());
    assert_eq!(ok(&mut s, "list_export_formats", json!({}))["formats"].as_array().unwrap().len(), 6);

    // Two bodies joined without touching are one part; splitting gives them back, side by side.
    let joined = ok(&mut s, "combine", json!({"ids": [a["id"], b["id"]], "operation": "join"}));
    let split = ok(&mut s, "split_parts", json!({"gap": 5}));
    assert_eq!(split["parts_split"], 1);
    let ids = split["ids"].as_array().unwrap();
    assert_eq!(ids.len(), 2);
    assert!(s.call("get_part", &json!({"id": joined["id"]})).is_err(), "the joined part is replaced by its pieces");
    for id in ids {
        let part = ok(&mut s, "get_part", json!({"id": id}));
        assert_eq!(part["print_ready"], true);
        assert!(part["bounds"]["min"][2].as_f64().unwrap().abs() < 1e-6, "each piece rests on the plate");
    }
    assert_eq!(ok(&mut s, "check_fit", json!({}))["collisions"], json!([]));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn mechanisms_come_with_joints_and_do_not_clash() {
    let mut s = session();
    let gears = ok(&mut s, "add_planetary_gears", json!({"module": 1.5, "sun_teeth": 12, "planet_teeth": 18}));
    assert_eq!(gears["parts"].as_array().unwrap().len(), 5);
    assert_eq!(gears["ring_teeth"], 48);
    let sun = gears["parts"][0]["joint"].clone();
    ok(&mut s, "set_joint", json!({"joint": sun, "value": 37}));
    let joints = ok(&mut s, "list_joints", json!({}));
    assert!((joints["joints"][4]["value"].as_f64().unwrap() + 37.0 * 12.0 / 48.0).abs() < 1e-6, "the ring follows the sun");
    let fit = ok(&mut s, "check_fit", json!({}));
    assert_eq!(fit["collisions"], json!([]), "no tooth touches another");
    ok(&mut s, "add_ratchet", json!({"teeth": 16, "diameter": 40, "position": [120, 0, 0]}));
    ok(&mut s, "add_geneva", json!({"slots": 6, "crank_radius": 15, "position": [0, 120, 0]}));
    ok(&mut s, "add_cam", json!({"base_radius": 10, "lift": 4, "position": [120, 120, 0]}));
    ok(&mut s, "add_dovetail", json!({"length": 30, "position": [200, 0, 0]}));
    let boss = ok(&mut s, "add_boss", json!({"size": "M3", "position": [200, 60, 0]}));
    assert_eq!(boss["hole_diameter"], 4.0);
    let hinge = ok(&mut s, "add_pin_hinge", json!({"length": 40, "position": [200, 120, 0]}));
    let (a, b) = (hinge["parts"][0]["id"].clone(), hinge["parts"][1]["id"].clone());
    let close = ok(&mut s, "check_clearance", json!({"ids": [a, b], "min_gap": 0.5}));
    assert_eq!(close["too_close"].as_array().unwrap().len(), 1, "a 0.3 mm hinge gap is under 0.5");
    let open = ok(&mut s, "check_clearance", json!({"ids": [a, b]}));
    assert!(open["too_close"].as_array().unwrap().is_empty(), "{open}");
    assert!(s.call("add_planetary_gears", &json!({"module": 1.5, "sun_teeth": 13, "planet_teeth": 18})).is_err());
    let list = ok(&mut s, "list_parts", json!({}));
    assert!(list["parts"].as_array().unwrap().iter().all(|p| p["print_ready"] == true));
}

#[test]
fn overhangs_clearance_cuts_and_snapping() {
    let mut s = session();
    let post = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 30}));
    let arm = ok(&mut s, "add_box", json!({"width": 30, "depth": 10, "height": 5, "position": [20, 0, 25]}));
    let joined = ok(&mut s, "combine", json!({"ids": [post["id"], arm["id"]], "operation": "join"}));
    let hung = ok(&mut s, "add_box", json!({"width": 6, "depth": 6, "height": 6, "position": [60, 0, 12]}));
    let found = ok(&mut s, "check_overhangs", json!({}));
    assert_eq!(found["floating"], 1, "{found}");
    assert!(found["parts"].as_array().unwrap().iter().any(|p| p["id"] == joined["id"] && p["overhang_area_mm2"].as_f64().unwrap() > 200.0), "{found}");
    // Stood on the arm it rests on another part instead of floating.
    let moved = ok(&mut s, "snap_parts", json!({"part": hung["id"], "to": joined["id"], "side": "top"}));
    assert_eq!(moved["position"][2], 30.0);
    let found = ok(&mut s, "check_overhangs", json!({}));
    assert_eq!((found["floating"].as_u64(), found["resting_on_other_parts"].as_u64()), (Some(0), Some(1)), "{found}");
    // A pocket with clearance is larger than the peg that goes in it.
    let block = ok(&mut s, "add_box", json!({"width": 30, "depth": 30, "height": 10, "position": [0, 80, 0]}));
    let peg = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 20, "position": [0, 80, 5]}));
    let cut = ok(&mut s, "cut_with_clearance", json!({"body": block["id"], "tools": [peg["id"]], "clearance": 0.25}));
    let removed = cut["removed_mm3"].as_f64().unwrap();
    assert!(removed > 10.0 * 10.0 * 5.0 && removed < 10.7 * 10.7 * 5.35, "{removed}");
    let gap = ok(&mut s, "measure_gap", json!({"a": block["id"], "b": peg["id"]}));
    assert!((0.2499..0.31).contains(&gap["gap_mm"].as_f64().unwrap()), "{gap}");
    ok(&mut s, "set_visibility", json!({"ids": [peg["id"]], "isolate": true}));
    assert_eq!(ok(&mut s, "set_visibility", json!({"show_all": true}))["hidden"].as_array().unwrap().len(), 0);
    let fits = ok(&mut s, "fit_clearance", json!({"nozzle": 0.6}));
    assert_eq!(fits["fits"].as_array().unwrap().len(), 5);
}

#[test]
fn meshes_come_back_in_and_lists_colours_and_animations_go_out() {
    let dir = std::env::temp_dir().join(format!("mechwright-more-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str| dir.join(name).to_string_lossy().into_owned();
    let mut s = session();
    let a = ok(&mut s, "add_box", json!({"width": 20, "depth": 10, "height": 5, "color": "#ff0000", "name": "Base"}));
    let b = ok(&mut s, "add_cylinder", json!({"diameter": 8, "height": 12, "position": [0, 0, 5], "color": "#0000ff", "name": "Post"}));
    ok(&mut s, "set_material", json!({"ids": [a["id"]], "material": "petg"}));
    for name in ["back.3mf", "back.stl", "back.obj"] {
        ok(&mut s, "export", json!({"path": file(name)}));
    }
    let quads = ok(&mut s, "export", json!({"path": file("quads.obj"), "ids": [a["id"]], "quads": true}));
    assert_eq!(quads["quads"], 6);
    let list = ok(&mut s, "parts_list", json!({"infill": 100}));
    assert!((list["parts"][0]["weight_g"].as_f64().unwrap() - 1.3).abs() < 0.11, "1000 mm3 of PETG: {list}");
    assert_eq!(list["per_colour"].as_array().unwrap().len(), 2);
    let colours = ok(&mut s, "export_by_colour", json!({"folder": file("colours")}));
    assert_eq!(colours["files"].as_array().unwrap().len(), 2);
    assert_eq!(colours["files"][1]["from_z"], 5.0);
    let joint = ok(&mut s, "add_joint", json!({"part": b["id"], "kind": "hinge"}));
    for args in [json!({"path": file("turn.gif"), "frames": 4, "width": 80, "height": 64}), json!({"path": file("move.gif"), "joint": joint["joint"], "to": 90, "frames": 3, "width": 80, "height": 64, "explode": 0.5})] {
        let gif = ok(&mut s, "animate", args);
        assert!(std::fs::read(gif["path"].as_str().unwrap()).unwrap().starts_with(b"GIF89a"));
    }
    assert_eq!(ok(&mut s, "list_joints", json!({}))["joints"][0]["value"], 0.0, "recording moves nothing");
    ok(&mut s, "snapshot", json!({"explode": 1.0, "width": 80, "height": 64}));
    for (name, parts) in [("back.3mf", 2), ("back.stl", 1), ("back.obj", 2)] {
        let mut fresh = session();
        let read = ok(&mut fresh, "import_mesh", json!({"path": file(name)}));
        assert_eq!(read["parts"].as_array().unwrap().len(), parts, "{name}: {read}");
        let listed = ok(&mut fresh, "list_parts", json!({}));
        assert!(listed["parts"].as_array().unwrap().iter().all(|p| p["print_ready"] == true), "{name}");
        if name == "back.3mf" {
            assert_eq!(listed["parts"][0]["name"], "Base");
            assert_eq!(listed["parts"][1]["size"], json!([8.0, 8.0, 12.0]));
        }
    }
    assert!(s.call("import_mesh", &json!({"path": file("missing.stl")})).is_err());
    let spring = ok(&mut s, "spring_info", json!({"kind": "leaf", "material": "petg", "thickness": 1.2, "width": 8, "length": 30, "movement": 2}));
    assert!(spring["rate"].as_f64().unwrap() > 0.0 && spring["safety_factor"].as_f64().unwrap() > 0.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enclosures_get_openings_channels_and_boards() {
    let mut s = session();
    // A box 60 x 40 x 30 with 2 mm walls; its back wall is at y = 20.
    let case = ok(&mut s, "add_box", json!({"width": 60, "depth": 40, "height": 30, "wall": 2}))["id"].as_u64().unwrap();
    let usb = ok(&mut s, "cut_connector", json!({"body": case, "kind": "usb-c", "position": [0, 19, 10], "depth": 6}));
    assert_eq!(usb["opening_mm"], json!([9.54, 3.86]));
    assert!(usb["removed_mm3"].as_f64().unwrap() > 50.0, "{usb}");
    let fan = ok(&mut s, "cut_fan_mount", json!({"body": case, "size": 25, "position": [-29, 0, 15], "direction": [1, 0, 0], "depth": 6, "grille": true}));
    assert!(fan["removed_mm3"].as_f64().unwrap() > 200.0, "{fan}");
    assert!(s.call("cut_connector", &json!({"body": case, "kind": "usb-c", "position": [0, 200, 10]})).is_err(), "a cut that misses is refused");
    let channel = ok(&mut s, "add_path_bar", json!({"points": [[-20, 0, 0], [20, 0, 0]], "diameter": 3, "cut_from": case}));
    assert!(channel["removed_mm3"].as_f64().unwrap() > 10.0);
    let cable = ok(&mut s, "add_path_bar", json!({"points": [[0, 0, 40], [0, 20, 40], [10, 20, 60]], "diameter": 3}));
    assert!((cable["length"].as_f64().unwrap() - (20.0 + 500f64.sqrt())).abs() < 0.01);
    assert_eq!(ok(&mut s, "check_mesh", json!({}))["parts_with_problems"], 0, "cut parts stay closed solids");

    let dir = std::env::temp_dir().join(format!("mw_board_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("demo.kicad_pcb");
    std::fs::write(&file, "(kicad_pcb (gr_rect (start 10 10) (end 60 40) (layer \"Edge.Cuts\")) (gr_circle (center 14 14) (end 15.6 14) (layer \"Edge.Cuts\")))").unwrap();
    let board = ok(&mut s, "import_board_outline", json!({"path": file}));
    assert_eq!(board["size_mm"], json!([50.0, 30.0]));
    assert_eq!(board["holes"], 1);

    let sheet = dir.join("sheet.svg");
    let drawn = ok(&mut s, "drawing_sheet", json!({"path": sheet, "ids": [case], "title": "Case"}));
    assert!(drawn["scale"].as_f64().unwrap() >= 1.0);
    assert!(std::fs::read_to_string(&sheet).unwrap().contains("Third-angle"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_bar_follows_an_outline_and_has_any_section() {
    let mut s = session();
    let bounds = |s: &mut gp_kernel::api::Session, id: &serde_json::Value| ok(s, "get_part", json!({"id": id}));
    let plate = ok(&mut s, "add_extrusion", json!({"polygon": [[0, 0], [60, 0], [60, 40], [0, 40]], "height": 3}))["id"].clone();
    // A seal round the plate, 1 mm over it, with bends at the corners.
    let seal = ok(&mut s, "add_path_bar", json!({"follow": plate, "raise": 4, "section": "rectangle", "width": 4, "height": 2, "bend": 6}));
    let long = 200.0 - 8.0 * 6.0 + std::f64::consts::TAU * 6.0;
    assert!((seal["length"].as_f64().unwrap() - long).abs() < 0.1, "{seal}");
    let d = bounds(&mut s, &seal["id"]);
    assert!((d["volume_mm3"].as_f64().unwrap() - 8.0 * seal["length"].as_f64().unwrap()).abs() < 0.5, "{d}");
    // An L for a section: its foot, drawn to the right, goes outside of an
    // outline that runs to the left.
    let l = ok(&mut s, "add_extrusion", json!({"polygon": [[0, 0], [5, 0], [5, 1], [1, 1], [1, 6], [0, 6]], "height": 1}))["id"].clone();
    let rim = ok(&mut s, "add_path_bar", json!({"follow": plate, "outline": l}));
    let straight = ok(&mut s, "add_path_bar", json!({"points": [[200, 0, 0], [200, 50, 0]], "outline": l}));
    let bar = s.doc.part(straight["id"].as_u64().unwrap()).unwrap();
    let solid = bar.solid(&gp_kernel::text::NoFonts).unwrap().transformed(&s.doc.pose(bar));
    let area = |x: f64| solid.mesh().tris.iter().flatten().map(|i| solid.mesh().p(*i)).filter(|p| (p.x - x).abs() < 1e-6).map(|p| p.z).fold(f64::MIN, f64::max);
    assert!((area(197.5) - 3.0).abs() < 1e-6 && (area(202.5) + 2.0).abs() < 1e-6, "{} {}", area(197.5), area(202.5));
    assert_eq!(ok(&mut s, "check_mesh", json!({"ids": [rim["id"], seal["id"]]}))["parts_with_problems"], 0);
    // The line of a wall, which is open, and a groove along it.
    let wall = ok(&mut s, "add_extrusion", json!({"path": [[0, 100], [40, 100], [40, 130]], "path_width": 2, "height": 5}))["id"].clone();
    let rail = ok(&mut s, "add_path_bar", json!({"follow": wall, "raise": 5, "diameter": 4}));
    assert!((rail["length"].as_f64().unwrap() - 70.0).abs() < 1e-6);
    let groove = ok(&mut s, "add_path_bar", json!({"follow": wall, "raise": 5, "section": "oval", "width": 1, "height": 1, "cut_from": wall}));
    assert!(groove["removed_mm3"].as_f64().unwrap() > 20.0);

    for (args, why) in [
        (json!({"diameter": 3}), "points"),
        (json!({"follow": plate}), "diameter"),
        (json!({"follow": plate, "section": "outline"}), "`outline` is missing"),
        (json!({"follow": seal["id"], "diameter": 3}), "`follow` is a part that was drawn"),
        (json!({"follow": plate, "diameter": 3, "bend": 30}), "`bend` is at most 20 mm"),
        (json!({"follow": plate, "section": "star", "diameter": 3}), "round, rectangle, oval or outline"),
    ] {
        let said = s.call("add_path_bar", &args).unwrap_err().to_string();
        assert!(said.contains(why), "{args}: {said}");
    }
}

#[test]
fn parts_are_cut_in_two_walls_are_measured_and_escapements_rock() {
    let mut s = session();
    let block = ok(&mut s, "add_box", json!({"width": 20, "depth": 20, "height": 30, "position": [5, 0, 0], "rotation": [0, 0, 30]}))["id"].as_u64().unwrap();
    let cut = ok(&mut s, "cut_plane", json!({"part": block, "offset": 10}));
    assert_eq!(cut["parts"][0]["volume"], 4000.0);
    assert_eq!(cut["parts"][1]["volume"], 8000.0);
    assert!(s.call("cut_plane", &json!({"part": block, "offset": 100})).is_err());
    assert_eq!(ok(&mut s, "check_thin_walls", json!({}))["thin_parts"], 0);
    let fin = ok(&mut s, "add_box", json!({"width": 30, "depth": 0.4, "height": 20, "position": [60, 0, 0]}))["id"].as_u64().unwrap();
    let thin = ok(&mut s, "check_thin_walls", json!({}));
    assert_eq!(thin["thin_parts"], 1);
    assert_eq!(thin["parts"][0]["id"], fin);
    assert_eq!(thin["parts"][0]["thinnest_mm"], 0.4);

    let mut s = session();
    let esc = ok(&mut s, "add_escapement", json!({"diameter": 40}));
    assert_eq!(esc["parts"].as_array().unwrap().len(), 2);
    assert_eq!(ok(&mut s, "check_fit", json!({}))["clashes"].as_array().map_or(0, Vec::len), 0);
    // The anchor rocks and comes back as the wheel goes on by one tooth.
    let (wheel, anchor) = (esc["joints"][0].as_u64().unwrap(), esc["joints"][1].as_u64().unwrap());
    let value = |s: &mut Session, at: f64| {
        ok(s, "set_joint", json!({"joint": wheel, "value": at}));
        ok(s, "list_joints", json!({}))["joints"].as_array().unwrap().iter().find(|j| j["id"] == anchor).unwrap()["value"].as_f64().unwrap()
    };
    let swing = esc["anchor_swing_deg"].as_f64().unwrap();
    assert!((value(&mut s, 3.0) - swing).abs() < 0.01, "a quarter of a tooth is the end of the swing");
    assert!(value(&mut s, 12.0).abs() < 0.01, "a whole tooth brings it back");
}

#[test]
fn linkages_and_followers_move_as_the_real_ones_do() {
    let mut s = session();
    let value = |s: &mut Session, joint: &Value| {
        let joints = ok(s, "list_joints", json!({}));
        joints["joints"].as_array().unwrap().iter().find(|j| j["id"] == *joint).unwrap()["value"].as_f64().unwrap()
    };
    // A crank-rocker: the bars never pass through each other, wherever the crank stands.
    let bars = ok(&mut s, "add_four_bar", json!({"crank": 20, "coupler": 60, "rocker": 45, "ground": 65}));
    assert_eq!(bars["parts"].as_array().unwrap().len(), 4);
    let crank = bars["joints"][0].clone();
    for angle in [0, 70, 150, 230, 310] {
        ok(&mut s, "set_joint", json!({"joint": crank, "value": angle}));
        let fit = ok(&mut s, "check_fit", json!({"ignore_attached": false}));
        assert_eq!(fit["collisions"], json!([]), "bars meet at {angle}: {fit}");
    }
    let swing = bars["rocker_swing_deg"].as_f64().unwrap();
    assert!(swing > 30.0 && swing < 90.0, "swing {swing}");
    assert!(s.call("add_four_bar", &json!({"crank": 50, "coupler": 30, "rocker": 30, "ground": 40})).is_err());
    // Two cranks, and bars that would run through a pivot, in a frame: with
    // and without an arm for a pen, nothing meets in a whole turn.
    for bars in [json!({"crank": 50, "coupler": 45, "rocker": 55, "ground": 20}), json!({"crank": 30, "coupler": 40, "rocker": 45, "ground": 38, "pen": true}), json!({"crank": 50, "coupler": 45, "rocker": 55, "ground": 20, "point_along": 20, "point_out": -40})] {
        let mut s = session();
        let made = ok(&mut s, "add_four_bar", bars.clone());
        assert_eq!((made["parts"].as_array().unwrap().len(), &made["framed"]), (5, &json!(true)), "{bars}");
        assert_eq!(made["path"].as_array().map_or(0, Vec::len), if bars.as_object().unwrap().len() > 4 { 72 } else { 0 });
        for angle in (0..360).step_by(30) {
            ok(&mut s, "set_joint", json!({"joint": made["joints"][0], "value": angle}));
            let fit = ok(&mut s, "check_fit", json!({"ignore_attached": false}));
            assert_eq!(fit["collisions"], json!([]), "{bars} meets at {angle}: {fit}");
        }
    }

    // A crank and slider: half a turn of the crank brings the block back by the stroke.
    let mut s = session();
    let made = ok(&mut s, "add_crank_slider", json!({"crank": 12, "rod": 50}));
    assert_eq!(made["stroke_mm"], json!(24.0));
    let (crank, block) = (made["joints"][0].clone(), made["joints"][2].clone());
    ok(&mut s, "set_joint", json!({"joint": crank, "value": 180}));
    assert!((value(&mut s, &block) + 24.0).abs() < 1e-3);
    for angle in [0, 90, 180, 270] {
        ok(&mut s, "set_joint", json!({"joint": crank, "value": angle}));
        let fit = ok(&mut s, "check_fit", json!({"ignore_attached": false}));
        assert_eq!(fit["collisions"], json!([]), "pieces meet at {angle}: {fit}");
    }

    // A Geneva wheel stands, goes on by one slot, and stands again, and the
    // pin and the round of the driver never touch it.
    for slots in [3, 4, 6, 12] {
        let mut s = session();
        let made = ok(&mut s, "add_geneva", json!({"slots": slots, "crank_radius": 40, "pin_diameter": 4}));
        let wheel = |s: &mut Session, angle: f64| {
            ok(s, "set_joint", json!({"joint": made["joints"][0], "value": angle}));
            value(s, &made["joints"][1])
        };
        let step = 360.0 / f64::from(slots);
        assert!(wheel(&mut s, 80.0).abs() < 1e-3 && (wheel(&mut s, 280.0) + step).abs() < 1e-3 && (wheel(&mut s, 180.0) + step / 2.0).abs() < 1e-3);
        assert!((wheel(&mut s, 720.0) + 2.0 * step).abs() < 1e-3, "it goes on turn after turn");
        for angle in (0..360).step_by(9) {
            wheel(&mut s, f64::from(angle) + 0.5);
            let fit = ok(&mut s, "check_fit", json!({"ignore_attached": false}));
            assert_eq!(fit["collisions"], json!([]), "{slots} slots at {angle}: {fit}");
        }
    }

    // A follower on a cam moves by the cam's lift and never digs into it.
    let mut s = session();
    let cam = ok(&mut s, "add_cam", json!({"kind": "eccentric", "base_radius": 10, "lift": 6}));
    let follower = ok(&mut s, "add_cam_follower", json!({"cam": cam["parts"][0]["id"], "direction": [0, 1, 0]}));
    assert!((follower["lift_mm"].as_f64().unwrap() - 6.0).abs() < 0.05);
    for angle in [0, 45, 90, 180, 300] {
        ok(&mut s, "set_joint", json!({"joint": cam["joints"][0], "value": angle}));
        let fit = ok(&mut s, "check_fit", json!({"ignore_attached": false}));
        assert_eq!(fit["collisions"], json!([]), "the follower digs in at {angle}: {fit}");
    }
    // A roller stays on the cam too, and turns on its pin with the follower.
    for kind in ["eccentric", "harmonic", "snail"] {
        let mut s = session();
        let cam = ok(&mut s, "add_cam", json!({"kind": kind, "base_radius": 15, "lift": 6}));
        let made = ok(&mut s, "add_cam_follower", json!({"cam": cam["parts"][0]["id"], "direction": [0, 1, 0], "follower": "roller"}));
        assert!((made["lift_mm"].as_f64().unwrap() - 6.0).abs() < if kind == "snail" { 0.5 } else { 0.1 }, "{kind}: {made}");
        // A snail that drops at once is for one way round only.
        assert_eq!(made["note"].as_str().is_some_and(|n| n.contains("backward")), kind == "snail", "{made}");
        assert_eq!(made["parts"].as_array().unwrap().len(), 2);
        for angle in (0..360).step_by(40) {
            ok(&mut s, "set_joint", json!({"joint": cam["joints"][0], "value": angle}));
            let fit = ok(&mut s, "check_fit", json!({"ignore_attached": false}));
            assert_eq!(fit["collisions"], json!([]), "{kind} digs in at {angle}: {fit}");
            let near = ok(&mut s, "check_clearance", json!({"min_gap": 0.12}));
            let pair = [&cam["parts"][0]["id"], &made["parts"][1]["id"]];
            assert!(near["too_close"].as_array().unwrap().iter().any(|c| pair.contains(&&c["a"]) && pair.contains(&&c["b"])), "{kind} at {angle}: the roller left the cam: {near}");
        }
    }
    // An eccentric pointing along X is at its lowest for a follower on Y three quarters round... and highest a quarter round.
    ok(&mut s, "set_joint", json!({"joint": cam["joints"][0], "value": 90}));
    let high = value(&mut s, &follower["joint"]);
    ok(&mut s, "set_joint", json!({"joint": cam["joints"][0], "value": 270}));
    assert!((high - value(&mut s, &follower["joint"]) - 6.0).abs() < 0.05);
    // The project keeps the worked-out motion when saved and opened again.
    let text = s.doc.to_json().unwrap();
    assert_eq!(gp_kernel::scene::Document::from_json(&text).unwrap().links, s.doc.links);
    assert!(s.call("add_cam_follower", &json!({"cam": follower["id"]})).is_err(), "a part without a hinge is no cam");
}

#[test]
fn a_box_gets_a_lid_that_fits() {
    // Lying side by side as they print: both closed solids, nothing touching.
    let mut s = session();
    let made = ok(&mut s, "add_box_with_lid", json!({"width": 60, "depth": 40, "height": 25}));
    let (base, lid) = (made["parts"][0]["id"].as_u64().unwrap(), made["parts"][1]["id"].as_u64().unwrap());
    assert_eq!(made["inside_mm"], json!([56.0, 36.0, 23.0]));
    assert_eq!(ok(&mut s, "check_fit", json!({}))["collisions"], json!([]));
    for id in [base, lid] {
        assert_eq!(ok(&mut s, "get_part", json!({"id": id}))["print_ready"], true, "part {id}");
    }
    assert!(ok(&mut s, "measure_gap", json!({"a": base, "b": lid}))["gap_mm"].as_f64().unwrap() > 5.0);
    // The box stays a box: its size can be read and changed.
    assert_eq!(ok(&mut s, "get_part", json!({"id": base}))["size"], json!([60.0, 40.0, 25.0]));

    // Put on, the lid rests on the walls and its rim goes inside them
    // without meeting them.
    let mut s = session();
    let made = ok(&mut s, "add_box_with_lid", json!({"width": 60, "depth": 40, "height": 25, "wall": 2, "clearance": 0.2, "rim": 4, "assembled": true}));
    let (base, lid) = (made["parts"][0]["id"].as_u64().unwrap(), made["parts"][1]["id"].as_u64().unwrap());
    assert_eq!(ok(&mut s, "check_fit", json!({}))["collisions"], json!([]), "the rim must not cut into the walls");
    assert_eq!(ok(&mut s, "measure_gap", json!({"a": base, "b": lid}))["gap_mm"], 0.0, "the lid rests on the box");
    assert_eq!(made["outside_mm"], json!([60.0, 40.0, 27.0]));

    // Numbers that cannot work are refused in words, and nothing is added.
    for wrong in [json!({"width": 5, "depth": 40, "height": 25}), json!({"width": 60, "depth": 40, "height": 2}), json!({"width": 60, "depth": 40, "height": 25, "rim": 40})] {
        let before = s.doc.parts.len();
        assert!(s.call("add_box_with_lid", &wrong).is_err(), "{wrong}");
        assert_eq!(s.doc.parts.len(), before);
    }
}

#[test]
fn pieces_and_mirrored_parts_stay_in_their_group() {
    let mut s = session();
    let a = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10}))["id"].as_u64().unwrap();
    let b = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [30, 0, 0]}))["id"].as_u64().unwrap();
    let two = ok(&mut s, "combine", json!({"ids": [a, b], "operation": "join"}))["id"].as_u64().unwrap();
    let group = s.doc.group_parts(&[two], "Pair");
    assert!(group.is_some());
    ok(&mut s, "mirror_parts", json!({"ids": [two], "normal": [1, 0, 0], "keep_original": false}));
    ok(&mut s, "split_parts", json!({}));
    assert_eq!(s.doc.parts.len(), 2);
    let id = s.doc.parts[0].id;
    ok(&mut s, "cut_plane", json!({"part": id, "offset": 5}));
    assert_eq!(s.doc.parts.len(), 3);
    assert!(s.doc.parts.iter().all(|p| p.group == group));
    assert_eq!(s.doc.groups.len(), 1);
}

#[test]
fn gears_are_matched_and_loaded_by_command() {
    let mut s = session();
    let main = ok(&mut s, "add_gear", json!({"teeth": 20}))["id"].clone();
    let other = ok(&mut s, "add_gear", json!({"teeth": 40, "module": 1.5, "position": [52, 3, 0]}))["id"].clone();
    let cube = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [95, 3, 0]}))["id"].clone();
    let steps = ok(&mut s, "list_parts", json!({}));
    let plan = ok(&mut s, "match_gears", json!({"ids": [main, other], "dry_run": true}));
    assert_eq!(ok(&mut s, "list_parts", json!({})), steps, "a dry run changes nothing");
    let done = ok(&mut s, "match_gears", json!({"ids": [main, other]}));
    assert_eq!((&plan["gears"], &plan["matched"]), (&done["gears"], &json!(1)));
    let g = &done["gears"][1];
    assert_eq!((&g["is"]["teeth"], &g["is"]["module"], &g["mesh"], &g["direction"]), (&json!(30), &json!(2.0), &json!("outside"), &json!("opposite")));
    assert_eq!(g["center_distance"], 50.0);
    assert_eq!(done["collisions"], json!([]));
    ok(&mut s, "set_joint", json!({"joint": done["driving_joint"], "value": 33}));
    assert_eq!(ok(&mut s, "check_fit", json!({}))["collisions"], json!([]));

    let load = ok(&mut s, "gear_train_info", json!({"gear": main, "speed": 300, "torque": 400}));
    assert_eq!(load["gears"][1]["speed_rpm"], 200.0);
    assert_eq!(load["gears"][1]["torque_nmm"], 576.0);
    assert!(load["lowest_safety"].as_f64().unwrap() > 4.0 && load["assumptions"].as_array().unwrap().len() > 4);
    assert!(s.call("gear_train_info", &json!({"gear": cube, "speed": 300, "torque": 400})).is_err());

    // Twice as large: it now reaches into the cube.
    let wide = ok(&mut s, "match_gears", json!({"ids": [main, other], "ratio": 2.5}));
    assert_eq!(wide["gears"][1]["is"]["teeth"], 50);
    assert_eq!(wide["collisions"][0]["with"], cube, "{wide}");
    ok(&mut s, "undo", json!({}));
    assert!(s.call("match_gears", &json!({"ids": [main]})).is_err());
    assert!(s.call("match_gears", &json!({"ids": [cube, main]})).is_err());
}

#[test]
fn every_kind_of_gear_and_shaft_can_be_added_by_command() {
    let mut s = session();
    for (i, args) in [
        json!({"teeth": 48, "kind": "ring", "rim": 5}),
        json!({"teeth": 24, "kind": "ring"}),
        json!({"teeth": 30, "kind": "worm_wheel", "starts": 2}),
        json!({"teeth": 20, "shaft": "d", "shaft_clearance": 0.2, "hub_diameter": 14, "hub_screw": 3}),
        json!({"teeth": 40, "shaft": "hex", "bore": 6, "web": "spokes", "web_count": 5}),
        json!({"teeth": 40, "shaft": "keyway", "bore": 10, "web": "holes"}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut args = args;
        args["position"] = json!([0, 150 * i, 0]);
        let id = ok(&mut s, "add_gear", args.clone())["id"].clone();
        assert_eq!(ok(&mut s, "get_part", json!({"id": id}))["print_ready"], true, "{args}");
    }
    assert!(s.call("add_gear", &json!({"teeth": 20, "shaft": "oval"})).is_err());
    assert!(s.call("add_gear", &json!({"teeth": 20, "hub_screw": 3})).is_err());
    let ring = ok(&mut s, "gear_info", json!({"teeth": 48, "kind": "ring", "mate_teeth": 16}));
    assert_eq!(ring["ratio"], 3.0);
    // A shaft hole that says its shaft gets its room from the printer.
    let report = ok(&mut s, "fit_report", json!({}));
    let bore = |r: &serde_json::Value, d: f64| r["places"].as_array().unwrap().iter().find(|p| p["what"] == "bore" && p["inside_mm"] == d).unwrap().clone();
    let hex = bore(&report, 6.0);
    assert_eq!(hex["state"], "tight");
    ok(&mut s, "apply_fits", json!({"places": [hex["place"]], "fit": "slide"}));
    let hex = bore(&ok(&mut s, "fit_report", json!({})), 6.0);
    assert_eq!((&hex["state"], &hex["from"]), (&json!("suits"), &json!("chosen")), "{hex}");
}

#[test]
fn the_gears_of_a_planetary_set_are_known_to_fit() {
    use gp_kernel::gear_train::{fits, pairs};
    let mut s = session();
    ok(&mut s, "add_planetary_gears", json!({"module": 1.5, "sun_teeth": 12, "planet_teeth": 18, "position": [30, -20, 5], "fit": "loose"}));
    let all = pairs(&s.doc);
    assert_eq!(all.len(), 4);
    assert!(all.iter().all(|p| fits(&s.doc, p)), "{all:?}");
    let places = ok(&mut s, "fit_report", json!({}));
    let teeth: Vec<_> = places["places"].as_array().unwrap().iter().filter(|p| p["what"] == "teeth").collect();
    assert!(teeth.len() == 5 && teeth.iter().all(|p| p["fit"] == "loose" && p["from"] == "chosen"), "{teeth:?}");
    // Another sun: the set is fitted again around it.
    let ids: Vec<u64> = s.doc.parts.iter().map(|p| p.id).collect();
    let again = ok(&mut s, "match_gears", json!({"ids": ids, "keep_pairs": true}));
    assert_eq!((&again["matched"], &again["touching"], &again["loops_that_cannot_turn"], &again["collisions"]), (&json!(4), &json!([]), &json!([]), &json!([])), "{again}");
    assert!(again["gears"].as_array().unwrap().iter().skip(1).all(|g| g["moved_mm"].as_f64().unwrap() < 0.001));
}

#[test]
fn a_rack_and_a_ring_have_no_shaft_hole_to_fit() {
    let mut s = session();
    ok(&mut s, "add_gear", json!({"kind": "rack", "module": 2, "teeth": 12}));
    ok(&mut s, "add_gear", json!({"kind": "ring", "module": 2, "teeth": 48}));
    let v = ok(&mut s, "fit_report", json!({}));
    assert!(v["places"].as_array().unwrap().iter().all(|p| p["what"] == "teeth"), "{v}");
}

#[test]
fn a_shaft_hole_is_as_wide_as_asked_or_refused() {
    let mut s = session();
    assert!(s.call("add_gear", &json!({"teeth": 8, "module": 1, "bore": 5})).is_err());
    assert!(s.call("add_gear", &json!({"kind": "worm_wheel", "teeth": 12, "module": 1, "bore": 9})).is_err());
    // Without a number it takes what there is room for.
    ok(&mut s, "add_gear", json!({"teeth": 8, "module": 1}));
    assert!(s.call("add_gear", &json!({"teeth": 1_000_000, "module": 1})).is_err());
    assert!(s.call("add_belt_drive", &json!({"center_distance": 1e9})).is_err());
    let two = ok(&mut s, "add_gear_pair", json!({"teeth": 20, "module": 1, "mate_teeth": 20, "position": [100, 0, 0]}));
    let v = ok(&mut s, "match_gears", json!({"ids": [two["driver"], two["driven"]], "ratio": 100}));
    assert_eq!(v["matched"], 0, "{v}");
}

#[test]
fn a_spring_to_buy_is_not_checked_for_fusing() {
    let mut s = session();
    ok(&mut s, "add_coil_spring", json!({"material": "spring-steel"}));
    ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5}));
    let v = ok(&mut s, "check_clearance", json!({}));
    assert_eq!(v["pairs"].as_array().map_or(0, Vec::len), 0, "{v}");
}

/// What one plate does not hold goes onto more, each part whole on its own.
#[test]
fn many_parts_are_laid_out_plate_by_plate() {
    let mut s = session();
    let size = |i: u64| [30 + 7 * (i % 5), 40 + 11 * (i % 4)];
    for i in 0..30u64 {
        let [w, d] = size(i);
        ok(&mut s, "add_box", json!({"width": w, "depth": d, "height": 10}));
    }
    let out = ok(&mut s, "arrange_plate", json!({"plate_width": 180, "plate_depth": 180, "plate_edge": 5}));
    let plates = s.doc.laid_on().unwrap();
    assert_eq!((out["plates"].as_u64(), plates.step), (Some(u64::from(plates.count)), 216.0));
    let area: u64 = (0..30).map(|i| size(i)[0] * size(i)[1]).sum();
    let least = (area as f64 / (170.0 * 170.0)).ceil() as u32;
    assert!(plates.count >= least && plates.count <= least + 1, "{} plates, at least {least}", plates.count);
    let mut seen = vec![0; plates.count as usize];
    let ids: Vec<u64> = s.doc.parts.iter().map(|p| p.id).collect();
    for id in ids {
        let b = ok(&mut s, "get_part", json!({"id": id}))["bounds"].clone();
        let side = |end: &str, i: usize| b[end][i].as_f64().unwrap();
        let plate = plates.at((side("min", 0) + side("max", 0)) / 2.0);
        seen[plate] += 1;
        let middle = plates.middle(plate);
        assert!(side("min", 0) > middle - 85.01 && side("max", 0) < middle + 85.01 && side("min", 1) > -85.01 && side("max", 1) < 85.01, "{b} on plate {plate}");
    }
    assert!(seen.iter().all(|n| *n > 0), "{seen:?}");
    assert_eq!(ok(&mut s, "check_fit", json!({}))["collisions"], json!([]));
    // Fewer parts, or a larger plate, and it is one again.
    ok(&mut s, "arrange_plate", json!({"plate_width": 600, "plate_depth": 600}));
    assert!(s.doc.plates.is_none());
    assert!(s.call("arrange_plate", &json!({"plate_width": 100, "plate_depth": 8, "plate_edge": 5})).is_err());
    // The pieces of a split part too; put together there are no plates.
    let mut s = session();
    let big = ok(&mut s, "add_box", json!({"width": 380, "depth": 380, "height": 20}))["id"].clone();
    ok(&mut s, "split_model", json!({"part": big, "printer": [220, 220, 220]}));
    assert!(s.doc.laid_on().is_some_and(|p| p.count >= 4), "{:?}", s.doc.plates);
    ok(&mut s, "put_together", json!({}));
    assert!(s.doc.laid_on().is_none());
    ok(&mut s, "put_together", json!({}));
    assert!(s.doc.laid_on().is_some());
}
