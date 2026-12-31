//! Cases with hinge, latches, magnets, seal, padlock, handle and walls that
//! lift out: every piece prints, nothing overlaps when closed, and what
//! moves is free to move.

use gp_kernel::api::Session;
use gp_kernel::mesh::Solid;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

const CASES: [&str; 12] = [
    r#"{}"#,
    r#"{"latch": "snap"}"#,
    r#"{"latch": "magnets", "hinge": false}"#,
    r#"{"latch": "magnets", "columns": 2}"#,
    r#"{"latch": "none", "hinge": false, "seal": 2}"#,
    r#"{"seal": 2.5, "padlock": true, "columns": 3, "rows": 2}"#,
    r#"{"width": 240, "depth": 150, "height": 100, "lid_height": 30, "seal": 3, "padlock": true, "handle": true, "wall": 3, "radius": 14}"#,
    r#"{"width": 200, "handle": true, "height": 80, "latch": "snap"}"#,
    r#"{"width": 60, "depth": 45, "height": 34, "lid_height": 12, "latch": "snap", "radius": 3}"#,
    r#"{"width": 60, "depth": 45, "height": 34, "lid_height": 12, "latch": "snap", "radius": 0, "wall": 1.6, "pin": 1.75}"#,
    r#"{"width": 90, "padlock": true, "latches": 1, "wall": 5}"#,
    r#"{"width": 150, "height": 90, "latch": "none", "handle": true, "padlock": true, "pin": 4}"#,
];

fn args(text: &str, more: Value) -> Value {
    let mut v: Value = serde_json::from_str(text).unwrap();
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

/// Every visible part where its joints put it.
fn placed(s: &mut Session) -> Vec<(String, Solid)> {
    let doc = s.doc.clone();
    doc.parts.iter().map(|p| (p.name.clone(), gp_kernel::shape::build(&p.shape, &p.fill, &NoFonts).unwrap().transformed(&doc.pose(p)))).collect()
}

/// What overlaps: the two names and how much, in cubic millimetres.
fn overlaps(s: &mut Session) -> Vec<(String, String, f64)> {
    let all = placed(s);
    let mut out = Vec::new();
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            let v = a.1.intersection_opt(&b.1).map_or(0.0, |c| c.volume());
            if v > 0.02 {
                out.push((a.0.clone(), b.0.clone(), (v * 100.0).round() / 100.0));
            }
        }
    }
    out
}

/// Look at all cases at the same time, and tell everything that is wrong.
fn look(at: fn(&str) -> Vec<String>) {
    let wrong: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> = CASES.iter().map(|text| s.spawn(move || at(text).into_iter().map(|w| format!("{}: {w}", text)).collect::<Vec<_>>())).collect();
        all.into_iter().flat_map(|t| t.join().unwrap_or_else(|_| vec!["stopped".into()])).collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_piece_prints_as_it_is_laid_out() {
    look(|text| {
        let mut wrong = Vec::new();
        let mut s = session();
        if let Err(e) = s.call("add_case", &args(text, json!({}))) {
            return vec![e.to_string()];
        }
        for (name, solid) in placed(&mut s) {
            let report = solid.mesh().report();
            if !report.is_printable() {
                wrong.push(format!("{name}: {report:?}"));
            }
            if solid.pieces().len() != 1 {
                wrong.push(format!("{name} is in {} pieces", solid.pieces().len()));
            }
            if solid.bounds().0.z.abs() > 1e-6 {
                wrong.push(format!("{name} does not stand on the plate"));
            }
        }
        wrong.extend(overlaps(&mut s).iter().map(|o| format!("they lie on each other: {o:?}")));
        let check = s.call("check_overhangs", &json!({})).unwrap();
        for p in check["parts"].as_array().unwrap() {
            if p["starts_in_air"].as_u64() != Some(0) {
                wrong.push(format!("starts in mid-air: {p}"));
            }
        }
        wrong
    });
}

#[test]
fn a_closed_case_fits_together_and_opens() {
    look(|text| {
        let mut wrong = Vec::new();
        let mut s = session();
        s.call("add_case", &args(text, json!({"assembled": true}))).unwrap();
        s.doc.parts.retain(|p| p.name != "Seal");
        wrong.extend(overlaps(&mut s).iter().map(|o| format!("closed: {o:?}")));
        // First what holds the lid, then the lid with it out of the way.
        for (name, ends) in [("Handle", 100.0), ("Lever", 100.0), ("Latch", 110.0), ("Lid", 180.0)] {
            let joints: Vec<u64> = s.doc.joints.iter().filter(|j| s.doc.part(j.part).is_some_and(|p| p.name == name)).map(|j| j.id).collect();
            if joints.is_empty() {
                continue;
            }
            for step in 1..=12 {
                let at = ends * f64::from(step) / 12.0;
                for j in &joints {
                    s.call("set_joint", &json!({"joint": j, "value": at})).unwrap();
                }
                // A snap latch has to spring over the pin, and a toggle is
                // stretched a little at its dead point.
                let found = overlaps(&mut s);
                wrong.extend(found.iter().filter(|o| !(at < 20.0 && o.2 < match name { "Latch" => 12.0, "Lever" => 2.0, _ => 0.0 })).map(|o| format!("{name} at {at:.0}: {o:?}")));
            }
            if name == "Handle" {
                for j in &joints {
                    s.call("set_joint", &json!({"joint": j, "value": 0})).unwrap();
                }
            }
        }
        wrong
    });
}

#[test]
fn what_cannot_be_made_says_what_would_work() {
    for (text, says) in [
        (r#"{"width": 36}"#, "`width` is at least"),
        (r#"{"height": 40}"#, "`height` is at least"),
        (r#"{"lid_height": 8}"#, "`lid_height` is at least"),
        (r#"{"width": 120, "handle": true}"#, "with a handle `width` is at least"),
        (r#"{"hinge": false}"#, "need a hinge"),
        (r#"{"handle": true, "width": 300, "latches": 1}"#, "set `latches` to 2"),
        (r#"{"columns": 30}"#, "`columns` is at most"),
        (r#"{"radius": 60}"#, "`radius` is at most"),
        (r#"{"latch": "magnets", "magnet": 20, "width": 60, "depth": 60}"#, "`magnet` is at most"),
        (r#"{"latch": "glue"}"#, "is not a latch"),
        (r#"{"wall": 0.5}"#, "`wall` is at least"),
    ] {
        let e = session().call("add_case", &args(text, json!({}))).unwrap_err().to_string();
        assert!(e.contains(says), "{text}: {e}");
    }
    // The number it names does work.
    for (text, field) in [(r#"{"width": 36}"#, "width"), (r#"{"height": 40}"#, "height"), (r#"{"lid_height": 8}"#, "lid_height"), (r#"{"width": 120, "handle": true, "height": 90}"#, "width"), (r#"{"columns": 30}"#, "columns")] {
        let e = session().call("add_case", &args(text, json!({}))).unwrap_err().to_string();
        let n: f64 = e.split_whitespace().filter_map(|w| w.parse().ok()).next().unwrap();
        let n = if field == "columns" { json!(n as u32) } else { json!(n) };
        session().call("add_case", &args(text, json!({field: n}))).unwrap_or_else(|e| panic!("{text}: {n} was named, but {e}"));
    }
}

#[test]
fn a_case_says_its_room_and_what_to_buy() {
    let mut s = session();
    let made = s.call("add_case", &json!({"latch": "magnets", "pins": "metal", "wall": 2.4, "name": "Tool case"})).unwrap();
    assert_eq!(made["inside_mm"], json!([155.2, 105.2, 65.2]));
    assert_eq!(made["buy"][0]["count"], json!(4));
    assert_eq!(made["buy"][1]["count"], json!(2), "{made}");
    assert!(s.doc.parts.iter().all(|p| !p.name.ends_with("pin")));
    assert_eq!(s.doc.groups[0].name, "Tool case");
    // The snap latch bends little enough for any usual material.
    let bend = session().call("add_case", &json!({"latch": "snap"})).unwrap()["latch_stretch_percent"].as_f64().unwrap();
    assert!((0.1..1.5).contains(&bend), "{bend}");
}

#[test]
fn a_closed_case_passes_the_checks_and_takes_another_gap() {
    let mut s = session();
    s.call("add_case", &json!({"assembled": true, "handle": true, "width": 220, "height": 90, "fit": "slide"})).unwrap();
    // A toggle latch presses over its dead point: told as a latch, not as
    // a fault. A snap latch springs over its pin in the same way.
    for latch in ["toggle", "snap"] {
        let mut s = session();
        s.call("add_case", &json!({"assembled": true, "latch": latch})).unwrap();
        for c in s.call("check_motion", &json!({})).unwrap()["collisions"].as_array().unwrap() {
            assert!(c["clears_when"].is_object() && c["worst_overlap_mm3"].as_f64().unwrap() < 12.0, "{latch}: {c}");
        }
        assert_eq!(s.call("ready_to_print", &json!({})).unwrap()["verdict"], json!("ready_with_notes"), "{latch}");
    }
    let before = s.doc.parts.len();
let report = s.call("fit_report", &json!({})).unwrap();
    let places: Vec<_> = report["places"].as_array().unwrap().iter().map(|p| p["place"].clone()).collect();
    s.call("apply_fits", &json!({"fit": "loose", "places": places})).unwrap();
    assert_eq!(s.doc.parts.len(), before);
    assert_eq!(overlaps(&mut s), vec![]);
}
