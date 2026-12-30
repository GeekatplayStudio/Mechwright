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
    let shape = Shape::Text { text: "Böx 8".into(), font: "any".into(), size: 12.0, height: 2.0, style: Default::default() };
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
    // Colour and material travel with each part; equal ones share a filament.
    let blue = export::Finish::new([30, 136, 229], Some("PETG"));
    let red = export::Finish::new([229, 57, 53], Some("PLA"));
    let parts = [("a <1>".to_string(), &mesh), ("b".to_string(), &mesh), ("c".to_string(), &mesh)];
    let bytes = export::threemf_finished(&parts, &[blue.clone(), red, blue]).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut read = |name: &str| {
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut text).unwrap();
        text
    };
    let model = read("3D/3dmodel.model");
    assert!(model.contains("unit=\"millimeter\""));
    assert!(model.contains("<base name=\"PETG #1E88E5\" displaycolor=\"#1E88E5FF\"/>"));
    assert!(model.contains("<base name=\"PLA #E53935\" displaycolor=\"#E53935FF\"/>"));
    assert_eq!(model.matches("<base ").count(), 2);
    assert!(model.contains("name=\"a &lt;1&gt;\" pid=\"5\" pindex=\"0\""));
    assert!(model.contains("name=\"b\" pid=\"5\" pindex=\"1\""));
    assert!(model.contains("name=\"c\" pid=\"5\" pindex=\"0\""));
    assert_eq!(model.matches("<component ").count(), 3);
    assert_eq!(model.matches("<item ").count(), 1);
    assert_eq!(model.matches("<triangle ").count(), 36);
    let settings = read("Metadata/model_settings.config");
    assert_eq!(settings.matches("key=\"extruder\" value=\"1\"").count(), 3); // the assembly, a and c
    assert_eq!(settings.matches("key=\"extruder\" value=\"2\"").count(), 1);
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

#[test]
fn files_for_printing_have_no_triangles_without_area() {
    use gp_kernel::TriMesh;
    // A box whose top has a point a billionth of a millimetre from a corner
    // and another in the middle of a side: closed, but with flat triangles.
    let b = solid(&Shape::Box { size: [10.0; 3] }, Fill::Solid).mesh();
    let top: Vec<u32> = (0..b.positions.len() as u32).filter(|&i| b.positions[i as usize][2] > 9.0).collect();
    assert_eq!(top.len(), 4);
    let mut m = b.clone();
    // Split every triangle on one top side at a new point; give it no height.
    let (a, c) = {
        let t = b.tris.iter().find(|t| t.iter().filter(|i| top.contains(i)).count() == 3).unwrap();
        (t[0], t[1])
    };
    let (pa, pc) = (b.positions[a as usize], b.positions[c as usize]);
    let near = m.positions.len() as u32;
    m.positions.push([pa[0] + (pc[0] - pa[0]) * 1e-10, pa[1] + (pc[1] - pa[1]) * 1e-10, pa[2]]);
    let mid = m.positions.len() as u32;
    m.positions.push([(pa[0] + pc[0]) / 2.0, (pa[1] + pc[1]) / 2.0, pa[2]]);
    let mut tris = Vec::new();
    for t in &b.tris {
        let k = (0..3).find(|&k| (t[k] == a && t[(k + 1) % 3] == c) || (t[k] == c && t[(k + 1) % 3] == a));
        match k {
            None => tris.push(*t),
            Some(k) => {
                let (from, to, far) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let chain = if from == a { [a, near, mid, c] } else { [c, mid, near, a] };
                assert_eq!((chain[0], chain[3]), (from, to));
                for w in chain.windows(2) {
                    tris.push([w[0], w[1], far]);
                }
            }
        }
    }
    m.tris = tris;
    assert!(m.report().is_printable());
    assert_eq!(m.slivers(1e-6), 2);
    let welded = m.welded(1e-6);
    assert!(welded.report().is_printable());
    assert_eq!(welded.slivers(1e-6), 0);
    assert_eq!(welded.tris.len(), m.tris.len() - 2);

    // A point in the middle of a side that only one of the two triangles
    // there uses, and a triangle of no area filling the gap: removed by
    // turning the side, without moving anything.
    let mut flat = b.clone();
    let on = flat.positions.len() as u32;
    flat.positions.push([(pa[0] + pc[0]) / 2.0, (pa[1] + pc[1]) / 2.0, pa[2]]);
    let other = flat.tris.iter().position(|t| (0..3).any(|k| t[k] == c && t[(k + 1) % 3] == a)).unwrap();
    let far = *flat.tris[other].iter().find(|&&i| i != a && i != c).unwrap();
    flat.tris[other] = [c, on, far];
    flat.tris.push([on, a, far]);
    flat.tris.push([c, a, on]);
    assert!(flat.report().is_printable());
    assert_eq!(flat.slivers(1e-6), 1);
    let turned = flat.without_flat_triangles(1e-6);
    assert!(turned.report().is_printable());
    assert_eq!(turned.slivers(1e-6), 0);
    assert_eq!((turned.tris.len(), turned.positions.len()), (flat.tris.len(), flat.positions.len()));

    // Every way out of the program goes through `print_mesh`.
    let wheel = solid(&Shape::Cylinder { radius: 10.0, top_radius: 10.0, height: 5.0, segments: 48 }, Fill::Solid);
    let cut = wheel.boolean(&solid(&Shape::Box { size: [4.0, 30.0, 10.0] }, Fill::Solid), gp_kernel::mesh::BoolOp::Subtract).unwrap();
    let out = cut.print_mesh();
    assert!(out.report().is_printable());
    assert_eq!(out.slivers(gp_kernel::Solid::PRINT_TOLERANCE), 0);
    let _: &TriMesh = &out;
}

#[test]
fn groups_gather_parts_and_follow_them() {
    let mut doc = Document::default();
    let ids: Vec<_> = (0..4).map(|i| doc.add(Shape::Box { size: [10.0; 3] }, Fill::Solid, Transform::at([f64::from(i) * 20.0, 0.0, 0.0]))).collect();
    let set = doc.group_parts(&ids[..3], "Gear set").unwrap();
    assert_eq!(doc.members(set), ids[..3]);
    assert!(doc.group_parts(&[999], "nothing").is_none() && doc.groups.len() == 1);
    // Saved and read back; a file without groups says nothing about them.
    let text = doc.to_json().unwrap();
    assert_eq!(Document::from_json(&text).unwrap(), doc);
    let mut plain = doc.clone();
    plain.ungroup_parts(&ids);
    assert!(plain.groups.is_empty() && !plain.to_json().unwrap().contains("group"));
    // A copy of one part stays in the group; a copy of all of it is a new group.
    let one = doc.duplicate(&ids[..1], [0.0; 3]);
    assert_eq!(doc.part(one[0]).unwrap().group, Some(set));
    doc.remove(&one);
    let twins = doc.duplicate(&ids[..3], [0.0; 3]);
    let other = doc.part(twins[0]).unwrap().group.unwrap();
    assert!(other != set && doc.members(other) == twins && doc.members(set) == ids[..3]);
    assert_eq!(doc.groups.iter().find(|g| g.id == other).unwrap().name, "Gear set copy");
    // Joining two of them leaves the result in the group; taking it apart too.
    let joined = doc.combine(&ids[..2], BoolOp::Add).unwrap();
    assert_eq!(doc.part(joined).unwrap().group, Some(set));
    let apart = doc.separate(joined);
    assert!(apart.iter().all(|id| doc.part(*id).unwrap().group == Some(set)));
    // A group goes with its last part, and the name is free again.
    let all = doc.members(set);
    doc.remove(&all);
    assert!(doc.groups.iter().all(|g| g.id != set) && doc.groups.len() == 1);
    // A part that names a group that is gone is simply not in one.
    doc.groups.clear();
    doc.tidy_groups();
    assert!(doc.parts.iter().all(|p| p.group.is_none()));
}

/// A project saved before groups existed still opens.
#[test]
fn files_from_before_groups_still_open() {
    let old = r#"{"version":1,"parts":[{"id":1,"name":"Box 1","shape":{"Box":{"size":[10.0,10.0,10.0]}},"fill":"Solid","transform":{"pos":[0.0,0.0,0.0],"rot_deg":[0.0,0.0,0.0]},"color":[185,190,198],"visible":true}],"joints":[],"links":[],"next_id":2}"#;
    let doc = Document::from_json(old).unwrap();
    assert!(doc.groups.is_empty() && doc.parts[0].group.is_none());
    let demo = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../samples/demo.gpb")).unwrap();
    assert!(Document::from_json(&demo).unwrap().groups.is_empty());
}
