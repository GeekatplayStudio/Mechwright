use std::f64::consts::PI;

use gp_kernel::Solid;
use gp_kernel::fasteners::{
    FastenerKind, FastenerSpec, Fit, Head, HoleKind, HoleSpec, MetricSize, Recess, cut_holes_for, info,
    screw_transform,
};
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::mesh::BoolOp;
use gp_kernel::shape::{Fill, Shape, build};
use gp_kernel::text::NoFonts;

const HEADS: [Head; 5] = [Head::SocketCap, Head::Hex, Head::Countersunk, Head::Pan, Head::None];

fn assert_printable(s: &Solid, what: &str) {
    let r = s.mesh().report();
    assert!(r.is_printable(), "{what} is not printable: {r:?}");
    assert!((r.volume - s.volume()).abs() < 1e-6 * r.volume.max(1.0), "{what}: volume mismatch");
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// Block centred on the axis with its top face at Z = 0.
fn block(side: f64, height: f64) -> Solid {
    build(&Shape::Box { size: [side, side, height] }, &Fill::Solid, &NoFonts)
        .expect("box builds")
        .translated(DVec3::new(0.0, 0.0, -height))
}

fn overlap(a: &Solid, b: &Solid) -> f64 {
    a.intersection_opt(b).map_or(0.0, |s| s.volume())
}

fn size_of(s: &Solid) -> DVec3 {
    let (lo, hi) = s.bounds();
    hi - lo
}

/// Whether the standard defines this head in this size.
fn head_exists(size: MetricSize, head: Head) -> bool {
    let i = info(size);
    match head {
        Head::Countersunk => i.countersunk_diameter.is_some(),
        Head::Pan => i.pan_diameter.is_some(),
        _ => true,
    }
}

fn rod(size: MetricSize, length: f64) -> FastenerSpec {
    FastenerSpec { clearance: 0.0, ..FastenerSpec::bolt(size, Head::None, length) }
}

/// Stretch a solid away from the Z axis so its radius grows by `by` at `radius`.
fn fatter(s: &Solid, radius: f64, by: f64) -> Solid {
    let k = (radius + by) / radius;
    s.transformed(&DMat4::from_scale(DVec3::new(k, k, 1.0)))
}

#[test]
fn every_size_and_head_builds_printable() {
    for size in MetricSize::ALL {
        let length = 3.0 * size.diameter() + 2.0;
        for head in HEADS {
            for simplified in [false, true] {
                let spec = FastenerSpec { simplified, ..FastenerSpec::bolt(size, head, length) };
                let what = format!("{size} {head:?} bolt (simplified: {simplified})");
                if !head_exists(size, head) {
                    let err = spec.build().err().unwrap_or_else(|| panic!("{what} should not exist"));
                    assert!(err.to_string().contains("choose another head"), "{err}");
                    continue;
                }
                let s = spec.build().unwrap_or_else(|e| panic!("{what}: {e}"));
                assert_printable(&s, &what);
            }
        }
        for simplified in [false, true] {
            for kind in [
                FastenerKind::Nut,
                FastenerKind::Washer,
                FastenerKind::Standoff { height: 2.0 * size.diameter(), outer: 2.0 * size.diameter() + 2.0 },
            ] {
                let spec = FastenerSpec { size, kind, simplified, ..FastenerSpec::default() };
                let s = spec.build().unwrap_or_else(|e| panic!("{size} {kind:?}: {e}"));
                assert_printable(&s, &format!("{size} {kind:?} (simplified: {simplified})"));
            }
        }
    }
}

#[test]
fn every_hole_cutter_is_printable() {
    let kinds = [
        HoleKind::Threaded,
        HoleKind::Clearance(Fit::Close),
        HoleKind::Clearance(Fit::Normal),
        HoleKind::Clearance(Fit::Loose),
        HoleKind::TapDrill,
        HoleKind::HeatSet,
        HoleKind::SelfTapping,
    ];
    let recesses = [Recess::None, Recess::Counterbore, Recess::Countersink, Recess::NutTrap];
    for size in MetricSize::ALL {
        let i = info(size);
        let length = 3.0 * size.diameter();
        for kind in kinds {
            for recess in recesses {
                for depth in [None, Some(2.0 * size.diameter())] {
                    let spec = HoleSpec { size, kind, recess, depth, ..HoleSpec::default() };
                    let what = format!("{size} {kind:?} {recess:?} depth {depth:?}");
                    let missing = (kind == HoleKind::HeatSet && i.heat_set_hole.is_none())
                        || (recess == Recess::Countersink && i.countersunk_diameter.is_none());
                    match spec.cutter(length) {
                        Ok(s) => {
                            assert!(!missing, "{what} should be refused");
                            assert_printable(&s, &what);
                            let (lo, hi) = s.bounds();
                            assert!(close(hi.z, 0.02, 1e-9), "{what}: opening should poke 0.02 above 0, got {}", hi.z);
                            assert!(lo.z < 0.0);
                        }
                        Err(e) => assert!(missing, "{what}: {e}"),
                    }
                }
            }
        }
    }
}

#[test]
fn dimensions_match_the_table() {
    for size in MetricSize::ALL {
        let i = info(size);
        let d = size.diameter();
        let length = 3.0 * d;

        // Threaded rod: major diameter and length.
        let s = rod(size, length).build().unwrap();
        let ext = size_of(&s);
        assert!(close(ext.x, d, 0.01 * d) && close(ext.y, d, 0.01 * d), "{size} major diameter: {ext:?}");
        assert!(ext.x <= d + 1e-9, "{size}: an external thread must not exceed nominal size");
        assert!(close(ext.z, length, 1e-9));
        // A real thread holds less material than a bar at the major diameter
        // and more than one at the minor diameter.
        let bar = |dia: f64| PI * dia * dia / 4.0 * length;
        assert!(s.volume() < bar(d) && s.volume() > bar(i.minor_diameter) * 0.93, "{size} thread volume");

        // Socket cap: head on top of Z = 0, shank below.
        let s = FastenerSpec::bolt(size, Head::SocketCap, length).build().unwrap();
        let (lo, hi) = s.bounds();
        assert!(close(hi.z, i.socket_head_height, 1e-9) && close(lo.z, -length, 1e-9), "{size} cap heights");
        assert!(close(hi.x - lo.x, i.socket_head_diameter, 0.01 * i.socket_head_diameter), "{size} cap diameter");
        // The socket takes material out of the head.
        let plain = FastenerSpec { simplified: true, ..FastenerSpec::bolt(size, Head::SocketCap, length) };
        let head_bar = PI * i.socket_head_diameter.powi(2) / 4.0 * i.socket_head_height;
        let shank_bar = PI * d * d / 4.0 * length;
        let missing = head_bar + shank_bar - plain.build().unwrap().volume();
        let socket = 3.0_f64.sqrt() / 2.0 * i.socket_key.powi(2) * i.socket_depth;
        assert!(close(missing, socket, 0.06 * (head_bar + shank_bar)), "{size} socket volume: {missing} vs {socket}");
        assert!(missing > 0.5 * socket, "{size}: the hex socket is missing");

        // Hex head: across flats one way, across corners the other.
        let s = FastenerSpec::bolt(size, Head::Hex, length).build().unwrap();
        let ext = size_of(&s);
        let (flats, corners) = (ext.x.min(ext.y), ext.x.max(ext.y));
        assert!(close(flats, i.hex_across_flats, 1e-6), "{size} hex across flats: {flats}");
        assert!(close(corners, i.hex_across_flats * 2.0 / 3.0_f64.sqrt(), 1e-6));
        assert!(close(s.bounds().1.z, i.hex_head_height, 1e-9));

        if let (Some(dk), Some(k)) = (i.pan_diameter, i.pan_height) {
            let s = FastenerSpec::bolt(size, Head::Pan, length).build().unwrap();
            assert!(close(size_of(&s).x, dk, 0.01 * dk) && close(s.bounds().1.z, k, 1e-9), "{size} pan head");
        }

        let s = FastenerSpec::nut(size).build().unwrap();
        let ext = size_of(&s);
        assert!(close(ext.x.min(ext.y), i.nut_across_flats, 1e-6) && close(ext.z, i.nut_thickness, 1e-9), "{size} nut");

        let s = FastenerSpec::washer(size).build().unwrap();
        let ext = size_of(&s);
        assert!(close(ext.x, i.washer_outer, 0.01 * i.washer_outer) && close(ext.z, i.washer_thickness, 1e-9));
        let ring = PI / 4.0 * (i.washer_outer.powi(2) - i.washer_inner.powi(2)) * i.washer_thickness;
        assert!(close(s.volume(), ring, 0.02 * ring), "{size} washer volume");
    }
}

#[test]
fn table_is_consistent() {
    let mut last = 0.0;
    for size in MetricSize::ALL {
        let i = info(size);
        assert!(i.diameter > last, "sizes ascend");
        last = i.diameter;
        assert_eq!(MetricSize::from_diameter(i.diameter).unwrap(), size);
        assert_eq!(MetricSize::parse(i.name).unwrap(), size);
        assert!(i.pitch > 0.0 && i.pitch < i.diameter / 3.0);
        assert!(close(i.minor_diameter, i.diameter - 1.082532 * i.pitch, 1e-5));
        // The tap drill is the usual "diameter minus pitch", to drill-set rounding.
        assert!(close(i.tap_drill, i.diameter - i.pitch, 0.06), "{size} tap drill");
        assert!(i.tap_drill > i.minor_diameter);
        assert!(i.diameter < i.clearance_close && i.clearance_close < i.clearance_normal);
        assert!(i.clearance_normal < i.clearance_loose);
        assert!(i.washer_inner > i.diameter && i.washer_outer > i.nut_across_flats);
        assert!(i.socket_head_height == i.diameter, "ISO 4762 heads are one diameter tall");
        assert!(i.socket_depth < i.socket_head_height && i.socket_key < i.socket_head_diameter);
        assert_eq!(i.hex_across_flats, i.nut_across_flats);
        if let Some(h) = i.heat_set_hole {
            assert!(h > i.diameter && i.heat_set_depth.unwrap() > 0.0);
        }
    }
    let m3 = info(MetricSize::M3);
    assert_eq!((m3.pitch, m3.socket_head_diameter, m3.socket_key), (0.5, 5.5, 2.5));
    assert_eq!((m3.nut_across_flats, m3.nut_thickness, m3.tap_drill), (5.5, 2.4, 2.5));
    assert_eq!((m3.washer_inner, m3.washer_outer, m3.washer_thickness), (3.2, 7.0, 0.5));
    assert_eq!((m3.clearance_close, m3.clearance_normal, m3.clearance_loose), (3.2, 3.4, 3.6));
    assert_eq!(MetricSize::parse("m2,5").unwrap(), MetricSize::M2_5);
    // The row can be sent to the interface.
    let json = serde_json::to_string(&m3).unwrap();
    assert!(json.contains("\"pitch\":0.5"), "{json}");
}

#[test]
fn bolt_screws_into_its_threaded_hole() {
    for size in [MetricSize::M1_6, MetricSize::M3, MetricSize::M6, MetricSize::M12] {
        let (d, p) = (size.diameter(), size.pitch());
        let depth = 2.5 * d;
        let part = block(3.0 * d, depth);
        let hole = HoleSpec { size, ..HoleSpec::default() };
        let tapped = part.boolean(&hole.cutter(depth).unwrap(), BoolOp::Subtract).unwrap();
        assert_printable(&tapped, &format!("{size} tapped block"));

        // The hole is not just a wide bore: thread crests are left standing
        // inside its own major diameter.
        let wide_bore = PI * (d + hole.clearance).powi(2) / 4.0 * depth;
        let removed = part.volume() - tapped.volume();
        assert!(removed < wide_bore, "{size}: removed {removed}, a plain bore would remove {wide_bore}");

        // A rod longer than the part, screwed `advance` mm back out of it.
        let bolt_in = |advance: f64| {
            rod(size, depth + 2.0 * d).build().unwrap().transformed(&screw_transform(size, advance))
        };

        // Screwed in by any amount, the bolt never cuts into the part.
        for advance in [0.0, d, d + 0.37 * p, 0.5 * d + 0.011] {
            let b = bolt_in(advance);
            let v = overlap(&b, &tapped);
            assert!(v < 1e-9, "{size}: bolt advanced {advance} overlaps the tapped block by {v} mm3");
            // ...yet it does pass through the part.
            assert!(overlap(&b, &part) > 0.5 * PI * i_minor(size).powi(2) / 4.0 * depth);
        }

        // Engagement: a slightly fatter bolt collides,
        let b = bolt_in(d);
        let v = overlap(&fatter(&b, d / 2.0, 0.3), &tapped);
        assert!(v > 0.05 * d * depth * p.min(0.3), "{size}: a bolt 0.3 mm fatter should collide, overlap {v}");
        // and the bolt cannot be pushed straight in: half a pitch out of
        // phase the two threads sit on top of each other.
        let shifted = b.translated(DVec3::new(0.0, 0.0, p / 2.0));
        let v = overlap(&shifted, &tapped);
        assert!(v > 0.02 * d * depth * p, "{size}: threads do not interlock, overlap {v}");

        // The same bolt in a plain clearance hole can be pushed straight in.
        let loose = HoleSpec { size, kind: HoleKind::Clearance(Fit::Normal), ..HoleSpec::default() };
        let drilled = part.boolean(&loose.cutter(depth).unwrap(), BoolOp::Subtract).unwrap();
        assert!(overlap(&shifted, &drilled) < 1e-9);
    }
}

fn i_minor(size: MetricSize) -> f64 {
    info(size).minor_diameter
}

#[test]
fn nut_runs_on_bolt() {
    for size in [MetricSize::M2, MetricSize::M4, MetricSize::M10] {
        let (d, p) = (size.diameter(), size.pitch());
        let bolt = FastenerSpec::bolt(size, Head::Hex, 4.0 * d).build().unwrap();
        let nut = FastenerSpec::nut(size).build().unwrap();
        let m = info(size).nut_thickness;
        for down in [m + 0.5 * d, m + d + 0.3 * p, 3.0 * d] {
            let placed = nut.transformed(&screw_transform(size, -down));
            let v = overlap(&placed, &bolt);
            assert!(v < 1e-9, "{size}: nut {down} mm down the bolt overlaps it by {v} mm3");
            // Slid half a pitch without turning, it jams.
            let jammed = placed.translated(DVec3::new(0.0, 0.0, p / 2.0));
            assert!(overlap(&jammed, &bolt) > 0.02 * d * m * p, "{size}: nut is not engaged");
            // And a fatter bolt does not fit.
            assert!(overlap(&placed, &fatter(&bolt, d / 2.0, 0.3)) > 0.0);
        }
        // No clearance at all still clears on paper, with nothing to spare.
        let tight = FastenerSpec { clearance: 0.0, ..FastenerSpec::nut(size) }.build().unwrap();
        let placed = tight.transformed(&screw_transform(size, -2.0 * d));
        assert!(overlap(&placed, &bolt) < 1e-6);
    }
}

#[test]
fn clearance_hole_is_iso_273() {
    for size in MetricSize::ALL {
        let i = info(size);
        let length = 2.0 * size.diameter();
        for (fit, want) in
            [(Fit::Close, i.clearance_close), (Fit::Normal, i.clearance_normal), (Fit::Loose, i.clearance_loose)]
        {
            let spec = HoleSpec { size, kind: HoleKind::Clearance(fit), ..HoleSpec::default() };
            assert_eq!(spec.diameter().unwrap(), want);
            let cut = spec.cutter(length).unwrap();
            let ext = size_of(&cut);
            // Facets lie outside the circle: flats touch the ISO diameter.
            assert!(ext.x >= want - 1e-9 && ext.x < want * 1.006, "{size} {fit:?}: {} vs {want}", ext.x);
            let n = 32.0;
            let area = cut.volume() / ext.z;
            let inscribed = 2.0 * (area / (n * (PI / n).tan())).sqrt();
            assert!(close(inscribed, want, 1e-6), "{size} {fit:?}: flats at {inscribed}, want {want}");
            assert!(close(ext.z, length + 0.04, 1e-9));
        }
    }
    // A blind hole stops at its depth.
    let blind = HoleSpec { kind: HoleKind::TapDrill, depth: Some(4.0), ..HoleSpec::default() };
    let (lo, _) = blind.cutter(10.0).unwrap().bounds();
    assert!(close(lo.z, -4.0, 1e-9));
    // A heat-set hole stops at the insert depth unless told otherwise.
    let insert = HoleSpec { kind: HoleKind::HeatSet, ..HoleSpec::default() };
    let (lo, hi) = insert.cutter(20.0).unwrap().bounds();
    let m3 = info(MetricSize::M3);
    assert!(close(lo.z, -m3.heat_set_depth.unwrap(), 1e-9));
    assert!(close(hi.x - lo.x, m3.heat_set_hole.unwrap(), 0.03));
}

#[test]
fn countersunk_head_sits_flush() {
    for size in [MetricSize::M3, MetricSize::M5, MetricSize::M12] {
        let i = info(size);
        let d = size.diameter();
        let dk = i.countersunk_diameter.unwrap();
        let spec = FastenerSpec::bolt(size, Head::Countersunk, 3.0 * d);
        let bolt = spec.build().unwrap();
        let (lo, hi) = bolt.bounds();
        assert!(close(hi.z, 0.0, 1e-9), "{size}: head top at {}", hi.z);
        assert!(close(lo.z, -3.0 * d, 1e-9));
        assert!(close(hi.x - lo.x, dk, 0.01 * dk), "{size} countersunk diameter");

        let part = block(3.0 * dk, 2.0 * d);
        for thread in [true, false] {
            let cut = cut_holes_for(&spec, DMat4::IDENTITY, &part, thread).unwrap();
            assert_printable(&cut, &format!("{size} countersunk block"));
            assert!(overlap(&bolt, &cut) < 1e-9, "{size}: bolt collides with its own hole");
            // Nothing sticks out above the part and the part keeps its top.
            assert!(close(cut.bounds().1.z, 0.0, 1e-9));
            // The cone is only as big as the head needs.
            let removed = part.volume() - cut.volume();
            assert!(removed < 1.6 * overlap(&bolt, &part), "{size}: hole far larger than the bolt");
        }
    }
}

#[test]
fn holes_are_cut_for_a_placed_bolt() {
    let size = MetricSize::M4;
    let i = info(size);
    let part = block(30.0, 12.0);
    let spec = FastenerSpec::bolt(size, Head::SocketCap, 16.0);
    let bolt = spec.build().unwrap();

    // Head sitting on the top face: only the shank needs a hole.
    for thread in [true, false] {
        let cut = cut_holes_for(&spec, DMat4::IDENTITY, &part, thread).unwrap();
        assert_printable(&cut, "bolted block");
        assert!(overlap(&bolt, &cut) < 1e-9);
        let removed = part.volume() - cut.volume();
        let widest = PI * i.clearance_normal.powi(2) / 4.0 * 12.0 * 1.02;
        assert!(removed > 0.0 && removed < widest, "thread {thread}: removed {removed}");
    }

    // Head sunk 6 mm into the part, off-centre and turned: a pocket opens
    // above it.
    let pose = DMat4::from_translation(DVec3::new(5.0, -4.0, -6.0)) * DMat4::from_rotation_z(0.4);
    let placed = bolt.transformed(&pose);
    let cut = cut_holes_for(&spec, pose, &part, true).unwrap();
    assert_printable(&cut, "counterbored block");
    assert!(overlap(&placed, &cut) < 1e-9);
    // The pocket reaches the surface: a point just above the head is empty.
    let above = DVec3::new(5.0, -4.0, -6.0 + i.socket_head_height + 0.5);
    assert!(cut.ray_cast(above, above + DVec3::new(0.0, 0.0, 20.0)).is_none(), "pocket is not open to the top");
    // The thread engages here too.
    assert!(overlap(&placed.translated(DVec3::new(0.0, 0.0, size.pitch() / 2.0)), &cut) > 0.01);

    // Lying on its side through the block.
    let pose = DMat4::from_translation(DVec3::new(8.0, 0.0, -6.0)) * DMat4::from_rotation_y(PI / 2.0);
    let cut = cut_holes_for(&spec, pose, &part, false).unwrap();
    assert_printable(&cut, "cross-drilled block");
    assert!(overlap(&bolt.transformed(&pose), &cut) < 1e-9);

    // A bolt that misses the part changes nothing.
    let away = DMat4::from_translation(DVec3::new(100.0, 0.0, 0.0));
    let same = cut_holes_for(&spec, away, &part, true).unwrap();
    assert!(close(same.volume(), part.volume(), 1e-9));

    let err = cut_holes_for(&FastenerSpec::nut(size), DMat4::IDENTITY, &part, true).err().unwrap();
    assert!(err.to_string().contains("bolt"), "{err}");
}

#[test]
fn recesses_fit_their_parts() {
    let size = MetricSize::M5;
    let i = info(size);
    let part = block(30.0, 15.0);
    // A counterbore swallows a socket cap head completely.
    let hole = HoleSpec {
        size,
        kind: HoleKind::Clearance(Fit::Normal),
        recess: Recess::Counterbore,
        ..HoleSpec::default()
    };
    let cut = part.boolean(&hole.cutter(15.0).unwrap(), BoolOp::Subtract).unwrap();
    let bolt = FastenerSpec::bolt(size, Head::SocketCap, 12.0)
        .build()
        .unwrap()
        .translated(DVec3::new(0.0, 0.0, -i.socket_head_height));
    assert!(overlap(&bolt, &cut) < 1e-9);
    assert!(bolt.bounds().1.z <= 1e-9, "head is below the surface");

    // A nut trap holds a nut and stops it turning.
    let hole = HoleSpec { size, kind: HoleKind::Clearance(Fit::Normal), recess: Recess::NutTrap, ..HoleSpec::default() };
    let cut = part.boolean(&hole.cutter(15.0).unwrap(), BoolOp::Subtract).unwrap();
    let nut = FastenerSpec::nut(size).build().unwrap().translated(DVec3::new(0.0, 0.0, -i.nut_thickness));
    assert!(overlap(&nut, &cut) < 1e-9, "nut does not fit its trap");
    let turned = nut.transformed(&DMat4::from_rotation_z(PI / 6.0));
    assert!(overlap(&turned, &cut) > 0.1, "a nut trap must stop the nut turning");
}

#[test]
fn bad_input_is_an_error_sentence() {
    let sentence = |e: gp_kernel::KernelError| {
        let s = e.to_string();
        assert!(s.len() > 12, "{s}");
        s
    };
    for length in [0.0, -5.0, f64::NAN, f64::INFINITY, 1e6] {
        for head in HEADS {
            let e = FastenerSpec::bolt(MetricSize::M3, head, length).build().err().expect("bad length");
            assert!(sentence(e).contains("length"));
        }
        let e = HoleSpec::default().cutter(length).err().expect("bad hole length");
        assert!(sentence(e).contains("length"));
        let e = HoleSpec { depth: Some(length), ..HoleSpec::default() }.cutter(10.0).err().expect("bad depth");
        assert!(sentence(e).contains("depth"));
        let e = cut_holes_for(&FastenerSpec::bolt(MetricSize::M3, Head::Hex, length), DMat4::IDENTITY, &block(10.0, 5.0), true)
            .err()
            .expect("bad bolt");
        sentence(e);
    }
    for text in ["M7", "M3.5", "M14", "bolt", "", "M-3"] {
        let e = MetricSize::parse(text).err().unwrap_or_else(|| panic!("{text:?} should be refused"));
        assert!(sentence(e).contains("not a supported thread size"));
    }
    assert!(MetricSize::from_diameter(7.0).is_err() && MetricSize::from_diameter(f64::NAN).is_err());

    // Too short to leave any thread under a countersunk head.
    let e = FastenerSpec::bolt(MetricSize::M6, Head::Countersunk, 2.0).build().err().unwrap();
    assert!(sentence(e).contains("length must be more than"));
    // Heads and inserts the tables do not cover.
    sentence(FastenerSpec::bolt(MetricSize::M12, Head::Pan, 20.0).build().err().unwrap());
    sentence(FastenerSpec::bolt(MetricSize::M2, Head::Countersunk, 8.0).build().err().unwrap());
    sentence(HoleSpec { size: MetricSize::M12, kind: HoleKind::HeatSet, ..HoleSpec::default() }.cutter(10.0).err().unwrap());
    // Standoff with no wall, and silly clearances.
    let thin = FastenerKind::Standoff { height: 10.0, outer: 3.2 };
    let e = FastenerSpec { kind: thin, ..FastenerSpec::default() }.build().err().unwrap();
    assert!(sentence(e).contains("outer diameter"));
    let zero = FastenerKind::Standoff { height: 0.0, outer: 6.0 };
    sentence(FastenerSpec { kind: zero, ..FastenerSpec::default() }.build().err().unwrap());
    for c in [-0.1, f64::NAN, 5.0] {
        sentence(FastenerSpec { clearance: c, ..FastenerSpec::nut(MetricSize::M3) }.build().err().unwrap());
        sentence(HoleSpec { clearance: c, ..HoleSpec::default() }.cutter(5.0).err().unwrap());
    }
    // Odd segment counts are brought into range rather than refused.
    for segments in [0, 3, 100_000] {
        let s = FastenerSpec { segments, ..FastenerSpec::default() }.build().unwrap();
        assert_printable(&s, "bolt with clamped segments");
        assert!(s.triangle_count() < 40_000);
    }
}

#[test]
fn specs_round_trip_and_have_defaults() {
    let bolt = FastenerSpec::default();
    assert_eq!(bolt.kind, FastenerKind::Bolt { head: Head::SocketCap, length: 10.0 });
    assert_eq!((bolt.size, bolt.segments, bolt.simplified), (MetricSize::M3, 24, false));
    let hole = HoleSpec::default();
    assert_eq!((hole.kind, hole.depth, hole.recess, hole.clearance), (HoleKind::Threaded, None, Recess::None, 0.2));
    let specs = [
        bolt.clone(),
        FastenerSpec::nut(MetricSize::M8),
        FastenerSpec { kind: FastenerKind::Standoff { height: 12.0, outer: 7.0 }, ..bolt.clone() },
    ];
    for spec in specs {
        let json = serde_json::to_string(&spec).unwrap();
        assert_eq!(serde_json::from_str::<FastenerSpec>(&json).unwrap(), spec, "{json}");
    }
    let hole = HoleSpec { kind: HoleKind::Clearance(Fit::Loose), depth: Some(6.5), recess: Recess::NutTrap, ..hole };
    let json = serde_json::to_string(&hole).unwrap();
    assert_eq!(serde_json::from_str::<HoleSpec>(&json).unwrap(), hole, "{json}");
}

#[test]
fn triangle_counts_stay_reasonable() {
    let m3 = FastenerSpec::default();
    let bolt = m3.build().unwrap();
    let quick = FastenerSpec { simplified: true, ..m3.clone() }.build().unwrap();
    let cutter = HoleSpec::default().cutter(10.0).unwrap();
    let nut = FastenerSpec::nut(MetricSize::M3).build().unwrap();
    let big = FastenerSpec::bolt(MetricSize::M12, Head::Hex, 40.0).build().unwrap();
    println!("triangles: M3x10 socket cap bolt {}", bolt.triangle_count());
    println!("triangles: M3x10 socket cap bolt, simplified {}", quick.triangle_count());
    println!("triangles: M3 threaded hole cutter, 10 mm {}", cutter.triangle_count());
    println!("triangles: M3 nut {}", nut.triangle_count());
    println!("triangles: M12x40 hex bolt {}", big.triangle_count());
    // 24 facets per turn and 4 rows per turn: about 200 triangles a turn.
    let turns = 10.0 / 0.5;
    assert!((bolt.triangle_count() as f64) < 230.0 * turns + 400.0, "{}", bolt.triangle_count());
    assert!((cutter.triangle_count() as f64) < 230.0 * turns + 200.0, "{}", cutter.triangle_count());
    assert!(quick.triangle_count() < 400);
    assert!(nut.triangle_count() < 1600);
    assert!(big.triangle_count() < 6000);
    // Fewer segments, fewer triangles.
    let coarse = FastenerSpec { segments: 12, ..m3 }.build().unwrap();
    assert!(coarse.triangle_count() < bolt.triangle_count() * 6 / 10);
}
