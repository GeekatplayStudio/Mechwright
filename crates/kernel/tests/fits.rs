use gp_kernel::api::Session;
use gp_kernel::fits::{self, By, Conditions, Fit, State};
use gp_kernel::glam::DVec3;
use gp_kernel::scene::{Document, Id};
use gp_kernel::shape::{Fill, Shape, build};
use gp_kernel::text::NoFonts;
use gp_kernel::{Solid, materials};
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} failed: {e}"))
}

fn with(nozzle: f64, layer: f64, material: &str) -> Conditions {
    Conditions { nozzle, layer, material: material.into(), correction: 0.0 }
}

fn places(s: &Session, c: &Conditions) -> Vec<fits::Place> {
    fits::report(&s.doc, None, c, &NoFonts)
}

fn solid(s: &Session, id: Id) -> Solid {
    let p = s.doc.part(id).unwrap();
    build(&p.shape, &p.fill, &NoFonts).unwrap().transformed(&s.doc.pose(p))
}

fn ids(v: &Value) -> Vec<Id> {
    v["parts"].as_array().unwrap().iter().map(|p| p["id"].as_u64().unwrap()).collect()
}

fn round4(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

#[test]
fn the_table_is_the_usual_one_for_pla_and_grows_where_it_should() {
    let usual: Vec<f64> = Fit::ALL.iter().map(|f| fits::gap(*f, &Conditions::default())).collect();
    assert_eq!(usual, [0.05, 0.1, 0.2, 0.3, 0.3]);
    let up = |a: f64, b: f64, what: &str| assert!(b >= a - 1e-12, "{what}: {a} then {b}");
    for m in materials::library() {
        for layer in [0.08, 0.12, 0.2, 0.28, 0.4] {
            for nozzle in [0.2, 0.4, 0.6, 0.8] {
                for correction in [-0.15, 0.0, 0.2] {
                    let c = Conditions { correction, ..with(nozzle, layer, &m.id) };
                    let row: Vec<f64> = Fit::ALL.iter().map(|f| fits::gap(*f, &c)).collect();
                    row.windows(2).for_each(|w| up(w[0], w[1], "more room for a looser fit"));
                    assert!(row.iter().all(|g| (0.0..=1.2).contains(g)), "{} {row:?}", m.id);
                    for f in Fit::ALL {
                        let g = fits::gap(f, &c);
                        up(g, fits::gap(f, &Conditions { nozzle: nozzle + 0.2, ..c.clone() }), "nozzle");
                        up(g, fits::gap(f, &Conditions { layer: layer + 0.05, ..c.clone() }), "layer");
                        up(g, fits::gap(f, &Conditions { correction: correction + 0.05, ..c.clone() }), "correction");
                    }
                    // A hole for a thicker shaft is always the larger hole.
                    let hole = |d: f64| d + 2.0 * fits::gap_around_bought(Fit::Slide, d, &c);
                    (1..60).for_each(|d| up(hole(f64::from(d)), hole(f64::from(d) + 1.0), "hole"));
                }
            }
        }
    }
    let slide = |m: &str| fits::gap(Fit::Slide, &with(0.4, 0.2, m));
    assert!(slide("petg") > slide("pla") && slide("pa6") > slide("petg"));
    // Resin does not care about the nozzle.
    assert_eq!(fits::gap(Fit::Snug, &with(0.8, 0.2, "resin-standard")), fits::gap(Fit::Snug, &with(0.2, 0.2, "resin-standard")));
    // A 5 mm shaft in PLA: 0.2 a side, 0.18 mm for the small hole, 0.3 % of 5 mm.
    assert_eq!(fits::gap_around_bought(Fit::Slide, 5.0, &Conditions::default()), 0.3);
}

#[test]
fn a_material_file_without_the_new_values_still_works() {
    let old = json!({"id": "mine", "name": "Mine", "process": "fdm", "density_g_cm3": 1.2, "tensile_strength_mpa": 40, "tensile_strength_kind": "yield", "tensile_modulus_mpa": 2000, "elongation_percent": 5, "layer_adhesion_factor": 0.6, "relative_cost": 2});
    let m: materials::Material = serde_json::from_value(old).unwrap();
    assert!(m.validate().is_ok());
    assert_eq!((m.gap_extra_mm, fits::shrinkage(&m)), (None, 0.3));
    let high: Vec<&str> = materials::library().iter().filter(|m| fits::shrinkage(m) >= fits::HIGH_SHRINKAGE).map(|m| m.id.as_str()).collect();
    assert!(["abs", "pa6", "pa12", "pp"].iter().all(|m| high.contains(m)) && !high.contains(&"pla"), "{high:?}");
}

#[test]
fn the_old_tool_keeps_its_answer_and_knows_materials_and_shafts() {
    let mut s = session();
    let old = ok(&mut s, "fit_clearance", json!({"nozzle": 0.6}));
    let names: Vec<&str> = old["fits"].as_array().unwrap().iter().map(|f| f["fit"].as_str().unwrap()).collect();
    assert_eq!(names, ["press", "snug", "slide", "loose", "print_in_place"]);
    let gaps: Vec<f64> = old["fits"].as_array().unwrap().iter().map(|f| f["clearance_per_side_mm"].as_f64().unwrap()).collect();
    assert_eq!(gaps, [0.075, 0.15, 0.3, 0.45, 0.45]);
    let petg = ok(&mut s, "fit_clearance", json!({"material": "petg", "diameter": 5}));
    assert_eq!(petg["fits"][2]["clearance_per_side_mm"], 0.25);
    assert!(petg["fits"][2]["hole_diameter_mm"].as_f64().unwrap() > 5.5);
    assert!(s.call("fit_clearance", &json!({"material": "wood"})).is_err());
    // The printer set in the program answers when nothing is said.
    s.printer = with(0.8, 0.2, "pla");
    assert_eq!(ok(&mut s, "fit_clearance", json!({}))["fits"][1]["clearance_per_side_mm"], 0.2);
}

#[test]
fn files_without_fits_load_and_are_written_as_before() {
    let mut s = session();
    ok(&mut s, "add_box", json!({"width": 20, "depth": 20, "height": 20}));
    let bolt = ok(&mut s, "add_fastener", json!({"size": "M4", "position": [0, 0, 20], "length": 12}))["id"].clone();
    ok(&mut s, "cut_fastener_holes", json!({"bolt": bolt, "thread": false}));
    ok(&mut s, "add_gear", json!({"teeth": 20, "position": [60, 0, 0]}));
    let text = s.doc.to_json().unwrap();
    for new in ["\"fits\"", "\"made\"", "\"oversize\""] {
        assert!(!text.contains(new), "{new} is only written when it says something");
    }
    assert_eq!(Document::from_json(&text).unwrap(), s.doc);
    let found = places(&s, &Conditions::default());
    let kinds: Vec<(&str, By, State)> = found.iter().map(|p| (p.kind.id(), p.by, p.state)).collect();
    assert_eq!(kinds, [("screw_hole", By::Usual, State::Suits), ("teeth", By::Usual, State::Tight), ("bore", By::Usual, State::Unknown)]);
}

#[test]
fn another_material_is_reported_changes_nothing_and_is_set_in_one_step() {
    let mut s = session();
    let a = ok(&mut s, "add_gear_pair", json!({"teeth": 20, "mate_teeth": 30, "fit": "snug"}));
    let hinge = ids(&ok(&mut s, "add_pin_hinge", json!({"length": 40, "fit": "print_in_place", "position": [0, 80, 5]})));
    let slide = ids(&ok(&mut s, "add_dovetail", json!({"length": 30, "position": [80, 80, 0]})));
    let pla = ok(&mut s, "fit_report", json!({}));
    assert_eq!(pla["to_adjust"], 0, "{pla}");
    let before = s.doc.clone();
    let abs = ok(&mut s, "fit_report", json!({"material": "abs", "nozzle": 0.6}));
    assert_eq!((abs["to_adjust"].as_u64(), abs["cannot_adjust"].as_u64()), (Some(4), Some(0)), "{abs}");
    assert_eq!(abs["shrinkage"][0]["percent"], 0.7);
    assert_eq!(s.doc, before);

    let done = ok(&mut s, "apply_fits", json!({"material": "abs", "nozzle": 0.6}));
    assert_eq!(done["changed"].as_array().unwrap().len(), 4, "{done}");
    let after = ok(&mut s, "fit_report", json!({"material": "abs", "nozzle": 0.6}));
    assert_eq!(after["to_adjust"], 0, "{after}");
    let Shape::Gear(g) = &s.doc.part(a["driver"].as_u64().unwrap()).unwrap().shape else { panic!() };
    assert_eq!(round4(g.backlash), 0.4);
    // The real solids have the new gap, and are still where they were.
    let apart = |s: &Session, p: &[Id]| solid(s, p[0]).min_gap(&solid(s, p[1]), 2.0);
    let need = fits::gap(Fit::PrintedInPlace, &with(0.6, 0.2, "abs"));
    assert_eq!(need, 0.5);
    assert!((need - 0.002..need + 0.01).contains(&apart(&s, &hinge)), "{}", apart(&s, &hinge));
    // The tail is 5 deep on a plate of 3; the slider starts beyond the gap.
    let top = DVec3::new(80.0, 88.01, 15.0);
    let wall = solid(&s, slide[1]).ray_cast(top, top + DVec3::Y * 4.0).unwrap().0.y - 88.0;
    assert!((wall - 0.35).abs() < 1e-6, "{wall}");
    assert!(solid(&s, hinge[0]).bounds().0.z.abs() - 5.0 < 1e-6);
    // The hinge line lies higher now, and its joint went with it.
    let j = s.doc.joint_of(hinge[1]).unwrap();
    assert!((j.origin[2] - (5.0 + 1.5 + 0.5 + 1.2)).abs() < 1e-6, "{:?}", j.origin);
    ok(&mut s, "undo", json!({}));
    assert_eq!(s.doc, before);
}

#[test]
fn typed_gaps_stay_until_they_are_named() {
    let mut s = session();
    let g = ok(&mut s, "add_gear", json!({"teeth": 20, "backlash": 0.02, "bore": 0}))["id"].as_u64().unwrap();
    ok(&mut s, "add_geneva", json!({"slots": 6, "crank_radius": 15, "clearance": 0.1, "position": [0, 80, 0]}));
    let report = ok(&mut s, "fit_report", json!({}));
    assert!(report["places"].as_array().unwrap().iter().all(|p| p["from"] == "typed" && p["state"] == "tight"), "{report}");
    let before = s.doc.clone();
    let done = ok(&mut s, "apply_fits", json!({}));
    assert_eq!((done["changed"].as_array().unwrap().len(), done["left"].as_array().unwrap().len()), (0, 2), "{done}");
    assert_eq!(s.doc, before);
    let name = report["places"][0]["place"].clone();
    let done = ok(&mut s, "apply_fits", json!({"places": [name]}));
    assert_eq!((done["changed"][0]["from_mm"].as_f64(), done["changed"][0]["to_mm"].as_f64()), (Some(0.01), Some(0.1)));
    // A number typed over a chosen fit is the person's again.
    let Some(Shape::Gear(spec)) = s.doc.part_mut(g).map(|p| &mut p.shape) else { panic!() };
    spec.backlash = 0.05;
    assert_eq!(places(&s, &Conditions::default())[0].by, By::Typed);
    ok(&mut s, "apply_fits", json!({"typed": true}));
    assert_eq!(ok(&mut s, "fit_report", json!({}))["to_adjust"], 0);
    assert!(s.call("apply_fits", &json!({"places": ["99:teeth"]})).is_err());
    assert!(s.call("apply_fits", &json!({"fit": "loose"})).is_err());
}

#[test]
fn fits_go_along_through_joining_copying_and_saving() {
    let mut s = session();
    let gear = ok(&mut s, "add_gear", json!({"teeth": 24, "fit": "slide", "bore": 5}))["id"].clone();
    let disc = ok(&mut s, "add_cylinder", json!({"diameter": 20, "height": 3, "position": [0, 0, 8]}))["id"].clone();
    let one = ok(&mut s, "combine", json!({"ids": [gear, disc], "operation": "join"}))["id"].clone();
    ok(&mut s, "duplicate_parts", json!({"ids": [one], "offset": [80, 0, 0]}));
    s.doc = Document::from_json(&s.doc.to_json().unwrap()).unwrap();
    let found = places(&s, &Conditions::default());
    let teeth: Vec<_> = found.iter().filter(|p| p.kind == fits::Kind::Teeth).collect();
    assert_eq!(teeth.len(), 2);
    assert!(teeth.iter().all(|p| p.fit == Fit::Slide && p.by == By::Named && p.state == State::Suits), "{teeth:?}");
    ok(&mut s, "apply_fits", json!({"nozzle": 0.6}));
    let gap = |s: &Session| places(s, &Conditions::default()).iter().filter(|p| p.kind == fits::Kind::Teeth).map(|p| round4(p.gap.unwrap())).collect::<Vec<_>>();
    // 0.12 of the module of 2 is the most teeth can give.
    assert_eq!(gap(&s), [0.24, 0.24]);
    ok(&mut s, "separate", json!({"id": one}));
    assert_eq!(places(&s, &Conditions::default()).iter().filter(|p| p.kind == fits::Kind::Teeth && p.fit == Fit::Slide).count(), 2);
}

#[test]
fn a_shaft_hole_follows_once_its_shaft_is_known() {
    let mut s = session();
    let g = ok(&mut s, "add_gear", json!({"teeth": 20, "bore": 5}))["id"].as_u64().unwrap();
    let place = format!("{g}:bore");
    let left = ok(&mut s, "apply_fits", json!({"places": [place]}));
    assert_eq!(left["left"].as_array().unwrap().len(), 1, "{left}");
    ok(&mut s, "apply_fits", json!({"places": [place], "shaft": 5, "fit": "press"}));
    let bore = |s: &Session| match &s.doc.part(g).unwrap().shape {
        Shape::Gear(g) => round4(g.bore),
        _ => 0.0,
    };
    // 0.05 a side, and 0.1 for the small hole and the shrinkage.
    assert_eq!(bore(&s), 5.3);
    ok(&mut s, "apply_fits", json!({"places": [place], "material": "pa6"}));
    assert!(bore(&s) > 5.4, "{}", bore(&s));
}

#[test]
fn threads_bolt_holes_and_ball_sockets_are_set_on_the_solid() {
    let mut s = session();
    let block = ok(&mut s, "add_box", json!({"width": 20, "depth": 20, "height": 20}))["id"].clone();
    let bolt = ok(&mut s, "add_fastener", json!({"size": "M3", "position": [0, 0, 20], "length": 12}))["id"].clone();
    let cut = ok(&mut s, "cut_fastener_holes", json!({"bolt": bolt, "targets": [block], "thread": false, "fit": "slide"}))["cut"][0].as_u64().unwrap();
    let volume = |s: &Session| solid(s, cut).volume();
    // 3 + 2 × (0.2 + 0.105) mm, through 12.5 mm of the block.
    let hole = |d: f64| std::f64::consts::PI * d * d / 4.0 * 12.5;
    assert!((8000.0 - volume(&s) - hole(3.61)).abs() < 2.5, "{} {}", 8000.0 - volume(&s), hole(3.61));
    ok(&mut s, "apply_fits", json!({"nozzle": 0.8}));
    assert!(8000.0 - volume(&s) > hole(4.1), "{}", 8000.0 - volume(&s));
    let nut = ok(&mut s, "add_fastener", json!({"size": "M8", "kind": "nut", "fit": "loose", "position": [60, 0, 0]}))["id"].as_u64().unwrap();
    assert!(matches!(&s.doc.part(nut).unwrap().shape, Shape::Fastener(f) if round4(f.clearance) == 0.6));

    let (a, b) = (ok(&mut s, "add_box", json!({"width": 14, "depth": 14, "height": 14, "position": [0, 100, 0]})), ok(&mut s, "add_box", json!({"width": 14, "depth": 14, "height": 6, "position": [0, 100, 22]})));
    let ball = ok(&mut s, "add_ball_joint", json!({"ball_part": b["id"], "socket_part": a["id"], "center": [0, 100, 12], "fit": "snug"}));
    let pair = [ball["ball_part"].as_u64().unwrap(), ball["socket_part"].as_u64().unwrap()];
    let apart = |s: &Session| solid(s, pair[0]).min_gap(&solid(s, pair[1]), 2.0);
    assert!((apart(&s) - 0.1).abs() < 0.02, "{}", apart(&s));
    ok(&mut s, "apply_fits", json!({"nozzle": 0.8, "ids": [pair[1]]}));
    assert!((apart(&s) - 0.2).abs() < 0.03, "{}", apart(&s));
}

#[test]
fn pockets_and_openings_are_cut_again_unless_the_part_was_changed() {
    let mut s = session();
    let block = ok(&mut s, "add_box", json!({"width": 40, "depth": 30, "height": 10, "position": [5, 0, 0]}))["id"].as_u64().unwrap();
    let peg = ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 20, "position": [0, 0, 5]}))["id"].as_u64().unwrap();
    ok(&mut s, "cut_with_clearance", json!({"body": block, "tools": [peg], "fit": "slide"}));
    ok(&mut s, "cut_connector", json!({"body": block, "kind": "usb-c", "position": [16, 0, 5], "direction": [0, 1, 0], "depth": 50, "fit": "loose"}));
    let found = places(&s, &Conditions::default());
    assert_eq!(found.iter().map(|p| p.id.clone()).collect::<Vec<_>>(), [format!("{block}:pocket-1"), format!("{block}:opening-2")]);
    assert!(found.iter().all(|p| p.adjustable && p.state == State::Suits && p.by == By::Named), "{found:?}");
    ok(&mut s, "delete_parts", json!({"ids": [peg]}));
    let before = solid(&s, block);
    let done = ok(&mut s, "apply_fits", json!({"nozzle": 0.6}));
    assert_eq!(done["changed"].as_array().unwrap().len(), 2, "{done}");
    let after = solid(&s, block);
    assert!(after.volume() < before.volume() - 10.0);
    // The wall of the pocket went from 5.2 to 5.3 mm from its middle.
    let hit = after.ray_cast(DVec3::new(0.0, 0.0, 9.0), DVec3::new(0.0, 20.0, 9.0)).unwrap().0.y;
    assert!((5.299..5.36).contains(&hit), "{hit}");
    // Anything done to the part since would be lost: it says so and stays.
    ok(&mut s, "cut_plane", json!({"part": block, "normal": [1, 0, 0], "offset": 20}));
    let rest = s.doc.parts.iter().find(|p| p.made.is_some()).map(|p| p.id);
    if let Some(id) = rest {
        let found = places(&s, &with(0.8, 0.2, "pla"));
        assert!(found.iter().filter(|p| p.parts == [id]).all(|p| p.changed && !p.adjustable), "{found:?}");
    }
    let report = ok(&mut s, "fit_report", json!({"nozzle": 0.8}));
    assert_eq!(report["to_adjust"], 0, "{report}");
}

#[test]
fn a_box_lid_and_a_moved_mechanism_are_made_anew_in_place() {
    let mut s = session();
    let made = ids(&ok(&mut s, "add_box_with_lid", json!({"width": 60, "depth": 40, "height": 25, "fit": "slide", "assembled": true})));
    s.doc.part_mut(made[1]).unwrap().transform.pos[2] += 30.0;
    let at = s.doc.part(made[1]).unwrap().transform;
    let wide = |s: &Session| solid(s, made[1]).volume();
    let before = wide(&s);
    ok(&mut s, "apply_fits", json!({"material": "petg", "nozzle": 0.6}));
    let now = s.doc.part(made[1]).unwrap().transform;
    assert!((0..3).all(|i| (now.pos[i] - at.pos[i]).abs() < 1e-9 && (now.rot_deg[i] - at.rot_deg[i]).abs() < 1e-6), "{now:?} {at:?}");
    assert!(wide(&s) < before);
    assert_eq!(s.doc.part(made[0]).unwrap().fill, Fill::Shell { wall: 2.0, open_top: true, infill: 0.0 });
}

#[test]
fn plain_solids_and_cases_say_that_they_cannot_be_set() {
    let mut s = session();
    ok(&mut s, "add_cam", json!({"base_radius": 10, "lift": 4}));
    ok(&mut s, "add_enclosure", json!({"device": "arduino-uno-r3", "position": [100, 0, 0], "clearance": 0.1}));
    let r = ok(&mut s, "fit_report", json!({}));
    let case = r["places"].as_array().unwrap().iter().find(|p| p["what"] == "case").unwrap();
    assert_eq!((case["adjustable"].as_bool(), case["state"].as_str()), (Some(false), Some("tight")), "{r}");
    assert_eq!(r["cannot_adjust"], 1);
    assert!(!r["not_known"].as_array().unwrap().is_empty());
}

#[test]
fn the_test_piece_has_the_gaps_it_says() {
    let mut s = session();
    let made = ids(&ok(&mut s, "add_fit_test", json!({})));
    let (plate, pins, tongue) = (solid(&s, made[0]), solid(&s, made[1]), solid(&s, made[2]));
    for id in &made {
        let one = solid(&s, *id);
        assert!(one.mesh().report().is_printable());
        assert!(one.bounds().0.z.abs() < 1e-9, "it stands on the plate");
        assert!(gp_kernel::printcheck::overhangs(&one.mesh(), 0.0, 45.5, 1e-4).starts_in_air.is_empty());
    }
    let up = 3.0;
    for (i, gap) in fits::TEST_GAPS.iter().enumerate() {
        let [x, y] = fits::test_pin_at(i);
        let from = DVec3::new(x, y, up);
        for turn in 0..12 {
            // Through the middle of a flat, as the gap is meant.
            let a = (f64::from(turn) * 8.0 + 0.5) * std::f64::consts::TAU / 96.0;
            let out = from + DVec3::new(a.cos(), a.sin(), 0.0) * 6.0;
            let wall = plate.ray_cast(from, out).unwrap().0.distance(from);
            let pin = pins.ray_cast(out, from).unwrap().0.distance(from);
            assert!((wall - pin - gap).abs() < 0.001, "{gap}: {}", wall - pin);
        }
        let slot = DVec3::new(x, -15.0, up);
        let width = [-1.0, 1.0].map(|s| plate.ray_cast(slot, slot + DVec3::X * s * 6.0).unwrap().0.distance(slot)).iter().sum::<f64>();
        assert!((width - fits::TEST_SIZE - 2.0 * gap).abs() < 1e-6, "{width}");
    }
    assert!((plate.min_gap(&pins, 1.0) - fits::TEST_GAPS[0]).abs() < 0.001);
    let (lo, hi) = tongue.intersection_opt(&build(&Shape::Box { size: [20.0, 200.0, 50.0] }, &Fill::Solid, &NoFonts).unwrap()).unwrap().bounds();
    assert!((hi.y - lo.y - fits::TEST_SIZE).abs() < 1e-9);
    // The reading becomes the correction, and with it the fit is the reading.
    let c = with(0.4, 0.2, "petg");
    let own = fits::correction_from(0.30, &c);
    assert!((own - 0.05).abs() < 1e-9);
    assert_eq!(fits::gap(Fit::Slide, &Conditions { correction: own, ..c }), 0.3);
}
