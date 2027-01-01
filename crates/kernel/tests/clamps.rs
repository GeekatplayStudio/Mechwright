//! Clamps for pipes: whole, flat on the plate, tight around the pipe once
//! they are screwed together, and clear of each other until then.

use gp_kernel::api::{Session, pipe_clamp};
use gp_kernel::extras::walls;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn all() -> Vec<Value> {
    vec![
        json!({"pipe": 25}),
        json!({"pipe": 4, "screw": "M3", "gap": 0.6, "width": 10}),
        json!({"pipe": 16, "count": 4, "width": 20}),
        json!({"pipe": 110, "screw": "M8", "wall": 8, "width": 30}),
        json!({"pipe": 32, "lining": 2, "gap": 3}),
        json!({"pipe": 25, "kind": "pair"}),
        json!({"pipe": 25, "kind": "pair", "crossed": true, "pipe_2": 40, "screw": "M6"}),
        json!({"pipe": 60, "kind": "pair", "crossed": true, "pipe_2": 10}),
    ]
}

#[test]
fn halves_are_whole_and_print_flat() {
    for v in all() {
        let clamp = pipe_clamp(&v).unwrap();
        for h in clamp.build().unwrap().halves {
            let mesh = h.solid.mesh();
            assert!(mesh.report().is_printable() && h.solid.pieces().len() == 1, "{v}");
            assert!(h.solid.bounds().0.z.abs() < 1e-9, "{v}");
            let o = gp_kernel::printcheck::overhangs(&mesh, 0.0, 47.0, 1e-4);
            assert!(o.overhang_area < 0.5 && o.starts_in_air.is_empty(), "{v}: {}", o.overhang_area);
            let least = (clamp.wall * 0.6).max(2.0).min(clamp.wall);
            let thin = walls(&h.solid, least * 0.95);
            assert!(thin.thin_area < 0.01, "{v}: {} mm at {:?}", thin.thinnest, thin.at);
        }
    }
}

#[test]
fn closed_they_go_round_the_pipe_and_leave_the_gap() {
    for v in all() {
        let clamp = pipe_clamp(&v).unwrap();
        let halves: Vec<_> = clamp.build().unwrap().halves.into_iter().map(|h| h.solid.transformed(&h.place)).collect();
        // The two that share a pipe never touch: they squeeze it.
        for pair in halves.chunks(2) {
            let gap = pair[0].min_gap(&pair[1], 10.0);
            assert!((gap - clamp.gap).abs() < 1e-6, "{v}: {gap}");
        }
        // Back to back two halves lie on each other.
        if let [_, under, over, _] = &halves[..] {
            assert!(under.min_gap(over, 1.0) < 1e-6 && under.intersection_opt(over).is_none_or(|c| c.volume() < 1e-3), "{v}");
        }
        // With several pipes there is none in the middle.
        if v["count"].is_null() {
            for (i, pipe) in clamp.pipes(200.0).iter().enumerate() {
                for half in &halves[2 * i..2 * i + 2] {
                    let room = pipe.min_gap(half, 5.0);
                    assert!((clamp.lining - 0.01..clamp.lining + 0.06).contains(&room), "{v}: {room}");
                }
                for other in halves.iter().enumerate().filter(|(k, _)| k / 2 != i).map(|h| h.1) {
                    assert!(pipe.intersection_opt(other).is_none(), "{v}: a pipe runs into the other clamp");
                }
            }
        }
    }
}

/// A rod as thick as the screw goes through every half at once.
#[test]
fn the_screws_go_straight_through() {
    let v = json!({"pipe": 25, "kind": "pair", "crossed": true, "pipe_2": 40, "screw": "M6"});
    let made = pipe_clamp(&v).unwrap().build().unwrap();
    let step = (40.0 + 2.0 * 2.4 + 6.6) / 2.0;
    let rod = gp_kernel::shape::build(&gp_kernel::shape::Shape::Cylinder { radius: 3.0, top_radius: 3.0, height: 300.0, segments: 48 }, &gp_kernel::shape::Fill::Solid, &NoFonts).unwrap();
    for (x, y) in [(step, step), (-step, step), (step, -step), (-step, -step)] {
        let rod = rod.translated(gp_kernel::glam::DVec3::new(x, y, -100.0));
        for h in &made.halves {
            assert!(h.solid.transformed(&h.place).intersection_opt(&rod).is_none_or(|c| c.volume() < 1e-6), "{x} {y}");
        }
    }
}

#[test]
fn it_is_laid_out_and_put_together() {
    let mut s = session();
    let out = s.call("add_pipe_clamp", &json!({"pipe": 25, "kind": "pair", "pipe_2": 20, "crossed": true, "position": [50, 0, 0]})).unwrap();
    assert_eq!(s.doc.parts.len(), 4);
    assert_eq!(s.call("check_fit", &json!({})).unwrap()["collisions"], json!([]));
    let through = out["through_mm"].as_f64().unwrap();
    let (screw, nut) = (&out["buy"][0], &out["buy"][1]);
    assert!(screw["length"].as_f64().unwrap() > through + 5.0 && screw["count"] == 4 && nut["kind"] == "nut", "{out}");
    s.call("put_together", &json!({})).unwrap();
    assert_eq!(s.call("check_fit", &json!({})).unwrap()["collisions"], json!([]));
    let high = s.doc.parts.iter().map(|p| p.solid(&NoFonts).unwrap().transformed(&s.doc.pose(p)).bounds()).fold((f64::MAX, f64::MIN), |a, b| (a.0.min(b.0.z), a.1.max(b.1.z)));
    assert!(high.0.abs() < 1e-6 && (high.1 - through).abs() < 1e-3, "{high:?} {through}");
    // The same when it is asked for closed at once.
    let mut other = session();
    other.call("add_pipe_clamp", &json!({"pipe": 25, "kind": "pair", "pipe_2": 20, "crossed": true, "position": [50, 0, 0], "assembled": true})).unwrap();
    for (a, b) in s.doc.parts.iter().zip(&other.doc.parts) {
        assert_eq!(a.transform, b.transform);
    }
}

/// Move these parts by so much over the plate.
fn shift(s: &mut Session, ids: &[usize], by: [f64; 2]) {
    for i in ids {
        let t = &mut s.doc.parts[*i].transform;
        (t.pos[0], t.pos[1]) = (t.pos[0] + by[0], t.pos[1] + by[1]);
    }
}

fn reach(s: &Session) -> (gp_kernel::glam::DVec3, gp_kernel::glam::DVec3) {
    s.doc.parts.iter().map(|p| p.solid(&NoFonts).unwrap().transformed(&s.doc.pose(p)).bounds()).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).unwrap()
}

#[test]
fn what_was_moved_goes_together_where_it_is_now() {
    let mut s = session();
    s.call("add_pipe_clamp", &json!({"pipe": 25})).unwrap();
    shift(&mut s, &[0, 1], [100.0, 40.0]);
    s.call("put_together", &json!({})).unwrap();
    let (lo, hi) = reach(&s);
    assert!(((lo.x + hi.x) / 2.0 - 100.0).abs() < 1e-6 && ((lo.y + hi.y) / 2.0 - 40.0).abs() < 1e-6, "{lo} {hi}");
    // Moved again while it is closed, and laid out there.
    shift(&mut s, &[0, 1], [-30.0, 0.0]);
    s.call("put_together", &json!({})).unwrap();
    let (lo, hi) = reach(&s);
    assert!(((lo.x + hi.x) / 2.0 - 70.0).abs() < 1e-6 && ((lo.y + hi.y) / 2.0 - 40.0).abs() < 1e-6, "{lo} {hi}");
    // Only one of the two was put elsewhere on the plate: that is no move.
    shift(&mut s, &[1], [0.0, 90.0]);
    s.call("put_together", &json!({})).unwrap();
    let (lo, hi) = reach(&s);
    assert!(((lo.x + hi.x) / 2.0 - 70.0).abs() < 1e-6 && hi.y - lo.y < 16.1, "{lo} {hi}");
}

#[test]
fn every_lid_goes_on_its_box() {
    for (tool, v, high) in [
        ("add_box_with_lid", json!({"width": 60, "depth": 40, "height": 25}), 27.0),
        ("add_container", json!({"lid": "cap", "height": 30}), 31.6),
        ("add_container", json!({"lid": "slide", "height": 30, "wall": 2.4}), 30.0),
        ("add_container", json!({"lid": "screw", "shape": "round", "height": 50, "width": 50, "wall": 2}), 52.3),
        ("add_enclosure", json!({"device": "arduino-uno-r3", "lid": "lipped"}), f64::NAN),
    ] {
        let mut s = session();
        s.call(tool, &v).unwrap_or_else(|e| panic!("{tool}: {e}"));
        assert_eq!(s.doc.parts.len(), 2, "{v}");
        // The box is moved, the lid is left behind.
        shift(&mut s, &[0], [15.0, -5.0]);
        assert_eq!(s.call("put_together", &json!({})).unwrap()["together"], json!(true), "{v}");
        let at = |i: usize| s.doc.parts[i].solid(&NoFonts).unwrap().transformed(&s.doc.pose(&s.doc.parts[i]));
        let shared = at(0).intersection_opt(&at(1)).map_or(0.0, |c| c.volume());
        assert!(shared < 0.05, "{v}: {shared} mm³ in both");
        let ((a, b), (lo, hi)) = (at(0).bounds(), reach(&s));
        assert!((hi.x - lo.x - (b.x - a.x)).abs() < 4.0, "{v}: the lid is beside the box");
        assert!(high.is_nan() || (hi.z - lo.z - high).abs() < 0.05, "{v}: {} high", hi.z - lo.z);
    }
}

#[test]
fn what_cannot_be_made_says_what_would_work() {
    for (v, field) in [
        (json!({"pipe": 2}), "pipe"),
        (json!({"pipe": 25, "width": 5}), "width"),
        (json!({"pipe": 25, "count": 20}), "count"),
        (json!({"pipe": 5, "gap": 3}), "gap"),
        (json!({"pipe": 25, "kind": "pair", "pipe_2": 300}), "pipe_2"),
    ] {
        let e = session().call("add_pipe_clamp", &v).unwrap_err().to_string();
        assert!(e.contains(&format!("`{field}` is at ")), "{v}: {e}");
        let n: f64 = e.split_whitespace().filter_map(|w| w.parse().ok()).next().unwrap();
        let mut again = v.clone();
        again[field] = if field == "count" { json!(n as u32) } else { json!(n) };
        session().call("add_pipe_clamp", &again).unwrap_or_else(|e| panic!("{v}: {n} was named, but {e}"));
    }
}

/// What goes into the parts is counted with them: twice for a second one, not
/// for a hidden one, and together with the same thing from the library.
#[test]
fn what_goes_into_the_parts_is_in_the_parts_list() {
    let count = |s: &mut Session, name: &str| -> u64 {
        let list = s.call("parts_list", &json!({})).unwrap();
        list["to_buy"].as_array().unwrap().iter().filter(|b| b["component"].as_str().unwrap_or("").starts_with(name)).map(|b| b["count"].as_u64().unwrap()).sum()
    };
    let mut s = session();
    let made = s.call("add_pipe_clamp", &json!({"pipe": 25, "kind": "pair", "pipe_2": 20})).unwrap();
    assert_eq!((count(&mut s, "screw-4x"), count(&mut s, "nut-4x"), count(&mut s, "washer-4x")), (4, 4, 8));
    let ids: Vec<u64> = made["parts"].as_array().unwrap().iter().map(|p| p["id"].as_u64().unwrap()).collect();
    s.call("add_hose_coupling", &json!({"hose": 32})).unwrap();
    assert_eq!(count(&mut s, "magnet-disc-6x3"), 12);
    s.call("add_component", &json!({"component": "magnet-disc-6x3"})).unwrap();
    assert_eq!(count(&mut s, "magnet-disc-6x3"), 13);
    // A design that was saved and read again still knows.
    let again: gp_kernel::scene::Document = serde_json::from_value(serde_json::to_value(&s.doc).unwrap()).unwrap();
    assert_eq!(again.parts, s.doc.parts);
    s.doc.part_mut(ids[0]).unwrap().visible = false;
    assert_eq!(count(&mut s, "screw"), 0);
    // Magnets are glued into both sides of every cut.
    let mut s = session();
    let id = s.call("add_box", &json!({"width": 400, "depth": 60, "height": 40})).unwrap()["id"].clone();
    let out = s.call("split_model", &json!({"part": id, "join": "magnets"})).unwrap();
    let all = out["buy"][0]["count"].as_u64().unwrap();
    assert!(all > 0 && count(&mut s, "magnet") == all && s.doc.parts.iter().all(|p| p.needs.iter().any(|b| b.count > 0)), "{out}");
    let page = std::env::temp_dir().join(format!("mechwright-bought-{}.html", std::process::id()));
    s.call("assembly_sheet", &json!({"path": page, "language": "ru"})).unwrap();
    let text = std::fs::read_to_string(&page).unwrap();
    let _ = std::fs::remove_file(&page);
    assert!(text.contains(&format!("<td>дисковый магнит</td><td>Ø6 × 3</td><td>{all}</td>")));
    // Parts that are joined to one bring theirs along; what is cut away does not.
    let two: Vec<u64> = s.doc.parts.iter().take(2).map(|p| p.id).collect();
    s.doc.combine(&two, gp_kernel::mesh::BoolOp::Add).unwrap();
    assert_eq!(count(&mut s, "magnet"), all);
}
