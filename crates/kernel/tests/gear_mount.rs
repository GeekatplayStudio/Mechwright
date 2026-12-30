//! Mounted gears: every pin goes through its gear with room to turn, the
//! frame is one piece, and nothing is in the way in a full turn.

use gp_kernel::api::Session;
use gp_kernel::mesh::Solid;
use gp_kernel::scene::{Id, find_clashes};
use gp_kernel::shape::Shape;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

fn gear(s: &mut Session, args: Value) -> Id {
    call(s, "add_gear", args)["id"].as_u64().unwrap()
}

/// Gears lying flat that run with each other: 20, 32, 16 and 40 teeth.
fn flat(s: &mut Session) -> Vec<Id> {
    let ids = vec![
        gear(s, json!({"teeth": 20, "module": 2, "position": [0, 0, 0]})),
        gear(s, json!({"teeth": 32, "module": 2, "position": [53, 0, 0]})),
        gear(s, json!({"teeth": 16, "module": 2, "position": [53, 49, 0]})),
        gear(s, json!({"teeth": 40, "module": 2, "position": [103, 75, 0]})),
    ];
    call(s, "match_gears", json!({"ids": ids}));
    ids
}

fn solid(s: &Session, id: Id) -> Solid {
    let p = s.doc.part(id).unwrap();
    p.solid(&NoFonts).unwrap().transformed(&s.doc.pose(p))
}

/// Mount, and look at the result in many positions of a turn.
fn mount(s: &mut Session, args: Value) -> Value {
    let out = call(s, "mount_gears", args);
    assert_eq!(out["touching"], json!([]), "{out:#}");
    let base = out["base"].as_u64().unwrap();
    let new: Vec<Id> = out["parts"].as_array().unwrap().iter().map(|p| p["id"].as_u64().unwrap()).chain([base]).collect();
    let own = solid(s, base);
    assert_eq!(own.pieces().len(), 1, "the frame is in pieces");
    assert!(own.print_mesh().report().is_printable());
    let joint = s.doc.links.first().map(|l| l.driver);
    for step in 0..7 {
        if let Some(j) = joint {
            s.doc.drive(j, 13.7 * f64::from(step));
        }
        let all: Vec<(Id, Solid)> = s.doc.parts.iter().map(|p| (p.id, solid(s, p.id))).collect();
        for c in find_clashes(&all, 0.05) {
            assert!(!new.contains(&c.a) && !new.contains(&c.b), "{} is in {} by {} mm3", c.a, c.b, c.volume);
        }
        for g in out["gears"].as_array().unwrap().iter().filter(|g| g["mounted"] == true) {
            // A pin is really there: the gear cannot leave its place sideways.
            let id = g["id"].as_u64().unwrap();
            let p = s.doc.part(id).unwrap();
            let Shape::Gear(spec) = &p.shape else { panic!() };
            let at = s.doc.pose(p);
            let probe = at.transform_point3(gp_kernel::glam::DVec3::Z * spec.face() / 2.0);
            let far = at.transform_vector3(gp_kernel::glam::DVec3::X) * (spec.bore / 2.0 - 0.02);
            let inside = all.iter().filter(|x| new.contains(&x.0)).any(|x| {
                let hit = x.1.ray_cast(probe + far, probe);
                let r = g["pin_diameter"].as_f64().unwrap() / 2.0;
                hit.is_some_and(|h| ((h.0 - probe).length() - r).abs() < 0.1)
            });
            assert!(inside, "no pin in gear {id}: {g}");
            assert!((spec.bore - g["hole_diameter"].as_f64().unwrap()).abs() < 0.01);
            assert!(spec.bore > g["pin_diameter"].as_f64().unwrap() + 0.1);
        }
    }
    if let Some(j) = joint {
        s.doc.drive(j, 0.0);
    }
    out
}

#[test]
fn flat_gears_get_a_frame_with_pins_and_still_run() {
    let mut s = session();
    let ids = flat(&mut s);
    let out = mount(&mut s, json!({"gears": [ids[0]]}));
    assert_eq!(out["mounted"], 4);
    // Frame and four caps, standing on the plate.
    assert_eq!(out["parts"].as_array().unwrap().len(), 5, "{out:#}");
    assert!(solid(&s, out["base"].as_u64().unwrap()).bounds().0.z.abs() < 1e-6);
    assert!(out["moved"][2].as_f64().unwrap() > 5.0);
    assert_eq!(s.doc.links.len(), 3);
    for g in out["gears"].as_array().unwrap() {
        assert!(g["pin_diameter"].as_f64().unwrap() >= 4.0, "{g}");
    }
    let walls = call(&mut s, "check_thin_walls", json!({}));
    assert!(walls["parts"].as_array().unwrap().iter().all(|p| p["name"] != "Gear frame" && p["name"] != "Cap"), "{walls:#}");
}

#[test]
fn metal_pins_are_rods_to_buy() {
    let mut s = session();
    let ids = flat(&mut s);
    let out = mount(&mut s, json!({"gears": ids, "pins": "metal"}));
    let rods: Vec<String> = s.doc.parts.iter().filter_map(|p| if let Shape::Device(k) = &p.shape { Some(k.clone()) } else { None }).collect();
    assert_eq!(rods.len(), 4);
    assert!(rods.iter().all(|r| r.starts_with("shaft-5@")), "{rods:?}");
    for g in out["gears"].as_array().unwrap() {
        assert_eq!(g["pin_diameter"], 5.0);
        assert!(g["hole_diameter"].as_f64().unwrap() > 5.3);
    }
    let list = call(&mut s, "parts_list", json!({})).to_string();
    assert!(list.contains("Ø5"), "{list}");
}

#[test]
fn a_chosen_pin_and_no_caps() {
    for pins in ["printed", "metal"] {
        let mut s = session();
        let ids = flat(&mut s);
        let out = mount(&mut s, json!({"gears": ids, "pins": pins, "pin_diameter": 8, "caps": false, "thickness": 4}));
        assert_eq!(out["gears"][0]["pin_diameter"], 8.0);
        assert!(out["parts"].as_array().unwrap().iter().all(|p| p["name"] != "Cap"));
    }
}

#[test]
fn gears_against_a_wall_get_pins_that_grow_from_it() {
    for pins in ["printed", "metal"] {
        for gap in [0.0f64, 3.0] {
            let mut s = session();
            // A wall standing up, its face at Y = 0, and gears in front of it.
            let wall = call(&mut s, "add_box", json!({"width": 200, "depth": 8, "height": 120, "position": [50, 4, 0]}))["id"].as_u64().unwrap();
            let at = |x: f64, z: f64| json!([x, -gap, z]);
            let ids = vec![
                gear(&mut s, json!({"teeth": 20, "module": 2, "position": at(0.0, 60.0), "rotation": [90, 0, 0]})),
                gear(&mut s, json!({"teeth": 32, "module": 2, "position": at(53.0, 60.0), "rotation": [90, 0, 0]})),
            ];
            call(&mut s, "match_gears", json!({"ids": ids}));
            let before = solid(&s, wall).volume();
            let out = mount(&mut s, json!({"gears": ids, "board": wall, "pins": pins}));
            assert_eq!(out["base"].as_u64(), Some(wall));
            assert_eq!(out["mounted"], 2);
            let moved = out["moved"][1].as_f64().unwrap();
            assert!((moved + (1.0 - gap).max(0.0)).abs() < 1e-6, "{moved}");
            assert!(solid(&s, wall).volume() != before);
            assert_eq!(s.doc.links.len(), 1);
        }
    }
}

#[test]
fn shafts_across_the_frame_get_posts() {
    for pins in ["printed", "metal"] {
        // A worm over its wheel.
        let mut s = session();
        let wheel = gear(&mut s, json!({"teeth": 30, "module": 2, "position": [0, 0, 0]}));
        let worm = gear(&mut s, json!({"teeth": 1, "module": 2, "kind": "worm", "length": 30, "position": [42, 0, 4], "rotation": [90, 0, 0]}));
        call(&mut s, "match_gears", json!({"ids": [worm, wheel]}));
        let out = mount(&mut s, json!({"gears": [worm, wheel], "pins": pins}));
        assert_eq!(out["mounted"], 2, "{out:#}");
        // Two bevel gears.
        let mut s = session();
        let a = gear(&mut s, json!({"teeth": 20, "module": 2, "kind": "bevel", "position": [0, 0, 0]}));
        let b = gear(&mut s, json!({"teeth": 20, "module": 2, "kind": "bevel", "position": [22, 0, 20], "rotation": [0, -90, 0]}));
        call(&mut s, "match_gears", json!({"ids": [a, b]}));
        let out = mount(&mut s, json!({"gears": [a, b], "pins": pins}));
        assert_eq!(out["mounted"], 2, "{out:#}");
    }
}

#[test]
fn what_has_no_place_for_a_pin_is_left_out_with_a_reason() {
    let mut s = session();
    let motor = gear(&mut s, json!({"teeth": 20, "module": 2, "shaft": "d", "position": [0, 0, 0]}));
    let next = gear(&mut s, json!({"teeth": 32, "module": 2, "position": [53, 0, 0]}));
    let rack = gear(&mut s, json!({"teeth": 12, "module": 2, "kind": "rack", "position": [53, 80, 0]}));
    call(&mut s, "match_gears", json!({"ids": [motor, next]}));
    let out = mount(&mut s, json!({"gears": [motor, next, rack]}));
    assert_eq!((out["mounted"].as_u64(), out["left_out"].as_u64()), (Some(1), Some(2)));
    assert_eq!(out["gears"][0]["codes"][0][0], "fixed-shaft");
    assert_eq!(out["gears"][2]["codes"][0][0], "no-centre");
    // Only such gears: nothing happens.
    let before = s.doc.clone();
    let e = s.call("mount_gears", &json!({"gears": [rack]})).unwrap_err().to_string();
    assert!(e.contains("no shaft"), "{e}");
    assert!(s.doc == before);
    // A pinion of 8 small teeth has no room for any pin.
    let tiny = gear(&mut s, json!({"teeth": 8, "module": 0.5, "bore": 0, "position": [0, 200, 0]}));
    let e = s.call("mount_gears", &json!({"gears": [tiny]})).unwrap_err().to_string();
    assert!(e.contains("too small"), "{e}");
}

#[test]
fn gears_on_one_shaft_share_a_pin_and_keep_their_distance() {
    let mut s = session();
    let low = gear(&mut s, json!({"teeth": 40, "module": 2, "position": [0, 0, 0]}));
    let high = gear(&mut s, json!({"teeth": 16, "module": 2, "position": [0, 0, 14]}));
    let side = gear(&mut s, json!({"teeth": 40, "module": 2, "position": [57, 0, 14]}));
    call(&mut s, "match_gears", json!({"ids": [low, high, side]}));
    let out = mount(&mut s, json!({"gears": [low, high, side]}));
    assert_eq!(out["mounted"], 3);
    let names: Vec<&str> = out["parts"].as_array().unwrap().iter().filter_map(|p| p["name"].as_str()).collect();
    assert_eq!(names.iter().filter(|n| **n == "Cap").count(), 2, "{names:?}");
    assert_eq!(names.iter().filter(|n| **n == "Spacer").count(), 1, "{names:?}");
}

#[test]
fn it_is_kept_in_a_file_and_a_second_frame_is_noticed() {
    let mut s = session();
    let ids = flat(&mut s);
    let one = mount(&mut s, json!({"gears": [ids[0]]}));
    let text = s.doc.to_json().unwrap();
    let back = gp_kernel::scene::Document::from_json(&text).unwrap();
    assert_eq!((back.parts.len(), back.links.len(), back.joints.len()), (s.doc.parts.len(), 3, 4));
    // Mounted twice, the old frame is named as what is in the way.
    let two = call(&mut s, "mount_gears", json!({"gears": [ids[0]]}));
    assert!(two["touching"].as_array().unwrap().iter().any(|t| t["with"] == one["base"]), "{two:#}");
}
