//! Springs and snap fits through the command API.

use gp_kernel::api::{Session, spring_problem, tools};
use gp_kernel::shape::Shape;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} failed: {e}"))
}

const SPRINGS: [&str; 8] = ["add_coil_spring", "add_pull_spring", "add_torsion_spring", "add_clock_spring", "add_leaf_spring", "add_disc_spring", "add_wave_spring", "add_zigzag_spring"];

#[test]
fn every_spring_and_snap_works_without_any_size_given() {
    let mut s = session();
    for tool in SPRINGS {
        let made = ok(&mut s, tool, json!({}));
        assert!(made["rate"].as_f64().unwrap() > 0.0 && made["load"].as_f64().unwrap() > 0.0, "{made}");
        assert!(["sometimes", "many"].contains(&made["life"].as_str().unwrap()), "{tool} {made}");
    }
    for tool in ["add_snap_hook", "add_snap_clip"] {
        let made = ok(&mut s, tool, json!({}));
        assert!(made["push_n"].as_f64().unwrap() > 0.0 && made["life"] != "never", "{made}");
    }
    // Two leaves of PETG would break: it says what would do.
    let error = s.call("add_living_hinge", &json!({})).unwrap_err().to_string();
    assert!(error.contains("`gap`: at least"), "{error}");
    ok(&mut s, "add_living_hinge", json!({"material": "pp"}));
    let all = ok(&mut s, "list_parts", json!({}));
    assert!(all["parts"].as_array().unwrap().iter().all(|p| p["print_ready"] == true));
    assert!(s.doc.parts.iter().all(|p| p.material.is_some()));
}

#[test]
fn a_spring_stays_a_spring_when_saved_and_old_calls_still_work() {
    let mut s = session();
    ok(&mut s, "add_coil_spring", json!({"material": "pa12", "section": "round", "ends": "closed", "top_diameter": 18, "shown_length": 35}));
    let text = serde_json::to_string(&s.doc).unwrap();
    let back: gp_kernel::scene::Document = serde_json::from_str(&text).unwrap();
    assert_eq!(back, s.doc);
    assert!(matches!(&back.parts[0].shape, Shape::Spring(spec) if spec.round && !spec.ground && spec.top_diameter == 18.0));
    let info = ok(&mut s, "spring_info", json!({"kind": "coil", "modulus": 2700, "strength": 50, "thickness": 2, "coil_diameter": 16, "turns": 5}));
    assert_eq!(info["rate"], 0.0977);
}

#[test]
fn bought_springs_are_drawn_and_not_printed() {
    let mut s = session();
    let made = ok(&mut s, "add_coil_spring", json!({"material": "spring-steel", "section": "round", "wire": 1, "diameter": 12, "length": 30, "turns": 8}));
    assert_eq!((made["bought"].clone(), made["prints"].clone()), (json!(true), json!("bought")));
    assert!(s.print_parts().is_err(), "nothing to print");
    ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [40, 0, 0]}));
    assert_eq!(s.print_parts().unwrap().0.len(), 1);
}

#[test]
fn a_travel_the_material_cannot_take_is_refused_with_what_would_do() {
    let mut s = session();
    for tool in SPRINGS {
        // These two turn, so their travel is in degrees.
        let turns = ["add_torsion_spring", "add_clock_spring"].contains(&tool);
        let far = json!({"travel": if turns { 1700 } else { 100 }, "material": "pla"});
        let p = spring_problem(tool, &far).unwrap();
        assert_eq!(p.field, "travel", "{tool}: {p:?}");
        assert!(s.call(tool, &far).is_err());
        if p.value > 0.0 && p.why != "spring-high" {
            ok(&mut s, tool, json!({"travel": p.value, "material": "pla"}));
        }
    }
    let p = spring_problem("add_coil_spring", &json!({"wire": 0.6, "nozzle": 0.4})).unwrap();
    assert_eq!((p.field, p.value), ("wire", 0.8));
    assert_eq!(spring_problem("add_coil_spring", &json!({"wire": 0.6, "nozzle": 0.4, "material": "spring-steel"})), None);
}

#[test]
fn a_spring_for_a_job_gives_the_force_asked_for() {
    let mut s = session();
    let made = ok(&mut s, "design_spring", json!({"force": 6, "travel": 8, "across": 25, "length": 60}));
    assert!((made["load"].as_f64().unwrap() - 6.0).abs() < 0.2, "{made}");
    assert!(made["overall_length"].as_f64().unwrap() <= 60.0);
    let error = s.call("design_spring", &json!({"force": 300, "travel": 8, "across": 25, "length": 60})).unwrap_err().to_string();
    assert!(error.contains("spring steel"), "{error}");
}

#[test]
fn the_catch_of_a_hook_is_a_second_part_that_does_not_touch() {
    let mut s = session();
    let made = ok(&mut s, "add_snap_hook", json!({"catch": true, "name": "Lid hook"}));
    let ids: Vec<u64> = made["parts"].as_array().unwrap().iter().map(|p| p["id"].as_u64().unwrap()).collect();
    assert_eq!(s.doc.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Lid hook", "Catch"]);
    assert_eq!(ok(&mut s, "measure_gap", json!({"a": ids[0], "b": ids[1]}))["gap_mm"], 0.2);
    assert!(made["pull_n"].is_null());
}

#[test]
fn the_sizes_of_a_spring_are_all_inputs_of_its_command() {
    let all = tools();
    for kind in gp_kernel::springs::SpringKind::ALL {
        let tool = all.iter().find(|t| t.name == kind.tool()).unwrap();
        for (name, ..) in kind.sizes() {
            assert!(tool.input_schema["properties"][name].is_object(), "{} has no {name}", kind.tool());
        }
    }
}

#[test]
fn the_room_at_a_catch_follows_the_printer() {
    let mut s = session();
    ok(&mut s, "add_snap_hook", json!({"catch": true, "fit": "slide"}));
    let report = ok(&mut s, "fit_report", json!({}));
    let first = &report["places"][0];
    assert_eq!((first["fit"].clone(), first["state"].clone(), first["adjustable"].clone()), (json!("slide"), json!("suits"), json!(true)), "{report}");
    ok(&mut s, "apply_fits", json!({"nozzle": 0.8, "layer_height": 0.4}));
    let again = ok(&mut s, "fit_report", json!({"nozzle": 0.8, "layer_height": 0.4}));
    assert_eq!(again["places"][0]["state"], "suits", "{again}");
    assert!(again["places"][0]["gap_mm"].as_f64() > first["gap_mm"].as_f64(), "{again}");
    assert_eq!(s.doc.parts.len(), 2);
}

/// Every kind of spring stays one closed solid while it is moved, keeps
/// about its volume, and gets shorter, longer or turned as it should.
#[test]
fn springs_bend() {
    use gp_kernel::springs::{SpringKind, SpringSpec, Stuff};
    let stuff = Stuff::printed(gp_kernel::materials::find("petg").unwrap());
    for kind in SpringKind::ALL {
        let free = SpringSpec::usual(kind);
        let still = free.build().unwrap();
        let most = free.answer(&stuff).touches_at.unwrap_or(free.travel * 2.0).min(3000.0);
        for share in [0.1, 0.5, 0.9, 1.5] {
            let bent = SpringSpec { moved: free.drawn(most * share, &stuff), ..free.clone() };
            let s = bent.build().unwrap_or_else(|e| panic!("{kind:?} {share}: {e}"));
            assert!(s.mesh().report().is_printable(), "{kind:?} {share}");
            assert_eq!(s.pieces().len(), 1, "{kind:?} {share}");
            let v = s.volume() / still.volume();
            assert!((0.9..1.1).contains(&v), "{kind:?} at {share}: {v} of its volume");
            let ((a0, b0), (a1, b1)) = (still.bounds(), s.bounds());
            // The end that stays has not moved, the other one has.
            let m = bent.moved;
            let near = |a: f64, b: f64| assert!((a - b).abs() < 0.32, "{kind:?} at {share}: {a} is not {b}");
            match kind {
                SpringKind::Coil | SpringKind::Disc => { near(a1.z, a0.z); near(b1.z, b0.z - m) } // A hair is left between closed turns.
                SpringKind::Wave => { near(a1.z, a0.z); assert!(b1.z < b0.z - 0.8 * m) }
                SpringKind::Pull => { near(a1.z, a0.z); near(b1.z, b0.z + m) }
                SpringKind::Arch => { near(b1.y, b0.y - m); assert!((a1.y - a0.y).abs() < 1.0 && b1.x > b0.x) }
                SpringKind::Zigzag => { near(a1.y, a0.y); near(b1.y, b0.y - m) }
                SpringKind::Leaf => near(a1.x, a0.x),
                SpringKind::Torsion | SpringKind::Clock => {}
            }
        }
    }
}
