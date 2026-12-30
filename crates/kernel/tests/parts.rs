//! Bought parts and their seats, printed parts that go with them, and
//! shapes that carry loads.

use std::f64::consts::PI;

use glam::{DMat4, DVec3};
use gp_kernel::api::Session;
use gp_kernel::components::{self, Geometry, LENGTHS};
use gp_kernel::fasteners::{MetricSize, info};
use gp_kernel::materials::{self, Axis};
use gp_kernel::mesh::{BoolOp, Solid};
use gp_kernel::printed;
use gp_kernel::scene::{Document, Id};
use gp_kernel::shape::{Fill, Shape, build};
use gp_kernel::structure;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap()
}

fn world(s: &Session, id: Id) -> Solid {
    let part = s.doc.part(id).unwrap();
    build(&part.shape, &part.fill, &NoFonts).unwrap().transformed(&s.doc.pose(part))
}

fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b} within {by}");
}

/// Volume of `solid` inside a rod along Z.
fn inside_rod(solid: &Solid, x: f64, y: f64, d: f64, z0: f64, z1: f64) -> f64 {
    let rod = build(&Shape::Cylinder { radius: d / 2.0, top_radius: d / 2.0, height: z1 - z0, segments: 96 }, &Fill::Solid, &NoFonts).unwrap().translated(DVec3::new(x, y, z0));
    solid.intersection_opt(&rod).map_or(0.0, |s| s.volume())
}

#[test]
fn every_component_is_named_once_and_says_where_its_sizes_come_from() {
    let all = components::library();
    assert!(all.len() >= 70, "{} components", all.len());
    for (i, c) in all.iter().enumerate() {
        assert!(!c.source.is_empty() && !c.name.is_empty(), "{}", c.id);
        assert!(all[..i].iter().all(|o| o.id != c.id), "{} twice", c.id);
        assert!(gp_kernel::devices::library().iter().all(|d| d.id != c.id), "{} is a board too", c.id);
        assert_eq!(components::find(&c.id).unwrap().id, c.id);
        assert!(components::KINDS.contains(&c.kind()));
        if c.accuracy != gp_kernel::devices::Accuracy::OfficialDrawing {
            assert!(!c.notes.is_empty(), "{} is uncertain and does not say what", c.id);
        }
    }
    for id in [
        "bearing-623", "bearing-624", "bearing-625", "bearing-626", "bearing-608", "bearing-688", "bearing-mr105", "bearing-f623", "bearing-f608", "bearing-6000", "bearing-6001", "bearing-6002", "bearing-6200", "bearing-6201", "bearing-6202",
        "linear-lm3uu", "linear-lm12uu", "stepper-nema14-36", "stepper-nema17-40", "stepper-nema23-56", "gearmotor-n20", "gearmotor-tt", "servo-sg90", "servo-mg90s", "servo-mg996r", "shaft-8", "shaft-5-d", "leadscrew-t8", "leadnut-t8", "profile-2020", "profile-2040", "profile-3030", "profile-4040",
    ] {
        assert!(components::by_id(id).is_some(), "{id}");
    }
}

/// ISO 15 boundary dimensions, bore × outside × width.
#[test]
fn bearings_have_the_standard_sizes() {
    for (name, d, big, b) in [
        ("623", 3.0, 10.0, 4.0), ("624", 4.0, 13.0, 5.0), ("625", 5.0, 16.0, 5.0), ("626", 6.0, 19.0, 6.0), ("608", 8.0, 22.0, 7.0), ("688", 8.0, 16.0, 5.0), ("MR105", 5.0, 10.0, 4.0),
        ("6000", 10.0, 26.0, 8.0), ("6001", 12.0, 28.0, 8.0), ("6002", 15.0, 32.0, 9.0), ("6200", 10.0, 30.0, 9.0), ("6201", 12.0, 32.0, 10.0), ("6202", 15.0, 35.0, 11.0),
    ] {
        let c = components::find(name).unwrap();
        let Geometry::Bearing { bore, outer, width, .. } = c.geometry else { panic!("{name}") };
        assert_eq!((bore, outer, width), (d, big, b), "{name}");
        let (lo, hi) = c.solid(0.0).unwrap().bounds();
        close(hi.x - lo.x, big, 0.01);
        close(hi.z - lo.z, b, 1e-6);
        // The shoulder holds the outer ring and stays off the inner one.
        let open = components::shoulder_opening(bore, outer);
        assert!(open > d + 0.5 * (big - d) && open <= big - 2.0, "{name}: {open}");
    }
}

#[test]
fn every_component_builds_closed_and_as_large_as_it_says() {
    for c in components::library() {
        let length = 60.0;
        let solid = c.solid(length).unwrap_or_else(|e| panic!("{}: {e}", c.id));
        assert_eq!(solid.pieces().len(), 1, "{}", c.id);
        assert!(solid.mesh().report().is_printable(), "{}", c.id);
        let (lo, hi) = solid.bounds();
        let size = hi - lo;
        match &c.geometry {
            Geometry::Stepper { frame, length, boss, shaft, .. } => {
                close(size.x, *frame, 0.01);
                close(-lo.z, *length, 0.01);
                close(hi.z, shaft.length.max(boss.height), 0.01);
            }
            Geometry::GearMotorN20 { .. } => close(size.z, 9.0 + 15.4 + 0.8 + 10.0, 0.05),
            Geometry::GearMotorTt { length, tab, .. } => close(size.x, length + tab, 0.05),
            Geometry::Servo { tabs, width, .. } => {
                close(size.x, *tabs, 0.01);
                close(size.y, *width, 0.01);
            }
            Geometry::Profile { width, depth, area, .. } => {
                close(size.x, *width, 0.01);
                close(size.y, *depth, 0.01);
                assert!((solid.volume() / length / area - 1.0).abs() < 0.03, "{}: {} mm², the catalogue says {area}", c.id, solid.volume() / length);
            }
            Geometry::Shaft { diameter, flat } if *flat == 0.0 => close(solid.volume(), PI * diameter * diameter / 4.0 * length, solid.volume() * 0.02),
            Geometry::MagnetBlock { width, depth, height } => close(solid.volume(), width * depth * height, 0.01),
            _ => {}
        }
    }
}

/// Second moments from the makers' catalogue, mm⁴.
#[test]
fn profiles_are_as_stiff_as_the_catalogue_says() {
    for (name, ix, iy) in [("2020", 0.742e4, 0.742e4), ("2040", 5.13e4, 1.358e4), ("3030", 2.83e4, 2.83e4), ("4040", 10.4e4, 10.4e4)] {
        let solid = components::find(name).unwrap().solid(50.0).unwrap();
        let s = materials::section_properties(&solid, Axis::Z, 25.0).unwrap();
        assert!((s.ixx / ix - 1.0).abs() < 0.08, "{name}: {} against {ix}", s.ixx);
        assert!((s.iyy / iy - 1.0).abs() < 0.08, "{name}: {} against {iy}", s.iyy);
    }
}

#[test]
fn components_are_found_by_what_people_type() {
    let first = |q: &str| components::search(q).first().map(|c| c.id.as_str()).unwrap_or("");
    assert_eq!(first("608"), "bearing-608");
    assert_eq!(first("608-2RS"), "bearing-608");
    assert_eq!(first("skate bearing"), "bearing-608");
    assert_eq!(first("подшипник 608"), "bearing-608");
    assert!(first("nema 17").starts_with("stepper-nema17"));
    assert!(first("шаговый двигатель").starts_with("stepper"));
    assert_eq!(first("lm8uu"), "linear-lm8uu");
    assert_eq!(first("sg90"), "servo-sg90");
    assert!(first("сервопривод").starts_with("servo"));
    assert!(first("магнит 10x3").starts_with("magnet-disc-10x3"));
    assert_eq!(first("2020"), "profile-2020");
    assert!(components::search("skate").iter().all(|c| c.kind() == "bearing"));
    assert!(components::search("qwertz").is_empty());
}

#[test]
fn bought_parts_are_listed_to_buy_and_never_printed() {
    let mut s = session();
    assert!(s.call("parts_list", &json!({})).is_err());
    for c in components::library() {
        s.call("add_component", &json!({"component": c.id})).unwrap_or_else(|e| panic!("{}: {e}", c.id));
    }
    s.call("add_component", &json!({"component": "608"})).unwrap();
    s.call("add_component", &json!({"component": "shaft-8", "length": 120})).unwrap();
    s.call("add_device", &json!({"device": "raspberry-pi-5"})).unwrap();
    let list = s.call("parts_list", &json!({})).unwrap();
    assert_eq!(list["parts"].as_array().unwrap().len(), 0);
    let buy = list["to_buy"].as_array().unwrap();
    let row = |n: &str| buy.iter().find(|r| r["name"] == n).unwrap_or_else(|| panic!("{n}"));
    assert_eq!(row("608")["count"], 2);
    assert_eq!(row("Ø8 × 120")["count"], 1);
    assert_eq!(row("Ø8 × 100")["count"], 1);
    assert_eq!(buy.len(), components::library().len() + 2);
    let path = std::env::temp_dir().join(format!("mw-parts-{}.stl", std::process::id()));
    let args = json!({"path": path.to_string_lossy()});
    assert!(s.call("export", &args).is_err(), "nothing here can be printed");
    let b = id(&s.call("add_box", &json!({"width": 10, "depth": 10, "height": 10})).unwrap());
    s.call("export", &args).unwrap();
    let size = std::fs::metadata(&path).unwrap().len();
    let _ = std::fs::remove_file(&path);
    assert_eq!(size, 84 + 12 * 50, "only the box is in the file");
    assert_eq!(s.call("parts_list", &json!({})).unwrap()["parts"][0]["id"], b);
}

#[test]
fn a_project_keeps_its_components_and_unknown_ones_do_not_stop_it() {
    let mut s = session();
    let a = id(&s.call("add_component", &json!({"component": "shaft-8", "length": 123.5})).unwrap());
    let doc = Document::from_json(&s.doc.to_json().unwrap()).unwrap();
    assert_eq!(doc.part(a).unwrap().shape, Shape::Device("shaft-8@123.5".into()));
    let (_, hi) = build(&doc.part(a).unwrap().shape, &Fill::Solid, &NoFonts).unwrap().bounds();
    close(hi.z, 123.5, 1e-9);
    for wrong in ["shaft-8@nonsense", "shaft-8@-4", "shaft-8@1e9", "no-such-thing@5"] {
        let _ = build(&Shape::Device(wrong.into()), &Fill::Solid, &NoFonts);
    }
    // Boards from before keep their names.
    for old in ["nema17-face", "sg90-servo"] {
        assert!(components::resolve(old).is_none());
        build(&Shape::Device(old.into()), &Fill::Solid, &NoFonts).unwrap();
    }
    let part = s.doc.part_mut(a).unwrap();
    components::set_length(part, 80.0).unwrap();
    assert_eq!(part.name, "Ø8 × 80");
    assert!(components::set_length(part, LENGTHS[1] + 1.0).is_err());
    for old in ["{\"component\": \"608\", \"mount\": \"sideways\"}", "{\"component\": \"609\"}", "{\"component\": \"shaft-8\", \"length\": 0}"] {
        assert!(s.call("add_component", &serde_json::from_str(old).unwrap()).is_err());
    }
}

/// A block with a component seated in its top, 40 mm thick, middle at 0.
fn seated(component: &str, extra: Value) -> (Session, Id, Id, Value) {
    let mut s = session();
    let body = id(&s.call("add_box", &json!({"width": 80, "depth": 80, "height": 40})).unwrap());
    let c = id(&s.call("add_component", &json!({"component": component, "mount": "face", "position": [0, 0, 40], "direction": [0, 0, -1], "length": 15})).unwrap());
    let mut args = json!({"component": c, "target": body});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    let out = s.call("cut_seat", &args).unwrap_or_else(|e| panic!("{component}: {e}"));
    (s, body, c, out)
}

#[test]
fn every_seat_leaves_the_promised_gap() {
    for c in components::library() {
        let (s, body, comp, out) = seated(&c.id, json!({}));
        let gap = out["gap_per_side"].as_f64().unwrap();
        let (part, bought) = (world(&s, body), world(&s, comp));
        assert!(part.mesh().report().is_printable(), "{}", c.id);
        assert_eq!(part.pieces().len(), 1, "{}", c.id);
        let shared = part.intersection_opt(&bought).map_or(0.0, |x| x.volume());
        assert!(shared < 1e-3, "{}: {shared} mm³ in each other", c.id);
        // Grown by a little less than the gap it still fits sideways: seen
        // on a slice of the component taken well inside the part.
        if let (Some(d), true) = (components::around(&Shape::Device(c.key(15.0))), matches!(c.kind(), "bearing" | "linear_bearing" | "magnet")) {
            let h = bought.bounds().1.z.min(40.0) - bought.bounds().0.z;
            let z = 40.0 - h * 0.5;
            let hole = |by: f64| inside_rod(&part, 0.0, 0.0, d + 2.0 * by, z - 0.2, z + 0.2);
            assert!(hole(gap - 0.01) < 1e-3, "{}: tighter than {gap}", c.id);
            assert!(hole(gap + 0.06) > 1e-3, "{}: roomier than {gap}", c.id);
        }
        // Nothing far from the component was touched.
        let reach = 78.0;
        let ring = part.volume() - inside_rod(&part, 0.0, 0.0, reach, 0.0, 40.0);
        let whole = build(&Shape::Box { size: [80.0, 80.0, 40.0] }, &Fill::Solid, &NoFonts).unwrap();
        close(ring, whole.volume() - inside_rod(&whole, 0.0, 0.0, reach, 0.0, 40.0), 1e-3);
    }
}

#[test]
fn a_bearing_seat_has_a_shoulder_and_room_for_the_shaft() {
    let (s, body, _, out) = seated("608", json!({"clearance": 0.05}));
    let part = world(&s, body);
    assert_eq!(out["sizes_mm"]["pocket"], 22.1);
    // Pocket 7 mm deep, then a hole of 18.64 mm right through.
    let open = components::shoulder_opening(8.0, 22.0);
    close(open, 18.64, 1e-9);
    let gone = 80.0 * 80.0 * 40.0 - part.volume();
    close(gone, PI * 11.05f64.powi(2) * 7.0 + PI * (open / 2.0).powi(2) * 33.0, 12.0);
    assert!(inside_rod(&part, 0.0, 0.0, open - 0.02, 0.0, 40.0) < 1e-3);
    // The shoulder is there: material under the outer ring.
    assert!(inside_rod(&part, 0.0, 0.0, 22.0, 30.0, 33.0) > 100.0);
}

#[test]
fn a_far_wall_stays_whole() {
    let mut s = session();
    let body = id(&s.call("add_box_with_lid", &json!({"width": 80, "depth": 80, "height": 60, "wall": 3})).unwrap()["parts"][0]);
    // A motor screwed to one side wall from inside.
    let m = id(&s.call("add_component", &json!({"component": "gearmotor-n20", "mount": "face", "position": [37, 0, 30], "direction": [1, 0, 0]})).unwrap());
    let before = world(&s, body);
    s.call("cut_seat", &json!({"component": m, "target": body})).unwrap();
    let after = world(&s, body);
    let half = |b: &Solid, left: bool| {
        let (l, r) = b.split(DVec3::X, 0.0);
        if left { l } else { r }.unwrap().volume()
    };
    let (a, b) = (half(&before, true) - half(&after, true), half(&before, false) - half(&after, false));
    assert!((a.abs() < 1e-6) != (b.abs() < 1e-6), "one side is cut and the other is not: {a} {b}");
    // Shaft and boss hole and two screw holes through 3 mm.
    let gap = 2.0 * after.volume();
    assert!(gap > 0.0);
    assert!(a.max(b) < 3.0 * (PI * 2.6f64.powi(2) + 2.0 * PI * 1.0) && a.max(b) > 3.0 * PI * 4.0);
}

#[test]
fn a_motor_plate_has_its_holes_where_the_motor_has_them() {
    for (motor, spacing, screw, boss) in [("stepper-nema17-40", 31.0, MetricSize::M3, 22.0), ("stepper-nema14-36", 26.0, MetricSize::M3, 22.0), ("stepper-nema23-56", 47.1, MetricSize::M5, 38.1)] {
        let mut s = session();
        let plate = id(&s.call("add_box", &json!({"width": 70, "depth": 70, "height": 5})).unwrap());
        let m = id(&s.call("add_component", &json!({"component": motor, "mount": "face", "position": [0, 0, 0], "direction": [0, 0, 1]})).unwrap());
        s.call("cut_seat", &json!({"component": m, "target": plate, "clearance": 0.2})).unwrap();
        let part = world(&s, plate);
        let hole = info(screw).clearance_normal;
        for (x, y) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
            assert!(inside_rod(&part, x * spacing / 2.0, y * spacing / 2.0, hole - 0.01, 0.0, 5.0) < 1e-3);
            assert!(inside_rod(&part, x * spacing / 2.0, y * spacing / 2.0, hole + 0.2, 0.0, 5.0) > 0.1);
        }
        let want = 70.0 * 70.0 * 5.0 - 5.0 * PI / 4.0 * ((boss + 0.4) * (boss + 0.4) + 4.0 * hole * hole);
        close(part.volume(), want, 8.0);
    }
}

#[test]
fn a_nut_trap_opens_on_the_nearer_side() {
    let mut s = session();
    let body = id(&s.call("add_box", &json!({"width": 30, "depth": 30, "height": 20})).unwrap());
    let nut = id(&s.call("add_fastener", &json!({"kind": "nut", "size": "M4", "position": [0, 0, 14]})).unwrap());
    let out = s.call("cut_seat", &json!({"component": nut, "target": body, "clearance": 0.1})).unwrap();
    assert_eq!(out["kind"], "nut");
    let part = world(&s, body);
    let i = info(MetricSize::M4);
    let across = i.nut_across_flats + 0.2;
    let want = 30.0 * 30.0 * 20.0 - 0.75f64.sqrt() * across * across * 6.0 - PI / 4.0 * i.clearance_normal.powi(2) * 14.0;
    close(part.volume(), want, 3.0);
    assert!(part.intersection_opt(&world(&s, nut)).is_none_or(|v| v.volume() < 1e-3), "the corners of nut and trap agree");
    let bolt = id(&s.call("add_fastener", &json!({"kind": "bolt", "size": "M4", "length": 10})).unwrap());
    assert!(s.call("cut_seat", &json!({"component": bolt, "target": body})).is_err());
}

#[test]
fn a_linear_bearing_housing_can_be_slit() {
    let mut s = session();
    let block = |s: &mut Session, w: f64| id(&s.call("add_box", &json!({"width": 40, "depth": w, "height": 30})).unwrap());
    let body = block(&mut s, 25.0);
    let c = id(&s.call("add_component", &json!({"component": "lm8uu", "mount": "face", "position": [0, 0, 30]})).unwrap());
    s.call("cut_seat", &json!({"component": c, "target": body, "slit": true})).unwrap();
    let part = world(&s, body);
    assert_eq!(part.pieces().len(), 1);
    // One of the two walls beside the bearing is open right through.
    let open = [1.0, -1.0].iter().filter(|y| inside_rod(&part, 0.0, *y * 11.0, 1.8, 0.0, 30.0) < 1e-6).count();
    assert_eq!(open, 1);
    let wide = block(&mut s, 80.0);
    assert!(s.call("cut_seat", &json!({"component": c, "target": wide, "slit": true})).unwrap_err().to_string().contains("slit"));
}

#[test]
fn a_seat_says_what_is_wrong() {
    let mut s = session();
    let body = id(&s.call("add_box", &json!({"width": 30, "depth": 30, "height": 20})).unwrap());
    let far = id(&s.call("add_component", &json!({"component": "608", "position": [200, 0, 0]})).unwrap());
    for args in [json!({"component": far, "target": body}), json!({"component": body, "target": body}), json!({"component": body, "target": far}), json!({"component": far, "target": far})] {
        assert!(s.call("cut_seat", &args).is_err(), "{args}");
    }
    let count = s.doc.parts.len();
    assert!(s.call("add_component", &json!({"component": "608", "position": [0, 300, 0], "seat": true, "body": body})).is_err());
    assert!(s.call("add_component", &json!({"component": "608", "seat": true})).is_err());
    assert_eq!(s.doc.parts.len(), count, "a refused seat leaves no component behind");
}

#[test]
fn seats_and_shaft_holes_follow_the_printer() {
    let mut s = session();
    let body = id(&s.call("add_box", &json!({"width": 40, "depth": 40, "height": 20})).unwrap());
    let c = id(&s.call("add_component", &json!({"component": "608", "mount": "face", "position": [0, 0, 20], "body": body, "seat": true})).unwrap());
    let p = id(&s.call("add_pulley", &json!({"position": [60, 0, 0]})).unwrap());
    let k = id(&s.call("add_coupler", &json!({"position": [90, 0, 0]})).unwrap());
    let report = s.call("fit_report", &json!({})).unwrap();
    let find = |r: &Value, part: Id| r["places"].as_array().unwrap().iter().find(|x| x["parts"][0] == part).unwrap().clone();
    for part in [body, p, k] {
        let r = find(&report, part);
        assert_eq!((r["state"].as_str(), r["adjustable"].as_bool()), (Some("suits"), Some(true)), "{r}");
    }
    assert_eq!(find(&report, body)["inside_mm"], 22.0);
    let before: Vec<f64> = [body, p, k].iter().map(|i| world(&s, *i).volume()).collect();
    // A coarser nozzle needs more room, and gets it.
    s.printer.nozzle = 0.8;
    s.call("apply_fits", &json!({})).unwrap();
    for (i, part) in [body, p, k].iter().enumerate() {
        let now = world(&s, *part);
        assert!(now.volume() < before[i] - 1.0, "part {part} got no more room");
        assert!(now.mesh().report().is_printable());
    }
    assert!(world(&s, body).intersection_opt(&world(&s, c)).is_none());
    let place = find(&s.call("fit_report", &json!({})).unwrap(), p)["place"].clone();
    s.call("apply_fits", &json!({"places": [place], "shaft": 6, "fit": "snug"})).unwrap();
    assert!(inside_rod(&world(&s, p), 0.0 + 60.0, 0.0, 6.0, 0.0, 5.0) < 1e-3, "the pulley takes the thicker shaft");
}

#[test]
fn a_gt2_pulley_has_the_sizes_of_the_belt_maker() {
    // Pitch and outside diameter from the maker's chart, mm.
    for (teeth, pitch, outside) in [(16u32, 10.19, 9.68), (20, 12.73, 12.22), (60, 38.20, 37.69), (88, 56.02, 55.51)] {
        close(printed::pitch_diameter(teeth, 2.0), pitch, 0.01);
        close(2.0 * gp_kernel::drives::pulley_radius(&gp_kernel::drives::GT2, teeth), outside, 0.01);
    }
    let mut s = session();
    let v = s.call("add_pulley", &json!({"teeth": 20, "flanges": false, "hub": 0, "belt_width": 6, "ease": 0})).unwrap();
    let solid = world(&s, id(&v));
    let (lo, hi) = solid.bounds();
    close(hi.z - lo.z, 7.0, 1e-6);
    assert!(hi.x - lo.x <= 12.23 && hi.x - lo.x > 12.0);
    // Twenty grooves, seen on a circle just under the rim.
    let r = 12.22 / 2.0 - 0.4;
    let hits: Vec<bool> = (0..2000).map(|i| {
        let a = PI * 2.0 * f64::from(i) / 2000.0;
        let p = DVec3::new(r * a.cos(), r * a.sin(), 3.5);
        solid.ray_cast(p, p + DVec3::Z * 100.0).is_some_and(|h| h.1.z > 0.0)
    }).collect();
    assert_eq!((0..hits.len()).filter(|i| hits[*i] && !hits[(i + 1) % hits.len()]).count(), 20);
    // The belt's tooth, 0.75 mm high with a 0.555 mm tip, lies in a groove.
    let tooth = |r: f64| inside_rod(&solid, 0.0, 12.22 / 2.0 - 0.75 + 0.555, r, 0.0, 7.0);
    assert!(tooth(1.08) < 0.05, "{}", tooth(1.08));
}

#[test]
fn belts_are_as_long_as_two_circles_and_two_straights() {
    let b = printed::belt(20, 20, 100.0, 2.0).unwrap();
    close(b.length, 240.0, 1e-9);
    assert_eq!((b.teeth, b.in_mesh), (120, 10.0));
    close(b.centre, 100.0, 1e-6);
    // By hand: PD 12.732 and 38.197, C 100: 2C + π(D+d)/2 + (D−d)²/4C.
    let b = printed::belt(20, 60, 100.0, 2.0).unwrap();
    close(b.length, 200.0 + 80.0 + (38.197f64 - 12.732).powi(2) / 400.0, 0.02);
    close(printed::open_belt(12.732395, 38.197186, b.centre), f64::from(b.teeth) * 2.0, 1e-3);
    close(b.ratio, 1.0 / 3.0, 1e-12);
    assert!(b.in_mesh < 10.0 && b.in_mesh > 8.0);
    assert!(printed::belt(20, 60, 20.0, 2.0).is_err());
    assert!(printed::belt(4, 60, 100.0, 2.0).is_err());
}

#[test]
fn printed_parts_build_and_print() {
    let mut s = session();
    let calls = [
        ("add_pulley", json!({})), ("add_pulley", json!({"teeth": 16, "bore": 4})), ("add_pulley", json!({"teeth": 80, "bore": 8, "bore_kind": "d", "belt_width": 10})),
        ("add_pulley", json!({"kind": "v", "diameter": 60, "belt_width": 10, "bore": 8})), ("add_pulley", json!({"kind": "round", "belt_width": 4})),
        ("add_knob", json!({})), ("add_knob", json!({"grips": 0})), ("add_knob", json!({"hold": "shaft", "bore_kind": "d", "grips": 24})), ("add_knob", json!({"hold": "shaft"})),
        ("add_shaft_collar", json!({})), ("add_shaft_collar", json!({"kind": "set_screw"})), ("add_coupler", json!({})), ("add_coupler", json!({"kind": "flexible"})), ("add_coupler", json!({"bore_kind": "d"})),
        ("add_hub", json!({})), ("add_foot", json!({})), ("add_handle", json!({})), ("add_cable_clip", json!({})), ("add_cable_clip", json!({"cable": 20, "wall": 3})),
        ("add_corner_bracket", json!({})), ("add_corner_bracket", json!({"profile": "3030"})), ("add_corner_bracket", json!({"profile": "4040"})), ("add_truss_plate", json!({})), ("add_truss_plate", json!({"bays": 9, "length": 300, "bar": 5})),
    ];
    for (tool, args) in calls {
        let v = s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"));
        let solid = world(&s, id(&v));
        assert_eq!(solid.pieces().len(), 1, "{tool} {args}");
        let r = solid.mesh().report();
        assert!(r.is_printable(), "{tool} {args}: {r:?}");
        close(solid.bounds().0.z, 0.0, 1e-6);
        // The shaft goes in.
        let bore = args["bore"].as_f64().unwrap_or(match tool { "add_pulley" => 5.0, "add_shaft_collar" | "add_hub" => 8.0, _ => 0.0 });
        if bore > 0.0 && args["bore_kind"] != "d" {
            assert!(inside_rod(&solid, 0.0, 0.0, bore, -1.0, 100.0) < 1e-3, "{tool} {args}");
        }
    }
    for (tool, args) in [
        ("add_pulley", json!({"teeth": 12, "bore": 8})), ("add_pulley", json!({"kind": "chain"})), ("add_pulley", json!({"hub": 2})), ("add_pulley", json!({"clearance": 9})), ("add_knob", json!({"diameter": 10})), ("add_shaft_collar", json!({"outer": 9})),
        ("add_coupler", json!({"length": 10})), ("add_hub", json!({"flange": 20})), ("add_hub", json!({"screws": 12})), ("add_foot", json!({"height": 5})), ("add_handle", json!({"height": 10})), ("add_cable_clip", json!({"width": 4})), ("add_corner_bracket", json!({"thickness": 15})), ("add_truss_plate", json!({"bar": 12})),
    ] {
        assert!(s.call(tool, &args).is_err(), "{tool} {args}");
    }
}

#[test]
fn sections_agree_with_the_formulas() {
    let (h, w, t) = (20.0f64, 15.0f64, 3.0f64);
    let rect = |b: f64, h: f64| b * h.powi(3) / 12.0;
    let web = h - 2.0 * t;
    // Area, then the moment that resists a load from above.
    let i_beam = (2.0 * w * t + web * t, rect(w, h) - rect(w - t, web));
    let boxed = (w * h - (w - 2.0 * t) * web, rect(w, h) - rect(w - 2.0 * t, web));
    let tube = (PI / 4.0 * (w * w - (w - 2.0 * t).powi(2)), PI / 64.0 * (w.powi(4) - (w - 2.0 * t).powi(4)));
    // Two rectangles, the moment about their common centroid.
    let two = |(a1, y1, i1): (f64, f64, f64), (a2, y2, i2): (f64, f64, f64)| {
        let y = (a1 * y1 + a2 * y2) / (a1 + a2);
        (a1 + a2, i1 + a1 * (y1 - y).powi(2) + i2 + a2 * (y2 - y).powi(2))
    };
    let tee = two((w * t, h - t / 2.0, rect(w, t)), (t * (h - t), (h - t) / 2.0, rect(t, h - t)));
    let ell = two((w * t, t / 2.0, rect(w, t)), (t * (h - t), t + (h - t) / 2.0, rect(t, h - t)));
    let channel = two((w * t, t / 2.0, rect(w, t)), (2.0 * t * (h - t), t + (h - t) / 2.0, rect(2.0 * t, h - t)));
    let mut s = session();
    for (name, want) in [("i", i_beam), ("box", boxed), ("round_tube", tube), ("t", tee), ("l", ell), ("u", channel), ("solid", (w * h, rect(w, h)))] {
        let v = s.call("add_beam", &json!({"section": name, "height": h, "width": w, "wall": t, "length": 150, "load": 20, "material": "pla"})).unwrap();
        let n = |k: &str| v[k].as_f64().unwrap_or_else(|| panic!("{name} {k}"));
        close(n("area_mm2"), want.0, want.0 * 0.005 + 0.01);
        close(n("ixx_mm4"), want.1, want.1 * 0.01 + 0.01);
        let pla = materials::find("pla").unwrap();
        close(n("weight_kg_per_m"), want.0 * pla.density_g_cm3 / 1000.0, 0.003);
        // F L³ / 48 E I in the middle.
        close(n("deflection_mm"), 20.0 * 150f64.powi(3) / (48.0 * pla.tensile_modulus_mpa * want.1), 0.02);
        let (lo, hi) = world(&s, id(&v)).bounds();
        close(hi.x - lo.x, 150.0, 1e-6);
        close(lo.z, 0.0, 1e-6);
        close(hi.z, if name == "round_tube" { w } else { h }, 0.02);
        // The load it says it carries leaves the asked margin.
        let again = s.call("add_beam", &json!({"section": name, "height": h, "width": w, "wall": t, "length": 150, "load": n("carries_n"), "material": "pla"})).unwrap();
        close(again["safety_factor"].as_f64().unwrap(), n("target_safety_factor"), 0.02);
    }
    let v = s.call("add_beam", &json!({"support": "one_end", "section": "solid", "height": 10, "width": 10, "length": 100, "load": 5})).unwrap();
    let pla = materials::find("pla").unwrap();
    close(v["deflection_mm"].as_f64().unwrap(), 5.0 * 1e6 / (3.0 * pla.tensile_modulus_mpa * 1e4 / 12.0), 0.02);
    assert!(s.call("add_beam", &json!({"wall": 8})).is_err());
    assert!(s.call("add_beam", &json!({"section": "z"})).is_err());
}

#[test]
fn gussets_fill_the_corner_they_are_given() {
    let mut s = session();
    let v = s.call("add_gusset", &json!({"length": 20, "height": 10, "thickness": 3, "count": 2, "spacing": 15})).unwrap();
    close(world(&s, id(&v)).volume(), 2.0 * 3.0 * 100.0, 1e-6);
    let v = s.call("add_gusset", &json!({"length": 20, "height": 20, "thickness": 4, "kind": "curved"})).unwrap();
    // The corner of a square less a quarter circle.
    close(world(&s, id(&v)).volume(), 4.0 * 400.0 * (1.0 - PI / 4.0), 6.0);
    // An angle of two plates, turned and moved: the gusset joins them.
    let ell = id(&s.call("add_beam", &json!({"section": "l", "height": 40, "width": 40, "wall": 4, "length": 60, "position": [0, 0, 5]})).unwrap());
    let out = s.call("add_gusset", &json!({"body": ell, "first": [3, 5, 9], "first_way": [0, 0, 1], "second": [3, -16, 25], "second_way": [0, 1, 0], "length": 15, "height": 15, "thickness": 3})).unwrap();
    let after = world(&s, ell);
    close(out["added_mm3"].as_f64().unwrap(), 3.0 * 15.0 * 15.0 / 2.0, 0.1);
    assert_eq!(after.pieces().len(), 1);
    assert!(after.mesh().report().is_printable());
    // It stands between the two clicks, 3 mm thick around x = 3.
    let at = |x: f64| inside_rod(&after, x, -14.0, 0.5, 9.5, 20.0) > 1.0;
    assert_eq!([1.0, 2.0, 3.0, 4.0, 5.0].map(at), [false, true, true, true, false]);
    // Faces that do not meet, and an outer corner.
    assert!(s.call("add_gusset", &json!({"first_way": [0, 0, 1], "second_way": [0, 0, -1]})).is_err());
    assert!(s.call("add_gusset", &json!({"first": [-10, 0, 0], "second": [0, 0, -10]})).is_err());
    assert!(s.call("add_gusset", &json!({"count": 3, "spacing": 1})).is_err());
}

#[test]
fn a_pattern_keeps_edges_holes_and_posts() {
    for (pattern, turn) in [("isogrid", [0, 0, 0]), ("hexagon", [0, 0, 0]), ("isogrid", [90, 0, 0]), ("hexagon", [0, 90, 0])] {
        let mut s = session();
        let plate = id(&s.call("add_box", &json!({"width": 100, "depth": 60, "height": 4})).unwrap());
        let post = id(&s.call("add_cylinder", &json!({"diameter": 12, "height": 12, "position": [-25, 0, 0]})).unwrap());
        let plate = id(&s.call("combine", &json!({"ids": [plate, post], "operation": "join"})).unwrap());
        let hole = id(&s.call("add_cylinder", &json!({"diameter": 10, "height": 12, "position": [25, 0, -1]})).unwrap());
        let plate = id(&s.call("combine", &json!({"ids": [plate, hole], "operation": "cut"})).unwrap());
        s.doc.part_mut(plate).unwrap().transform.rot_deg = turn.map(f64::from);
        let local = |s: &Session| build(&s.doc.part(plate).unwrap().shape, &Fill::Solid, &NoFonts).unwrap();
        let before = local(&s);
        let v = s.call("cut_pattern", &json!({"body": plate, "pattern": pattern, "cell": 10, "rib": 2, "edge": 4})).unwrap();
        let after = local(&s);
        assert!(after.mesh().report().is_printable());
        assert_eq!(after.pieces().len(), 1);
        let gone = 100.0 * (1.0 - after.volume() / before.volume());
        close(v["lighter_percent"].as_f64().unwrap(), gone, 0.01);
        assert!(gone > 25.0, "{pattern}: only {gone} % lighter");
        let taken = before.boolean(&after, BoolOp::Subtract).unwrap();
        // The middle of the plate is off by where the group rests, so look
        // for the post and the hole by what they are.
        let (lo, hi) = taken.bounds();
        let (a, b) = before.bounds();
        assert!(lo.x >= a.x + 4.0 - 1e-6 && hi.x <= b.x - 4.0 + 1e-6 && lo.y >= a.y + 4.0 - 1e-6 && hi.y <= b.y - 4.0 + 1e-6);
        let mid = (a + b) / 2.0;
        assert!(inside_rod(&taken, mid.x - 25.0, mid.y, 2.0 * (6.0 + 3.9), a.z - 1.0, b.z + 1.0) < 1e-3, "around the post");
        assert!(inside_rod(&taken, mid.x + 25.0, mid.y, 2.0 * (5.0 + 3.9), a.z - 1.0, b.z + 1.0) < 1e-3, "around the hole");
    }
    let mut s = session();
    let ball = id(&s.call("add_sphere", &json!({"diameter": 40})).unwrap());
    let small = id(&s.call("add_box", &json!({"width": 10, "depth": 10, "height": 2})).unwrap());
    assert!(s.call("cut_pattern", &json!({"body": ball})).is_err());
    assert!(s.call("cut_pattern", &json!({"body": small})).is_err());
}

#[test]
fn seats_work_whatever_way_the_parts_stand() {
    let mut s = session();
    let body = id(&s.call("add_box", &json!({"width": 50, "depth": 30, "height": 50, "position": [10, 20, 5]})).unwrap());
    // Into the front wall, along +Y.
    let c = id(&s.call("add_component", &json!({"component": "lm8uu", "mount": "face", "position": [10, 5, 30], "direction": [0, 1, 0]})).unwrap());
    s.call("cut_seat", &json!({"component": c, "target": body})).unwrap();
    let (part, bought) = (world(&s, body), world(&s, c));
    assert!(part.intersection_opt(&bought).is_none());
    let (lo, hi) = bought.bounds();
    close(lo.y, 5.0, 1e-6);
    close(hi.y, 29.0, 1e-6);
    let through = DMat4::from_translation(DVec3::new(10.0, 4.0, 30.0)) * DMat4::from_rotation_x(-PI / 2.0);
    let rod = build(&Shape::Cylinder { radius: 5.0, top_radius: 5.0, height: 40.0, segments: 48 }, &Fill::Solid, &NoFonts).unwrap().transformed(&through);
    assert!(part.intersection_opt(&rod).is_none_or(|v| v.volume() < 1e-3), "the rod passes right through");
    assert!(structure::SECTIONS.len() == 7);
}

#[test]
fn printed_parts_have_no_thin_walls_as_they_open() {
    // The teeth of a GT2 pulley are left out: the belt makes them that thin.
    let v = json!({"kind": "flexible", "bore_1": 5, "bore_2": 8});
    let w = json!({"kind": "flexible", "bore_1": 8, "bore_2": 5});
    for (tool, args) in [
        ("add_pulley", json!({"kind": "v"})), ("add_pulley", json!({"kind": "round"})), ("add_knob", json!({})), ("add_shaft_collar", json!({})), ("add_coupler", json!({})), ("add_coupler", v), ("add_coupler", w), ("add_hub", json!({})),
        ("add_foot", json!({})), ("add_handle", json!({})), ("add_cable_clip", json!({})), ("add_corner_bracket", json!({})), ("add_beam", json!({})), ("add_truss_plate", json!({})),
    ] {
        let mut s = session();
        s.call(tool, &args).unwrap();
        let thin = s.call("check_thin_walls", &json!({})).unwrap();
        assert_eq!(thin["thin_parts"], 0, "{tool} {args}: {thin}");
    }
}

#[test]
fn shaft_holes_of_every_shape_let_their_shaft_in_and_hold_it() {
    use gp_kernel::shaft_bore::{BoreShape, Shaft};
    // The flat faces +Y, where the set screw comes in.
    let turn = DMat4::from_rotation_z(std::f64::consts::FRAC_PI_2);
    for shape in BoreShape::ALL {
        for (tool, usual, extra) in [("add_pulley", "bore", json!({"teeth": 40})), ("add_knob", "bore", json!({"hold": "shaft"})), ("add_shaft_collar", "bore", json!({"kind": "set_screw"})), ("add_hub", "bore", json!({})), ("add_coupler", "bore_1", json!({"bore_2": 6}))] {
            let mut args = extra.clone();
            args[usual] = json!(6.0);
            args["bore_kind"] = json!(shape.name());
            args["clearance"] = json!(0.2);
            let mut s = session();
            let v = s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"));
            let part = world(&s, id(&v));
            let shaft = |clearance: f64| {
                let flat = (shape == BoreShape::D).then_some(5.5);
                let block = build(&Shape::Box { size: [30.0, 30.0, 3.0] }, &Fill::Solid, &NoFonts).unwrap();
                let holed = Shaft { shape, flat, clearance }.cut(&block, 6.0, &DMat4::from_translation(DVec3::new(0.0, 0.0, -1.0)), 9.0).unwrap();
                block.boolean(&holed, BoolOp::Subtract).unwrap().transformed(&turn)
            };
            let meet = |clearance: f64| part.boolean(&shaft(clearance), BoolOp::Intersect).map_or(0.0, |x| x.volume());
            assert!(meet(0.19) < 1e-3, "{tool} {}: the shaft goes in", shape.name());
            assert!(meet(0.3) > 0.5, "{tool} {}: and no more room than that", shape.name());
        }
    }
    let mut s = session();
    assert!(s.call("add_hub", &json!({"bore_kind": "star"})).is_err());
    assert!(s.call("add_hub", &json!({"bore_kind": "d", "shaft_flat": 3})).is_err());
}

#[test]
fn belts_chains_and_metal_springs_are_bought_too() {
    let mut s = session();
    for x in [0.0, 200.0] {
        s.call("add_belt_drive", &json!({"position": [x, 0, 0]})).unwrap();
    }
    s.call("add_chain_drive", &json!({"position": [0, 200, 0]})).unwrap();
    for shown in [0.0, 15.0] {
        let mut args = json!({"material": "spring-steel", "wire": 1, "diameter": 12, "length": 25, "turns": 6, "position": [0, -100, 0]});
        if shown > 0.0 {
            args["shown_length"] = json!(shown);
        }
        s.call("add_coil_spring", &args).unwrap();
    }
    s.call("add_coil_spring", &json!({"position": [50, -100, 0]})).unwrap();
    let list = s.call("parts_list", &json!({})).unwrap();
    let buy = list["to_buy"].as_array().unwrap();
    assert_eq!(buy.len(), 3, "{buy:#?}");
    assert!(buy[0]["name"].as_str().unwrap().contains("GT2 belt") && buy[0]["count"] == 2, "{}", buy[0]);
    assert!(buy[1]["name"].as_str().unwrap().contains("roller chain") && buy[1]["count"] == 1);
    assert!(buy[2]["spring"]["kind"] == "coil" && buy[2]["count"] == 2 && buy[2]["size"] == "1 × 12 × 25", "{}", buy[2]);
    assert!(list["parts"].as_array().unwrap().iter().any(|p| p["name"].as_str().unwrap().to_lowercase().contains("spring")), "the printed one is printed");
}
