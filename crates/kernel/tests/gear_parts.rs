//! What goes with gears: printed shafts in their holes, several wheels in
//! one piece, the crank, and the closed planetary gearbox. Every piece is
//! closed and prints as it is laid out, and what turns turns freely.

use gp_kernel::api::{self, Session};
use gp_kernel::gear_parts::{Compound, Limit, PrintedShaft};
use gp_kernel::gears::{GearKind, GearSpec, driven_angle, mesh_pair};
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::mesh::Solid;
use gp_kernel::shaft_bore::{BoreShape, Shaft};
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn made(tool: &str, args: &Value) -> (Session, Value) {
    let mut s = session();
    let out = s.call(tool, args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"));
    (s, out)
}

fn with(a: &Value, b: Value) -> Value {
    let mut a = a.clone();
    a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
    a
}

fn placed(s: &Session) -> Vec<(String, Solid)> {
    s.doc.parts.iter().map(|p| (p.name.clone(), gp_kernel::shape::build(&p.shape, &p.fill, &NoFonts).unwrap().transformed(&s.doc.pose(p)))).collect()
}

/// Closed, in one piece, on the plate, starting nowhere in mid-air, and none
/// in another.
fn prints(what: &str, s: &mut Session) {
    let all = placed(s);
    for (i, (name, solid)) in all.iter().enumerate() {
        assert!(solid.mesh().report().is_printable(), "{what}: {name} is not closed");
        assert_eq!(solid.pieces().len(), 1, "{what}: {name} falls apart");
        let (lo, _) = solid.bounds();
        assert!(lo.z.abs() < 1e-3, "{what}: {name} is at {}", lo.z);
        let hangs = gp_kernel::printcheck::overhangs(&solid.mesh(), 0.0, 45.5, 1e-4).starts_in_air;
        assert!(hangs.is_empty(), "{what}: {name} starts in mid-air");
        for (other, b) in &all[i + 1..] {
            assert!(solid.min_gap(b, 3.0) > 1.0, "{what}: {name} lies on {other}");
        }
    }
}

/// Nothing overlaps where it is put together, nor on the way round.
fn turns(what: &str, s: &mut Session) {
    let all = placed(s);
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            let v = a.1.intersection_opt(&b.1).map_or(0.0, |c| c.volume());
            assert!(v < 0.002, "{what}: {} is in {} by {v}", a.0, b.0);
        }
    }
    let hits = s.call("check_motion", &json!({"steps": 72})).unwrap()["collisions"].clone();
    assert!(hits.as_array().unwrap().is_empty(), "{what}: {hits}");
}

const KINDS: [BoreShape; 6] = [BoreShape::Round, BoreShape::D, BoreShape::DoubleD, BoreShape::Hex, BoreShape::Square, BoreShape::Spline];

#[test]
fn a_printed_shaft_goes_into_its_hole_and_holds_there() {
    for shape in KINDS {
        for size in [6.0, 10.0, 25.0] {
            let shaft = |lying| PrintedShaft { shape, size, flat: None, length: 30.0, lying };
            let (up, flat) = (shaft(false).build().unwrap(), shaft(true).build().unwrap());
            for s in [&up, &flat] {
                assert!(s.mesh().report().is_printable() && s.pieces().len() == 1, "{shape:?} {size}");
            }
            // It lies on a strip of some width, not on a line.
            let mesh = flat.mesh();
            let on = mesh.positions.iter().filter(|p| p[2].abs() < 1e-6).map(|p| p[1]);
            let (lo, hi) = on.fold((f64::MAX, f64::MIN), |a, y| (a.0.min(y), a.1.max(y)));
            assert!(hi - lo > 0.25 * size, "{shape:?} {size} lies on {} mm", hi - lo);
            // In a gear with a hole of the same size: free, and not turned.
            let gear = GearSpec { teeth: 60, module: 1.0, bore: size, shaft: Shaft { shape, flat: None, clearance: 0.1 }, ..Default::default() }.build().unwrap();
            let gap = up.transformed(&DMat4::from_translation(DVec3::new(0.0, 0.0, -10.0)));
            assert!(gear.intersection_opt(&gap).is_none_or(|c| c.volume() < 1e-6), "{shape:?} {size} does not go in");
            let near = gear.min_gap(&gap, 2.0);
            assert!((0.05..0.13).contains(&near), "{shape:?} {size}: {near} mm of room");
            let twisted = gap.transformed(&DMat4::from_rotation_z(12f64.to_radians()));
            let bites = gear.intersection_opt(&twisted).map_or(0.0, |c| c.volume());
            assert_eq!(bites > 0.1, shape != BoreShape::Round, "{shape:?} {size}: {bites}");
        }
    }
}

#[test]
fn a_shaft_says_what_it_needs() {
    for (args, field) in [(json!({"size": 4}), "size"), (json!({"kind": "hex", "size": 1}), "size"), (json!({"length": 2}), "length")] {
        let l = api::printed_shaft(&args).unwrap().limit().unwrap();
        assert_eq!(l.field, field);
        assert!(session().call("add_printed_shaft", &args).is_err());
        made("add_printed_shaft", &with(&args, json!({l.field: l.number})));
    }
    assert!(session().call("add_printed_shaft", &json!({"kind": "keyway"})).is_err());
}

#[test]
fn wheels_in_one_piece_run_with_a_gear_each() {
    for (wheels, bore) in [(vec![(40, 1.5, 8.0), (12, 1.5, 8.0)], 5.0), (vec![(48, 1.0, 6.0), (24, 1.5, 7.0), (10, 2.0, 9.0)], 6.0), (vec![(14, 1.5, 6.0), (30, 1.5, 6.0)], 5.0), (vec![(20, 1.0, 5.0), (40, 1.0, 5.0), (20, 1.0, 5.0)], 4.0)] {
        let c = Compound { wheels: wheels.clone(), bore, shaft: Shaft { shape: BoreShape::D, flat: None, clearance: 0.1 }, backlash: 0.1, gap: 0.5 };
        let name = format!("{wheels:?}");
        let whole = gp_kernel::shape::build(&c.shape().unwrap(), &gp_kernel::shape::Fill::Solid, &NoFonts).unwrap();
        assert!(whole.mesh().report().is_printable() && whole.pieces().len() == 1, "{name}");
        let hangs = gp_kernel::printcheck::overhangs(&whole.mesh(), 0.0, 45.5, 1e-4);
        assert_eq!(c.overhangs(), !hangs.starts_in_air.is_empty() || wheels.windows(2).any(|w| f64::from(w[1].0) * w[1].1 > f64::from(w[0].0) * w[0].1), "{name}");
        for ((z, g), (_, _, width)) in c.gears().unwrap().into_iter().zip(&wheels) {
            // A partner as wide as was asked for, beside its own wheel, on
            // the side away from the larger neighbour's face.
            let mate = GearSpec { teeth: 17, bore: 4.0, thickness: *width, shaft: Shaft::default(), ..g.clone() };
            let m = mesh_pair(&g, &mate).unwrap();
            let own = mate.build().unwrap();
            for step in 0..6 {
                let turn = std::f64::consts::TAU / f64::from(g.teeth) * f64::from(step) / 6.0;
                let a = whole.transformed(&DMat4::from_rotation_z(turn));
                let level = z + (g.thickness - width) / 2.0;
                let b = own.transformed(&(DMat4::from_translation(DVec3::new(m.center_distance, 0.0, level)) * DMat4::from_rotation_z(driven_angle(&m, g.teeth, 17, turn, 0.0))));
                let v = a.intersection_opt(&b).map_or(0.0, |c| c.volume());
                assert!(v < 0.002, "{name}: wheel of {} at step {step} cuts by {v}", g.teeth);
                assert!(a.min_gap(&b, 2.0) < 0.15, "{name}: loose");
            }
        }
    }
}

#[test]
fn a_compound_gear_is_one_part_with_known_teeth() {
    let (s, out) = made("add_compound_gear", &json!({"teeth_1": 45, "teeth_2": 15, "teeth_3": 10, "module_3": 2, "bore_kind": "spline", "bore": 6, "position": [10, 5, 0]}));
    assert_eq!((s.doc.parts.len(), s.doc.joints.len()), (1, 1));
    assert_eq!(out["needs_support"], json!(false));
    assert_eq!(out["wheels"].as_array().unwrap().iter().map(|w| w["pitch_diameter"].as_f64().unwrap()).collect::<Vec<_>>(), [67.5, 22.5, 20.0]);
    assert_eq!(made("add_compound_gear", &json!({"teeth_1": 12, "teeth_2": 40})).1["needs_support"], json!(true));
    for kind in ["round", "hex", "keyway", "spline", "d"] {
        let args = json!({"bore": 14, "bore_kind": kind});
        let l = api::compound_gear(&args).unwrap().limit().unwrap();
        assert!(session().call("add_compound_gear", &args).is_err());
        made("add_compound_gear", &with(&args, json!({l.field: l.number})));
    }
}

const CRANKS: [&str; 5] = [
    r#"{}"#,
    r#"{"bore": 12, "bore_kind": "hex", "radius": 80, "knob": 30, "knob_length": 60, "thickness": 10}"#,
    r#"{"bore": 5, "bore_kind": "d", "radius": 25, "knob": 18, "knob_length": 20, "thickness": 5}"#,
    r#"{"bore": 10, "bore_kind": "spline", "clearance": 0.3}"#,
    r#"{"bore": 16, "bore_kind": "keyway", "radius": 120, "knob": 45, "knob_length": 90}"#,
];

#[test]
fn a_crank_prints_and_turns() {
    for text in CRANKS {
        let args: Value = serde_json::from_str(text).unwrap();
        let (mut s, out) = made("add_crank", &args);
        assert_eq!((s.doc.parts.len(), s.doc.joints.len()), (3, 2), "{text}");
        assert_eq!(out["buy"][0]["kind"], "screw");
        turns(text, &mut s);
        let (mut s, _) = made("add_crank", &with(&args, json!({"assembled": false})));
        prints(text, &mut s);
        assert!(s.doc.joints.is_empty());
    }
}

/// Follow the numbers in the refusals until it works.
fn mend(tool: &str, mut args: Value, limit: impl Fn(&Value) -> Option<Limit>) {
    let first = limit(&args).unwrap_or_else(|| panic!("{args} is taken"));
    assert!(session().call(tool, &args).is_err(), "{args} is made all the same");
    for _ in 0..6 {
        let Some(l) = limit(&args) else {
            made(tool, &args);
            return;
        };
        args[l.field] = json!(l.number);
        assert!(limit(&args).is_none_or(|next| next.field != l.field), "{tool}: {} = {} is refused again", l.field, l.number);
    }
    panic!("{tool} is never content: {first:?}, now {args}");
}

#[test]
fn cranks_and_gearboxes_name_sizes_that_work() {
    for args in [json!({"radius": 10}), json!({"knob": 12}), json!({"knob_length": 8}), json!({"thickness": 2}), json!({"bore": 40, "radius": 20, "bore_kind": "square"}), json!({"knob": 12, "knob_length": 3, "radius": 5, "thickness": 1, "bore": 1})] {
        mend("add_crank", args, |a| api::crank(a).unwrap().limit());
    }
    for args in [json!({"bore": 14}), json!({"output": 60}), json!({"module": 0.5}), json!({"thickness": 1, "wall": 1}), json!({"bore": 9, "bore_kind": "hex", "output": 30, "output_kind": "square"}), json!({"module": 0.6, "output_kind": "spline", "output": 4, "bore": 6, "bore_kind": "spline"})] {
        mend("add_planetary_gearbox", args, |a| api::planetary_gearbox(a).unwrap().limit());
    }
}

const BOXES: [&str; 6] = [
    r#"{}"#,
    r#"{"sun_teeth": 12, "planet_teeth": 12, "planets": 4, "module": 2, "thickness": 12}"#,
    r#"{"sun_teeth": 18, "planet_teeth": 12, "planets": 5, "module": 1.5, "output_kind": "spline", "output": 12, "bore": 6, "bore_kind": "hex"}"#,
    r#"{"sun_teeth": 24, "planet_teeth": 24, "planets": 3, "module": 1, "output_kind": "hex", "output": 10, "bore_kind": "d", "wall": 5, "clearance": 0.3}"#,
    r#"{"sun_teeth": 10, "planet_teeth": 26, "planets": 3, "module": 1.25, "bore": 3, "output_kind": "round", "clearance": 0.15}"#,
    r#"{"sun_teeth": 30, "planet_teeth": 15, "planets": 6, "module": 1.5, "bore": 10, "bore_kind": "keyway", "output": 14, "output_kind": "square"}"#,
];

#[test]
fn a_planetary_gearbox_turns_and_prints() {
    std::thread::scope(|scope| {
        for text in BOXES {
            scope.spawn(move || {
                let args: Value = serde_json::from_str(text).unwrap();
                let (mut s, out) = made("add_planetary_gearbox", &args);
                turns(text, &mut s);
                // The output turns as the tooth counts say, the same way.
                let z = |name: &str, usual: f64| args[name].as_f64().unwrap_or(usual);
                let (sun, planet, planets) = (z("sun_teeth", 12.0), z("planet_teeth", 18.0), z("planets", 3.0) as usize);
                let slow = sun / (2.0 * (sun + planet));
                assert!((out["output_turns_per_input_turn"].as_f64().unwrap() - slow).abs() < 1e-3, "{text}");
                let joint = |name: &str| s.doc.joint_of(s.doc.parts.iter().find(|p| p.name == name).unwrap().id).unwrap().id;
                let ratio = |to: u64| s.doc.links.iter().find(|l| l.driven == to).unwrap().ratio;
                assert!((ratio(joint("Carrier with shaft")) - slow).abs() < 1e-9);
                // Seen from the carrier the ring runs back: the planets must
                // roll on it as well.
                assert!((ratio(joint("Planet gear 1")) + slow * (sun + 2.0 * planet) / planet).abs() < 1e-9, "{text}");
                assert_eq!(s.doc.parts.len(), 4 + 2 * planets, "{text}");
                let metal = made("add_planetary_gearbox", &with(&args, json!({"pins": "metal"})));
                assert_eq!((metal.0.doc.parts.len(), metal.1["buy"][1]["count"].as_u64()), (4 + planets, Some(planets as u64)));
                let (mut s, _) = made("add_planetary_gearbox", &with(&args, json!({"assembled": false})));
                prints(text, &mut s);
            });
        }
    });
}

#[test]
fn the_teeth_of_a_gearbox_do_not_sit_loose() {
    let (mut s, _) = made("add_planetary_gearbox", &json!({}));
    let sun = s.doc.joint_of(s.doc.parts[1].id).unwrap().id;
    for step in 0..12 {
        s.doc.drive(sun, 31.0 * f64::from(step));
        let all = placed(&s);
        let of = |name: &str| &all.iter().find(|p| p.0 == name).unwrap().1;
        for other in ["Sun gear", "Gearbox housing"] {
            let gap = of("Planet gear 2").min_gap(of(other), 2.0);
            assert!(gap > 0.01 && gap < 0.16, "{other} stands {gap} mm away");
        }
    }
}

#[test]
fn gears_across_come_as_a_pair() {
    for (args, ratio) in [
        (json!({"kind": "crown", "teeth": 48, "mate_teeth": 12}), 4.0),
        (json!({"kind": "bevel", "teeth": 16, "mate_teeth": 32, "spiral_angle": 35}), 0.5),
        (json!({"kind": "bevel", "teeth": 20, "mate_teeth": 24}), 20.0 / 24.0),
        (json!({"kind": "bevel", "teeth": 20, "mate_teeth": 20, "shaft_angle": 45, "spiral_angle": -30}), 1.0),
        (json!({"kind": "bevel", "teeth": 20, "mate_teeth": 20, "shaft_angle": 10}), 1.0),
        (json!({"kind": "bevel", "teeth": 18, "mate_teeth": 22, "shaft_angle": 120}), 18.0 / 22.0),
    ] {
        let (mut s, out) = made("add_gear_pair", &with(&args, json!({"position": [10, 0, 30]})));
        assert!((out["ratio"].as_f64().unwrap().abs() - ratio).abs() < 1e-3, "{args}: {out}");
        turns(&args.to_string(), &mut s);
        assert_eq!(s.doc.parts[0].transform.pos, [10.0, 0.0, 30.0]);
    }
    for (args, words) in [(json!({"kind": "rack", "teeth": 10, "mate_teeth": 20}), "automatic"), (json!({"kind": "crown", "teeth": 12, "mate_teeth": 12}), "at least")] {
        let mut s = session();
        let said = s.call("add_gear_pair", &args).unwrap_err().to_string();
        assert!(said.contains(words), "{said}");
        assert!(s.doc.parts.is_empty());
    }
    // Teeth that lean the same way do not run together.
    let crossed = GearSpec { kind: GearKind::Bevel { mate_teeth: 20 }, spiral_deg: 60.0, ..Default::default() };
    assert!(crossed.build().is_err());
}
