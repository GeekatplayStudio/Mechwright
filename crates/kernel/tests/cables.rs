//! Cables: round what is there, in bends they can take, and into connectors.

use gp_kernel::api::Session;
use gp_kernel::cables::Cable;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn no(s: &mut Session, args: Value) -> String {
    let before = s.doc.clone();
    let why = s.call("lay_cable", &args).expect_err("it was laid").to_string();
    assert!(s.doc == before, "nothing changes when it fails: {why}");
    why
}

/// The cable is closed, has its room to everything, and does not run into
/// itself.
fn sound(s: &Session, id: u64, gap: f64) -> Cable {
    let part = s.doc.part(id).unwrap();
    let cable = Cable::of(&part.shape).unwrap();
    let solid = part.solid(&NoFonts).unwrap();
    assert!(solid.mesh().report().is_printable(), "the cable is not closed");
    // Right at its ends it is where it was told to be, however close that is.
    let ends = [cable.points[0], *cable.points.last().unwrap()];
    let off = |p: &[f64; 3], q: &[f64; 3]| (0..3).map(|i| (p[i] - q[i]).powi(2)).sum::<f64>().sqrt();
    let inner = cable.points.iter().copied().filter(|p| ends.iter().all(|e| off(p, e) > cable.diameter + gap * 2.0 + 3.0)).collect();
    let solid = Cable { points: inner, ..cable.clone() }.solid().unwrap();
    for p in s.doc.parts.iter().filter(|p| p.id != id && p.visible) {
        let other = p.solid(&NoFonts).unwrap().transformed(&s.doc.pose(p));
        let apart = solid.min_gap(&other, gap + 1.0);
        assert!(apart > gap - 0.25, "{}: {apart} mm", p.name);
    }
    cable
}

#[test]
fn a_cable_goes_straight_where_nothing_is_and_round_what_stands_there() {
    let mut s = session();
    let ends = json!({"from": {"point": [0, 0, 20], "way": [1, 0, 0]}, "to": {"point": [120, 0, 20], "way": [-1, 0, 0]}});
    let out = call(&mut s, "lay_cable", ends.clone());
    let id = out["id"].as_u64().unwrap();
    assert!((out["length_mm"].as_f64().unwrap() - 120.0).abs() < 0.2, "{out}");
    assert_eq!((out["buy_mm"].as_f64(), out.get("warning")), (Some(120.0), None));
    assert!(s.doc.part(id).unwrap().shape.is_bought());

    // A wall across it: over it or beside it, whatever is shorter.
    call(&mut s, "add_box", json!({"width": 4, "depth": 60, "height": 50, "position": [60, 0, 0]}));
    let out = call(&mut s, "lay_cable", json!({"cable": id}));
    assert_eq!((out["id"].as_u64(), s.doc.parts.len()), (Some(id), 2), "the same cable, laid again");
    let cable = sound(&s, id, 0.5);
    assert!(cable.length > 130.0 && cable.length < 160.0, "{}", cable.length);
    assert!(!cable.is_tight() && out.get("warning").is_none(), "{}", cable.tightest);
    assert_eq!(cable.points.iter().filter(|p| (p[0] - 60.0).abs() < 1.0).count() > 0, true);

    // Through it when it may: the wall gets a hole and stays one piece.
    let wall = s.doc.parts.iter().find(|p| p.id != id).unwrap().id;
    let out = call(&mut s, "lay_cable", json!({"cable": id, "through": [wall]}));
    assert!((out["length_mm"].as_f64().unwrap() - 120.0).abs() < 0.5, "{out}");
    let new = out["cut"][0]["id"].as_u64().unwrap();
    assert!(out["cut"][0]["was"].as_u64() == Some(wall) && s.doc.part(new).is_some() && s.doc.part(wall).is_none());
    sound(&s, id, 0.5);
    // Once the hole is there nothing has to be allowed any more.
    let out = call(&mut s, "lay_cable", json!({"cable": id}));
    assert!(out["length_mm"].as_f64().unwrap() < 121.0 && out["cut"].as_array().unwrap().is_empty(), "{out}");

    // It is read back from a file as it was, and is on the shopping list.
    let text = serde_json::to_string(&s.doc).unwrap();
    assert!(serde_json::from_str::<gp_kernel::scene::Document>(&text).unwrap() == s.doc);
    let list = call(&mut s, "parts_list", json!({})).to_string();
    assert!(list.contains("cable, 4 mm thick"), "{list}");
}

#[test]
fn boards_are_wired_from_connector_to_connector() {
    let mut s = session();
    let pi = call(&mut s, "add_device", json!({"device": "raspberry-pi-4b", "position": [0, 0, 5]}))["id"].as_u64().unwrap();
    let uno = call(&mut s, "add_device", json!({"device": "arduino-uno-r3", "position": [150, 20, 5], "rotation": [0, 0, 90]}))["id"].as_u64().unwrap();
    let why = no(&mut s, json!({"from": {"board": pi, "connector": "nothing"}, "to": {"board": uno, "connector": "USB-B"}}));
    assert!(why.contains("USB-C power"), "the names are given: {why}");
    let names = gp_kernel::cables::connectors(&s.doc.part(uno).unwrap().shape);
    let usb = names.iter().find(|n| n.contains("USB")).unwrap().clone();
    let out = call(&mut s, "lay_cable", json!({"from": {"board": pi, "connector": "USB-C power"}, "to": {"board": uno, "connector": usb}, "gap": 1}));
    let id = out["id"].as_u64().unwrap();
    let straight = sound(&s, id, 1.0);
    assert!(!straight.is_tight(), "{}", straight.tightest);
    // The plugs count for the length, and the cable begins behind them.
    let run: f64 = straight.points.windows(2).map(|w| (0..3).map(|i| (w[1][i] - w[0][i]).powi(2)).sum::<f64>().sqrt()).sum();
    assert!((straight.length - run - 70.0).abs() < 0.5, "{} {run}", straight.length);
    // With a right-angled plug it begins at its side.
    let out = call(&mut s, "lay_cable", json!({"cable": id, "from": {"board": pi, "connector": "usb-c power", "turned": "right"}}));
    let turned = sound(&s, id, 1.0);
    assert!(out["length_mm"].as_f64().unwrap() > 50.0 && turned.points[0] != straight.points[0]);
    // The cable keeps no plug out of a board.
    assert_eq!(call(&mut s, "check_plug_room", json!({}))["in_the_way"].as_array().unwrap().iter().filter(|r| r["part"] == id).count(), 0);
    // The board goes away: the cable says what it misses.
    call(&mut s, "delete_parts", json!({"ids": [uno]}));
    assert!(no(&mut s, json!({"cable": id})).contains(&uno.to_string()));
}

#[test]
fn what_shuts_the_way_is_named() {
    let mut s = session();
    let ends = json!({"from": {"point": [0, 0, 20]}, "to": {"point": [100, 0, 20], "way": [-1, 0, 0]}});
    let case = call(&mut s, "add_box", json!({"width": 40, "depth": 40, "height": 40, "wall": 2, "open_top": false, "name": "Closed case"}))["id"].clone();
    let why = no(&mut s, ends.clone());
    assert!(why.contains("Closed case") && why.contains("`through`"), "{why}");
    let mut open = ends.clone();
    open["through"] = json!([case]);
    let out = call(&mut s, "lay_cable", open);
    sound(&s, out["id"].as_u64().unwrap(), 0.5);
    let case = out["cut"][0]["id"].clone();

    let why = no(&mut s, json!({"from": {"point": [-19, 0, 20]}, "to": {"point": [-60, 0, 20]}, "diameter": 6}));
    assert!(why.contains("begins") || why.contains("no free way"), "{why}");
    for (args, word) in [
        (json!({"to": {"point": [0, 0, 0]}}), "`from` is missing"),
        (json!({"from": {"place": 1}, "to": {"point": [0, 0, 0]}}), "`from` is an object"),
        (json!({"from": {}, "to": {"point": [0, 0, 0]}}), "`board` with `connector`"),
        (json!({"from": {"point": [0, 0, 30]}, "to": {"point": [0, 0, 30]}}), "same place"),
        (json!({"from": {"point": [0, 0, 30], "way": [0, 0, 0]}, "to": {"point": [0, 50, 30]}}), "no direction"),
        (json!({"from": {"point": [0, 0, 30]}, "to": {"point": [0, 50, 30]}, "diameter": 0}), "0.3 to 50"),
        (json!({"from": {"point": [0, 0, 30]}, "to": {"point": [0, 50, 30]}, "bend": 1}), "tightest bend"),
        (json!({"cable": case}), "lay_cable"),
    ] {
        let why = no(&mut s, args);
        assert!(why.contains(word), "{word}: {why}");
    }
}

/// Blocks and posts anywhere, and ends anywhere between them: a cable that is
/// laid has its room, and no way is refused without a reason.
#[test]
fn cables_find_their_way_through_any_clutter() {
    let mut seed = 7u64;
    let mut random = |from: f64, to: f64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        from + (to - from) * ((seed >> 33) as f64 / (1u64 << 31) as f64)
    };
    let (mut laid, mut tight) = (0, 0);
    for round in 0..40 {
        let mut s = session();
        for _ in 0..12 {
            let at = [random(-60.0, 60.0), random(-60.0, 60.0), random(0.0, 20.0)];
            if random(0.0, 1.0) < 0.5 {
                call(&mut s, "add_box", json!({"width": random(2.0, 40.0), "depth": random(2.0, 40.0), "height": random(5.0, 50.0), "position": at, "rotation": [0, random(0.0, 30.0), random(0.0, 90.0)]}));
            } else {
                call(&mut s, "add_cylinder", json!({"diameter": random(3.0, 25.0), "height": random(5.0, 60.0), "position": at}));
            }
        }
        let thick = random(1.0, 7.0);
        let mut end = |x: f64| json!({"point": [x, random(-50.0, 50.0), random(10.0, 50.0)], "way": [random(-1.0, 1.0), random(-1.0, 1.0), random(-1.0, 1.0)]});
        let args = json!({"from": end(-75.0), "to": end(75.0), "diameter": thick, "gap": 1});
        match s.call("lay_cable", &args) {
            Ok(out) => {
                let cable = sound(&s, out["id"].as_u64().unwrap(), 1.0);
                let ends = [&cable.points[0], cable.points.last().unwrap()];
                assert_eq!(json!(ends[0].map(|v| (v * 100.0).round())), json!(args["from"]["point"].as_array().unwrap().iter().map(|v| (v.as_f64().unwrap() * 100.0).round()).collect::<Vec<_>>()), "{round}");
                assert!(cable.length < 420.0, "{round}: {} mm", cable.length);
                laid += 1;
                tight += usize::from(cable.is_tight());
            }
            Err(why) => assert!(why.to_string().contains("no room") || why.to_string().contains("no free way"), "{round}: {why}"),
        }
    }
    // Where it is crowded, or an end points at a wall, no wide bend fits.
    assert!(laid >= 38 && tight <= 12, "{laid} laid, {tight} of them bend too tightly");
}
