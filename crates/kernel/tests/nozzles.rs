//! Nozzles, branches, couplings and test rings for hoses: closed, in one
//! piece, open from end to end, with the wall that was asked for, and
//! printed without supports where that is promised.

use gp_kernel::api::{Session, hose_barb, hose_branch, hose_coupling, nozzle};
use gp_kernel::extras::walls;
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::mesh::Solid;
use gp_kernel::nozzles::{Made, Side, rings};
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

const STRAIGHT: [&str; 12] = [
    r#"{"hose": 32}"#,
    r#"{"hose": 32, "mouth": "slot", "width": 60, "height": 6}"#,
    r#"{"hose": 35, "side": "into", "mouth": "slot", "width": 90, "height": 10, "wall": 2.4}"#,
    r#"{"hose": 40, "mouth": "oval", "width": 70, "height": 14, "hold": "taper"}"#,
    r#"{"hose": 32, "mouth": "into", "width": 50}"#,
    r#"{"hose": 50, "side": "into", "mouth": "over", "width": 27, "hold": "taper"}"#,
    r#"{"hose": 20, "mouth": "over", "width": 63, "wall": 3}"#,
    r#"{"hose": 38, "hold": "screw", "width": 10, "cuff": 14}"#,
    r#"{"hose": 8, "wall": 1.2, "width": 2, "cuff": 8}"#,
    r#"{"hose": 100, "side": "into", "mouth": "round", "width": 150, "cuff": 40}"#,
    r#"{"hose": 32, "width": 28, "length": 120}"#,
    r#"{"hose": 32, "mouth": "slot", "width": 5, "height": 50, "clearance": 0.4}"#,
];

const BENT: [&str; 6] = [
    r#"{"hose": 32, "mouth": "slot", "width": 60, "height": 8, "bend": 30}"#,
    r#"{"hose": 32, "mouth": "into", "width": 32, "bend": 90, "side": "into"}"#,
    r#"{"hose": 25, "mouth": "over", "width": 40, "bend": 60, "hold": "screw"}"#,
    r#"{"hose": 40, "mouth": "oval", "width": 30, "height": 50, "bend": 45}"#,
    r#"{"hose": 6, "width": 3, "bend": 90, "wall": 1.2, "cuff": 10}"#,
    r#"{"hose": 32, "mouth": "over", "width": 32, "bend": 20}"#,
];

const BRANCHES: [&str; 6] = [
    r#"{"hose": 32}"#,
    r#"{"hose": 50, "side": "into", "out": 32, "hold": "taper"}"#,
    r#"{"hose": 32, "out": 50, "out_side": "into", "angle": 70}"#,
    r#"{"hose": 40, "out": 40, "out_2": 25, "angle": 30, "wall": 3}"#,
    r#"{"hose": 10, "wall": 1.2, "cuff": 10, "angle": 60}"#,
    r#"{"hose": 100, "out": 63, "angle": 50}"#,
];

const COUPLINGS: [&str; 5] = [
    r#"{"hose": 32}"#,
    r#"{"hose": 38, "side": "into", "hold": "taper", "magnets": 8}"#,
    r#"{"hose": 32, "hose_2": 50, "side_2": "into", "magnet": 10, "magnet_height": 5, "wall": 2.4}"#,
    r#"{"hose": 10, "wall": 1.2, "cuff": 12, "magnet": 4, "magnet_height": 1.5, "magnets": 4}"#,
    r#"{"hose": 100, "hose_2": 32, "magnets": 12}"#,
];

const BARBS: [&str; 16] = [
    r#"{"hose": 12}"#,
    r#"{"hose": 5, "wall": 1.2}"#,
    r#"{"hose": 12, "hose_2": 25, "grip": 0.5}"#,
    r#"{"hose": 25, "hose_2": 8, "barbs": 6}"#,
    r#"{"hose": 60, "hose_2": 80, "wall": 3}"#,
    r#"{"hose": 12, "bend": 25}"#,
    r#"{"hose": 12, "bend": 90}"#,
    r#"{"hose": 12, "end": "branch"}"#,
    r#"{"hose": 25, "end": "branch", "hose_2": 12, "hose_3": 19, "angle": 30}"#,
    r#"{"hose": 8, "end": "branch", "hose_2": 12, "angle": 60, "wall": 1.2}"#,
    r#"{"hose": 12, "end": "thread"}"#,
    r#"{"hose": 6, "end": "thread", "thread": "g1", "wall": 1.2}"#,
    r#"{"hose": 19, "end": "thread", "thread": "g1/8", "wall": 1.2}"#,
    r#"{"hose": 19, "end": "thread", "thread": "ght", "wall": 2}"#,
    r#"{"hose": 12, "end": "plug"}"#,
    r#"{"hose": 50, "end": "plug", "barbs": 2}"#,
];

fn args(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// Look at all of them at the same time, and tell everything that is wrong.
fn look(all: &[&'static str], at: fn(&Value) -> Vec<String>) {
    let wrong: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> = all.iter().map(|text| s.spawn(move || at(&args(text)).into_iter().map(|w| format!("{text}: {w}")).collect::<Vec<_>>())).collect();
        all.into_iter().flat_map(|t| t.join().unwrap_or_else(|_| vec!["stopped".into()])).collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn sound(solid: &Solid) -> Vec<String> {
    let mut wrong = Vec::new();
    let report = solid.mesh().report();
    if !report.is_printable() {
        wrong.push(format!("{report:?}"));
    }
    if solid.pieces().len() != 1 {
        wrong.push(format!("in {} pieces", solid.pieces().len()));
    }
    if solid.bounds().0.z.abs() > 1e-6 {
        wrong.push(format!("lowest at {}", solid.bounds().0.z));
    }
    wrong
}

/// Closed, open right through `openings` ends, and as thick as asked.
fn tube(made: &Made, wall: f64, openings: i64) -> Vec<String> {
    let mut wrong = sound(&made.solid);
    if made.bore.pieces().len() != 1 {
        wrong.push(format!("the way through is in {} pieces", made.bore.pieces().len()));
    }
    if made.solid.intersection_opt(&made.bore).is_some_and(|c| c.volume() > 0.01) {
        wrong.push("something stands in the way".into());
    }
    // A ball with a hole right through it has one handle, and each opening
    // more is one handle more.
    let mesh = made.solid.mesh();
    let handles = 1 - (mesh.positions.len() as i64 - mesh.tris.len() as i64 / 2) / 2;
    if handles != openings - 1 {
        wrong.push(format!("{handles} handles for {openings} openings"));
    }
    let found = walls(&made.solid, wall * 0.97);
    if found.thin_area > 0.0 {
        wrong.push(format!("{} mm² thinner than {wall}: {} at {:?}", found.thin_area, found.thinnest, found.at));
    }
    wrong
}

fn wall_of(v: &Value) -> f64 {
    v["wall"].as_f64().unwrap_or(2.0)
}

/// Two ends, and a hole for a screw.
fn holes(v: &Value) -> i64 {
    if v["hold"] == "screw" { 3 } else { 2 }
}

#[test]
fn straight_nozzles_print_without_supports() {
    look(&STRAIGHT, |v| {
        let n = nozzle(v).unwrap();
        let made = match n.build() {
            Ok(m) => m,
            Err(e) => return vec![e.to_string()],
        };
        let mut wrong = tube(&made, wall_of(v), holes(v));
        if made.supports {
            let o = gp_kernel::printcheck::overhangs(&made.solid.mesh(), 0.0, 47.0, 1e-4);
            wrong.push(format!("needs supports: {} mm², {:?}", o.overhang_area, o.starts_in_air));
        }
        wrong
    });
}

#[test]
fn bent_nozzles_are_whole_and_say_when_they_need_supports() {
    look(&BENT, |v| {
        let made = match nozzle(v).unwrap().build() {
            Ok(m) => m,
            Err(e) => return vec![e.to_string()],
        };
        let mut wrong = tube(&made, wall_of(v), holes(v));
        let bend = v["bend"].as_f64().unwrap();
        if (bend > 46.0) != made.supports && (bend <= 30.0 || bend > 46.0) {
            wrong.push(format!("supports: {}", made.supports));
        }
        wrong
    });
}

#[test]
fn branches_open_to_both_hoses() {
    look(&BRANCHES, |v| {
        let made = match hose_branch(v).unwrap().build() {
            Ok(m) => m,
            Err(e) => return vec![e.to_string()],
        };
        let mut wrong = tube(&made, wall_of(v), 3);
        if made.supports {
            let o = gp_kernel::printcheck::overhangs(&made.solid.mesh(), 0.0, 47.0, 1e-4);
            wrong.push(format!("needs supports: {} mm², {:?}", o.overhang_area, o.starts_in_air));
        }
        wrong
    });
}

#[test]
fn the_halves_of_a_coupling_meet() {
    look(&COUPLINGS, |v| {
        let made = match hose_coupling(v).unwrap().build() {
            Ok(m) => m,
            Err(e) => return vec![e.to_string()],
        };
        let mut wrong = Vec::new();
        for half in &made.halves {
            wrong.extend(tube(half, wall_of(v), 2));
            if half.supports {
                wrong.push("needs supports".into());
            }
        }
        // The other half turned over, face on face.
        let over = DMat4::from_translation(DVec3::Z * (made.faces[0] + made.faces[1])) * DMat4::from_rotation_x(std::f64::consts::PI);
        let other = made.halves[1].solid.transformed(&over);
        if let Some(c) = made.halves[0].solid.intersection_opt(&other).filter(|c| c.volume() > 0.05) {
            wrong.push(format!("the halves share {} mm³", c.volume()));
        }
        let gap = made.halves[0].solid.min_gap(&other, 1.0);
        if gap > 0.01 {
            wrong.push(format!("the halves are {gap} mm apart"));
        }
        // Together they are still open.
        let way = made.halves[0].bore.boolean(&made.halves[1].bore.transformed(&over), gp_kernel::mesh::BoolOp::Add).unwrap();
        if way.pieces().len() != 1 {
            wrong.push("the way does not go on".into());
        }
        wrong
    });
}

#[test]
fn barbed_fittings_are_open_and_grip_the_hose() {
    look(&BARBS, |v| {
        let b = hose_barb(v).unwrap();
        let made = match b.build() {
            Ok(m) => m,
            Err(e) => return vec![e.to_string()],
        };
        let openings = match v["end"].as_str() {
            Some("branch") => 3,
            Some("plug") => 1,
            _ => 2,
        };
        let mut wrong = tube(&made, v["wall"].as_f64().unwrap_or(1.6), openings);
        if made.supports != (v["bend"] == 90) {
            let o = gp_kernel::printcheck::overhangs(&made.solid.mesh(), 0.0, 47.0, 1e-4);
            wrong.push(format!("supports: {}, {} mm², {:?}", made.supports, o.overhang_area, o.starts_in_air));
        }
        // The ridges, and the tube between them, which fills the hose. The
        // first ridge ends before anything else gets wide.
        let first = made.solid.mesh().positions.iter().filter(|p| p[2] < b.hose.max(8.0) * 0.35).map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
        if (first * 2.0 - b.ridge()).abs() > 0.02 {
            wrong.push(format!("the ridge is {} wide, not {}", first * 2.0, b.ridge()));
        }
        wrong
    });
}

/// A bought nut, drawn by the numbers of ISO 228 for G 1/2 B: its thread has
/// an inner diameter of 18.631 mm at least.
#[test]
fn a_pipe_thread_goes_into_its_nut() {
    let made = hose_barb(&args(r#"{"hose": 12, "end": "thread", "thread": "G1/2"}"#)).unwrap().build().unwrap();
    let top = made.solid.bounds().1.z;
    let wide = |lo: f64, hi: f64| made.solid.mesh().positions.iter().filter(|p| p[2] > lo && p[2] < hi).map(|p| p[0].hypot(p[1])).filter(|r| *r > 8.0).fold((f64::MAX, 0.0f64), |(a, b), r| (a.min(r), b.max(r)));
    let (core, outside) = wide(top - 11.0, top - 3.0);
    assert!(outside * 2.0 < 20.955 && outside * 2.0 > 20.955 - 0.284 - 0.1, "{}", outside * 2.0);
    assert!(core * 2.0 < 18.631 && core * 2.0 > 18.0, "{}", core * 2.0);
}

#[test]
fn the_cuff_has_the_gap_it_says() {
    // A plain bar as thick as the hose goes in with 0.2 mm around it.
    let hose = |d: f64| gp_kernel::shape::build(&gp_kernel::shape::Shape::Cylinder { radius: d / 2.0, top_radius: d / 2.0, height: 25.0, segments: 256 }, &gp_kernel::shape::Fill::Solid, &NoFonts).unwrap();
    let made = nozzle(&json!({"hose": 32})).unwrap().build().unwrap();
    let gap = made.solid.min_gap(&hose(32.0), 1.0);
    assert!((0.19..0.23).contains(&gap), "{gap}");
    // Into: the cuff in a pipe.
    let made = nozzle(&json!({"hose": 32, "side": "into", "clearance": 0.3})).unwrap().build().unwrap();
    let pipe = hose(40.0).boolean(&hose(32.0), gp_kernel::mesh::BoolOp::Subtract).unwrap();
    let gap = made.solid.min_gap(&pipe, 1.0);
    assert!((0.28..0.34).contains(&gap), "{gap}");
}

#[test]
fn rings_for_the_hose_are_marked() {
    for side in [Side::Over, Side::Into] {
        let all = rings(32.0, side, 2.0).unwrap();
        assert_eq!(all.len(), 6);
        for ring in &all {
            assert_eq!(sound(ring), Vec::<String>::new());
        }
        // Notches are only in the upper half.
        let low = gp_kernel::shape::build(&gp_kernel::shape::Shape::Cylinder { radius: 40.0, top_radius: 40.0, height: 6.0, segments: 32 }, &gp_kernel::shape::Fill::Solid, &NoFonts).unwrap();
        for (i, ring) in all.iter().enumerate() {
            let cut = (2.0 * ring.intersection_opt(&low).unwrap().volume() - ring.volume()) / 4.8;
            assert!((cut - (i + 1) as f64).abs() < 0.2, "{side:?} {i}: {cut}");
        }
    }
    let mut s = session();
    let out = s.call("add_hose_test", &json!({"hose": 32})).unwrap();
    assert_eq!((s.doc.parts.len(), &out["rings"][2]), (6, &json!({"notches": 3, "clearance": 0.2})));
    assert_eq!(s.call("check_fit", &json!({})).unwrap()["collisions"], json!([]));
}

#[test]
fn what_cannot_be_made_says_what_would_work() {
    for (tool, text, field) in [
        ("add_nozzle", r#"{"hose": 5, "side": "into"}"#, "hose"),
        ("add_nozzle", r#"{"hose": 32, "wall": 0.8}"#, "wall"),
        ("add_nozzle", r#"{"hose": 32, "width": 400}"#, "width"),
        ("add_nozzle", r#"{"hose": 32, "mouth": "into", "width": 5}"#, "width"),
        ("add_nozzle", r#"{"hose": 32, "mouth": "slot", "width": 90, "length": 10}"#, "length"),
        ("add_nozzle", r#"{"hose": 32, "hold": "screw", "cuff": 9}"#, "cuff"),
        ("add_nozzle", r#"{"hose": 20, "mouth": "slot", "width": 20, "height": 120, "bend": 90}"#, "cuff"),
        ("add_nozzle", r#"{"hose": 20, "mouth": "oval", "width": 20, "height": 200, "bend": 90, "cuff": 20, "wall": 6}"#, "cuff"),
        ("add_hose_branch", r#"{"hose": 32, "angle": 90}"#, "angle"),
        ("add_hose_branch", r#"{"hose": 32, "out": 5, "out_side": "into"}"#, "out"),
        ("add_hose_coupling", r#"{"hose": 20, "magnets": 40}"#, "magnets"),
        ("add_hose_coupling", r#"{"hose": 20, "hose_2": 4}"#, "hose_2"),
        ("add_hose_barb", r#"{"hose": 4}"#, "hose"),
        ("add_hose_barb", r#"{"hose": 12, "hose_2": 90}"#, "hose_2"),
        ("add_hose_barb", r#"{"hose": 12, "end": "branch", "hose_3": 3}"#, "hose_3"),
        ("add_hose_barb", r#"{"hose": 12, "end": "thread", "thread": "g1/8", "wall": 4}"#, "wall"),
        ("add_hose_barb", r#"{"hose": 6, "hose_2": 80, "bend": 90}"#, "hose_2"),
        ("add_hose_barb", r#"{"hose": 12, "barbs": 9}"#, "barbs"),
        ("add_hose_test", r#"{"hose": 5, "side": "into"}"#, "hose"),
    ] {
        let e = session().call(tool, &args(text)).unwrap_err().to_string();
        assert!(e.contains(&format!("`{field}` is at ")), "{text}: {e}");
        let n: f64 = e.split_whitespace().filter_map(|w| w.parse().ok()).next().unwrap();
        let mut again = args(text);
        again[field] = if ["magnets", "barbs"].contains(&field) { json!(n as u32) } else { json!(n) };
        session().call(tool, &again).unwrap_or_else(|e| panic!("{text}: {n} was named, but {e}"));
    }
    let e = session().call("add_nozzle", &json!({"hose": 32, "side": "into", "hold": "screw"})).unwrap_err().to_string();
    assert!(e.contains("goes over the hose"), "{e}");
}

#[test]
fn the_answer_says_what_the_air_gets() {
    let mut s = session();
    let out = s.call("add_nozzle", &json!({"hose": 32, "mouth": "slot", "width": 60, "height": 6, "name": "Crevice"})).unwrap();
    let (hose, mouth) = (out["hose_area_mm2"].as_f64().unwrap(), out["mouth_area_mm2"].as_f64().unwrap());
    assert!((hose - std::f64::consts::PI * 14.5 * 14.5).abs() < 1.0, "{hose}");
    assert!((350.0..360.0).contains(&mouth), "{mouth}");
    assert_eq!((&out["narrowest_area_mm2"], &out["needs_supports"]), (&out["mouth_area_mm2"], &json!(false)));
    assert_eq!(s.doc.parts[0].name, "Crevice");
    let out = s.call("add_hose_coupling", &json!({"hose": 32})).unwrap();
    assert_eq!(out["buy"], json!([{"what": "disc magnet 6 x 3 mm", "kind": "magnet", "diameter": 6.0, "length": 3.0, "count": 12}]));
}

#[test]
fn another_gap_makes_them_anew() {
    for (tool, what) in [("add_nozzle", json!({"hose": 32, "fit": "slide"})), ("add_hose_branch", json!({"hose": 32, "fit": "slide"})), ("add_hose_coupling", json!({"hose": 32, "fit": "slide"}))] {
        let mut s = session();
        s.call(tool, &what).unwrap();
        let before = s.doc.parts[0].shape.clone();
        let report = s.call("fit_report", &json!({})).unwrap();
        let places: Vec<_> = report["places"].as_array().unwrap().iter().map(|p| p["place"].clone()).collect();
        assert!(!places.is_empty(), "{tool}");
        s.call("apply_fits", &json!({"fit": "loose", "places": places})).unwrap();
        assert_ne!(s.doc.parts[0].shape, before, "{tool}");
    }
}
