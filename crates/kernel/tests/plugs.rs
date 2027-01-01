//! Room for plugs: what keeps them out of a board, and openings that fit.

use gp_kernel::api::Session;
use gp_kernel::devices;
use gp_kernel::plugs::{self, Need, Turn};
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

/// What is in the way: the connector and what is wrong.
fn wrong(s: &mut Session) -> Vec<(String, String)> {
    let found = call(s, "check_plug_room", json!({}));
    let rows = found["in_the_way"].as_array().unwrap();
    assert_eq!(found["free"], rows.is_empty());
    rows.iter().map(|r| (r["component"].as_str().unwrap().to_string(), r["what"].as_str().unwrap().to_string())).collect()
}

#[test]
fn plugs_go_into_every_case_that_is_made() {
    let mut problems = Vec::new();
    for dev in devices::library().iter().filter(|d| plugs::rooms(d, Turn::Straight).iter().any(|r| matches!(r.need, Need::Plug | Need::Card))) {
        for args in [json!({"device": dev.id, "assembled": true}), json!({"device": dev.id, "assembled": true, "wall": 3.2, "clearance": 1.5})] {
            let mut s = session();
            call(&mut s, "add_enclosure", args.clone());
            for p in &s.doc.parts {
                let solid = gp_kernel::shape::build(&p.shape, &p.fill, &NoFonts).unwrap();
                if !solid.mesh().report().is_printable() {
                    problems.push(format!("{args}: {} is not closed", p.name));
                }
            }
            problems.extend(call(&mut s, "check_plug_room", json!({}))["in_the_way"].as_array().unwrap().iter().map(|r| format!("{args}: {}", r["text"])));
        }
    }
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.join("\n"));
}

#[test]
fn an_opening_as_small_as_the_connector_holds_the_plug_off() {
    let mut s = session();
    call(&mut s, "add_enclosure", json!({"device": "raspberry-pi-4b", "assembled": true, "wall": 3, "plug_room": false}));
    let board = s.doc.parts.iter().find(|p| p.shape.is_bought()).unwrap().id;
    let before = wrong(&mut s);
    assert!(before.iter().any(|(c, w)| c.contains("USB-C") && w == "held_off"), "{before:?}");
    assert!(before.iter().all(|(_, w)| w != "closed"), "{before:?}");
    let doc = s.doc.clone();
    let cut = call(&mut s, "cut_plug_room", json!({"board": board}));
    assert_eq!(cut["cut"].as_array().unwrap().len(), 1, "only the base is cut: {cut}");
    assert!(wrong(&mut s).is_empty());
    assert_eq!(s.doc.parts.len(), doc.parts.len());
    // Once more there is nothing to do, and it says so.
    let again = s.call("cut_plug_room", &json!({"board": board})).unwrap_err().to_string();
    assert!(again.contains("nothing to cut"), "{again}");
}

#[test]
fn a_closed_wall_a_post_in_front_and_a_low_lid_are_told_apart() {
    let mut s = session();
    let board = call(&mut s, "add_device", json!({"device": "raspberry-pi-4b", "position": [0, 0, 10]}))["id"].as_u64().unwrap();
    assert!(wrong(&mut s).is_empty());
    let (lo, hi) = {
        let p = call(&mut s, "get_part", json!({"id": board}));
        let n = |k: &str, i: usize| p["bounds"][k][i].as_f64().unwrap();
        ([n("min", 0), n("min", 1)], [n("max", 0), n("max", 1), n("max", 2)])
    };
    let middle = (lo[0] + hi[0]) / 2.0;
    // A wall 2 mm thick right in front of all of the front edge.
    let wall = call(&mut s, "add_box", json!({"width": 100, "depth": 2, "height": 60, "position": [middle, lo[1] - 1.2, 0]}))["id"].as_u64().unwrap();
    let found = wrong(&mut s);
    assert!(found.len() >= 4 && found.iter().all(|f| f.1 == "closed"), "{found:?}");
    call(&mut s, "cut_plug_room", json!({"board": board, "margin": 0.3}));
    assert!(wrong(&mut s).is_empty());
    assert!(s.doc.part(wall).is_none(), "the cut part is a new one");
    // A block where the cables go.
    let block = call(&mut s, "add_box", json!({"width": 100, "depth": 10, "height": 60, "position": [middle, lo[1] - 20.0, 0]}))["id"].as_u64().unwrap();
    assert!(wrong(&mut s).iter().all(|f| f.1 == "in_the_way"));
    call(&mut s, "delete_parts", json!({"ids": [block]}));
    // A lid right over the pins.
    call(&mut s, "add_box", json!({"width": 120, "depth": 90, "height": 2, "position": [middle, (lo[1] + hi[1]) / 2.0, hi[2] + 3.0]}));
    let found = wrong(&mut s);
    assert!(!found.is_empty() && found.iter().all(|f| f.1 == "low"), "{found:?}");
    let board_again = s.call("cut_plug_room", &json!({"board": board})).unwrap_err().to_string();
    assert!(board_again.contains("nothing to cut"), "a lid is not cut for leads: {board_again}");
}

#[test]
fn metal_by_the_antenna_is_named_and_plastic_is_not() {
    let mut s = session();
    call(&mut s, "add_device", json!({"device": "raspberry-pi-pico-w"}));
    call(&mut s, "add_box", json!({"width": 20, "depth": 8, "height": 2, "position": [10, 4, 3]}));
    assert!(wrong(&mut s).is_empty());
    call(&mut s, "add_component", json!({"component": "608", "position": [10, 4, 6]}));
    assert_eq!(wrong(&mut s).iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), ["metal"]);
}

#[test]
fn the_room_shows_goes_with_the_board_and_is_never_printed() {
    let mut s = session();
    let board = call(&mut s, "add_device", json!({"device": "raspberry-pi-5"}))["id"].as_u64().unwrap();
    let bought = call(&mut s, "parts_list", json!({}));
    let room = call(&mut s, "show_plug_room", json!({"board": board}))["id"].as_u64().unwrap();
    assert_eq!(call(&mut s, "show_plug_room", json!({"board": board}))["id"], room, "once is enough");
    assert_eq!(call(&mut s, "parts_list", json!({})), bought, "nobody buys it");
    let part = s.doc.part(room).unwrap();
    assert!(part.see_through && part.parent == Some(board) && part.shape.is_bought());
    assert_eq!(call(&mut s, "check_fit", json!({}))["collisions"].as_array().map_or(0, Vec::len), 0);
    // It is read back from a file as it was.
    let text = serde_json::to_string(&s.doc).unwrap();
    assert!(serde_json::from_str::<gp_kernel::scene::Document>(&text).unwrap() == s.doc);
    call(&mut s, "show_plug_room", json!({"board": board, "show": false}));
    assert!(s.doc.part(room).is_none() && s.doc.parts.len() == 1);
    // Only boards have one.
    let other = call(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10}))["id"].clone();
    for tool in ["show_plug_room", "cut_plug_room", "check_plug_room"] {
        assert!(s.call(tool, &json!({"board": other})).unwrap_err().to_string().contains("board"));
    }
}

#[test]
fn it_is_the_same_wherever_the_board_stands() {
    let look = |turn: [f64; 3], at: [f64; 3]| {
        let mut s = session();
        call(&mut s, "add_enclosure", json!({"device": "arduino-uno-r3", "assembled": true, "wall": 3, "plug_room": false}));
        let ids: Vec<u64> = s.doc.parts.iter().map(|p| p.id).collect();
        // Turn everything as one.
        let m = gp_kernel::shape::Transform { pos: at, rot_deg: turn }.matrix();
        for id in ids {
            let p = s.doc.part_mut(id).unwrap();
            p.transform = gp_kernel::scene::to_transform(&(m * p.transform.matrix()));
        }
        let found = wrong(&mut s);
        let board = s.doc.parts.iter().find(|p| p.shape.is_bought()).unwrap().id;
        call(&mut s, "cut_plug_room", json!({"board": board}));
        assert!(wrong(&mut s).is_empty());
        found
    };
    let plain = look([0.0; 3], [0.0; 3]);
    assert!(!plain.is_empty());
    assert_eq!(look([90.0, 0.0, 30.0], [50.0, -20.0, 5.0]), plain);
    assert_eq!(look([10.0, 200.0, 70.0], [0.0, 0.0, 90.0]), plain);
}

/// A right-angled plug needs less room outward and more to its side.
#[test]
fn a_right_angled_plug_goes_to_the_side_that_was_chosen() {
    let dev = devices::find("raspberry-pi-4b").unwrap();
    let straight = plugs::rooms(dev, Turn::Straight);
    let size = |r: &plugs::Room, i: usize| r.body[1][i] - r.body[0][i];
    let plug = straight.iter().position(|r| r.component.contains("USB-C")).unwrap();
    // The USB-C of this board looks along -Y: to the right is +X.
    for (turn, axis, more) in [(Turn::Up, 2, true), (Turn::Down, 2, false), (Turn::Right, 0, true), (Turn::Left, 0, false)] {
        let rooms = plugs::rooms(dev, turn);
        let (was, now) = (&straight[plug], &rooms[plug]);
        assert!(size(now, 1) < size(was, 1) && size(now, axis) > 35.0, "{turn:?} {now:?}");
        assert_eq!(now.body[usize::from(!more)][axis], was.body[usize::from(!more)][axis], "{turn:?}");
        assert_eq!((now.body[1][1], now.tongue[1][0]), (was.body[1][1], was.tongue[1][0]), "it is in the same connector");
        for (a, b) in straight.iter().zip(&rooms).filter(|(a, _)| a.need != Need::Plug) {
            assert_eq!(a, b, "only plugs are turned");
        }
    }

    let mut s = session();
    call(&mut s, "add_enclosure", json!({"device": "raspberry-pi-4b", "assembled": true, "wall": 3}));
    let board = s.doc.parts.iter().find(|p| p.shape.is_bought()).unwrap().id;
    assert!(wrong(&mut s).is_empty());
    let id = call(&mut s, "show_plug_room", json!({"board": board, "turned": "left"}))["id"].clone();
    // What is shown is what is asked about, until something else is said.
    assert!(!wrong(&mut s).is_empty());
    assert_eq!(call(&mut s, "check_plug_room", json!({"turned": "straight"}))["free"], true);
    call(&mut s, "cut_plug_room", json!({"board": board}));
    assert!(wrong(&mut s).is_empty());
    for p in s.doc.parts.iter().filter(|p| !p.shape.is_bought()) {
        assert!(gp_kernel::shape::build(&p.shape, &p.fill, &NoFonts).unwrap().mesh().report().is_printable(), "{}", p.name);
    }
    assert_eq!(call(&mut s, "show_plug_room", json!({"board": board, "turned": "up"}))["id"], id);
    assert_eq!(s.doc.plug_turn(board), Some(Turn::Up));
    assert!(s.call("check_plug_room", &json!({"turned": "sideways"})).unwrap_err().to_string().contains("`turned`"));
}
