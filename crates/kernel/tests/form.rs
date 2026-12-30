//! Scaling, tilting, twisting and bending of whole parts.

use gp_kernel::api::Session;
use gp_kernel::mesh::BoolOp;
use gp_kernel::shape::Shape;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn near(a: f64, b: f64, off: f64) -> bool {
    (a - b).abs() <= off * b.abs().max(1.0)
}

fn bar(s: &mut Session) -> u64 {
    s.call("add_box", &json!({"width": 10, "depth": 20, "height": 60})).unwrap()["id"].as_u64().unwrap()
}

fn size(v: &Value) -> [f64; 3] {
    serde_json::from_value(v["size_mm"].clone()).unwrap()
}

#[test]
fn each_change_does_what_it_says() {
    let mut s = session();
    let id = bar(&mut s);
    let mut form = |v: Value| {
        let mut v = v;
        v["id"] = json!(id);
        v["reset"] = json!(true);
        s.call("form_part", &v).unwrap_or_else(|e| panic!("{v}: {e}"))
    };
    let box_volume = 12000.0;
    let v = form(json!({"scale": [2, 1, 0.5]}));
    assert_eq!(size(&v), [20.0, 20.0, 30.0]);
    // Leaning keeps the volume; the top moves by the tangent of the angle.
    let v = form(json!({"tilt": [45, 0]}));
    assert!(near(size(&v)[0], 70.0, 1e-6) && near(v["volume_mm3"].as_f64().unwrap(), box_volume, 1e-6), "{v}");
    // Twisting and bending keep it as well, bar the facets.
    for change in [json!({"twist": [0, 0, 180]}), json!({"twist": [120, 0, 0]}), json!({"bend": [90, 0]}), json!({"bend": [0, -120]})] {
        let v = form(change.clone());
        assert!(near(v["volume_mm3"].as_f64().unwrap(), box_volume, 0.03), "{change}: {v}");
    }
    // A quarter bend stands on its foot and reaches out by its radius.
    let v = form(json!({"bend": [90, 0]}));
    let radius = 60.0 / std::f64::consts::FRAC_PI_2;
    assert!(near(size(&v)[0], radius + 5.0, 0.02) && near(size(&v)[2], radius + 5.0, 0.02), "{v}");
    let v = form(json!({"taper": [50, 50]}));
    assert_eq!(size(&v), [10.0, 20.0, 60.0]);
    assert!(near(v["volume_mm3"].as_f64().unwrap(), box_volume * 7.0 / 12.0, 0.01), "{v}");
    assert!(near(size(&form(json!({"squeeze": 50})))[0], 15.0, 0.01));
    assert!(form(json!({"squeeze": -50}))["volume_mm3"].as_f64().unwrap() < box_volume * 0.6);
    // And back to where it was.
    assert_eq!(size(&form(json!({}))), [10.0, 20.0, 60.0]);
}

#[test]
fn everything_at_once_is_still_printable_and_is_kept() {
    let mut s = session();
    let id = s.call("add_cylinder", &json!({"diameter": 20, "height": 50, "wall": 2})).unwrap()["id"].as_u64().unwrap();
    s.call("form_part", &json!({"id": id, "scale": [1.5, 1, 1], "twist": [0, 0, 60], "bend": [40, 20], "taper": [70, 120], "squeeze": -20, "tilt": [5, 5]})).unwrap();
    let part = s.call("get_part", &json!({"id": id})).unwrap();
    assert_eq!(part["print_ready"], json!(true), "{part}");
    assert_eq!(part["form"]["twist"], json!([0.0, 0.0, 60.0]));
    // One value changed leaves the others.
    let v = s.call("form_part", &json!({"id": id, "tilt": [0, 0]})).unwrap();
    assert_eq!(v["form"]["squeeze"], json!(-0.2));
    // It goes into a file and comes back.
    let text = serde_json::to_string(&s.doc).unwrap();
    assert_eq!(serde_json::from_str::<gp_kernel::scene::Document>(&text).unwrap(), s.doc);
}

#[test]
fn a_bent_part_can_be_combined_taken_apart_and_cut() {
    let mut s = session();
    let id = bar(&mut s);
    s.call("form_part", &json!({"id": id, "bend": [60, 0]})).unwrap();
    let whole = s.call("get_part", &json!({"id": id})).unwrap()["volume_mm3"].as_f64().unwrap();
    let peg = s.call("add_box", &json!({"width": 4, "depth": 4, "height": 4, "position": [0, 0, 5]})).unwrap()["id"].as_u64().unwrap();
    let form = s.doc.part(id).unwrap().form;
    let both = s.doc.combine(&[id, peg], BoolOp::Subtract).unwrap();
    let cut = s.call("get_part", &json!({"id": both})).unwrap()["volume_mm3"].as_f64().unwrap();
    assert!(near(whole - cut, 64.0, 0.01), "{whole} {cut}");
    let apart = s.doc.separate(both);
    assert_eq!(s.doc.part(apart[0]).unwrap().form, form);
    assert!(matches!(s.doc.part(apart[0]).unwrap().shape, Shape::Box { .. }));
    // Cut in two it is a finished solid, and is not bent a second time.
    s.call("cut_plane", &json!({"part": apart[0], "normal": [0, 0, 1], "offset": 20})).unwrap();
    let halves: f64 = s.doc.parts.iter().filter(|p| p.id != apart[1]).map(|p| p.solid(&NoFonts).unwrap().volume()).sum();
    assert!(near(halves, whole, 0.001), "{halves} {whole}");
}

#[test]
fn what_cannot_work_is_refused_and_changes_nothing() {
    let mut s = session();
    let id = s.call("add_box", &json!({"width": 60, "depth": 20, "height": 10})).unwrap()["id"].as_u64().unwrap();
    let before = s.doc.clone();
    let e = s.call("form_part", &json!({"id": id, "bend": [90, 0]})).unwrap_err();
    assert!(e.to_string().contains("the bend is at most 18 degrees"), "{e}");
    assert!(s.call("form_part", &json!({"id": id, "scale": [0, 1, 1]})).is_err());
    assert_eq!(s.doc, before);
    s.call("form_part", &json!({"id": id, "bend": [18, 0]})).unwrap();
    let gear = s.call("add_gear", &json!({"module": 2, "teeth": 20, "thickness": 6})).unwrap()["id"].as_u64().unwrap();
    assert!(s.call("form_part", &json!({"id": gear, "scale": [2, 2, 2]})).is_err());
}

#[test]
fn sizes_take_up_a_stretch_when_they_can() {
    let mut s = session();
    for (tool, args) in [
        ("add_box", json!({"width": 10, "depth": 20, "height": 30})),
        ("add_cylinder", json!({"diameter": 10, "height": 30})),
        ("add_sphere", json!({"diameter": 12})),
        ("add_pyramid", json!({"sides": 5, "diameter": 20, "height": 15})),
    ] {
        let id = s.call(tool, &args).unwrap()["id"].as_u64().unwrap();
        for by in [[2.0, 2.0, 2.0], [1.5, 1.0, 1.0], [1.0, 1.0, 0.5]] {
            let mut part = s.doc.part(id).unwrap().clone();
            let (lo, hi) = part.solid(&NoFonts).unwrap().bounds();
            part.form.scale = part.shape.stretch(by);
            let (a, b) = part.solid(&NoFonts).unwrap().bounds();
            for i in 0..3 {
                assert!(near(a[i], lo[i] * by[i], 1e-3) && near(b[i], hi[i] * by[i], 1e-3), "{tool} {by:?}: {a} {b}");
            }
            if by[0] == by[1] {
                assert!(part.form.is_plain(), "{tool} {by:?}");
            }
        }
    }
}
