//! Screws that go into printed parts stand in the parts list, in a length
//! that goes in.

use gp_kernel::api::Session;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

/// Kind, thread, length and count of everything in the parts list.
fn listed(s: &mut Session) -> Vec<(String, f64, f64, u64)> {
    let list = call(s, "parts_list", json!({}));
    let mut all: Vec<_> = list["to_buy"]
        .as_array()
        .unwrap_or_else(|| panic!("{list}"))
        .iter()
        .filter(|r| r["item"].is_object())
        .map(|r| (r["item"]["kind"].as_str().unwrap().to_owned(), r["item"]["diameter"].as_f64().unwrap(), r["item"]["length"].as_f64().unwrap(), r["count"].as_u64().unwrap()))
        .collect();
    all.sort_by(|a, b| a.partial_cmp(b).unwrap());
    all
}

fn row(kind: &str, d: f64, l: f64, n: u64) -> (String, f64, f64, u64) {
    (kind.to_owned(), d, l, n)
}

#[test]
fn what_sits_on_a_shaft_lists_its_set_screws() {
    // The neck is 16 mm wide round a shaft of 8: 4 mm are left, less the room
    // round the shaft.
    let mut s = session();
    call(&mut s, "add_hub", json!({"bore": 8, "hub": 16, "clearance": 0.1}));
    assert_eq!(listed(&mut s), [row("setscrew", 3.0, 3.0, 1)]);
    // Two screws at each end, longer on the thinner shaft.
    let mut s = session();
    call(&mut s, "add_coupler", json!({"bore_1": 5, "bore_2": 8, "outer": 20, "clearance": 0.1}));
    assert_eq!(listed(&mut s), [row("setscrew", 3.0, 5.0, 2), row("setscrew", 3.0, 6.0, 2)]);
    let mut s = session();
    call(&mut s, "add_shaft_collar", json!({"bore": 8, "outer": 20, "kind": "set_screw", "screw": "M4", "clearance": 0.1}));
    assert_eq!(listed(&mut s), [row("setscrew", 4.0, 5.0, 1)]);
    // A clamped one has a screw and its nut.
    let mut s = session();
    call(&mut s, "add_shaft_collar", json!({"bore": 8, "outer": 20}));
    let all = listed(&mut s);
    assert!(all.len() == 2 && all[0] == row("nut", 3.0, 0.0, 1) && all[1] == row("screw", 3.0, 12.0, 1), "{all:?}");
    let mut s = session();
    call(&mut s, "add_knob", json!({"screw": "M5"}));
    call(&mut s, "add_knob", json!({"hold": "shaft", "bore": 6, "bore_kind": "d"}));
    assert_eq!(listed(&mut s), [row("nut", 5.0, 0.0, 1)], "a knob on a flat needs no screw");
    call(&mut s, "add_pulley", json!({"teeth": 20, "bore": 5}));
    assert!(listed(&mut s).iter().any(|r| r.0 == "setscrew"));
    let mut s = session();
    call(&mut s, "add_pulley", json!({"teeth": 20, "bore": 5, "hub": 0}));
    assert!(listed(&mut s).is_empty());
}

#[test]
fn the_screw_of_a_gear_follows_its_hub() {
    let mut s = session();
    let gear = call(&mut s, "add_gear", json!({"teeth": 40, "module": 1.5, "thickness": 6, "bore": 5, "hub_diameter": 16, "hub_height": 8, "hub_screw": 3}));
    let id = gear["id"].as_u64().unwrap_or_else(|| gear["parts"][0]["id"].as_u64().unwrap());
    assert_eq!(listed(&mut s), [row("setscrew", 3.0, 5.0, 1)]);
    // Copied, it is needed twice.
    let twin = call(&mut s, "duplicate_parts", json!({"ids": [id], "offset": [80, 0, 0]}))["ids"][0].as_u64().unwrap();
    assert_eq!(listed(&mut s), [row("setscrew", 3.0, 5.0, 2)]);
    // Joined with something, or made a plain solid, it still is.
    let plate = call(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 3, "position": [0, 20, 0]}))["id"].as_u64().unwrap();
    call(&mut s, "combine", json!({"ids": [id, plate], "operation": "join"}));
    assert_eq!(listed(&mut s), [row("setscrew", 3.0, 5.0, 2)]);
    let solid = s.doc.part(twin).unwrap().solid(&NoFonts).unwrap();
    let before = s.doc.clone();
    s.doc.part_mut(twin).unwrap().become_solid(&solid);
    assert_eq!(listed(&mut s), [row("setscrew", 3.0, 5.0, 2)]);
    // Cut out of something, it brings nothing along.
    s.doc = before;
    let block = call(&mut s, "add_box", json!({"width": 90, "depth": 90, "height": 20, "position": [80, 0, 0]}))["id"].as_u64().unwrap();
    call(&mut s, "combine", json!({"ids": [block, twin], "operation": "cut"}));
    assert_eq!(listed(&mut s), [row("setscrew", 3.0, 5.0, 1)]);
}

#[test]
fn a_case_lists_what_holds_the_board_and_the_lid() {
    let (board, holes) = gp_kernel::devices::library().iter().map(|d| (d, d.holes.len())).find(|(d, n)| *n == 4 && d.holes.iter().all(|h| h.diameter >= 3.0)).unwrap();
    let mut s = session();
    let out = call(&mut s, "add_enclosure", json!({"device": board.id, "lid_screws": true, "screw": 2.5, "wall": 2, "floor": 2}));
    let all = listed(&mut s);
    assert!(all.iter().all(|r| r.0 == "tapping" && r.1 == 2.5) && all.iter().map(|r| r.3).sum::<u64>() == holes as u64 + 4, "{all:?}");
    assert_eq!(out["buy"].as_array().unwrap().len(), all.len());
    // None reaches the end of its hole.
    let post = out["layout"]["posts"][0]["height"].as_f64().unwrap();
    let deepest = board.board.thickness + post + 2.0 - 0.8;
    assert!(all.iter().any(|r| r.2 <= deepest + 1e-9), "{all:?} in {deepest}");
    // Bolts go right through, into nuts.
    let mut s = session();
    call(&mut s, "add_enclosure", json!({"device": board.id, "posts": "bolt", "screw": 3, "lid": "none", "wall": 2, "floor": 2}));
    let all = listed(&mut s);
    assert!(all.len() == 2 && all[0] == row("nut", 3.0, 0.0, 4) && all[1].0 == "screw" && all[1].2 >= board.board.thickness + post + 2.0 + 2.4, "{all:?}");
    // Pegs need nothing.
    let mut s = session();
    call(&mut s, "add_enclosure", json!({"device": board.id, "posts": "peg"}));
    assert!(listed(&mut s).is_empty());
}

#[test]
fn no_screw_is_longer_than_its_place() {
    use gp_kernel::bought::{set_screw, tapping};
    for thread in [2.0, 3.0, 4.0, 5.0] {
        for tenth in 10..300 {
            let wall = f64::from(tenth) / 10.0;
            let long = set_screw(thread, wall, 1).length;
            assert!(long <= wall + 0.06 || long <= thread, "M{thread} in {wall}: {long}");
            let t = tapping(thread, 2.0, wall, 1).length;
            assert!(t <= wall + 2.0 + 1e-9 || t == 4.0, "M{thread} in {wall}: {t}");
        }
    }
}
