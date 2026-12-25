use std::f64::consts::PI;

use gp_kernel::edit::{EditMesh, Element, ElementInfo, ElementKind, simplify_coplanar, weld};
use gp_kernel::glam::DVec3;
use gp_kernel::mesh::BoolOp;
use gp_kernel::profile::Profile;
use gp_kernel::shape::{Child, Fill, Shape, Transform, build};
use gp_kernel::text::NoFonts;
use gp_kernel::{Solid, TriMesh};

fn solid(shape: &Shape) -> Solid {
    build(shape, &Fill::Solid, &NoFonts).expect("shape builds")
}

fn edit(shape: &Shape) -> EditMesh {
    EditMesh::from_solid(&solid(shape)).expect("editable")
}

/// 10 mm cube: x and y from -5 to 5, z from 0 to 10.
fn cube() -> EditMesh {
    edit(&Shape::Box { size: [10.0, 10.0, 10.0] })
}

fn child(shape: Shape, pos: [f64; 3]) -> Child {
    Child { shape, fill: Fill::Solid, transform: Transform::at(pos) }
}

fn assert_printable(s: &Solid, what: &str) {
    let r = s.mesh().report();
    assert!(r.is_printable(), "{what} is not printable: {r:?}");
    assert!((r.volume - s.volume()).abs() < 1e-6 * r.volume.max(1.0), "{what}: volume mismatch");
}

fn assert_close(got: f64, want: f64, tol: f64, what: &str) {
    assert!((got - want).abs() <= tol, "{what}: got {got}, expected {want}");
}

fn face_with_normal(m: &EditMesh, n: DVec3) -> u32 {
    m.faces().iter().position(|f| f.normal.dot(n) > 0.999).expect("face with that normal") as u32
}

/// The edge whose two ends are at the given points.
fn edge_between(m: &EditMesh, a: [f64; 3], b: [f64; 3]) -> u32 {
    let (a, b) = (DVec3::from_array(a), DVec3::from_array(b));
    (0..m.edges().len() as u32)
        .find(|&e| {
            let [p, q] = m.edge_points(e).unwrap();
            (p.distance(a) < 1e-9 && q.distance(b) < 1e-9) || (p.distance(b) < 1e-9 && q.distance(a) < 1e-9)
        })
        .expect("edge between the points")
}

fn vertex_at(m: &EditMesh, p: [f64; 3]) -> u32 {
    m.vertices().iter().position(|v| v.distance(DVec3::from_array(p)) < 1e-9).expect("vertex there") as u32
}

/// Area between a corner and the `n`-chord round of radius `r` that
/// replaces it, for faces meeting at right angles.
fn round_corner_area(r: f64, n: u32) -> f64 {
    r * r - n as f64 * r * r / 2.0 * (PI / (2.0 * n as f64)).sin()
}

#[test]
fn box_has_eight_points_twelve_edges_six_faces() {
    let m = cube();
    assert_eq!((m.vertices().len(), m.edges().len(), m.faces().len()), (8, 12, 6));
    assert_eq!(m.triangles().len(), 12);
    for e in m.edges() {
        assert!(e.convex);
        assert_close(e.dihedral_deg, 90.0, 1e-9, "cube edge angle");
        assert_close(e.length, 10.0, 1e-9, "cube edge length");
    }
    for f in m.faces() {
        assert_close(f.area, 100.0, 1e-9, "cube face area");
        assert_eq!(f.loops.len(), 1);
        assert_eq!(f.loops[0].len(), 4);
        assert_eq!(f.tris.len(), 2);
    }
    // The same mesh always gives the same numbering.
    assert_eq!(m, EditMesh::new(&m.to_mesh()).unwrap());
}

#[test]
fn through_hole_shows_as_inner_loop() {
    let m = edit(&Shape::Group {
        op: BoolOp::Subtract,
        children: vec![
            child(Shape::Box { size: [20.0, 20.0, 10.0] }, [0.0; 3]),
            child(Shape::Cylinder { radius: 3.0, top_radius: 3.0, height: 20.0, segments: 16 }, [0.0, 0.0, -5.0]),
        ],
    });
    assert_eq!(m.faces().len(), 6 + 16);
    let top = &m.faces()[face_with_normal(&m, DVec3::Z) as usize];
    assert_eq!(top.loops.len(), 2, "outline plus one hole");
    assert_eq!(top.loops[0].len(), 4);
    assert_eq!(top.loops[1].len(), 16);
    let hole_area = 16.0 * 0.5 * 9.0 * (2.0 * PI / 16.0).sin();
    assert_close(top.area, 400.0 - hole_area, 1e-6, "top area");
    // The hole wall is an inside surface made of convex-in-air strips: its
    // rim edges are still outside corners of the material.
    let loops = m.face_loops(face_with_normal(&m, DVec3::Z));
    assert_eq!(loops[1].len(), 16);
}

#[test]
fn cylinder_side_is_one_smooth_group_and_rim_one_chain() {
    let m = edit(&Shape::Cylinder { radius: 10.0, top_radius: 10.0, height: 20.0, segments: 32 });
    assert_eq!(m.faces().len(), 34);
    let groups = m.smooth_groups(30.0);
    assert_eq!(groups.len(), 3);
    let side = groups.iter().find(|g| g.len() == 32).expect("the side is one group");
    assert!(side.iter().all(|&f| m.faces()[f as usize].normal.z.abs() < 1e-9));
    assert_eq!(m.smooth_group(side[5], 30.0), *side);

    let top = face_with_normal(&m, DVec3::Z);
    let rim_edge = m.edges().iter().position(|e| e.faces.contains(&top)).unwrap() as u32;
    let rim = m.edge_chain(rim_edge, 20.0);
    assert_eq!(rim.len(), 32);
    assert!(rim.iter().all(|&e| m.edges()[e as usize].faces.contains(&top)));
    // A cube edge turns 90 degrees at each end, so it is a chain of one.
    let c = cube();
    assert_eq!(c.edge_chain(0, 20.0), vec![0]);
}

#[test]
fn moving_the_top_face_up_keeps_ids_and_gives_exact_volume() {
    let m = cube();
    let top = face_with_normal(&m, DVec3::Z);
    let moved = m.translate(&[Element::Face(top)], DVec3::new(0.0, 0.0, 5.0)).unwrap();
    let s = moved.to_solid().unwrap();
    assert_printable(&s, "raised cube");
    assert_close(s.volume(), 1500.0, 1e-6, "raised cube volume");
    assert_eq!(s.triangle_count(), 12);

    // Ids: nothing was renumbered, and every id still means the same thing.
    assert!(!moved.renumbered());
    assert_eq!(moved.triangles(), m.triangles());
    assert_eq!((moved.vertices().len(), moved.edges().len(), moved.faces().len()), (8, 12, 6));
    for (a, b) in m.edges().iter().zip(moved.edges()) {
        assert_eq!((a.verts, a.faces), (b.verts, b.faces));
    }
    for (a, b) in m.faces().iter().zip(moved.faces()) {
        assert_eq!((&a.loops, &a.tris), (&b.loops, &b.tris));
        assert!(a.normal.dot(b.normal) > 0.999999);
    }
    for (i, (a, b)) in m.vertices().iter().zip(moved.vertices()).enumerate() {
        let lift = if a.z > 5.0 { 5.0 } else { 0.0 };
        assert!(b.distance(*a + DVec3::Z * lift) < 1e-12, "vertex {i}");
    }
    assert_close(moved.faces()[top as usize].centroid.z, 15.0, 1e-9, "top height");
    // A sideways move shears the walls but keeps them flat and numbered.
    let sheared = m.translate(&[Element::Face(top)], DVec3::new(3.0, 0.0, 0.0)).unwrap();
    assert!(!sheared.renumbered());
    assert_eq!(sheared.faces().len(), 6);
    assert_close(sheared.to_solid().unwrap().volume(), 1000.0, 1e-6, "sheared cube volume");
}

#[test]
fn lifting_one_corner_folds_only_that_corner() {
    let m = cube();
    let corner = vertex_at(&m, [5.0, 5.0, 10.0]);
    let top = face_with_normal(&m, DVec3::Z);
    let bottom = face_with_normal(&m, -DVec3::Z);
    let moved = m.translate(&[Element::Vertex(corner)], DVec3::new(0.0, 0.0, 3.0)).unwrap();
    let s = moved.to_solid().unwrap();
    assert_printable(&s, "cube with lifted corner");
    // The top splits along the diagonal that does not touch the lifted
    // corner: half of it stays flat, the other half is a triangle with one
    // point 3 higher. That adds a pyramid of base 50 and height 3.
    assert_close(s.volume(), 1000.0 + 50.0 * 3.0 / 3.0, 1e-6, "lifted corner volume");

    assert!(!moved.renumbered());
    assert_eq!(moved.vertices().len(), 8);
    assert_eq!(moved.faces().len(), 7);
    assert_eq!(moved.edges().len(), 13);
    assert_eq!(vertex_at(&moved, [5.0, 5.0, 13.0]), corner);
    // Old faces and edges keep their ids; the new pieces come after them.
    assert!(moved.faces()[bottom as usize].normal.dot(-DVec3::Z) > 0.999999);
    assert_eq!(moved.faces()[top as usize].loops[0].len(), 3);
    assert!(moved.faces()[top as usize].normal.dot(DVec3::Z) > 0.999999, "the kept half is still level");
    // (An edge beside the split face may now list the new piece as its
    // neighbour and run the other way; it is still the same two points.)
    for (a, b) in m.edges().iter().zip(moved.edges()) {
        let sorted = |v: [u32; 2]| (v[0].min(v[1]), v[0].max(v[1]));
        assert_eq!(sorted(a.verts), sorted(b.verts));
    }
    let crease = &moved.edges()[12];
    assert!(!crease.verts.contains(&corner));
    assert!(!crease.convex, "the fold between the level half and the raised half is a valley");
    assert!(crease.dihedral_deg > 180.0 && crease.dihedral_deg < 210.0);

    // Putting the corner back makes the two halves one face again, which
    // cannot keep both ids: the mesh says it was renumbered.
    let back = moved.translate(&[Element::Vertex(corner)], DVec3::new(0.0, 0.0, -3.0)).unwrap();
    assert!(back.renumbered());
    assert_eq!((back.faces().len(), back.edges().len()), (6, 12));
    assert_close(back.to_solid().unwrap().volume(), 1000.0, 1e-6, "restored cube");
}

#[test]
fn chamfer_removes_exactly_the_corner_prism() {
    let m = cube();
    let e = edge_between(&m, [-5.0, -5.0, 10.0], [5.0, -5.0, 10.0]);
    let s = m.chamfer(&[e], 2.0).unwrap();
    assert_printable(&s, "chamfered cube");
    assert_close(s.volume(), 1000.0 - 2.0 * 2.0 / 2.0 * 10.0, 1e-6, "chamfered volume");
    let after = EditMesh::from_solid(&s).unwrap();
    assert_eq!(after.faces().len(), 7);
    assert_eq!(after.vertices().len(), 10);
    assert_eq!(s.triangle_count(), 16, "no needless triangles");
    let slope = face_with_normal(&after, DVec3::new(0.0, -1.0, 1.0).normalize());
    assert_close(after.faces()[slope as usize].area, 10.0 * 2.0 * 2f64.sqrt(), 1e-9, "chamfer face area");
}

#[test]
fn fillet_removes_the_corner_outside_the_round() {
    let m = cube();
    let e = edge_between(&m, [5.0, -5.0, 0.0], [5.0, -5.0, 10.0]);
    let exact = (1.0 - PI / 4.0) * 2.0 * 2.0 * 10.0;
    let mut last_error = f64::INFINITY;
    for segments in [2, 4, 8, 16, 32] {
        let s = m.fillet(&[e], 2.0, segments).unwrap();
        assert_printable(&s, "filleted cube");
        let removed = 1000.0 - s.volume();
        // The round is made of flat strips whose edges lie on the true arc.
        assert_close(removed, round_corner_area(2.0, segments) * 10.0, 1e-6, "strip-accurate volume");
        let error = (removed - exact).abs();
        assert!(error < last_error, "{segments} segments should be closer than fewer");
        last_error = error;
        assert_eq!(EditMesh::from_solid(&s).unwrap().faces().len(), 6 + segments as usize);
    }
    assert!(last_error < 0.02, "32 segments is within 0.02 mm^3, got {last_error}");
}

#[test]
fn chamfer_works_on_a_sixty_degree_edge() {
    let m = edit(&Shape::Pyramid { sides: 3, radius: 10.0, top_scale: 1.0, height: 10.0 });
    assert_eq!((m.vertices().len(), m.edges().len(), m.faces().len()), (6, 9, 5));
    let before = m.to_solid().unwrap().volume();
    let upright = m
        .edges()
        .iter()
        .position(|e| {
            let [a, b] = [m.vertices()[e.verts[0] as usize], m.vertices()[e.verts[1] as usize]];
            (a.z - b.z).abs() > 9.0
        })
        .unwrap() as u32;
    assert_close(m.edges()[upright as usize].dihedral_deg, 60.0, 1e-6, "prism corner angle");
    let s = m.chamfer(&[upright], 2.0).unwrap();
    assert_printable(&s, "chamfered prism");
    // Triangle with two sides of 2 at 60 degrees, swept 10 high.
    let removed = 0.5 * 2.0 * 2.0 * (PI / 3.0).sin() * 10.0;
    assert_close(before - s.volume(), removed, 1e-6, "volume removed from the 60 degree edge");

    // A fillet there: the round touches both faces r / tan(30) from the edge.
    let r = 1.5;
    let s = m.fillet(&[upright], r, 64).unwrap();
    assert_printable(&s, "filleted prism");
    let half = PI / 6.0;
    let exact = r * r * (1.0 / half.tan() - (PI - PI / 3.0) / 2.0) * 10.0;
    assert_close(before - s.volume(), exact, 0.01, "volume removed by the fillet");
}

#[test]
fn chamfering_all_twelve_edges_stays_printable() {
    let m = cube();
    let all: Vec<u32> = (0..12).collect();
    let s = m.chamfer(&all, 1.0).unwrap();
    assert_printable(&s, "fully chamfered cube");
    // Twelve prisms of 0.5 x 10, less what they share at the eight corners:
    // each corner has three pairwise overlaps of 1/3 and one triple of 1/4.
    assert_close(s.volume(), 1000.0 - (60.0 - 8.0 * (1.0 - 0.25)), 1e-6, "fully chamfered volume");
    let after = EditMesh::from_solid(&s).unwrap();
    assert_eq!(after.faces().len(), 18);
    // The corners end in a point where three chamfers meet.
    assert_eq!(after.vertices().len(), 8 * 4);

    let s = m.fillet(&all, 2.0, 6).unwrap();
    assert_printable(&s, "fully filleted cube");
    assert!(s.volume() < 1000.0 - 80.0 && s.volume() > 1000.0 - 12.0 * round_corner_area(2.0, 6) * 10.0);

    // Two edges that meet at a corner along the top face.
    let pair = [
        edge_between(&m, [-5.0, -5.0, 10.0], [5.0, -5.0, 10.0]),
        edge_between(&m, [5.0, -5.0, 10.0], [5.0, 5.0, 10.0]),
    ];
    let s = m.chamfer(&pair, 2.0).unwrap();
    assert_printable(&s, "two chamfers at a corner");
    assert_close(s.volume(), 1000.0 - (40.0 - 8.0 / 3.0), 1e-6, "two chamfers sharing a corner");
}

fn l_block() -> EditMesh {
    edit(&Shape::Extrude {
        profile: Profile::Polygon {
            points: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [10.0, 10.0], [10.0, 20.0], [0.0, 20.0]],
        },
        height: 10.0,
        top_scale: 1.0,
        twist_deg: 0.0,
        segments: 8,
    })
}

#[test]
fn inside_corner_fillet_adds_material() {
    let m = l_block();
    assert_eq!((m.vertices().len(), m.edges().len(), m.faces().len()), (12, 18, 8));
    let inner: Vec<u32> = (0..18).filter(|&e| !m.edges()[e as usize].convex).collect();
    assert_eq!(inner.len(), 1, "an L block has one inside corner");
    assert_close(m.edges()[inner[0] as usize].dihedral_deg, 270.0, 1e-9, "inside corner angle");
    let before = m.to_solid().unwrap().volume();
    assert_close(before, 3000.0, 1e-6, "L block volume");

    let exact = (1.0 - PI / 4.0) * 3.0 * 3.0 * 10.0;
    let mut last_error = f64::INFINITY;
    for segments in [4, 16, 32] {
        let s = m.fillet(&inner, 3.0, segments).unwrap();
        assert_printable(&s, "L block with filled corner");
        let added = s.volume() - before;
        assert_close(added, round_corner_area(3.0, segments) * 10.0, 1e-6, "strip-accurate fill");
        let error = (added - exact).abs();
        assert!(error < last_error);
        last_error = error;
        let (lo, hi) = s.bounds();
        assert!(lo.z > -1e-9 && hi.z < 10.0 + 1e-9, "the fill ends flush with top and bottom");
    }
    assert!(last_error < 0.05);

    let s = m.chamfer(&inner, 3.0).unwrap();
    assert_printable(&s, "L block with chamfer fill");
    assert_close(s.volume() - before, 3.0 * 3.0 / 2.0 * 10.0, 1e-6, "chamfer fill volume");
    assert_eq!(s.triangle_count(), EditMesh::from_solid(&s).unwrap().triangles().len());
}

#[test]
fn oversized_chamfer_and_fillet_name_the_limit() {
    let m = cube();
    let e = edge_between(&m, [-5.0, -5.0, 10.0], [5.0, -5.0, 10.0]);
    let err = m.chamfer(&[e], 11.0).err().expect("should be refused").to_string();
    assert!(err.contains("too large") && err.contains("largest that fits is 10 mm"), "{err}");
    let err = m.fillet(&[e], 12.5, 8).err().expect("should be refused").to_string();
    assert!(err.contains("too large") && err.contains("largest that fits is 10 mm"), "{err}");
    // Opposite edges of one face have to share it.
    let all: Vec<u32> = (0..12).collect();
    let err = m.chamfer(&all, 6.0).err().expect("should be refused").to_string();
    assert!(err.contains("largest that fits is 5 mm"), "{err}");
    assert!(m.chamfer(&all, 4.0).is_ok());
    // On the 60 degree prism a radius reaches further along the faces.
    let p = edit(&Shape::Pyramid { sides: 3, radius: 10.0, top_scale: 1.0, height: 10.0 });
    let upright = p.edges().iter().position(|e| e.dihedral_deg < 61.0).unwrap() as u32;
    // Each side is 10 * sqrt(3) wide, and tan(30 degrees) of that is 10.
    let err = p.fillet(&[upright], 12.0, 8).err().expect("should be refused").to_string();
    assert!(err.contains("largest that fits is 10 mm"), "{err}");
    let err = p.chamfer(&[upright], 18.0).err().expect("should be refused").to_string();
    assert!(err.contains("largest that fits is 17.32 mm"), "{err}");
    assert!(p.chamfer(&[upright], 17.32).is_ok());
    assert!(m.chamfer(&[e], 0.0).is_err() && m.chamfer(&[], 1.0).is_err() && m.chamfer(&[99], 1.0).is_err());
}

#[test]
fn moves_that_wreck_the_solid_are_refused() {
    let m = cube();
    let copy = m.clone();
    let top = face_with_normal(&m, DVec3::Z);
    let err = m.translate(&[Element::Face(top)], DVec3::new(0.0, 0.0, -20.0)).expect_err("should be refused").to_string();
    assert!(err.contains("inside out"), "{err}");
    let err = m.translate(&[Element::Face(top)], DVec3::new(0.0, 0.0, -10.0)).expect_err("should be refused").to_string();
    assert!(err.contains("less far"), "{err}");
    // One corner dragged right through the opposite side of the cube.
    let corner = vertex_at(&m, [5.0, 5.0, 10.0]);
    let err = m.translate(&[Element::Vertex(corner)], DVec3::new(-30.0, -30.0, -30.0)).expect_err("should be refused").to_string();
    assert!(err.contains("less far"), "{err}");
    // One corner dragged across the top to beyond the opposite corner.
    assert!(m.translate(&[Element::Vertex(corner)], DVec3::new(-25.0, -25.0, 0.0)).is_err());
    assert!(m.translate(&[Element::Vertex(99)], DVec3::Z).is_err());
    assert!(m.translate(&[Element::Vertex(0)], DVec3::new(f64::NAN, 0.0, 0.0)).is_err());
    assert_eq!(m, copy, "a refused move leaves the mesh as it was");
    // A long but harmless move is fine.
    assert!(m.translate(&[Element::Vertex(corner)], DVec3::new(0.0, 0.0, 50.0)).is_ok());
}

#[test]
fn split_edge_then_move_stays_printable() {
    let m = cube();
    let e = edge_between(&m, [-5.0, -5.0, 10.0], [5.0, -5.0, 10.0]);
    let split = m.split_edge(e, 0.5).unwrap();
    assert!(!split.renumbered());
    assert_eq!((split.vertices().len(), split.edges().len(), split.faces().len()), (9, 13, 6));
    assert_eq!(split.triangles().len(), 14);
    assert!(split.vertices()[8].distance(DVec3::new(0.0, -5.0, 10.0)) < 1e-12, "new vertex has the next id");
    // The old id is now the first half; faces are untouched.
    let first = &split.edges()[e as usize];
    assert_eq!(first.verts.iter().filter(|&&v| v == 8).count(), 1);
    assert!(first.verts.contains(&m.edges()[e as usize].verts[0]));
    assert_close(first.length + split.edges()[12].length, 10.0, 1e-12, "the halves add up");
    for (a, b) in m.faces().iter().zip(split.faces()) {
        assert!(a.normal.dot(b.normal) > 0.999999);
        assert_close(a.area, b.area, 1e-9, "face area");
    }
    assert_printable(&split.to_solid().unwrap(), "cube with split edge");

    // Lift the new point: the front stays one flat five-sided face. The
    // far half of the top stays level and two triangles climb from it to
    // the point, so half of the top (50) rises by a third of the lift.
    let roof = split.translate(&[Element::Vertex(8)], DVec3::new(0.0, 0.0, 2.0)).unwrap();
    let s = roof.to_solid().unwrap();
    assert_printable(&s, "cube with lifted midpoint");
    assert_close(s.volume(), 1000.0 + 50.0 * 2.0 / 3.0, 1e-6, "roof volume");
    assert_eq!(roof.faces().len(), 8);
    assert!(!roof.renumbered());
    let front = face_with_normal(&roof, -DVec3::Y);
    assert_eq!(roof.faces()[front as usize].loops[0].len(), 5);
    assert_close(roof.faces()[front as usize].area, 110.0, 1e-9, "front area");
    // Pushing it down and in works just as well.
    let dent = split.translate(&[Element::Vertex(8)], DVec3::new(0.0, 2.0, -2.0)).unwrap();
    assert_printable(&dent.to_solid().unwrap(), "cube with dented edge");
    assert!(dent.to_solid().unwrap().volume() < 1000.0);

    assert!(m.split_edge(e, 0.0).is_err() && m.split_edge(e, 1.0).is_err() && m.split_edge(40, 0.5).is_err());
}

#[test]
fn push_pull_adds_or_cuts_a_block() {
    let m = cube();
    let top = face_with_normal(&m, DVec3::Z);
    let s = m.push_pull(top, 5.0).unwrap();
    assert_printable(&s, "pulled cube");
    assert_close(s.volume(), 1500.0, 1e-6, "pulled volume");
    assert_eq!(s.triangle_count(), 12, "walls merge back into single faces");
    let s = m.extrude_face(top, -3.0).unwrap();
    assert_printable(&s, "pushed cube");
    assert_close(s.volume(), 700.0, 1e-6, "pushed volume");
    assert_eq!(s.triangle_count(), 12);
    let err = m.push_pull(top, -15.0).err().expect("should be refused").to_string();
    assert!(err.contains("whole part"), "{err}");
    assert!(m.push_pull(77, 1.0).is_err());

    // A boss, a pocket and a hole right through.
    let s = m.inset_push_pull(top, 2.0, 3.0).unwrap();
    assert_printable(&s, "boss");
    assert_close(s.volume(), 1000.0 + 36.0 * 3.0, 1e-4, "boss volume");
    let s = m.inset_push_pull(top, 2.0, -3.0).unwrap();
    assert_printable(&s, "pocket");
    assert_close(s.volume(), 1000.0 - 36.0 * 3.0, 1e-4, "pocket volume");
    let s = m.inset_push_pull(top, 2.0, -20.0).unwrap();
    assert_printable(&s, "square hole");
    assert_close(s.volume(), 1000.0 - 360.0, 1e-4, "hole volume");
    assert!(m.inset_push_pull(top, 6.0, 1.0).err().expect("should be refused").to_string().contains("smaller inset"));

    // A sloping face of a pyramid stump, and a face with a hole in it.
    let stump = edit(&Shape::Pyramid { sides: 4, radius: 10.0, top_scale: 0.5, height: 10.0 });
    let slope = stump.faces().iter().position(|f| f.normal.z.abs() > 0.01 && f.normal.z.abs() < 0.99).unwrap();
    let area = stump.faces()[slope].area;
    let before = stump.to_solid().unwrap().volume();
    let s = stump.push_pull(slope as u32, 2.0).unwrap();
    assert_printable(&s, "stump with pulled slope");
    assert_close(s.volume() - before, area * 2.0, 1e-6, "pulled slope volume");
    let s = stump.push_pull(slope as u32, -1.0).unwrap();
    assert_printable(&s, "stump with pushed slope");
    assert!(s.volume() < before);

    let holed = edit(&Shape::Group {
        op: BoolOp::Subtract,
        children: vec![
            child(Shape::Box { size: [20.0, 20.0, 10.0] }, [0.0; 3]),
            child(Shape::Cylinder { radius: 3.0, top_radius: 3.0, height: 20.0, segments: 16 }, [0.0, 0.0, -5.0]),
        ],
    });
    let top = face_with_normal(&holed, DVec3::Z);
    let s = holed.push_pull(top, 4.0).unwrap();
    assert_printable(&s, "holed plate pulled up");
    assert_close(s.volume(), holed.to_solid().unwrap().volume() * 1.4, 1e-6, "the hole grows with the face");
}

#[test]
fn chamfer_runs_round_a_rim_and_fills_round_a_boss() {
    let n = 16.0;
    let apothem = 10.0 * (PI / n).cos();
    let ring = |a: f64| n * a * a * (PI / n).tan();
    let m = edit(&Shape::Cylinder { radius: 10.0, top_radius: 10.0, height: 10.0, segments: 16 });
    let top = face_with_normal(&m, DVec3::Z);
    let first = m.edges().iter().position(|e| e.faces.contains(&top)).unwrap() as u32;
    let rim = m.edge_chain(first, 30.0);
    assert_eq!(rim.len(), 16);
    let before = m.to_solid().unwrap().volume();
    let s = m.chamfer(&rim, 1.0).unwrap();
    assert_printable(&s, "cylinder with chamfered rim");
    // What is left of the top millimetre is a frustum of the 16-gon.
    let frustum = n * (PI / n).tan() * (apothem.powi(3) - (apothem - 1.0).powi(3)) / 3.0;
    assert_close(before - s.volume(), ring(apothem) - frustum, 1e-6, "rim chamfer volume");
    let after = EditMesh::from_solid(&s).unwrap();
    assert_eq!(after.faces().len(), 18 + 16, "one sloping face per rim edge and nothing else");
    let s = m.fillet(&rim, 2.0, 4).unwrap();
    assert_printable(&s, "cylinder with rounded rim");
    assert_eq!(EditMesh::from_solid(&s).unwrap().faces().len(), 18 + 16 * 4);
    // Only part of the rim: the cut runs out at both ends.
    let s = m.chamfer(&rim[..5], 1.0).unwrap();
    assert_printable(&s, "cylinder with part of the rim chamfered");
    assert!(s.volume() < before);

    // A boss standing on a plate: the ring where they meet is an inside
    // corner, so the chamfer adds a collar.
    let m = edit(&Shape::Group {
        op: BoolOp::Add,
        children: vec![
            child(Shape::Box { size: [40.0, 40.0, 5.0] }, [0.0; 3]),
            child(Shape::Cylinder { radius: 10.0, top_radius: 10.0, height: 10.0, segments: 16 }, [0.0, 0.0, 4.0]),
        ],
    });
    let first = m.edges().iter().position(|e| !e.convex).expect("an inside corner") as u32;
    let foot = m.edge_chain(first, 30.0);
    assert_eq!(foot.len(), 16);
    let before = m.to_solid().unwrap().volume();
    let s = m.chamfer(&foot, 1.0).unwrap();
    assert_printable(&s, "boss with collar");
    let collar = n * (PI / n).tan() * ((apothem + 1.0).powi(3) - apothem.powi(3)) / 3.0 - ring(apothem);
    assert_close(s.volume() - before, collar, 1e-4, "collar volume");
    let s = m.fillet(&foot, 2.0, 4).unwrap();
    assert_printable(&s, "boss with rounded foot");
    assert!(s.volume() > before);

    // An edge that runs into a wall: the cut stops flush against it.
    let m = edit(&Shape::Group {
        op: BoolOp::Add,
        children: vec![
            child(Shape::Box { size: [40.0, 40.0, 5.0] }, [0.0; 3]),
            child(Shape::Box { size: [10.0, 10.0, 10.0] }, [0.0, 0.0, 4.0]),
        ],
    });
    let upright = edge_between(&m, [5.0, 5.0, 5.0], [5.0, 5.0, 14.0]);
    let before = m.to_solid().unwrap().volume();
    let s = m.chamfer(&[upright], 2.0).unwrap();
    assert_printable(&s, "boss with one chamfered upright");
    assert_close(before - s.volume(), 2.0 * 9.0, 1e-6, "the plate is not touched");
}

#[test]
fn picking_and_measuring() {
    let m = cube();
    let down = -DVec3::Z;
    let top = face_with_normal(&m, DVec3::Z);
    assert_eq!(m.pick(DVec3::new(1.0, 2.0, 50.0), down, ElementKind::Face, 0.0), Some(Element::Face(top)));
    assert_eq!(m.pick(DVec3::new(30.0, 2.0, 50.0), down, ElementKind::Face, 0.5), None);
    let corner = vertex_at(&m, [5.0, 5.0, 10.0]);
    assert_eq!(m.pick(DVec3::new(4.8, 4.9, 50.0), down, ElementKind::Vertex, 0.5), Some(Element::Vertex(corner)));
    assert_eq!(m.pick(DVec3::new(0.0, 0.0, 50.0), down, ElementKind::Vertex, 0.5), None);
    // The point right below the picked one is hidden by the top face.
    assert_eq!(m.pick(DVec3::new(4.8, 4.9, 50.0), down, ElementKind::Vertex, 0.5), Some(Element::Vertex(corner)));
    let e = edge_between(&m, [-5.0, 5.0, 10.0], [5.0, 5.0, 10.0]);
    assert_eq!(m.pick(DVec3::new(0.0, 4.9, 50.0), down, ElementKind::Edge, 0.3), Some(Element::Edge(e)));
    // Just outside the silhouette still catches the edge, not the one below.
    assert_eq!(m.pick(DVec3::new(0.0, 5.1, 50.0), down, ElementKind::Edge, 0.3), Some(Element::Edge(e)));
    assert_eq!(m.pick(DVec3::new(0.0, 0.0, 50.0), down, ElementKind::Edge, 0.3), None);

    match m.element_info(Element::Edge(e)).unwrap() {
        ElementInfo::Edge { length, dihedral_deg, convex, .. } => {
            assert_close(length, 10.0, 1e-12, "edge length");
            assert_close(dihedral_deg, 90.0, 1e-9, "edge angle");
            assert!(convex);
        }
        other => panic!("wrong info: {other:?}"),
    }
    match m.element_info(Element::Face(top)).unwrap() {
        ElementInfo::Face { area, perimeter, normal, centroid } => {
            assert_close(area, 100.0, 1e-9, "area");
            assert_close(perimeter, 40.0, 1e-9, "perimeter");
            assert!(normal.distance(DVec3::Z) < 1e-12 && centroid.distance(DVec3::new(0.0, 0.0, 10.0)) < 1e-9);
        }
        other => panic!("wrong info: {other:?}"),
    }
    assert_eq!(
        m.element_info(Element::Vertex(corner)),
        Some(ElementInfo::Vertex { position: DVec3::new(5.0, 5.0, 10.0) })
    );
    assert_eq!(m.element_info(Element::Vertex(8)), None);
    let bottom = face_with_normal(&m, -DVec3::Z);
    let side = face_with_normal(&m, DVec3::X);
    assert_close(m.face_angle_deg(top, side).unwrap(), 90.0, 1e-9, "neighbouring faces");
    assert_close(m.face_angle_deg(top, bottom).unwrap(), 180.0, 1e-9, "opposite faces");
    assert_eq!(m.element_vertices(&[Element::Face(top), Element::Vertex(corner)]).unwrap().len(), 4);
}

#[test]
fn meshes_come_in_welded_and_checked() {
    let s = solid(&Shape::Box { size: [10.0, 10.0, 10.0] });
    let mesh = s.mesh();
    let back = Solid::from_mesh(&mesh).unwrap();
    assert_printable(&back, "round-tripped cube");
    assert_close(back.volume(), 1000.0, 1e-9, "round-tripped volume");

    // Three loose points per triangle, as an STL file has them.
    let mut soup = TriMesh::default();
    for t in &mesh.tris {
        let base = soup.positions.len() as u32;
        soup.positions.extend(t.iter().map(|&i| mesh.positions[i as usize]));
        soup.tris.push([base, base + 1, base + 2]);
    }
    assert!(Solid::from_mesh(&soup).err().expect("should be refused").to_string().contains("closed surface"));
    assert_eq!(weld(&soup).positions.len(), 8);
    let m = EditMesh::new(&soup).unwrap();
    assert_eq!((m.vertices().len(), m.edges().len(), m.faces().len()), (8, 12, 6));

    let mut holed = mesh.clone();
    holed.tris.pop();
    assert!(Solid::from_mesh(&holed).is_err() && EditMesh::new(&holed).is_err());
    let mut inside_out = mesh.clone();
    for t in &mut inside_out.tris {
        t.swap(1, 2);
    }
    assert!(Solid::from_mesh(&inside_out).err().expect("should be refused").to_string().contains("inside out"));
    assert!(EditMesh::new(&inside_out).is_err());
    let mut flat = mesh.clone();
    for p in &mut flat.positions {
        p[2] = 0.0;
    }
    assert!(Solid::from_mesh(&flat).is_err() && EditMesh::new(&flat).is_err());
    assert!(Solid::from_mesh(&TriMesh::default()).is_err());
    let mut wild = mesh.clone();
    wild.tris[0][0] = 99;
    assert!(Solid::from_mesh(&wild).is_err() && EditMesh::new(&wild).is_err());

    // Two boxes joined keep the seam between them until tidied.
    let upper = solid(&Shape::Box { size: [10.0, 10.0, 2.0] }).translated(DVec3::new(0.0, 0.0, 10.0));
    let joined = s.boolean(&upper, BoolOp::Add).unwrap();
    assert_eq!(joined.triangle_count(), 20);
    let tidy = simplify_coplanar(&joined);
    assert_eq!(tidy.triangle_count(), 12);
    assert_close(tidy.volume(), 1200.0, 1e-9, "tidied volume");
}

#[test]
fn edits_do_not_depend_on_being_square_to_the_axes() {
    use gp_kernel::glam::{DMat4, DQuat};
    let turn = DMat4::from_quat(DQuat::from_axis_angle(DVec3::new(0.3, 0.5, 0.8).normalize(), 0.7))
        * DMat4::from_translation(DVec3::new(1.234, 5.678, 9.1));
    let m = EditMesh::from_solid(&cube().to_solid().unwrap().transformed(&turn)).unwrap();
    assert_eq!((m.vertices().len(), m.edges().len(), m.faces().len()), (8, 12, 6));
    let all: Vec<u32> = (0..12).collect();
    let s = m.chamfer(&all, 1.0).unwrap();
    assert_printable(&s, "turned cube, all edges chamfered");
    assert_close(s.volume(), 946.0, 1e-6, "turned cube chamfer volume");
    assert_eq!(EditMesh::from_solid(&s).unwrap().faces().len(), 18);
    let s = m.push_pull(2, 5.0).unwrap();
    assert_close(s.volume(), 1500.0, 1e-6, "turned cube pulled");
    assert_eq!(s.triangle_count(), 12);
    let s = m.push_pull(2, -3.0).unwrap();
    assert_close(s.volume(), 700.0, 1e-6, "turned cube pushed");
    let lifted = m.translate(&[Element::Face(1)], m.faces()[1].normal * 5.0).unwrap();
    assert!(!lifted.renumbered());
    assert_eq!(lifted.faces().len(), 6);
    assert_close(lifted.to_solid().unwrap().volume(), 1500.0, 1e-6, "turned cube, face moved");

    let l = EditMesh::from_solid(&l_block().to_solid().unwrap().transformed(&turn)).unwrap();
    let inner: Vec<u32> = (0..18).filter(|&e| !l.edges()[e as usize].convex).collect();
    let s = l.chamfer(&inner, 3.0).unwrap();
    assert_printable(&s, "turned L block with fill");
    assert_close(s.volume(), 3045.0, 1e-6, "turned L block fill volume");
    assert_eq!(EditMesh::from_solid(&s).unwrap().faces().len(), 9);
}

#[test]
fn outside_and_inside_corners_can_be_done_together() {
    // A plate carrying a round boss and a square post.
    let m = edit(&Shape::Group {
        op: BoolOp::Add,
        children: vec![
            child(Shape::Box { size: [40.0, 40.0, 5.0] }, [0.0; 3]),
            child(Shape::Cylinder { radius: 10.0, top_radius: 10.0, height: 10.0, segments: 32 }, [0.0, 0.0, 4.0]),
            child(Shape::Box { size: [6.0, 6.0, 10.0] }, [14.0, 14.0, 4.0]),
        ],
    });
    assert_eq!(m.faces().len(), 44);
    let before = m.to_solid().unwrap().volume();
    let inside: Vec<u32> = (0..m.edges().len() as u32).filter(|&e| !m.edges()[e as usize].convex).collect();
    assert_eq!(inside.len(), 36);
    // Fills alone: one new face per strip, nothing stray.
    let s = m.chamfer(&inside, 1.0).unwrap();
    assert_printable(&s, "collars");
    assert!(s.volume() > before);
    assert_eq!(EditMesh::from_solid(&s).unwrap().faces().len(), 44 + 36);
    let s = m.fillet(&inside, 1.5, 4).unwrap();
    assert_printable(&s, "rounded collars");
    assert_eq!(EditMesh::from_solid(&s).unwrap().faces().len(), 44 + 36 * 4);
    // Every sharp edge of the part in one go.
    let mut every = inside.clone();
    every.extend((0..m.edges().len() as u32).filter(|&e| m.edges()[e as usize].dihedral_deg < 100.0));
    assert_eq!(every.len(), 36 + 52);
    for s in [m.chamfer(&every, 0.5).unwrap(), m.fillet(&every, 0.5, 3).unwrap()] {
        assert_printable(&s, "everything blended");
        assert_eq!(s.mesh().report().degenerate_triangles, 0);
        assert!(EditMesh::from_solid(&s).is_ok(), "the result can be edited again");
    }
}

#[test]
fn a_face_with_a_hole_can_be_bent() {
    let m = edit(&Shape::Group {
        op: BoolOp::Subtract,
        children: vec![
            child(Shape::Box { size: [20.0, 20.0, 10.0] }, [0.0; 3]),
            child(Shape::Cylinder { radius: 3.0, top_radius: 3.0, height: 20.0, segments: 16 }, [0.0, 0.0, -5.0]),
        ],
    });
    let before = m.to_solid().unwrap().volume();
    let corner = vertex_at(&m, [10.0, 10.0, 10.0]);
    let lifted = m.translate(&[Element::Vertex(corner)], DVec3::new(0.0, 0.0, 3.0)).unwrap();
    assert!(!lifted.renumbered());
    assert!(lifted.faces().len() > m.faces().len());
    let s = lifted.to_solid().unwrap();
    assert_printable(&s, "holed plate with lifted corner");
    assert!(s.volume() > before);
    // Sliding the corner inward keeps the top flat, in one piece and with
    // its hole; the two walls that meet at the corner each fold in two.
    let slid = m.translate(&[Element::Vertex(corner)], DVec3::new(-2.0, -2.0, 0.0)).unwrap();
    assert!(!slid.renumbered());
    assert_eq!(slid.faces().len(), m.faces().len() + 2);
    let top = face_with_normal(&m, DVec3::Z);
    assert_eq!(slid.faces()[top as usize].loops.len(), 2);
    assert_close(slid.faces()[top as usize].area, m.faces()[top as usize].area - 2.0 * 20.0, 1e-9, "top area");
    let s = slid.to_solid().unwrap();
    assert_printable(&s, "holed plate with corner slid in");
    assert!(s.volume() < before);
}

#[test]
fn faces_move_turn_and_stretch() {
    let m = cube();
    for f in 0..6u32 {
        let n = m.faces()[f as usize].normal;
        for delta in [DVec3::Z * 3.0, DVec3::X * 3.0, DVec3::Y * -2.0] {
            let moved = m.translate(&[Element::Face(f)], delta);
            assert!(moved.is_ok(), "face {f} (normal {n}) by {delta}: {:?}", moved.err());
        }
        // Stretched to half as wide again about its own middle.
        let ids = m.element_vertices(&[Element::Face(f)]).unwrap();
        let mid = ids.iter().map(|i| m.vertices()[*i as usize]).sum::<DVec3>() / ids.len() as f64;
        let wide = m.reshape(&[Element::Face(f)], &|p| mid + (p - mid) * 1.5).unwrap();
        assert!(wide.to_solid().unwrap().volume() > 1000.0, "face {f} grew");
        let turn = gp_kernel::glam::DQuat::from_axis_angle(n, 0.3);
        assert!(m.reshape(&[Element::Face(f)], &|p| mid + turn * (p - mid)).is_ok(), "face {f} turns in its own plane");
    }
}
