//! STEP files of other programs, and this program's own, read back.
//! The files in `step_files` were written by Open CASCADE.

use gp_kernel::api::Session;
use gp_kernel::export::Finish;
use gp_kernel::glam::DVec3;
use gp_kernel::mesh::{BoolOp, Solid};
use gp_kernel::shape::{Fill, Shape, build};
use gp_kernel::step_in::{self, Body};
use gp_kernel::text::NoFonts;
use gp_kernel::{TriMesh, step};
use serde_json::json;

fn file(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/step_files/{name}.step", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn bodies(bytes: &[u8]) -> Vec<Body> {
    let all = step_in::read(bytes, "file").unwrap();
    for b in &all {
        let r = b.mesh.welded(1e-6).report();
        assert!(b.lost == 0 && r.is_printable() && r.volume > 0.0, "{}: {} faces lost, {r:?}", b.name, b.lost);
    }
    all
}

fn bounds(mesh: &TriMesh) -> [[f64; 3]; 2] {
    let all = mesh.positions.iter().map(|p| DVec3::from_array(*p));
    let (lo, hi) = (all.clone().fold(DVec3::INFINITY, DVec3::min), all.fold(DVec3::NEG_INFINITY, DVec3::max));
    [lo, hi].map(|p| p.to_array().map(|c| (c * 1e3).round() / 1e3))
}

#[test]
fn round_and_free_faces_of_another_program_are_read() {
    // Turned splines with and without a tip, pieces of a ball and a ring, a
    // loft that ends in a point, rounded edges.
    for (name, volume) in [("vase", 7650.9), ("drop", 5002.4), ("spherepart", 1581.8), ("toruspart", 2411.7), ("torusslice", 2490.9), ("revring", 3360.0), ("lofttip", 3909.3), ("filletcyl", 3938.6)] {
        let all = bodies(&file(name));
        let v = all[0].mesh.report().volume;
        assert!(all.len() == 1 && (v / volume - 1.0).abs() < 0.006, "{name}: {v} instead of {volume}");
    }
}

#[test]
fn an_assembly_keeps_its_places_names_and_colours() {
    let all = bodies(&file("assembly_inch"));
    let found: Vec<_> = all.iter().map(|b| (b.name.as_str(), b.color, bounds(&b.mesh))).collect();
    let (plate, bolt) = (("Plate Ж 'q'", Some([0, 128, 255])), ("Bolt M4", Some([255, 0, 0])));
    let want = [
        (plate, [[100.0, 0.0, 0.0], [140.0, 20.0, 5.0]]),
        (bolt, [[106.0, 8.0, -3.0], [110.0, 12.0, 9.0]]),
        (plate, [[-20.0, 50.0, 10.0], [0.0, 90.0, 15.0]]),
        (bolt, [[-12.0, 56.0, 7.0], [-8.0, 60.0, 19.0]]),
        (bolt, [[-2.0, -12.0, 28.0], [2.0, 0.0, 32.0]]),
    ];
    assert_eq!(found, want.map(|((n, c), b)| (n, c, b)));
}

#[test]
fn parts_of_triangles_are_read() {
    // Written by Open CASCADE without any true face.
    let all = bodies(&file("triangles"));
    let found: Vec<_> = all.iter().map(|b| (b.name.as_str(), b.color)).collect();
    assert_eq!(found, [("Block", Some([0, 188, 255])), ("Ball", Some([255, 0, 0])), ("Ball", Some([255, 0, 0]))]);
    let v = all[0].mesh.report().volume;
    assert!((v / (40.0 * 30.0 * 20.0 - 36.0 * std::f64::consts::PI * 20.0) - 1.0).abs() < 0.001, "{v}");
    assert_eq!(bounds(&all[0].mesh), [[0.0, 0.0, 30.0], [40.0, 30.0, 50.0]]);
}

#[test]
fn a_part_that_is_there_twice_comes_in_once() {
    // True faces, and triangles that stand for them.
    let all = bodies(&file("both"));
    assert_eq!(all.len(), 1);
    assert!((all[0].mesh.report().volume / 21738.05 - 1.0).abs() < 0.001);
}

#[test]
fn strips_and_fans_of_triangles_are_read() {
    // A block: four sides as one strip, its ends as fans, all from one list
    // of points, in inches.
    let text = "ISO-10303-21;
HEADER;
ENDSEC;
DATA;
#1=COORDINATES_LIST('',9,((9.,9.,9.),(0.,0.,0.),(1.,0.,0.),(1.,1.,0.),(0.,1.,0.),(0.,0.,2.),(1.,0.,2.),(1.,1.,2.),(0.,1.,2.)));
#2=COMPLEX_TRIANGULATED_FACE('',#1,8,(),$,(2,3,4,5,6,7,8,9),((5,1,6,2,7,3,8,4,5,1)),());
#3=COMPLEX_TRIANGULATED_SURFACE_SET('',#1,8,(),(2,3,4,5,6,7,8,9),(),((1,4,3,2),(5,6,7,8)));
#4=TESSELLATED_SOLID('Block',(#2,#3),$);
#5=TESSELLATED_SHAPE_REPRESENTATION('',(#4),#6);
#6=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#7))REPRESENTATION_CONTEXT('',''));
#7=(CONVERSION_BASED_UNIT('INCH',#8)LENGTH_UNIT()NAMED_UNIT(#9));
#8=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#10);
#9=DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.);
#10=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));
ENDSEC;
END-ISO-10303-21;
";
    let all = bodies(text.as_bytes());
    assert_eq!((all.len(), all[0].name.as_str(), all[0].mesh.positions.len()), (1, "Block", 8));
    assert!((all[0].mesh.report().volume - 2.0 * 25.4f64.powi(3)).abs() < 1e-6);
    // A number that points nowhere loses the face, not the program.
    let broken = text.replace("(2,3,4,5,6,7,8,9),()", "(2,3,4,5,6,7,8,99),()");
    assert_eq!(step_in::read(broken.as_bytes(), "file").unwrap()[0].lost, 1);
}

#[test]
fn own_files_come_back_as_they_were() {
    let solid = |s: Shape| build(&s, &Fill::Solid, &NoFonts).unwrap();
    let block = solid(Shape::Box { size: [30.0, 20.0, 10.0] });
    let hole = solid(Shape::Cylinder { radius: 3.0, top_radius: 3.0, height: 40.0, segments: 48 }).translated(DVec3::new(5.0, 2.0, -10.0));
    let ball = solid(Shape::Sphere { radius: 3.0, segments: 48 }).translated(DVec3::new(-6.0, 0.0, 2.0));
    for (name, tool) in [("hole", hole), ("hollow", ball)] {
        let s = block.boolean(&tool, BoolOp::Subtract).unwrap();
        let mesh = s.print_mesh();
        let parts = [("Крышка №1".to_string(), &mesh), ("Крышка №2".to_string(), &mesh)];
        let bytes = step::bytes(&parts, &[Finish::new([12, 200, 99], None), Finish::new([0, 0, 255], None)], &[]).unwrap();
        let back = bodies(&bytes);
        assert_eq!(back.iter().map(|b| (b.name.as_str(), b.color)).collect::<Vec<_>>(), [("Крышка №1", Some([12, 200, 99])), ("Крышка №2", Some([0, 0, 255]))]);
        let v = back[0].mesh.report().volume;
        assert!((v / s.volume() - 1.0).abs() < 0.003, "{name}: {v} instead of {}", s.volume());
        assert_eq!(bounds(&back[0].mesh), bounds(&mesh));
    }
}

#[test]
fn a_damaged_file_is_refused_or_read_but_never_stops_the_program() {
    for name in ["spherepart", "toruspart", "lofttip", "both"] {
        let whole = file(name);
        let marks: Vec<usize> = whole.iter().enumerate().filter(|c| *c.1 == b'#').map(|c| c.0).collect();
        for k in 0..60_usize {
            // Cut short, a reference to something else, a wrong number.
            let mut b = whole.clone();
            let at = marks[k * 7919 % marks.len()];
            match k % 3 {
                0 => b.truncate(at),
                1 => b[at + 1] = b'1' + (k % 9) as u8,
                _ => {
                    if let Some(i) = b[at..].windows(2).position(|w| w[0].is_ascii_digit() && w[1] == b'.') {
                        b.splice(at + i..=at + i, b"1E9".iter().copied());
                    }
                }
            }
            if let Ok(all) = step_in::read(&b, "x") {
                assert!(all.iter().all(|b| b.mesh.positions.iter().flatten().all(|c| c.is_finite())));
            }
        }
    }
    for text in ["", "solid x", "ISO-10303-21;HEADER;ENDSEC;DATA;#1=CARTESIAN_POINT('',(0.,0.,0.));ENDSEC;END-ISO-10303-21;"] {
        assert!(step_in::read(text.as_bytes(), "x").is_err());
    }
}

#[test]
fn the_command_brings_a_step_file_in_as_a_group() {
    let mut s = Session::new(Box::new(NoFonts), Vec::new());
    let path = format!("{}/tests/step_files/assembly_inch.step", env!("CARGO_MANIFEST_DIR"));
    let done = s.call("import_mesh", &json!({"path": path})).unwrap();
    assert_eq!((done["parts"].as_array().unwrap().len(), done["skipped"].as_array().unwrap().len()), (5, 0), "{done}");
    assert!(done["parts"].as_array().unwrap().iter().all(|p| p["repaired"] == false && p.get("faces_lost").is_none()));
    let doc = &s.doc;
    assert_eq!((doc.groups.len(), doc.groups[0].name.as_str()), (1, "assembly_inch"));
    assert_eq!((doc.parts[1].name.as_str(), doc.parts[1].color), ("Bolt M4", [255, 0, 0]));
    assert!(doc.parts.iter().all(|p| Solid::from_mesh(match &p.shape { Shape::Fixed(m) => m, _ => panic!() }).is_ok()));
}
