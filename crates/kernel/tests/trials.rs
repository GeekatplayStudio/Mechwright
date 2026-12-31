//! Test prints: what is expected of them against exact answers, and what a
//! reading says about the material.

use std::collections::BTreeMap;
use std::sync::Arc;

use gp_kernel::api::Session;
use gp_kernel::materials::{self, Axis, Measured};
use gp_kernel::trials::{self, Reading, Test};
use serde_json::{Value, json};

struct NoFonts;
impl gp_kernel::text::FontProvider for NoFonts {
    fn font(&self, _: &str) -> Option<Arc<Vec<u8>>> {
        None
    }
}

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn near(a: f64, b: f64, share: f64) {
    assert!((a - b).abs() <= share * b.abs(), "{a} is not {b}");
}

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{v} is no number"))
}

/// A thin strip held at one end with a weight at the other, bent as far as
/// it likes: how far the end goes down, in lengths of the strip. Followed
/// along its length; how far out the end is, is found by trying.
fn bent(load: f64) -> f64 {
    let follow = |out: f64| {
        const STEPS: usize = 4000;
        let ds = 1.0 / STEPS as f64;
        let (mut x, mut y, mut angle) = (0.0, 0.0, 0.0f64);
        for _ in 0..STEPS {
            let half = angle + load * (out - x) * ds / 2.0;
            x += half.cos() * ds;
            y += half.sin() * ds;
            angle = half + load * (out - x) * ds / 2.0;
        }
        (x, y)
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..50 {
        let middle = (low + high) / 2.0;
        if follow(middle).0 > middle { low = middle } else { high = middle }
    }
    follow(low).1
}

#[test]
fn a_strip_that_is_bent_far_follows_the_exact_curve() {
    // Known value: a load of E·I/L² moves the end by 0.3015 L.
    near(bent(1.0), 0.3015, 0.002);
    let (e, length, thick) = (2000.0, 120.0, 3.0);
    let stiff = e * 15.0 * 27.0 / 12.0;
    for load in [0.05, 0.2, 0.5, 0.8, 1.1] {
        let grams = load * stiff / (length * length) / trials::GRAM;
        let down = trials::sag(e, grams, length, thick);
        near(down / length, bent(load), 0.01);
        near(trials::modulus_from(down, grams, length, thick), e, 1e-6);
    }
}

#[test]
fn the_pieces_are_what_the_calculation_takes_them_for() {
    let pla = materials::find("pla").unwrap();
    for (test, count) in [(Test::Bend, 1), (Test::Break, 2), (Test::Slide, 2)] {
        let made = trials::pieces(test, pla).unwrap();
        assert_eq!(made.len(), count);
        for (name, s) in &made {
            let mesh = s.mesh();
            let low = mesh.positions.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
            assert!(low.abs() < 1e-6, "{name} lies on the plate: {low}");
        }
        // Printed at once, so they must not touch.
        if let [(_, a), (_, b)] = &made[..] {
            assert!(a.intersection_opt(b).is_none_or(|both| both.volume() < 1e-9));
        }
    }
    // The strip, cut across half way.
    let strip = &trials::pieces(Test::Bend, pla).unwrap()[0].1;
    let cut = materials::section_properties(strip, Axis::X, 30.0).unwrap();
    near(cut.area, 45.0, 1e-3);
    // The thin place of both bars, and how far the hole is from it.
    let bars = trials::pieces(Test::Break, pla).unwrap();
    for (i, (axis, at)) in [(Axis::X, 0.0), (Axis::Z, 16.99)].into_iter().enumerate() {
        near(materials::section_properties(&bars[i].1, axis, at).unwrap().area, 20.0, 0.005);
        for off in [-3.0, 3.0, 20.0] {
            assert!(materials::section_properties(&bars[i].1, axis, at + off).unwrap().area > 20.5, "thinnest in the middle");
        }
        let ends = materials::section_properties(&bars[i].1, axis, at + trials::ARM).unwrap();
        near(ends.area, 5.0 * (14.0 - 5.5), 0.01);
    }
    // Far from the thin place nothing breaks first: the foot's root bears
    // more bending, but is much thicker.
    let root: f64 = (trials::ARM + 12.0) / (5.0 * 100.0 / 6.0);
    assert!(root < 0.25 * trials::ARM / (5.0 * 16.0 / 6.0));
}

#[test]
fn a_reading_as_expected_changes_nothing() {
    for m in materials::shipped() {
        for test in [Test::Bend, Test::Break, Test::Layers, Test::Slide] {
            let blank = trials::compare(test, m, &Reading::default());
            if m.flexible && matches!(test, Test::Break | Test::Layers) {
                assert!(blank.unwrap_err().to_string().contains("without breaking"), "{}", m.id);
                continue;
            }
            let f = blank.unwrap();
            assert!(f.times.is_none() && f.keep(test).is_none());
            // Readable by hand: some millimetres, and no crane.
            match test {
                Test::Bend => assert!((2.0..=0.2 * trials::reach(m)).contains(&f.expected), "{}: {} mm with {:?} g", m.id, f.expected, f.weight),
                Test::Slide => assert!((40.0..46.0).contains(&f.expected)),
                _ => assert!((150.0..7000.0).contains(&f.expected), "{}: {} g", m.id, f.expected),
            }
            let read = match test {
                Test::Bend => Reading { weight: f.weight, moved: Some(f.expected), ..Default::default() },
                Test::Slide => Reading { raised: Some(f.expected), ..Default::default() },
                _ => Reading { weight: Some(f.expected), ..Default::default() },
            };
            near(trials::compare(test, m, &read).unwrap().times.unwrap(), 1.0, 1e-6);
        }
    }
}

#[test]
fn what_cannot_be_right_is_not_kept() {
    let pla = materials::find("pla").unwrap();
    // Ten times too far: grams and ounces mixed up, or the like.
    let f = trials::compare(Test::Break, pla, &Reading { weight: Some(100.0), ..Default::default() }).unwrap();
    assert_eq!((f.doubts.as_slice(), f.keep(Test::Break)), (&["far-off"][..], None));
    let f = trials::compare(Test::Bend, pla, &Reading { weight: Some(900.0), moved: Some(60.0), ..Default::default() }).unwrap();
    assert!(f.doubts.contains(&"bent-far") && f.keep(Test::Bend).is_none());
    // A small reading is kept, but said to be unsure.
    let f = trials::compare(Test::Bend, pla, &Reading { weight: Some(30.0), moved: Some(2.0), ..Default::default() }).unwrap();
    assert!(f.doubts.contains(&"hardly-moved") && f.keep(Test::Bend).is_some() && f.sure > 0.25);
    for (test, read) in [
        (Test::Bend, Reading { moved: Some(130.0), ..Default::default() }),
        (Test::Bend, Reading { thickness: Some(9.0), ..Default::default() }),
        (Test::Slide, Reading { raised: Some(150.0), ..Default::default() }),
        (Test::Break, Reading { weight: Some(-1.0), ..Default::default() }),
        (Test::Break, Reading { weight: Some(f64::NAN), ..Default::default() }),
    ] {
        assert!(trials::compare(test, pla, &read).is_err(), "{test:?} {read:?}");
    }
    // Calipers make it surer.
    let with = |t| trials::compare(Test::Bend, pla, &Reading { thickness: t, ..Default::default() }).unwrap().sure;
    assert!(with(Some(3.0)) < 0.7 * with(None));
}

/// The only test that sets measured values: they hold for the whole
/// program. PVB is used by no other test here.
#[test]
fn measured_values_are_used_everywhere_and_can_be_taken_back() {
    let mut s = session();
    let bend = |s: &mut Session| ok(s, "compare_test_print", json!({"test": "bend", "material": "pvb", "weight": 200, "moved": 20}));
    let first = bend(&mut s);
    let part = ok(&mut s, "add_coil_spring", json!({"material": "pvb"}))["id"].clone();
    let rate = |s: &mut Session| n(&ok(s, "compare_test_print", json!({"test": "spring", "spring": part}))["expected"]);
    let (before, info) = (rate(&mut s), n(&ok(&mut s, "spring_info", json!({"kind": "leaf", "material": "pvb", "thickness": 2, "width": 10, "length": 50, "movement": 5}))["load"]));

    let own = Measured { stiffness: Some(0.8), strength: Some(0.9), layers: Some(0.6), friction: Some(0.4) };
    materials::set_measured(&BTreeMap::from([("pvb".to_owned(), own), ("no-such".to_owned(), own)]));
    let (now, was) = (materials::find("pvb").unwrap(), materials::shipped().iter().find(|m| m.id == "pvb").unwrap());
    assert!(now.measured && !was.measured && !materials::find("pla").unwrap().measured);
    near(now.tensile_modulus_mpa, 0.8 * was.tensile_modulus_mpa, 1e-9);
    near(now.tensile_strength_mpa, 0.9 * was.tensile_strength_mpa, 1e-9);
    near(now.tensile_strength_mpa * now.layer_adhesion_factor, 0.6 * was.tensile_strength_mpa * was.layer_adhesion_factor, 1e-9);
    near(n(&ok(&mut s, "spring_info", json!({"kind": "leaf", "material": "pvb", "thickness": 2, "width": 10, "length": 50, "movement": 5}))["load"]), 0.8 * info, 0.002);
    // A second reading is compared with the shipped values, not the first.
    assert_eq!(bend(&mut s), first);
    assert_eq!(rate(&mut s), before);

    // A gear let go down a slope: the measured friction is the usual one now.
    let wheel = ok(&mut s, "add_cylinder", json!({"diameter": 20, "height": 4}))["id"].clone();
    let joint = ok(&mut s, "add_joint", json!({"part": wheel, "kind": "hinge", "axis": [0, 0, 1], "origin": [0, 0, 0]}))["joint"].clone();
    let friction = |s: &mut Session| n(&ok(s, "run_mechanism", json!({"joint": joint, "push": 50, "seconds": 0.5, "material": "pvb"}))["friction"]);
    assert_eq!(friction(&mut s), 0.4);

    // Nonsense from a settings file is not used, and an empty list ends it.
    materials::set_measured(&BTreeMap::from([("pvb".to_owned(), Measured { stiffness: Some(f64::NAN), strength: Some(-1.0), layers: Some(1e9), friction: Some(7.0) })]));
    assert_eq!(materials::find("pvb").unwrap(), was);
    materials::set_measured(&BTreeMap::new());
    assert_eq!(materials::library(), materials::shipped());
    assert_eq!(friction(&mut s), 0.3);
}

#[test]
fn the_commands_go_from_the_pieces_to_a_value_to_keep() {
    let mut s = session();
    for (test, parts) in [("bend", 1), ("break", 2), ("slide", 2)] {
        let v = ok(&mut s, "add_test_print", json!({"test": test, "material": "petg"}));
        assert_eq!(v["parts"].as_array().unwrap().len(), parts);
        assert!(n(&v["expected"][0]["expected"]) > 0.0);
    }
    assert!(s.doc.parts.iter().all(|p| p.material.as_deref() == Some("petg")));
    let e = s.call("add_test_print", &json!({"test": "break", "material": "tpu-95a"})).unwrap_err().to_string();
    assert!(e.contains("without breaking"), "{e}");
    assert!(s.call("add_test_print", &json!({"test": "spring"})).is_err());

    // Nothing measured: what to expect, and nothing to keep.
    let v = ok(&mut s, "compare_test_print", json!({"test": "bend", "material": "pla"}));
    assert!(v["times_usual"].is_null() && v["keep"].is_null() && n(&v["weight_g"]) > 0.0);
    let (grams, down) = (n(&v["weight_g"]), n(&v["expected"]));
    // It goes down a fifth further: about a fifth softer.
    let v = ok(&mut s, "compare_test_print", json!({"test": "bend", "material": "pla", "weight": grams, "moved": 1.25 * down}));
    near(n(&v["times_usual"]), 0.8, 0.02);
    near(n(&v["keep"]["stiffness"]), n(&v["times_usual"]), 0.001);
    near(n(&v["value"]["yours"]), n(&v["times_usual"]) * n(&v["value"]["usual"]), 0.001);
    // Slides at 45 degrees: friction 1, too much to believe; at 25: 0.47.
    let v = ok(&mut s, "compare_test_print", json!({"test": "slide", "raised": 150.0 * 25f64.to_radians().sin()}));
    near(n(&v["keep"]["friction"]), 25f64.to_radians().tan(), 0.002);
    let v = ok(&mut s, "compare_test_print", json!({"test": "slide", "raised": 106.1}));
    assert_eq!((&v["doubts"], &v["keep"]), (&json!(["far-off"]), &Value::Null));
}

#[test]
fn any_spring_can_be_compared_and_bought_ones_are_refused() {
    let mut s = session();
    let coil = ok(&mut s, "add_coil_spring", json!({"material": "petg"}));
    let clock = ok(&mut s, "add_clock_spring", json!({"material": "petg", "position": [60, 0, 0]}));
    for (made, arm) in [(&coil, None), (&clock, Some(40.0))] {
        let mut args = json!({"test": "spring", "spring": made["id"]});
        if let Some(a) = arm {
            args["arm"] = json!(a);
        }
        let v = ok(&mut s, "compare_test_print", args.clone());
        assert_eq!(v["unit"], if arm.is_some() { "degrees" } else { "mm" });
        // As expected, and then with twice the weight for the same way.
        args["weight"] = v["weight_g"].clone();
        args["moved"] = v["expected"].clone();
        near(n(&ok(&mut s, "compare_test_print", args.clone())["times_usual"]), 1.0, 0.01);
        args["weight"] = json!(2.0 * n(&v["weight_g"]));
        near(n(&ok(&mut s, "compare_test_print", args)["keep"]["stiffness"]), 2.0, 0.02);
    }
    let steel = ok(&mut s, "add_coil_spring", json!({"material": "spring-steel", "wire": 1}))["id"].clone();
    let cube = ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5}))["id"].clone();
    for (args, word) in [(json!({"test": "spring", "spring": steel}), "bought"), (json!({"test": "spring", "spring": cube}), "not a spring"), (json!({"test": "spring"}), "which `spring`"), (json!({"test": "taste"}), "not a test")] {
        let e = s.call("compare_test_print", &args).unwrap_err().to_string();
        assert!(e.contains(word), "{args}: {e}");
    }
}

#[test]
fn the_time_of_a_real_one_gives_its_friction() {
    // A gear with a clock spring, let go: it swings to rest, and the more
    // friction there is, the sooner.
    let mut s = session();
    let gear = ok(&mut s, "add_gear", json!({"module": 1.5, "teeth": 48, "thickness": 6, "bore": 6}))["id"].clone();
    ok(&mut s, "add_cylinder", json!({"diameter": 5.6, "height": 8}));
    let joint = ok(&mut s, "add_joint", json!({"part": gear, "kind": "hinge", "axis": [0, 0, 1], "origin": [0, 0, 0]}))["joint"].clone();
    ok(&mut s, "attach_spring", json!({"joint": joint, "rate": 0.05, "most": 720}));
    let ran = |s: &mut Session, more: Value| {
        let mut args = json!({"joint": joint, "from": 360, "down": [0, 0, 1]});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        ok(s, "run_mechanism", args)
    };
    let real = ran(&mut s, json!({"friction": 0.42}));
    let v = ran(&mut s, json!({"took": real["seconds"]}));
    assert!(n(&v["real"]["times"]) < 1.0, "more friction, a shorter run: {}", v["real"]);
    near(n(&v["real"]["friction"]), 0.42, 0.12);
    // The way tells it better, and leaves the time as a check.
    let v = ran(&mut s, json!({"went": real["turns"], "took": real["seconds"]}));
    near(n(&v["real"]["friction"]), 0.42, 0.05);
    near(n(&v["real"]["seconds_with_it"]), n(&real["seconds"]), 0.1);
    // No friction makes it run for an hour.
    let v = ran(&mut s, json!({"took": 3000}));
    assert!(v["real"]["friction"].is_null() && n(&v["real"]["between"][1]) < 3000.0, "{}", v["real"]);
}
