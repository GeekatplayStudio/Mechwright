//! The shapes of the gear kinds: closed solids, the sizes the formulas give,
//! and old gears that have not changed.

use gp_kernel::gears::{GearKind, GearSpec};
use gp_kernel::shaft_bore::{BoreShape, Hub, Shaft, Web};

fn gear(kind: GearKind, teeth: u32) -> GearSpec {
    GearSpec { kind, teeth, ..Default::default() }
}

#[test]
fn gears_from_before_keep_their_shape() {
    // Volumes from the version before ring gears and worm wheels.
    for (kind, teeth, angle, volume, triangles) in [
        (GearKind::Spur, 20, 20.0, 9577.826640, 908),
        (GearKind::Spur, 12, 20.0, 3615.269380, 588),
        (GearKind::Spur, 48, 14.5, 57016.766362, 2028),
        (GearKind::Helical { helix_deg: 20.0 }, 16, 20.0, 6938.949546, 1870),
        (GearKind::Herringbone { helix_deg: 25.0 }, 30, 20.0, 26864.487592, 4578),
        (GearKind::Rack, 16, 20.0, 5102.571673, 268),
    ] {
        let s = GearSpec { pressure_angle_deg: angle, ..gear(kind, teeth) }.build().unwrap();
        assert!((s.volume() - volume).abs() < 1e-4, "{kind:?} {teeth}: {}", s.volume());
        assert_eq!(s.triangle_count(), triangles, "{kind:?} {teeth}");
    }
    // And a file written then still loads.
    let old = r#"{"kind":"Spur","module":2.0,"teeth":14,"pressure_angle_deg":20.0,"thickness":8.0,"bore":5.0,"backlash":0.1,"flank_points":4}"#;
    let spec: GearSpec = serde_json::from_str(old).unwrap();
    assert_eq!(spec, gear(GearKind::Spur, 14));
    assert_eq!(serde_json::to_string(&spec).unwrap(), old, "a plain gear is written as before");
}

#[test]
fn every_kind_is_one_closed_solid_in_many_sizes() {
    let mut specs = Vec::new();
    for z in [4, 5, 6, 8, 12, 17, 40, 120] {
        specs.push(gear(GearKind::Spur, z));
        specs.push(gear(GearKind::Helical { helix_deg: -30.0 }, z));
    }
    for z in [24, 30, 48, 90] {
        specs.push(gear(GearKind::Ring { rim: 4.0, smallest_mate: 12 }, z));
    }
    for (starts, q, z) in [(1, 10.0, 20), (1, 10.0, 40), (2, 10.0, 30), (4, 8.0, 24), (1, 16.0, 12), (3, 12.0, 60)] {
        for left_hand in [false, true] {
            specs.push(GearSpec { left_hand, ..gear(GearKind::WormWheel { starts, diameter_factor: q }, z) });
            specs.push(GearSpec { left_hand, ..gear(GearKind::Worm { diameter_factor: q, length: 30.0 }, starts) });
        }
    }
    for (z, mate) in [(12, 48), (48, 12), (16, 20), (20, 20), (12, 24), (24, 12), (8, 24)] {
        specs.push(gear(GearKind::Bevel { mate_teeth: mate }, z));
    }
    for (z, mate, spiral_deg) in [(12, 48, 35.0), (48, 12, 35.0), (20, 20, -45.0), (8, 24, 20.0)] {
        specs.push(GearSpec { spiral_deg, ..gear(GearKind::Bevel { mate_teeth: mate }, z) });
    }
    for (z, mate) in [(40, 12), (30, 8), (60, 20), (120, 17), (200, 12)] {
        specs.push(gear(GearKind::Crown { mate_teeth: mate }, z));
    }
    specs.push(GearSpec { slant_deg: 20.0, ..gear(GearKind::Rack, 12) });
    for s in specs {
        let bore = if s.pitch_radius() < 9.0 { 2.0 } else { 5.0 };
        let s = GearSpec { bore, ..s };
        let solid = s.build().unwrap_or_else(|e| panic!("{s:?}: {e}"));
        let r = solid.mesh().report();
        assert!(r.is_printable(), "{s:?}: {r:?}");
        assert_eq!(solid.pieces().len(), 1, "{s:?}");
    }
}

#[test]
fn ring_wheel_and_bevel_have_the_sizes_of_the_formulas() {
    let far = |s: &GearSpec| s.build().unwrap().mesh().positions.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
    let near = |s: &GearSpec| s.build().unwrap().mesh().positions.iter().map(|p| p[0].hypot(p[1])).fold(f64::MAX, f64::min);
    // Ring: 48 teeth of module 2, root 48 + 2.5, rim 4 outside it.
    let ring = gear(GearKind::Ring { rim: 4.0, smallest_mate: 18 }, 48);
    assert!((far(&ring) - 54.5).abs() < 1e-6 && (ring.outer_radius() - 54.5).abs() < 1e-9);
    // Its heads are at most one module high, and less for small gears.
    assert!(near(&ring) >= 45.99 && near(&ring) < 47.0, "{}", near(&ring));
    // Bevel: the pitch cone is that of the tooth counts, and the tips stand
    // 1 module out square to it.
    let bevel = gear(GearKind::Bevel { mate_teeth: 20 }, 20);
    let cone = 20.0 * 2f64.sqrt();
    assert!((bevel.cone_tip() - 20.0).abs() < 1e-9);
    let tip = 20.0 * (45f64.to_radians() + (2.0f64 / cone).atan()).tan();
    assert!((far(&bevel) - tip).abs() < 1e-6, "{} against {tip}", far(&bevel));
    // Worm wheel: in the middle, the pitch radius and one module.
    let wheel = GearSpec { bore: 0.0, ..gear(GearKind::WormWheel { starts: 1, diameter_factor: 10.0 }, 40) };
    let middle = wheel.build().unwrap().mesh().positions.iter().filter(|p| (p[2] - 4.0).abs() < 0.4).map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
    assert!((middle - 42.0).abs() < 0.05, "{middle}");
    assert!((wheel.lead_angle_deg() - 0.1f64.atan().to_degrees()).abs() < 1e-9);
}

#[test]
fn gears_take_every_hole_hub_and_web() {
    let hub = Some(Hub { diameter: 14.0, height: 6.0, screw: 3.0 });
    for kind in [
        GearKind::Spur,
        GearKind::Helical { helix_deg: 20.0 },
        GearKind::Herringbone { helix_deg: 25.0 },
        GearKind::Bevel { mate_teeth: 40 },
        GearKind::Crown { mate_teeth: 12 },
        GearKind::WormWheel { starts: 1, diameter_factor: 10.0 },
        GearKind::Worm { diameter_factor: 12.0, length: 30.0 },
    ] {
        for shape in BoreShape::ALL {
            for web in [Web::Solid, Web::Holes(6), Web::Spokes(5)] {
                let teeth = if matches!(kind, GearKind::Worm { .. }) { 1 } else { 40 };
                let s = GearSpec { shaft: Shaft { shape, ..Default::default() }, hub, web, ..gear(kind, teeth) };
                let solid = s.build().unwrap_or_else(|e| panic!("{s:?}: {e}"));
                assert!(solid.mesh().report().is_printable(), "{s:?}");
                assert_eq!(solid.pieces().len(), 1, "{s:?}");
            }
        }
    }
}
