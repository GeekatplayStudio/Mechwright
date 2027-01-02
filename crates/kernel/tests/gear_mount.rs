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
        for g in out["gears"].as_array().unwrap().iter().filter(|g| g["mounted"] == true && g["posts"] == 0) {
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
    assert!(walls["parts"].as_array().unwrap().iter().all(|p| p["name"] != "Support frame" && p["name"] != "Cap"), "{walls:#}");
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
    // Nothing runs with it, so nothing would keep it against its posts.
    assert_eq!(out["gears"][2]["codes"][0][0], "no-partner");
    // Only such gears: nothing happens.
    let before = s.doc.clone();
    let e = s.call("mount_gears", &json!({"gears": [rack]})).unwrap_err().to_string();
    assert!(e.contains("with its gear first"), "{e}");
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

/// A part in the way of `id` when it is pushed by `by`.
fn stopped(s: &Session, id: Id, by: gp_kernel::glam::DVec3) -> bool {
    let me = solid(s, id).transformed(&gp_kernel::glam::DMat4::from_translation(by));
    s.doc.parts.iter().filter(|p| p.id != id).any(|p| me.intersection_opt(&solid(s, p.id)).is_some_and(|x| x.volume() > 0.05))
}

#[test]
fn a_ring_turns_between_three_posts() {
    use gp_kernel::glam::DVec3;
    for pins in ["printed", "metal"] {
        let mut s = session();
        call(&mut s, "add_planetary_gears", json!({"module": 1.5, "sun_teeth": 12, "planet_teeth": 18}));
        let sun = s.doc.parts[0].id;
        let ring = s.doc.parts.iter().find(|p| p.name.starts_with("Ring")).unwrap().id;
        let out = mount(&mut s, json!({"gears": [sun], "pins": pins}));
        assert_eq!((out["mounted"].as_u64(), out["left_out"].as_u64()), (Some(5), Some(0)), "{out:#}");
        let g = out["gears"].as_array().unwrap().iter().find(|g| g["id"] == ring).unwrap();
        assert_eq!((g["posts"].as_u64(), g["codes"].as_array().unwrap().len()), (Some(3), 0), "{g}");
        // It can leave in no direction, and has room to turn.
        for k in 0..12 {
            let way = DVec3::new((f64::from(k) * 30.0).to_radians().cos(), (f64::from(k) * 30.0).to_radians().sin(), 0.0);
            assert!(!stopped(&s, ring, way * 0.05) && stopped(&s, ring, way * 1.5), "{k}");
        }
        for way in [DVec3::Z, -DVec3::Z] {
            assert!(!stopped(&s, ring, way * 0.1) && stopped(&s, ring, way * 0.5));
        }
        // One lone ring too.
        let mut s = session();
        let ring = gear(&mut s, json!({"teeth": 48, "module": 2, "kind": "ring", "position": [0, 0, 0]}));
        let out = mount(&mut s, json!({"gears": [ring], "pins": pins}));
        assert_eq!(out["parts"].as_array().unwrap().len(), 4, "{out:#}");
        assert_eq!(s.doc.joints.len(), 1);
    }
}

#[test]
fn a_rack_slides_along_two_posts() {
    use gp_kernel::glam::DVec3;
    let mut s = session();
    let pinion = gear(&mut s, json!({"teeth": 20, "module": 2, "position": [0, 0, 0]}));
    let rack = gear(&mut s, json!({"teeth": 16, "module": 2, "kind": "rack", "position": [0, -40, 0]}));
    call(&mut s, "match_gears", json!({"ids": [pinion, rack]}));
    let out = mount(&mut s, json!({"gears": [pinion]}));
    assert_eq!(out["mounted"], 2, "{out:#}");
    let g = &out["gears"][1];
    assert_eq!((g["posts"].as_u64(), g["codes"][0][0].as_str()), (Some(2), Some("stops")));
    let most: f64 = g["codes"][0][1][0].as_str().unwrap().parse().unwrap();
    assert!(most > 25.0, "{g}");
    assert!(out["touching"].as_array().unwrap().is_empty(), "{out:#}");
    // The pinion turns as far as the rack slides, and no farther.
    let (pin, bar) = (s.doc.joints.iter().find(|j| j.part == pinion).unwrap(), s.doc.joints.iter().find(|j| j.part == rack).unwrap());
    assert!(pin.limited && bar.limited && (bar.min + most).abs() < 1e-6 && (bar.max - most).abs() < 1e-6, "{bar:?}");
    assert!((pin.max.to_radians() * 20.0 - most).abs() < 1e-3, "{pin:?}");
    // A millimetre past its end it runs into a post.
    let hits = |s: &Session, by: f64| {
        let me = solid(s, rack).transformed(&gp_kernel::glam::DMat4::from_translation(DVec3::X * by));
        me.intersection_opt(&solid(s, out["base"].as_u64().unwrap())).map_or(0.0, |x| x.volume())
    };
    for sign in [-1.0, 1.0] {
        assert!(hits(&s, sign * (most + 1.0)) > 1.0 && hits(&s, sign * most) < 1e-3, "{sign}");
    }
    // As far as it is said to be held, both posts are still behind it.
    let j = s.doc.links[0].driver;
    for to in [-most, 0.0, most] {
        s.doc.drive(j, (to / 20.0f64).to_degrees());
        assert!(!stopped(&s, rack, DVec3::Y * -0.05) && stopped(&s, rack, DVec3::Y * -1.0), "{to}");
        assert!(stopped(&s, rack, DVec3::Z * 0.5) && stopped(&s, rack, DVec3::Z * -0.5), "{to}");
        // Nor can it lean away from the gear at either end.
        for lean in [-4.0f64, 4.0] {
            let p = s.doc.pose(s.doc.part(rack).unwrap()).w_axis.truncate();
            let turn = gp_kernel::glam::DMat4::from_translation(p) * gp_kernel::glam::DMat4::from_rotation_z(lean.to_radians()) * gp_kernel::glam::DMat4::from_translation(-p);
            let me = solid(&s, rack).transformed(&turn);
            let holds = |id: &Id| me.intersection_opt(&solid(&s, *id)).is_some_and(|x| x.volume() > 0.05);
            assert!([out["base"].as_u64().unwrap(), pinion].iter().any(holds), "{to} {lean}");
        }
    }
}

#[test]
fn a_rack_keeps_its_own_limits_and_a_short_board_stops_it_nowhere() {
    let mut s = session();
    let pinion = gear(&mut s, json!({"teeth": 20, "module": 2, "position": [0, 0, 8]}));
    let rack = gear(&mut s, json!({"teeth": 16, "module": 2, "kind": "rack", "position": [0, -40, 8]}));
    call(&mut s, "match_gears", json!({"ids": [pinion, rack]}));
    let before = s.doc.clone();
    // Under both posts, but not at the ends of the way.
    let board = call(&mut s, "add_box", json!({"width": 90, "depth": 120, "height": 6, "position": [0, 0, 0]}))["id"].as_u64().unwrap();
    let out = mount(&mut s, json!({"gears": [pinion], "board": board}));
    let codes: Vec<&str> = out["gears"][1]["codes"].as_array().unwrap().iter().map(|c| c[0].as_str().unwrap()).collect();
    assert_eq!(codes, ["travel", "no-stop"], "{out:#}");
    // Its own limits stay; without stops nothing is limited.
    s.doc = before.clone();
    let j = s.doc.joints.iter_mut().find(|j| j.part == rack).unwrap();
    (j.limited, j.min, j.max) = (true, -5.0, 7.0);
    mount(&mut s, json!({"gears": [pinion]}));
    assert!(s.doc.joints.iter().any(|j| j.part == rack && (j.min, j.max) == (-5.0, 7.0)));
    s.doc = before;
    let out = mount(&mut s, json!({"gears": [pinion], "stops": false}));
    assert!(out["gears"][1]["codes"][0][0] == "travel" && s.doc.joints.iter().all(|j| !j.limited));
}

#[test]
fn rings_and_racks_stand_on_a_board() {
    for (pins, side) in [("printed", -1.0), ("metal", 1.0)] {
        let mut s = session();
        // In front of a wall that stands up, on either side of it.
        let wall = call(&mut s, "add_box", json!({"width": 340, "depth": 8, "height": 200, "position": [60, -side * 4.0, 0]}))["id"].as_u64().unwrap();
        let turn = json!([-90.0 * side, 0, 0]);
        let at = |x: f64, z: f64| json!([x, side * 3.0, z]);
        let a = gear(&mut s, json!({"teeth": 16, "module": 2, "position": at(0.0, 100.0), "rotation": turn}));
        let ring = gear(&mut s, json!({"teeth": 48, "module": 2, "kind": "ring", "position": at(32.0, 100.0), "rotation": turn}));
        let b = gear(&mut s, json!({"teeth": 20, "module": 2, "position": at(120.0, 100.0), "rotation": turn}));
        let rack = gear(&mut s, json!({"teeth": 12, "module": 2, "kind": "rack", "position": at(120.0, 60.0), "rotation": turn}));
        call(&mut s, "match_gears", json!({"ids": [a, ring]}));
        call(&mut s, "match_gears", json!({"ids": [b, rack]}));
        let out = mount(&mut s, json!({"gears": [a, ring, b, rack], "board": wall, "pins": pins}));
        assert_eq!(out["mounted"], 4, "{out:#}");
        assert_eq!(out["base"].as_u64(), Some(wall));
        assert_eq!(out["gears"][3]["codes"][0][0], "stops", "{out:#}");
    }
    // A board that ends inside the ring cannot hold it.
    let mut s = session();
    let board = call(&mut s, "add_box", json!({"width": 60, "depth": 60, "height": 5, "position": [0, 0, 0]}))["id"].as_u64().unwrap();
    let ring = gear(&mut s, json!({"teeth": 48, "module": 2, "kind": "ring", "position": [0, 0, 8]}));
    let e = s.call("mount_gears", &json!({"gears": [ring], "board": board})).unwrap_err().to_string();
    assert!(e.contains("does not reach"), "{e}");
}

#[test]
fn planets_get_their_pins_on_the_carrier() {
    let mut s = session();
    call(&mut s, "add_planetary_gears", json!({"module": 1.5, "sun_teeth": 12, "planet_teeth": 18}));
    let id = |s: &Session, name: &str| s.doc.parts.iter().filter(|p| p.name.starts_with(name)).map(|p| p.id).collect::<Vec<_>>();
    let (planets, ring) = (id(&s, "Planet"), id(&s, "Ring")[0]);
    let carrier = call(&mut s, "add_cylinder", json!({"diameter": 62, "height": 5, "position": [0, 0, -6]}))["id"].as_u64().unwrap();
    call(&mut s, "add_joint", json!({"part": carrier, "kind": "hinge", "axis": [0, 0, 1], "origin": [0, 0, 0]}));
    for p in &planets {
        call(&mut s, "set_parent", json!({"ids": [p], "parent": carrier}));
    }
    // The frame stands still: these go round.
    let before = s.doc.clone();
    let out = call(&mut s, "mount_gears", json!({"gears": planets.iter().chain([&ring]).collect::<Vec<_>>()}));
    assert_eq!(out["gears"][0]["codes"][0][0], "carried");
    s.doc = before;
    let out = mount(&mut s, json!({"gears": planets, "board": carrier}));
    assert_eq!(out["mounted"], 3, "{out:#}");
    // Caps go round with it.
    let joint = s.doc.joint_of(carrier).unwrap().id;
    let caps: Vec<Id> = out["parts"].as_array().unwrap().iter().map(|p| p["id"].as_u64().unwrap()).collect();
    assert_eq!(caps.len(), 3);
    for turn in [0.0, 50.0, 200.0] {
        s.doc.drive(joint, turn);
        for (cap, planet) in caps.iter().zip(&planets) {
            let (a, b) = (s.doc.pose(s.doc.part(*cap).unwrap()).w_axis, s.doc.pose(s.doc.part(*planet).unwrap()).w_axis);
            assert!((a - b).truncate().truncate().length() < 1e-6, "{turn}");
        }
    }
    // A gear beside the carrier does not go round with it.
    let far = gear(&mut s, json!({"teeth": 12, "module": 1.5, "position": [25, 0, 20]}));
    let e = s.call("mount_gears", &json!({"gears": [far], "board": carrier})).unwrap_err().to_string();
    assert!(e.contains("does not take this part along"), "{e}");
}

/// The ids of what a tool made, belts left out.
fn made(out: &Value) -> Vec<Id> {
    out["parts"].as_array().unwrap().iter().filter(|p| !p["joint"].is_null()).map(|p| p["id"].as_u64().unwrap()).collect()
}

/// Mount things that are no gears, and look at them in many positions: a pin
/// stands in every hole with room round it, and nothing meets the new parts.
fn hold(s: &mut Session, args: Value) -> Value {
    use gp_kernel::glam::DVec3;
    let out = call(s, "mount_gears", args);
    assert_eq!(out["touching"], json!([]), "{out:#}");
    let base = out["base"].as_u64().unwrap();
    let new: Vec<Id> = out["parts"].as_array().unwrap().iter().map(|p| p["id"].as_u64().unwrap()).chain([base]).collect();
    assert_eq!(solid(s, base).pieces().len(), 1, "the frame is in pieces");
    assert!(solid(s, base).print_mesh().report().is_printable());
    let mounted: Vec<&Value> = out["gears"].as_array().unwrap().iter().filter(|g| g["mounted"] == true).collect();
    let first = s.doc.joint_of(mounted[0]["id"].as_u64().unwrap()).unwrap().id;
    for step in 0..6 {
        s.doc.drive(first, 17.3 * f64::from(step));
        let all: Vec<(Id, Solid)> = s.doc.parts.iter().map(|p| (p.id, solid(s, p.id))).collect();
        for c in find_clashes(&all, 0.05) {
            assert!(!new.contains(&c.a) && !new.contains(&c.b), "{} is in {} by {} mm3 at {step}", c.a, c.b, c.volume);
        }
        for g in &mounted {
            let id = g["id"].as_u64().unwrap();
            let j = s.doc.joint_of(id).unwrap();
            let (at, way) = (DVec3::from_array(j.origin), DVec3::from_array(j.axis).normalize());
            let (hole, pin) = (g["hole_diameter"].as_f64().unwrap() / 2.0, g["pin_diameter"].as_f64().unwrap() / 2.0);
            let (lo, hi) = all.iter().find(|a| a.0 == id).unwrap().1.bounds();
            let probe = at + way * ((lo + hi) / 2.0 - at).dot(way);
            let side = way.any_orthonormal_vector();
            let outwards = all.iter().find(|a| a.0 == id).unwrap().1.ray_cast(probe, probe + side * 200.0).unwrap();
            assert!(((outwards.0 - probe).length() - hole).abs() < 0.1, "{g}: {}", (outwards.0 - probe).length());
            let inwards = all.iter().filter(|a| new.contains(&a.0)).filter_map(|a| a.1.ray_cast(probe + side * (hole - 0.01), probe)).map(|h| (h.0 - probe).length()).fold(0.0, f64::max);
            assert!((inwards - pin).abs() < 0.1 && hole > pin + 0.05, "no pin in {g}: {inwards}");
        }
    }
    s.doc.drive(first, 0.0);
    out
}

#[test]
fn belts_and_chains_run_on_a_frame_of_their_own() {
    for (tool, args) in [("add_belt_drive", json!({})), ("add_belt_drive", json!({"kind": "round"})), ("add_chain_drive", json!({})), ("add_chain_drive", json!({"chain": "35", "center_distance": 120}))] {
        for pins in ["printed", "metal"] {
            let mut s = session();
            let wheels = made(&call(&mut s, tool, args.clone()));
            assert_eq!(wheels.len(), 2);
            let belt = s.doc.parts.iter().find(|p| p.belt.is_some()).unwrap().id;
            let apart = |s: &Session| {
                let at = |id: Id| s.doc.pose(s.doc.part(id).unwrap()).w_axis.truncate();
                (at(wheels[1]) - at(wheels[0]), at(belt) - at(wheels[0]))
            };
            let before = apart(&s);
            // One wheel stands for the whole drive; the belt goes along.
            let out = hold(&mut s, json!({"gears": [wheels[0]], "pins": pins}));
            assert_eq!(out["mounted"], 2, "{tool} {pins} {out:#}");
            let now = apart(&s);
            assert!((now.0 - before.0).length() < 1e-6 && (now.1 - before.1).length() < 1e-6, "the belt came off");
            assert!(solid(&s, out["base"].as_u64().unwrap()).bounds().0.z.abs() < 1e-6);
            let on = s.doc.part(belt).unwrap().belt.clone().unwrap();
            for (w, g) in on.wheels.iter().zip(out["gears"].as_array().unwrap()) {
                assert!((w.bore - g["hole_diameter"].as_f64().unwrap()).abs() < 0.3, "{w:?} {g}");
            }
        }
    }
}

#[test]
fn gears_and_a_belt_share_one_frame() {
    let mut s = session();
    let ids = flat(&mut s);
    let wheels = made(&call(&mut s, "add_belt_drive", json!({"position": [0, 90, 0]})));
    let all: Vec<Id> = ids.iter().chain(&wheels).copied().collect();
    let out = hold(&mut s, json!({"gears": all}));
    assert_eq!(out["mounted"], 6, "{out:#}");
}

#[test]
fn a_double_gear_stays_a_gear_when_its_hole_is_changed() {
    let mut s = session();
    let double = made(&call(&mut s, "add_compound_gear", json!({})))[0];
    let out = hold(&mut s, json!({"gears": [double], "pin_diameter": 6}));
    let Shape::Group { children, .. } = &s.doc.part(double).unwrap().shape else { panic!("it is a plain mesh now") };
    let hole = out["gears"][0]["hole_diameter"].as_f64().unwrap();
    assert!(hole > 6.0);
    assert!(children.iter().all(|c| matches!(&c.shape, Shape::Gear(g) if (g.bore - hole).abs() < 0.01)));
}

#[test]
fn a_drawn_wheel_gets_a_hole_and_a_wall_can_hold_it() {
    for board in [false, true] {
        let mut s = session();
        let wheel = |s: &mut Session, x: f64| {
            let id = call(s, "add_cylinder", json!({"diameter": 40, "height": 8, "position": [x, 0, 4]}))["id"].as_u64().unwrap();
            call(s, "add_joint", json!({"part": id, "kind": "hinge", "axis": [0, 0, 1], "pivot": [x, 0, 0]}));
            id
        };
        let ids = [wheel(&mut s, 0.0), wheel(&mut s, 60.0)];
        let mut args = json!({"gears": ids});
        if board {
            args["board"] = call(&mut s, "add_box", json!({"width": 120, "depth": 50, "height": 5, "position": [30, 0, -3]}))["id"].clone();
        }
        let out = hold(&mut s, args);
        assert_eq!(out["mounted"], 2, "{out:#}");
        assert!(out["gears"][0]["hole_diameter"].as_f64().unwrap() > 5.0);
    }
}

#[test]
fn what_cannot_turn_on_a_pin_says_why() {
    let mut s = session();
    let code = |s: &mut Session, id: Id, other: Id| call(s, "mount_gears", json!({"gears": [id, other]}))["gears"][0]["codes"][0][0].as_str().unwrap().to_owned();
    let good = gear(&mut s, json!({"teeth": 20, "module": 2, "position": [0, 200, 0]}));
    let start = s.doc.clone();
    let still = call(&mut s, "add_cylinder", json!({"diameter": 40, "height": 8, "position": [0, 0, 0]}))["id"].as_u64().unwrap();
    assert_eq!(code(&mut s, still, good), "not-gear");
    for (size, x, want) in [((6.0, 80.0), 0.0, "shaft"), ((40.0, 8.0), 60.0, "beside")] {
        s.doc = start.clone();
        let id = call(&mut s, "add_cylinder", json!({"diameter": size.0, "height": size.1, "position": [0, 0, 0]}))["id"].as_u64().unwrap();
        call(&mut s, "add_joint", json!({"part": id, "kind": "hinge", "axis": [0, 0, 1], "pivot": [x, 0, 0]}));
        assert_eq!(code(&mut s, id, good), want);
    }
    // A flat in the hole, and a set screw: both belong on a motor.
    for args in [json!({"bore_kind": "d", "position": [0, 0, 0]}), json!({"position": [0, 0, 0]})] {
        s.doc = start.clone();
        let id = call(&mut s, "add_pulley", args)["id"].as_u64().unwrap();
        call(&mut s, "add_joint", json!({"part": id, "kind": "hinge", "axis": [0, 0, 1], "origin": [0, 0, 0]}));
        assert_eq!(code(&mut s, id, good), "fixed-shaft");
    }
}
