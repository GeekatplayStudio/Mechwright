//! Mechanisms that run: checked against motions with known answers.

use std::sync::Arc;

use gp_kernel::glam::DVec3;
use gp_kernel::gears::GearSpec;
use gp_kernel::run::{End, Run, Setup, Weighed, run};
use gp_kernel::scene::{Document, Id, JointKind, Link};
use gp_kernel::shape::{Fill, Shape, Transform};
use gp_kernel::spring_work::SpringWork;

fn setup(joint: Id, from: f64) -> Setup {
    Setup { joint, from, to: None, seconds: 60.0, push: 0.0, loads: Vec::new(), down: None, friction: 0.0, wheels: None, knocked: None }
}

struct NoFonts;
impl gp_kernel::text::FontProvider for NoFonts {
    fn font(&self, _: &str) -> Option<Arc<Vec<u8>>> {
        None
    }
}

fn weigh(doc: &Document, grams: f64) -> Vec<Weighed> {
    doc.parts.iter().map(|p| Weighed::new(p.id, Arc::new(p.solid(&NoFonts).unwrap().mesh()), grams)).collect()
}

/// A block of `grams` on a slider along X with a spring of `rate` N/mm.
fn block(grams: f64, rate: f64) -> (Document, Vec<Weighed>, Id) {
    let mut doc = Document::default();
    let part = doc.add(Shape::Box { size: [10.0, 10.0, 10.0] }, Fill::Solid, Transform::default());
    let joint = doc.add_joint(part, JointKind::Slider, [0.0; 3], [1.0, 0.0, 0.0]);
    doc.springs.push(SpringWork { id: 90, joint, part: None, rate, most: 0.0, loaded: 0.0, gain: 1.0, room: None });
    let parts = weigh(&doc, grams);
    (doc, parts, joint)
}

fn near(a: f64, b: f64, share: f64) {
    assert!((a - b).abs() <= share * b.abs(), "{a} is not {b}");
}

/// The books balance: what is given is used.
fn balanced(r: &Run) {
    let b = &r.books;
    let used = b.teeth + b.bearings + b.rubbing + b.knocks + b.rolling + b.load + b.lifted + b.moving;
    near(used, b.given, 0.01);
}

#[test]
fn a_block_let_go_by_a_spring() {
    // 100 g and 0.5 N/mm, pushed in 20 mm: v = x √(k/m) = 1414 mm/s, after a
    // quarter of 2π √(m/k).
    let (doc, parts, joint) = block(100.0, 0.5);
    let r = run(&doc, &parts, &Setup { to: Some(0.0), ..setup(joint, 20.0) }).unwrap();
    assert_eq!(r.end, End::Arrived);
    near(r.fastest, 20.0 * (0.5f64 / 0.1 * 1000.0).sqrt(), 0.002);
    near(r.seconds, std::f64::consts::FRAC_PI_2 * (0.1f64 / 500.0).sqrt(), 0.01);
    near(r.books.given, 0.5 * 0.5 * 400.0, 0.001);
    balanced(&r);
}

#[test]
fn friction_stops_it_where_the_energy_is_used_up() {
    // It slides freely once the spring is past: ½kx² = µmg·s.
    let (doc, parts, joint) = block(100.0, 0.02);
    let r = run(&doc, &parts, &Setup { friction: 0.3, down: Some(DVec3::NEG_Z), ..setup(joint, 50.0) }).unwrap();
    assert_eq!(r.end, End::Rest);
    near(50.0 - r.to, 0.5 * 0.02 * 2500.0 / (0.3 * 0.1 * 9.81), 0.005);
    balanced(&r);
    // Too weak to start: 0.02 N/mm at 10 mm against 0.294 N.
    let r = run(&doc, &parts, &Setup { friction: 0.3, down: Some(DVec3::NEG_Z), ..setup(joint, 10.0) }).unwrap();
    assert_eq!(r.end, End::Stuck);
    near(r.margin.unwrap().0, 0.2 / 0.2943, 0.01);
}

#[test]
fn a_pendulum_keeps_time() {
    // A bob 200 mm under its hinge, turned aside by 10 degrees.
    let mut doc = Document::default();
    let part = doc.add(Shape::Sphere { radius: 5.0, segments: 32 }, Fill::Solid, Transform::at([0.0, 0.0, -205.0]));
    let joint = doc.add_joint(part, JointKind::Hinge, [0.0; 3], [0.0, 1.0, 0.0]);
    let r = run(&doc, &weigh(&doc, 50.0), &Setup { down: Some(DVec3::NEG_Z), seconds: 10.0, ..setup(joint, 10.0) }).unwrap();
    assert_eq!(r.end, End::Running);
    let period = std::f64::consts::TAU * (0.2f64 / 9.81).sqrt() * (1.0 + 10f64.to_radians().powi(2) / 16.0);
    // Each time it passes the bottom.
    let passes = r.line.windows(2).filter(|w| (w[0][1] > 0.0) != (w[1][1] > 0.0)).count() as f64;
    assert!((passes - 10.0 / period * 2.0).abs() <= 1.0, "{passes} against {}", 10.0 / period * 2.0);
}

#[test]
fn a_motor_spins_up_a_wheel_and_its_gears() {
    let mut doc = Document::default();
    let spec = |teeth| GearSpec { teeth, module: 2.0, thickness: 10.0, bore: 0.0, ..Default::default() };
    let (joint, _) = doc.add_gear_pair(spec(20), spec(40), [0.0; 3]).unwrap();
    let parts = weigh(&doc, 100.0);
    let about = |w: &Weighed| w.inertia.z_axis.z;
    let r = run(&doc, &parts, &Setup { push: 50.0, to: Some(3600.0), ..setup(joint, 0.0) }).unwrap();
    // ½ I ω² = M φ, the second gear at half the speed.
    let inertia = (about(&parts[0]) + about(&parts[1]) / 4.0) * 1e-6;
    let speed = (2.0 * 50.0 * 20.0 * std::f64::consts::PI / inertia).sqrt().to_degrees();
    near(r.fastest, speed, 0.002);
    balanced(&r);
    // With friction the losses in the teeth and the bearings show, and a
    // load on the second gear takes its share.
    let second = doc.joints[1].id;
    let r = run(&doc, &parts, &Setup { push: 50.0, to: Some(3600.0), friction: 0.3, loads: vec![(second, 60.0)], ..setup(joint, 0.0) }).unwrap();
    near(r.books.load, 60.0 * 10.0 * std::f64::consts::PI, 1e-6);
    // 4 % of what goes on, and bearings of 3 mm on wheels of 20 and 40 mm.
    // Only what the second gear needs goes through the teeth.
    let share = about(&parts[1]) / 4.0 * 1e-6 / inertia;
    let on = r.books.load + r.books.moving * share;
    let teeth = on * (1.0 + 0.9 / 40.0);
    near(r.books.teeth, teeth * 0.04 / 0.96, 0.001);
    near(r.books.bearings, on * 0.9 / 40.0 + teeth * 0.9 / 20.0, 0.001);
    balanced(&r);
}

/// A wheel with an anchor that swings once for each of its 15 teeth.
fn clockwork() -> (Document, Vec<Weighed>, Id) {
    let mut doc = Document::default();
    let wheel = doc.add(Shape::Cylinder { radius: 15.0, top_radius: 15.0, height: 4.0, segments: 48 }, Fill::Solid, Transform::default());
    let anchor = doc.add(Shape::Box { size: [30.0, 10.0, 4.0] }, Fill::Solid, Transform::at([0.0, 25.0, 0.0]));
    let lead = doc.add_joint(wheel, JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]);
    let swing = doc.add_joint(anchor, JointKind::Hinge, [0.0, 25.0, 0.0], [0.0, 0.0, 1.0]);
    doc.links.push(Link { swing: 5.0, cycles: 15.0, ..Link::plain(lead, swing, 0.0) });
    let parts = weigh(&doc, 20.0);
    (doc, parts, lead)
}

#[test]
fn an_anchor_holds_the_speed() {
    let (doc, parts, lead) = clockwork();
    let at = |push: f64, to: f64| run(&doc, &parts, &Setup { push, to: Some(to), friction: 0.2, ..setup(lead, 0.0) }).unwrap();
    let (short, long) = (at(2.0, 3600.0), at(2.0, 7200.0));
    assert!(long.joints[1].knocked && !long.joints[0].knocked);
    // It does not get faster and faster: twice the way takes twice the time.
    near(long.seconds / short.seconds, 2.0, 0.05);
    // Four times the push, twice the speed.
    near(at(8.0, 7200.0).seconds, long.seconds / 2.0, 0.05);
    assert!(long.books.knocks > 0.5 * long.books.given, "{:?}", long.books);
    near(long.joints[1].swings, 300.0, 0.01);
    balanced(&long);
    // Led and not knocked, it would keep what it gave and race away.
    let free = run(&doc, &parts, &Setup { push: 2.0, to: Some(7200.0), knocked: Some(Vec::new()), ..setup(lead, 0.0) }).unwrap();
    assert!(free.seconds < 0.6 * long.seconds);
}

#[test]
fn wheels_carry_the_weight() {
    // 200 g on wheels of 40 mm, pushed by 20 N·mm: 1 N, less the rolling.
    let mut doc = Document::default();
    let wheel = doc.add(Shape::Cylinder { radius: 20.0, top_radius: 20.0, height: 4.0, segments: 64 }, Fill::Solid, Transform::default());
    let lead = doc.add_joint(wheel, JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]);
    let parts = weigh(&doc, 0.001);
    let s = Setup { push: 20.0, to: Some(720.0), down: Some(DVec3::NEG_Y), wheels: Some(gp_kernel::run::Wheels { joints: vec![lead], diameter: 40.0, grams: 200.0 }), ..setup(lead, 0.0) };
    let r = run(&doc, &parts, &s).unwrap();
    let way: f64 = 720f64.to_radians() * 0.02;
    let speed = (2.0 * (1.0 - 0.03 * 0.2 * 9.81) * way / 0.2).sqrt();
    near(r.fastest.to_radians() * 0.02, speed, 0.003);
    balanced(&r);
}

#[test]
fn a_bearing_is_found() {
    let mut doc = Document::default();
    let tube = |r: f64, hole: f64, h: f64| {
        let out = gp_kernel::shape::Child::new(Shape::Cylinder { radius: r, top_radius: r, height: h, segments: 48 }, Fill::Solid, Transform::default());
        let inner = gp_kernel::shape::Child::new(Shape::Cylinder { radius: hole, top_radius: hole, height: h + 2.0, segments: 48 }, Fill::Solid, Transform::at([0.0, 0.0, -1.0]));
        Shape::Group { op: gp_kernel::mesh::BoolOp::Subtract, children: vec![out, inner] }
    };
    let wheel = doc.add(tube(20.0, 4.4, 8.0), Fill::Solid, Transform::default());
    doc.add(Shape::Cylinder { radius: 4.0, top_radius: 4.0, height: 20.0, segments: 48 }, Fill::Solid, Transform::default());
    let lead = doc.add_joint(wheel, JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]);
    let r = run(&doc, &weigh(&doc, 10.0), &Setup { push: 10.0, friction: 0.3, to: Some(360.0), ..setup(lead, 0.0) }).unwrap();
    assert!(r.joints[0].found);
    near(r.joints[0].bearing, 4.0, 0.02);
}

#[test]
fn a_wound_spring_swings_a_wheel_back() {
    // Held at both ends it pulls back past free: a balance wheel.
    let mut doc = Document::default();
    let part = doc.add(Shape::Cylinder { radius: 20.0, top_radius: 20.0, height: 5.0, segments: 64 }, Fill::Solid, Transform::default());
    let joint = doc.add_joint(part, JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]);
    doc.springs.push(SpringWork { id: 90, joint, part: None, rate: 0.5, most: 0.0, loaded: 0.0, gain: 1.0, room: None });
    let parts = weigh(&doc, 100.0);
    let r = run(&doc, &parts, &Setup { seconds: 3.0, ..setup(joint, 90.0) }).unwrap();
    // T = 2π √(I/k): I = m r²/2, k in N·mm for each radian.
    let period = std::f64::consts::TAU * (0.5 * 0.1 * 400.0 / 1000.0 / 0.5f64.to_degrees()).sqrt();
    let crossings = r.line.windows(2).filter(|w| (w[0][1] > 0.0) != (w[1][1] > 0.0)).count() as f64;
    assert!((crossings - 2.0 * 3.0 / period).abs() <= 1.5, "{crossings} in 3 s, period {period}");
    assert!(r.line.iter().all(|p| p[1] >= -91.0));
}

mod commands {
    //! The same through the commands.
    use gp_kernel::api::Session;
    use gp_kernel::shape::Shape;
    use serde_json::{Value, json};

    fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
        s.call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"))
    }

    fn moved(s: &Session, part: u64) -> f64 {
        match &s.doc.part(part).unwrap().shape {
            Shape::Spring(x) => x.moved,
            _ => panic!("not a spring"),
        }
    }

    fn joint(s: &mut Session, part: u64, kind: &str, axis: [f64; 3], origin: [f64; 3]) -> u64 {
        ok(s, "add_joint", json!({"part": part, "kind": kind, "axis": axis, "pivot": origin}))["joint"].as_u64().unwrap()
    }

    /// A barrel turned by a clock spring, that drives a small gear.
    fn barrel() -> (Session, u64, u64, u64) {
        let mut s = Session::new(Box::new(super::NoFonts), Vec::new());
        let pair = ok(&mut s, "add_gear_pair", json!({"module": 1.5, "teeth": 48, "mate_teeth": 16, "thickness": 6, "bore": 6}));
        let lead = s.doc.links[0].driver;
        let spring = ok(&mut s, "add_clock_spring", json!({"position": [0, 0, 10]}))["id"].as_u64().unwrap();
        assert!(pair.is_object());
        let gear = s.doc.joints.iter().find(|j| j.id == s.doc.links[0].driven).unwrap().part;
        (s, lead, spring, gear)
    }

    #[test]
    fn a_clock_spring_runs_a_train_and_is_drawn_wound() {
        let (mut s, lead, spring, gear) = barrel();
        let a = ok(&mut s, "attach_spring", json!({"joint": lead, "part": spring}));
        assert_eq!(a["part"], spring);
        let gain = a["movement_per_unit"].as_f64().unwrap();
        s.doc.drive_past(lead, 90.0 / gain);
        assert!((moved(&s, spring) - 90.0).abs() < 1e-6);
        // Printed and exported as it is made.
        let free = s.doc.part(spring).unwrap().at_rest().into_owned();
        assert!(matches!(&free.shape, Shape::Spring(x) if x.moved == 0.0));
        assert!(free.same_made(s.doc.part(spring).unwrap()));
        s.doc.drive(lead, 0.0);
        let before = s.doc.clone();
        let r = ok(&mut s, "run_mechanism", json!({"down": [0, 0, 0]}));
        assert_eq!(s.doc, before, "a check moves nothing");
        assert_eq!((&r["runs"], &r["joint"]), (&json!(true), &json!(lead)), "{r}");
        assert!(r["seconds"].as_f64().unwrap() > 0.0 && r["line"].as_array().unwrap().len() > 5);
        assert!(r["spring_at_start"]["limit"].as_f64().unwrap() >= r["spring_at_start"]["moved"].as_f64().unwrap());
        assert!(r["push_to_need"]["times"].as_f64().unwrap() > 1.0, "{}", r["push_to_need"]);
        // More friction, a shorter way or none at all.
        let hard = ok(&mut s, "run_mechanism", json!({"down": [0, 0, 0], "friction": 1.2}));
        assert!(hard["way"].as_f64() <= r["way"].as_f64());
        // The second gear as a wheel: by its part, as wide as it is.
        let wide = ok(&mut s, "run_mechanism", json!({"down": [0, 0, 0], "wheels": [gear], "weight": 50}));
        let given = ok(&mut s, "run_mechanism", json!({"down": [0, 0, 0], "wheels": [gear], "weight": 50, "wheel_diameter": 27}));
        let (wide, given) = (wide["rolls_mm"].as_f64().unwrap(), given["rolls_mm"].as_f64().unwrap());
        assert!(wide > 0.0 && (wide / given - 1.0).abs() < 0.1, "{wide} {given}");
        // Taken off it is free again, and nothing pushes any more.
        s.doc.drive_past(lead, 90.0 / gain);
        ok(&mut s, "detach_spring", json!({"spring": spring}));
        assert_eq!(moved(&s, spring), 0.0);
        assert!(s.call("run_mechanism", &json!({"joint": lead, "down": [0, 0, 0]})).is_err());
    }

    #[test]
    fn a_coil_follows_a_slider_and_goes_with_its_joint() {
        let mut s = Session::new(Box::new(super::NoFonts), Vec::new());
        let lid = ok(&mut s, "add_box", json!({"width": 30, "depth": 30, "height": 4, "position": [0, 0, 47]}))["id"].as_u64().unwrap();
        let slide = joint(&mut s, lid, "slider", [0.0, 0.0, -1.0], [0.0; 3]);
        let spring = ok(&mut s, "add_coil_spring", json!({"length": 45}))["id"].as_u64().unwrap();
        let a = ok(&mut s, "attach_spring", json!({"joint": slide, "part": spring}));
        assert_eq!(a["movement_per_unit"], 1.0, "{a}");
        s.doc.drive(slide, 5.0);
        assert!((moved(&s, spring) - 5.0).abs() < 1e-9);
        let mesh = s.doc.part(spring).unwrap().solid(&super::NoFonts).unwrap().mesh();
        let top = mesh.positions.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        assert!((top - 40.0).abs() < 0.4, "{top}");
        // Saved and read again it is still attached.
        let again = gp_kernel::scene::Document::from_json(&s.doc.to_json().unwrap()).unwrap();
        assert_eq!(again.springs, s.doc.springs);
        // Attached again it is one spring, not two.
        ok(&mut s, "attach_spring", json!({"joint": slide, "part": spring, "loaded": 2}));
        assert_eq!(s.doc.springs.len(), 1);
        assert!((moved(&s, spring) - 7.0).abs() < 1e-9);
        ok(&mut s, "remove_joint", json!({"joint": slide}));
        assert!(s.doc.springs.is_empty() && moved(&s, spring) == 0.0);
    }

    #[test]
    fn what_cannot_push_is_refused_in_words() {
        let mut s = Session::new(Box::new(super::NoFonts), Vec::new());
        let lid = ok(&mut s, "add_box", json!({"width": 30, "depth": 30, "height": 4}))["id"].as_u64().unwrap();
        let slide = joint(&mut s, lid, "slider", [1.0, 0.0, 0.0], [0.0; 3]);
        let coil = ok(&mut s, "add_coil_spring", json!({}))["id"].as_u64().unwrap();
        for (args, word) in [
            (json!({"joint": slide, "part": coil}), "does not push along"),
            (json!({"joint": slide, "part": lid}), "not a spring"),
            (json!({"joint": slide}), "`rate`"),
            (json!({"joint": 999, "rate": 1}), "no joint"),
            (json!({"joint": slide, "rate": 1, "room": [10, 5, 1]}), "`room`"),
        ] {
            let e = s.call("attach_spring", &args).unwrap_err().to_string();
            assert!(e.contains(word), "{args}: {e}");
        }
        let e = s.call("run_mechanism", &json!({"down": [0, 0, 0]})).unwrap_err().to_string();
        assert!(e.contains("nothing pushes"), "{e}");
        assert!(s.doc.springs.is_empty());
    }

    #[test]
    fn a_spring_drawn_by_hand_is_not_a_collision() {
        let mut s = Session::new(Box::new(super::NoFonts), Vec::new());
        ok(&mut s, "add_cylinder", json!({"diameter": 20, "height": 4}));
        let hub = ok(&mut s, "add_box", json!({"width": 12, "depth": 4, "height": 10}))["id"].as_u64().unwrap();
        let turn = joint(&mut s, hub, "hinge", [0.0, 0.0, 1.0], [0.0; 3]);
        assert_eq!(ok(&mut s, "check_motion", json!({"steps": 12}))["collisions"].as_array().unwrap().len(), 1);
        // The room has to hold all of the overlap.
        for (room, hits) in [([22.0, -1.0, 2.0], 1), ([22.0, -1.0, 5.0], 0)] {
            let known = s.doc.springs.first().map(|w| w.id);
            let mut args = json!({"joint": turn, "rate": 0.5, "room": room});
            if let Some(id) = known {
                args["spring"] = json!(id);
            }
            ok(&mut s, "attach_spring", args);
            let r = ok(&mut s, "check_motion", json!({"steps": 12}));
            assert_eq!(r["collisions"].as_array().unwrap().len(), hits, "{r}");
            assert_eq!(r["springs"].is_array(), hits == 0);
        }
    }
}
