//! Input that a damaged file, a script or a large number could bring:
//! each must be refused in words, or handled, and never bring the
//! program down or leave the project half changed.

use gp_kernel::api::Session;
use gp_kernel::scene::Document;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} failed: {e}"))
}

fn id(v: &Value) -> u64 {
    v["id"].as_u64().expect("an id")
}

#[test]
fn copies_round_a_circle_have_a_limit() {
    let mut s = session();
    let a = id(&ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5})));
    assert!(s.call("circular_copy", &json!({"ids": [a], "count": 100_000})).is_err());
    assert_eq!(s.doc.parts.len(), 1);
}

#[test]
fn a_new_joint_takes_the_links_of_the_old_one_with_it() {
    let mut s = session();
    let a = id(&ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5})));
    let b = id(&ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5, "position": [20, 0, 0]})));
    let ja = ok(&mut s, "add_joint", json!({"part": a, "kind": "hinge"}))["joint"].as_u64().unwrap();
    let jb = ok(&mut s, "add_joint", json!({"part": b, "kind": "hinge"}))["joint"].as_u64().unwrap();
    ok(&mut s, "link_joints", json!({"driver": ja, "driven": jb}));
    assert_eq!(s.doc.links.len(), 1);
    ok(&mut s, "add_joint", json!({"part": b, "kind": "slider"}));
    assert!(s.doc.links.is_empty(), "a link to a joint that is gone");
    assert!(s.doc.links.iter().all(|l| s.doc.joints.iter().any(|j| j.id == l.driven)));
}

#[test]
fn a_copy_follows_the_copy_of_what_it_was_attached_to() {
    let mut s = session();
    let a = id(&ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5})));
    let b = id(&ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5, "position": [20, 0, 0]})));
    ok(&mut s, "set_parent", json!({"ids": [b], "parent": a}));
    let made = ok(&mut s, "duplicate_parts", json!({"ids": [a, b]}));
    let new: Vec<u64> = made["ids"].as_array().expect("ids").iter().map(|v| v.as_u64().unwrap()).collect();
    let child = s.doc.parts.iter().find(|p| p.id == new[1]).unwrap();
    assert_eq!(child.parent, Some(new[0]));
}

#[test]
fn combining_a_part_with_what_hangs_under_it_makes_no_circle() {
    let mut s = session();
    let b = id(&ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10})));
    let c = id(&ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [30, 0, 0]})));
    let a = id(&ok(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [5, 0, 0]})));
    ok(&mut s, "set_parent", json!({"ids": [c], "parent": b}));
    ok(&mut s, "set_parent", json!({"ids": [a], "parent": c}));
    // `a` comes first and follows `c`, which itself follows `b`.
    let _ = s.call("combine", &json!({"ids": [a, b], "operation": "join"}));
    for part in &s.doc.parts {
        let (mut at, mut steps) = (part.parent, 0);
        while let Some(up) = at {
            steps += 1;
            assert!(steps < 100, "part {} hangs under itself", part.id);
            at = s.doc.parts.iter().find(|p| p.id == up).and_then(|p| p.parent);
        }
    }
}

#[test]
fn a_file_with_one_number_twice_is_refused() {
    let mut s = session();
    ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5}));
    let mut v: Value = serde_json::from_str(&s.doc.to_json().unwrap()).unwrap();
    let again = v["parts"][0].clone();
    v["parts"].as_array_mut().unwrap().push(again);
    assert!(Document::from_json(&v.to_string()).is_err());
    // A counter behind the parts would hand out a number that is taken.
    let mut v: Value = serde_json::from_str(&s.doc.to_json().unwrap()).unwrap();
    v["next_id"] = json!(1);
    let doc = Document::from_json(&v.to_string()).unwrap();
    assert!(doc.next_id > doc.parts[0].id);
}

#[test]
fn a_script_nested_without_end_is_refused() {
    let mut s = session();
    let deep = format!("x = {}1{}", "(".repeat(20_000), ")".repeat(20_000));
    assert!(s.call("run_script", &json!({"text": deep})).is_err());
    let minus = format!("x = {}1", "-".repeat(20_000));
    assert!(s.call("run_script", &json!({"text": minus})).is_err());
    assert!(s.call("run_script", &json!({"text": "x = ((1 + 2) * -3)"})).is_ok());
}

#[test]
fn a_hollow_cone_keeps_its_wall_to_the_tip() {
    let mut s = session();
    let solid = id(&ok(&mut s, "add_cylinder", json!({"diameter": 40, "height": 40, "top_diameter": 0})));
    let hollow = id(&ok(&mut s, "add_cylinder", json!({"diameter": 40, "height": 40, "top_diameter": 0, "wall": 2, "open_top": false, "position": [60, 0, 0]})));
    let volume = |s: &mut Session, id: u64| ok(s, "get_part", json!({"id": id}))["volume_mm3"].as_f64().expect("a volume");
    let (full, shell) = (volume(&mut s, solid), volume(&mut s, hollow));
    // Before, the hollow reached past the tip and the cone had a hole there.
    assert!(shell > 0.2 * full && shell < 0.9 * full, "{shell} of {full}");
    assert_eq!(ok(&mut s, "get_part", json!({"id": hollow}))["print_ready"], true);
}

#[test]
fn a_fastener_made_larger_is_one_that_can_be_built() {
    use gp_kernel::fasteners::{FastenerKind, FastenerSpec, Head, MetricSize};
    use gp_kernel::shape::Shape;
    let mut s = session();
    let bolt = id(&ok(&mut s, "add_fastener", json!({"kind": "bolt", "size": "M3", "head": "pan", "length": 10, "simplified": true})));
    let Shape::Fastener(first) = s.doc.parts.iter().find(|p| p.id == bolt).unwrap().shape.clone() else { panic!("not a fastener") };
    for size in MetricSize::ALL {
        for head in [Head::SocketCap, Head::Hex, Head::Countersunk, Head::Pan] {
            let spec = FastenerSpec { size, kind: FastenerKind::Bolt { head, length: 12.0 }, ..first.clone() };
            if spec.build().is_err() {
                continue;
            }
            for times in [0.2, 0.5, 2.0, 4.0, 9.0] {
                let to = spec.scaled(times);
                assert!(to.build().is_ok(), "{size:?} {head:?} times {times}: {:?}", to.kind);
            }
        }
    }
    for kind in [FastenerKind::Nut, FastenerKind::Washer] {
        let spec = FastenerSpec { kind, ..first.clone() };
        for times in [0.2, 3.0, 9.0] {
            assert!(spec.scaled(times).build().is_ok());
        }
    }
}
