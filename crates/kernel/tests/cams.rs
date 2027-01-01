//! Cams worked out from the motion they give: checked by turning them
//! against their followers.

use glam::{DMat4, DVec3};
use gp_kernel::api::Session;
use gp_kernel::cams::{Rides, Wanted, build, gentle_base, laid_out, least_base, plan};
use gp_kernel::linkage::motion_curve;
use serde_json::json;

fn wanted(rides: Rides) -> Wanted {
    Wanted { points: vec![[0.0, 0.0], [90.0, 8.0], [180.0, 8.0], [270.0, 0.0]], between: "stop".into(), base_radius: 20.0, rides, thickness: 6.0, bore: 5.0, length: 40.0, clearance: 0.2 }
}

#[test]
fn a_round_cam_off_its_centre_comes_out_round() {
    // A flat face on a disc of radius 15, 5 mm off its centre, moves as
    // 15 + 5 cos: the textbook case, known exactly.
    let points: Vec<[f64; 2]> = (0..180).map(|i| [2.0 * f64::from(i), 5.0 * (2.0 * f64::from(i)).to_radians().cos()]).collect();
    let w = Wanted { points, between: "through".into(), base_radius: 10.0, ..wanted(Rides::Flat) };
    let cam = plan(&w).unwrap();
    let middle = glam::DVec2::new(5.0, 0.0);
    for p in &cam.outline {
        assert!((p.distance(middle) - 15.0).abs() < 0.02, "{p}: {}", p.distance(middle));
    }
    assert!((cam.face - 12.0).abs() < 0.3, "touched 5 mm to either side: {}", cam.face);
    // The same disc under a roller: its middle stays 15 + 5 mm from the
    // middle of the disc.
    let r = 5.0f64;
    let points: Vec<[f64; 2]> = (0..180).map(|i| {
        let a = (2.0 * f64::from(i)).to_radians();
        [2.0 * f64::from(i), 5.0 * a.cos() + ((15.0 + r).powi(2) - (5.0 * a.sin()).powi(2)).sqrt() - r]
    }).collect();
    let cam = plan(&Wanted { points, between: "through".into(), base_radius: 10.0, ..wanted(Rides::Roller(2.0 * r)) }).unwrap();
    for p in &cam.outline {
        assert!((p.distance(middle) - 15.0).abs() < 0.02, "{p}: {}", p.distance(middle));
    }
}

#[test]
fn the_follower_touches_the_cam_all_the_way_round() {
    for (rides, base) in [(Rides::Roller(10.0), 20.0), (Rides::Flat, 30.0)] {
        let w = Wanted { base_radius: base, ..wanted(rides) };
        let (parts, cam) = build(&w).unwrap();
        let curve = motion_curve(&w.points, "stop").unwrap();
        assert_eq!(parts.len(), if rides == Rides::Flat { 2 } else { 3 });
        let moves = &parts[1].curve;
        for degree in (0..360).step_by(15) {
            let i = degree * 2;
            assert!((moves[i] - (curve[i] - curve[0])).abs() < 0.06, "{rides:?} at {degree}: {} for {}", moves[i], curve[i]);
            let turned = parts[0].solid.transformed(&DMat4::from_rotation_z((degree as f64).to_radians()));
            let touch = if rides == Rides::Flat { 1 } else { 2 };
            let at = |more: f64| parts[touch].solid.transformed(&DMat4::from_translation(DVec3::from_array(parts[touch].pos) + DVec3::X * (moves[i] - moves[0] + more)));
            let overlap = |more: f64| turned.intersection_opt(&at(more)).map_or(0.0, |x| x.volume());
            assert!(overlap(0.0) < 0.05, "{rides:?} overlaps at {degree}: {}", overlap(0.0));
            assert!(overlap(-0.12) > 0.001, "{rides:?} hangs in the air at {degree}");
            // The bar over the cam never meets it.
            if touch == 2 {
                let bar = parts[1].solid.transformed(&DMat4::from_translation(DVec3::X * moves[i]));
                assert!(turned.intersection_opt(&bar).map_or(0.0, |x| x.volume()) < 1e-6);
            }
        }
        assert!((cam.lift - 8.0).abs() < 1e-9);
    }
    // The roller turns freely on its pin.
    let (parts, _) = build(&wanted(Rides::Roller(10.0))).unwrap();
    let roller = parts[2].solid.transformed(&DMat4::from_translation(DVec3::from_array(parts[2].pos)));
    assert!(roller.intersection_opt(&parts[1].solid).is_none_or(|x| x.volume() < 1e-9));
}

#[test]
fn a_curve_that_is_too_sharp_says_what_would_do() {
    // A flat face needs more room for the same motion.
    let w = Wanted { base_radius: 8.0, ..wanted(Rides::Flat) };
    let text = plan(&w).unwrap_err().to_string();
    let least = least_base(&w).unwrap().unwrap();
    assert!(text.contains(&format!("at least {least:.1} mm")), "{text}");
    assert!(plan(&Wanted { base_radius: least, ..w.clone() }).is_ok());
    assert!(plan(&Wanted { base_radius: least - 1.5, ..w }).is_err());
    // Even speed changes at once at a top, which no flat face can do.
    let w = Wanted { between: "straight".into(), base_radius: 30.0, ..wanted(Rides::Flat) };
    assert!(plan(&w).unwrap_err().to_string().contains("no cam can make this curve"));
    // A gentle push needs a larger cam too.
    let steep = Wanted { points: vec![[0.0, 0.0], [40.0, 15.0], [180.0, 0.0]], base_radius: 20.0, ..wanted(Rides::Roller(10.0)) };
    let cam = plan(&Wanted { base_radius: least_base(&steep).unwrap().unwrap().max(12.0), ..steep.clone() }).unwrap();
    assert!(cam.push_deg > 30.0 && cam.push_at < 40.0, "{} at {}", cam.push_deg, cam.push_at);
    let gentle = gentle_base(&steep).unwrap().unwrap();
    assert!(plan(&Wanted { base_radius: gentle, ..steep }).unwrap().push_deg <= 30.0);
    for (w, says) in [
        (Wanted { points: vec![[0.0, 3.0], [90.0, 3.0]], ..wanted(Rides::Flat) }, "level"),
        (Wanted { bore: 39.0, ..wanted(Rides::Roller(10.0)) }, "shaft hole"),
        (Wanted { ..wanted(Rides::Roller(2.0)) }, "roller is"),
        (Wanted { base_radius: 0.0, ..wanted(Rides::Flat) }, "base_radius"),
    ] {
        let text = plan(&w).unwrap_err().to_string();
        assert!(text.contains(says), "{text}");
    }
}

#[test]
fn it_prints_flat_and_works_from_a_command() {
    let (parts, _) = laid_out(&wanted(Rides::Roller(10.0))).unwrap();
    for p in &parts {
        assert!(p.solid.bounds().0.z.abs() < 1e-9, "{} floats", p.name);
        // Most of it lies on the plate, or stands on what does.
        let low = p.solid.transformed(&DMat4::from_translation(DVec3::Z * -0.2));
        assert!(low.bounds().0.z < 0.0);
    }
    let mut s = Session::new(Box::new(gp_kernel::text::NoFonts), Vec::new());
    let out = s.call("add_curve_cam", &json!({"points": [[0, 0], [90, 8], [180, 8], [270, 0]]})).unwrap();
    assert_eq!(out["parts"].as_array().unwrap().len(), 3);
    assert_eq!(out["lift_mm"], 8.0);
    let (turn, slide) = (s.doc.joints[0].id, s.doc.joints[1].id);
    s.doc.drive(turn, 120.0);
    let now = s.doc.joints.iter().find(|j| j.id == slide).unwrap().value;
    assert!((now - 8.0).abs() < 0.06, "{now}");
    // The roller goes along with the follower, and its gap can be set again.
    let report = s.call("fit_report", &json!({})).unwrap();
    let place = report["places"][0]["place"].clone();
    s.call("apply_fits", &json!({"fit": "loose", "places": [place]})).unwrap();
    let clashes = s.call("check_fit", &json!({})).unwrap();
    assert!(clashes["collisions"].as_array().is_none_or(Vec::is_empty), "{clashes}");
    let flat = s.call("add_curve_cam", &json!({"points": [[0, 0], [180, 6]], "follower": "flat", "base_radius": 30, "assembled": false, "position": [0, 200, 0]})).unwrap();
    assert_eq!(flat["parts"].as_array().unwrap().len(), 2);
}
