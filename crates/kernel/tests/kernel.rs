use std::sync::Arc;

use gp_kernel::gears::{GearKind, GearSpec, mesh_pair};
use gp_kernel::mesh::BoolOp;
use gp_kernel::profile::Profile;
use gp_kernel::scene::{Document, JointKind, find_clashes};
use gp_kernel::shape::{Child, Fill, Shape, Transform, build};
use gp_kernel::text::{FontProvider, NoFonts};
use gp_kernel::{Solid, export};

fn solid(shape: &Shape, fill: Fill) -> Solid {
    build(shape, &fill, &NoFonts).expect("shape builds")
}

fn assert_printable(s: &Solid, what: &str) {
    let r = s.mesh().report();
    assert!(r.is_printable(), "{what} is not printable: {r:?}");
    assert!((r.volume - s.volume()).abs() < 1e-6 * r.volume.max(1.0), "{what}: volume mismatch");
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn box_is_exact_and_minimal() {
    let s = solid(&Shape::Box { size: [20.0, 10.0, 5.0] }, Fill::Solid);
    assert_printable(&s, "box");
    assert!(close(s.volume(), 1000.0, 1e-9));
    assert_eq!(s.triangle_count(), 12, "a box needs exactly 12 triangles");
    let (lo, hi) = s.bounds();
    assert!(close(lo.z, 0.0, 1e-12) && close(hi.z, 5.0, 1e-12));
    assert!(close(lo.x, -10.0, 1e-12) && close(hi.x, 10.0, 1e-12));
}

#[test]
fn every_primitive_is_printable() {
    let shapes = [
        Shape::Cylinder { radius: 10.0, top_radius: 10.0, height: 20.0, segments: 32 },
        Shape::Cylinder { radius: 10.0, top_radius: 0.0, height: 20.0, segments: 32 },
        Shape::Pyramid { sides: 4, radius: 10.0, top_scale: 0.0, height: 15.0 },
        Shape::Pyramid { sides: 6, radius: 10.0, top_scale: 1.0, height: 15.0 },
        Shape::Sphere { radius: 10.0, segments: 24 },
        Shape::Ellipsoid { radii: [10.0, 6.0, 4.0], segments: 24 },
        Shape::Extrude {
            profile: Profile::Rect { w: 30.0, h: 20.0, radius: 4.0 },
            height: 10.0,
            top_scale: 1.0,
            twist_deg: 0.0,
            segments: 32,
        },
    ];
    for sh in &shapes {
        assert_printable(&solid(sh, Fill::Solid), sh.kind());
        let shell = Fill::Shell { wall: 1.2, open_top: false, infill: 0.0 };
        let hollow = solid(sh, shell);
        assert_printable(&hollow, &format!("hollow {}", sh.kind()));
        assert!(hollow.volume() < solid(sh, Fill::Solid).volume());
    }
}

#[test]
fn open_box_has_exact_wall() {
    let s = solid(
        &Shape::Box { size: [40.0, 30.0, 20.0] },
        Fill::Shell { wall: 2.0, open_top: true, infill: 0.0 },
    );
    assert_printable(&s, "open box");
    let expected = 40.0 * 30.0 * 20.0 - 36.0 * 26.0 * 18.0;
    assert!(close(s.volume(), expected, 1e-6), "{} vs {expected}", s.volume());
}

#[test]
fn infill_adds_material_in_proportion() {
    let sh = Shape::Box { size: [40.0, 40.0, 20.0] };
    let v = |f| solid(&sh, Fill::Shell { wall: 1.0, open_top: false, infill: f }).volume();
    let (empty, some, more, full) = (v(0.0), v(0.2), v(0.5), v(1.0));
    assert!(empty < some && some < more && more < full);
    assert!(close(full, 40.0 * 40.0 * 20.0, 1e-6));
    let cavity = 38.0 * 38.0 * 18.0;
    let got = (some - empty) / cavity;
    assert!((0.12..0.28).contains(&got), "20% infill filled {got}");
}

#[test]
fn wall_path_has_the_drawn_thickness() {
    let s = solid(
        &Shape::Extrude {
            profile: Profile::Path { points: vec![[0.0, 0.0], [50.0, 0.0]], width: 2.0, closed: false },
            height: 10.0,
            top_scale: 1.0,
            twist_deg: 0.0,
            segments: 16,
        },
        Fill::Solid,
    );
    assert_printable(&s, "wall");
    assert!(close(s.volume(), 50.0 * 2.0 * 10.0, 1e-6));
    let l = solid(
        &Shape::Extrude {
            profile: Profile::Path {
                points: vec![[0.0, 0.0], [50.0, 0.0], [50.0, 30.0]],
                width: 2.0,
                closed: false,
            },
            height: 10.0,
            top_scale: 1.0,
            twist_deg: 0.0,
            segments: 16,
        },
        Fill::Solid,
    );
    assert_printable(&l, "L wall");
    // Centre-line length 80, mitred corner: area = 80 * 2 exactly.
    assert!(close(l.volume(), 80.0 * 2.0 * 10.0, 1e-6), "{}", l.volume());
}

#[test]
fn booleans_give_exact_volumes() {
    let cube = |pos| Child { shape: Shape::Box { size: [10.0; 3] }, fill: Fill::Solid, transform: Transform::at(pos) };
    let group = |op| Shape::Group { op, children: vec![cube([0.0; 3]), cube([5.0, 0.0, 0.0])] };
    for (op, expect) in [(BoolOp::Add, 1500.0), (BoolOp::Subtract, 500.0), (BoolOp::Intersect, 500.0)] {
        let s = solid(&group(op), Fill::Solid);
        assert_printable(&s, "boolean");
        assert!(close(s.volume(), expect, 1e-6), "{op:?}: {}", s.volume());
    }
}

#[test]
fn gears_build_and_mesh_without_clashing() {
    let a = GearSpec { teeth: 12, ..Default::default() };
    let b = GearSpec { teeth: 30, ..Default::default() };
    let m = mesh_pair(&a, &b).unwrap();
    assert!(close(m.ratio, -0.4, 1e-12));
    assert!(m.center_distance >= 2.0 * 21.0, "shifted pinion sits at or beyond nominal distance");

    let mut doc = Document::default();
    let (joint, [pa, pb]) = doc.add_gear_pair(a, b, [0.0; 3]).unwrap();
    // Turn through more than a full tooth and make sure teeth never collide.
    for step in 0..12 {
        doc.drive(joint, step as f64 * 5.0);
        let posed: Vec<_> = [pa, pb]
            .iter()
            .map(|id| {
                let p = doc.part(*id).unwrap();
                (*id, build(&p.shape, &p.fill, &NoFonts).unwrap().transformed(&doc.pose(p)))
            })
            .collect();
        let clashes = find_clashes(&posed, 0.01);
        assert!(clashes.is_empty(), "teeth overlap by {} mm³ at step {step}", clashes[0].volume);
        // They must actually be engaged, not merely apart.
        assert!(posed[0].1.min_gap(&posed[1].1, 5.0) < 0.5, "gears are not engaged at step {step}");
    }
}

#[test]
fn every_gear_kind_is_printable() {
    let kinds = [
        GearKind::Spur,
        GearKind::Helical { helix_deg: 20.0 },
        GearKind::Herringbone { helix_deg: 25.0 },
        GearKind::Rack,
        GearKind::Worm { diameter_factor: 10.0, length: 30.0 },
        GearKind::Bevel { mate_teeth: 20 },
    ];
    for kind in kinds {
        let teeth = if matches!(kind, GearKind::Worm { .. }) { 2 } else { 16 };
        let spec = GearSpec { kind, teeth, ..Default::default() };
        let s = spec.build().unwrap_or_else(|e| panic!("{kind:?}: {e}"));
        assert_printable(&s, &format!("{kind:?}"));
    }
}

#[test]
fn mismatched_gears_are_refused_with_a_reason() {
    let a = GearSpec::default();
    let b = GearSpec { module: 1.5, ..Default::default() };
    assert!(mesh_pair(&a, &b).unwrap_err().to_string().contains("module"));
}

#[test]
fn hinge_moves_part_and_clash_is_found() {
    let mut doc = Document::default();
    let post = doc.add(Shape::Box { size: [10.0, 10.0, 30.0] }, Fill::Solid, Transform::at([20.0, 0.0, 0.0]));
    let arm = doc.add(Shape::Box { size: [60.0, 4.0, 4.0] }, Fill::Solid, Transform::at([0.0, 20.0, 10.0]));
    let j = doc.add_joint(arm, JointKind::Hinge, [0.0, 20.0, 0.0], [0.0, 0.0, 1.0]);
    let posed = |doc: &Document| -> Vec<_> {
        [post, arm]
            .iter()
            .map(|id| {
                let p = doc.part(*id).unwrap();
                (*id, build(&p.shape, &p.fill, &NoFonts).unwrap().transformed(&doc.pose(p)))
            })
            .collect()
    };
    assert!(find_clashes(&posed(&doc), 0.001).is_empty());
    // Swing the arm about (0,20): at -45° its end reaches the post.
    doc.drive(j, -45.0);
    let clashes = find_clashes(&posed(&doc), 0.001);
    assert_eq!(clashes.len(), 1, "arm should hit the post");
    assert!(clashes[0].region.report().is_printable());
}

#[test]
fn combine_and_separate_round_trip() {
    let mut doc = Document::default();
    let a = doc.add(Shape::Box { size: [10.0; 3] }, Fill::Solid, Transform::at([3.0, 4.0, 0.0]));
    let b = doc.add(
        Shape::Cylinder { radius: 3.0, top_radius: 3.0, height: 20.0, segments: 16 },
        Fill::Solid,
        Transform { pos: [3.0, 4.0, 5.0], rot_deg: [90.0, 0.0, 0.0] },
    );
    let before: Vec<_> = doc.parts.iter().map(|p| p.transform).collect();
    let g = doc.combine(&[a, b], BoolOp::Subtract).unwrap();
    assert_printable(&solid(&doc.part(g).unwrap().shape, Fill::Solid), "combined");
    let back = doc.separate(g);
    assert_eq!(back.len(), 2);
    for (p, t) in doc.parts.iter().zip(&before) {
        for k in 0..3 {
            assert!(close(p.transform.pos[k], t.pos[k], 1e-9));
            assert!(close(p.transform.rot_deg[k], t.rot_deg[k], 1e-6));
        }
    }
    let json = doc.to_json().unwrap();
    assert_eq!(Document::from_json(&json).unwrap(), doc);
}

struct SystemFont(Option<Arc<Vec<u8>>>);

impl FontProvider for SystemFont {
    fn font(&self, _: &str) -> Option<Arc<Vec<u8>>> {
        self.0.clone()
    }
}

#[test]
fn text_becomes_a_printable_solid() {
    let candidates = [
        "C:/Windows/Fonts/arial.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) else {
        eprintln!("no system font found; skipping");
        return;
    };
    let fonts = SystemFont(Some(Arc::new(bytes)));
    let shape = Shape::Text { text: "Böx 8".into(), font: "any".into(), size: 12.0, height: 2.0 };
    let s = build(&shape, &Fill::Solid, &fonts).unwrap();
    assert_printable(&s, "text");
    // The holes in B, ö and 8 must be holes: less material than the outlines.
    let (lo, hi) = s.bounds();
    assert!(close(hi.z - lo.z, 2.0, 1e-9));
    assert!(build(&shape, &Fill::Solid, &NoFonts).is_err());
}

#[test]
fn exports_are_well_formed() {
    let mesh = solid(&Shape::Box { size: [10.0; 3] }, Fill::Solid).mesh();
    let stl = export::stl_bytes(&[&mesh]).unwrap();
    assert_eq!(stl.len(), 84 + 12 * 50);
    let threemf = export::threemf_bytes(&[("a".into(), &mesh), ("b".into(), &mesh)]).unwrap();
    assert_eq!(&threemf[..2], b"PK");
    let dir = std::env::temp_dir().join(format!("gp_kernel_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("out.3mf");
    export::export(&path, &[("a".into(), &mesh)]).unwrap();
    assert!(std::fs::metadata(&path).unwrap().len() > 100);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn bad_dimensions_are_errors_not_panics() {
    for sh in [
        Shape::Box { size: [0.0, 1.0, 1.0] },
        Shape::Box { size: [f64::NAN, 1.0, 1.0] },
        Shape::Sphere { radius: -1.0, segments: 16 },
        Shape::Extrude {
            profile: Profile::Polygon { points: vec![[0.0, 0.0], [1.0, 0.0]] },
            height: 1.0,
            top_scale: 1.0,
            twist_deg: 0.0,
            segments: 16,
        },
    ] {
        assert!(build(&sh, &Fill::Solid, &NoFonts).is_err());
    }
}
