//! STEP files are read back by a small reader of their own: every line that
//! is referred to exists, shells are closed, and the volume is right.

use std::collections::HashMap;

use gp_kernel::export::{self, Finish, Format};
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::mesh::BoolOp;
use gp_kernel::scene::Document;
use gp_kernel::shape::{Child, Fill, Shape, Transform, build};
use gp_kernel::text::NoFonts;
use gp_kernel::{TriMesh, step};

#[derive(Debug, Clone, PartialEq)]
enum Item {
    Ref(usize),
    Num(f64),
    Text(String),
    Name(String),
    List(Vec<Item>),
}

struct Reader(HashMap<usize, (String, Vec<Item>)>);

fn items(s: &[u8], at: &mut usize) -> Vec<Item> {
    let mut out = Vec::new();
    assert_eq!(s[*at], b'(');
    *at += 1;
    loop {
        match s[*at] {
            b')' => {
                *at += 1;
                return out;
            }
            b',' => *at += 1,
            b'(' => out.push(Item::List(items(s, at))),
            b'\'' => {
                let from = *at + 1;
                *at += 1;
                while s[*at] != b'\'' || s[*at + 1] == b'\'' {
                    assert!(s[*at].is_ascii());
                    *at += if s[*at] == b'\'' { 2 } else { 1 };
                }
                out.push(Item::Text(String::from_utf8(s[from..*at].to_vec()).unwrap()));
                *at += 1;
            }
            _ => {
                let from = *at;
                while ![b',', b')', b'('].contains(&s[*at]) {
                    *at += 1;
                }
                let word = std::str::from_utf8(&s[from..*at]).unwrap();
                out.push(if let Some(n) = word.strip_prefix('#') {
                    Item::Ref(n.parse().unwrap())
                } else if word.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
                    assert!(word.contains('.') || word.parse::<i64>().is_ok(), "{word}");
                    Item::Num(word.parse().unwrap())
                } else {
                    Item::Name(word.to_owned())
                });
            }
        }
    }
}

impl Reader {
    fn new(bytes: &[u8]) -> Reader {
        let text = std::str::from_utf8(bytes).unwrap();
        assert!(text.starts_with("ISO-10303-21;\nHEADER;") && text.ends_with("ENDSEC;\nEND-ISO-10303-21;\n"));
        let data = text.split("DATA;\n").nth(1).unwrap();
        let mut all = HashMap::new();
        for line in data.lines().take_while(|l| *l != "ENDSEC;") {
            let (id, rest) = line.strip_prefix('#').unwrap().split_once('=').unwrap();
            let rest = rest.strip_suffix(';').unwrap();
            let open = rest.find('(').unwrap();
            let mut at = open;
            let args = if open == 0 {
                // Several kinds in one: only what they refer to is of interest.
                rest.split('#').skip(1).map(|w| Item::Ref(w.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap())).collect()
            } else {
                let args = items(rest.as_bytes(), &mut at);
                assert_eq!(at, rest.len(), "{rest}");
                args
            };
            assert!(all.insert(id.parse().unwrap(), (rest[..open].to_owned(), args)).is_none());
        }
        fn refs(i: &Item, out: &mut Vec<usize>) {
            match i {
                Item::Ref(n) => out.push(*n),
                Item::List(l) => l.iter().for_each(|i| refs(i, out)),
                _ => {}
            }
        }
        for (id, (name, args)) in &all {
            let mut to = Vec::new();
            args.iter().for_each(|a| refs(a, &mut to));
            for r in to {
                assert!(all.contains_key(&r), "#{id} {name} refers to #{r}");
            }
        }
        Reader(all)
    }
    fn of(&self, kind: &str) -> Vec<usize> {
        let mut v: Vec<usize> = self.0.iter().filter(|e| e.1.0 == kind).map(|e| *e.0).collect();
        v.sort_unstable();
        v
    }
    fn arg(&self, id: usize, i: usize) -> &Item {
        &self.0[&id].1[i]
    }
    fn to(&self, id: usize, i: usize) -> usize {
        let Item::Ref(n) = self.arg(id, i) else { panic!("#{id} {i}: {:?}", self.0[&id]) };
        *n
    }
    fn all(&self, id: usize, i: usize) -> Vec<usize> {
        let Item::List(l) = self.arg(id, i) else { panic!("#{id}") };
        l.iter().map(|i| if let Item::Ref(n) = i { *n } else { panic!() }).collect()
    }
    fn xyz(&self, id: usize) -> DVec3 {
        let Item::List(l) = self.arg(id, 1) else { panic!() };
        DVec3::from_array(std::array::from_fn(|k| if let Item::Num(n) = l[k] { n } else { panic!() }))
    }

    /// Every edge of every shell is used twice, once each way; loops close;
    /// lines run through their ends; flat faces are flat and look outwards.
    /// Returns the volume inside all flat faces.
    fn check(&self) -> f64 {
        let mut volume = 0.0;
        for shell in self.of("CLOSED_SHELL") {
            let mut used: HashMap<usize, [u32; 2]> = HashMap::new();
            for face in self.all(shell, 1) {
                assert_eq!(self.0[&face].0, "ADVANCED_FACE");
                let surface = self.to(face, 2);
                let bounds = self.all(face, 1);
                assert_eq!(bounds.iter().filter(|b| self.0[b].0 == "FACE_OUTER_BOUND").count(), 1);
                let mut area = DVec3::ZERO;
                let frame = self.to(surface, 1);
                let (at, normal) = (self.xyz(self.to(frame, 1)), self.xyz(self.to(frame, 2)));
                assert!((normal.length() - 1.0).abs() < 1e-9 && normal.dot(self.xyz(self.to(frame, 3))).abs() < 1e-9);
                let flat = self.0[&surface].0 == "PLANE";
                for (i, bound) in bounds.iter().enumerate() {
                    let mut ring = Vec::new();
                    let edges = self.all(self.to(*bound, 1), 1);
                    for oriented in edges {
                        let edge = self.to(oriented, 3);
                        let with = *self.arg(oriented, 4) == Item::Name(".T.".into());
                        used.entry(edge).or_default()[usize::from(with)] += 1;
                        let ends = [1, 2].map(|k| self.to(edge, k));
                        let ends = if with { ends } else { [ends[1], ends[0]] };
                        let curve = self.to(edge, 3);
                        if self.0[&curve].0 == "LINE" {
                            let (from, way) = (self.xyz(self.to(curve, 1)), self.xyz(self.to(self.to(curve, 2), 1)));
                            for v in ends {
                                assert!((self.xyz(self.to(v, 1)) - from).cross(way).length() < 1e-5);
                            }
                        }
                        ring.push(ends);
                    }
                    for k in 0..ring.len() {
                        assert_eq!(ring[k][1], ring[(k + 1) % ring.len()][0], "the loop is open");
                    }
                    let points: Vec<DVec3> = ring.iter().map(|e| self.xyz(self.to(e[0], 1))).collect();
                    if flat {
                        assert!(points.iter().all(|p| (*p - at).dot(normal).abs() < 3e-4));
                        let own: DVec3 = (0..points.len()).map(|k| (points[k] - at).cross(points[(k + 1) % points.len()] - at) / 2.0).sum();
                        if points.len() > 1 {
                            assert_eq!(own.dot(normal) > 0.0, i == 0, "a loop runs the wrong way");
                        }
                        area += own;
                    }
                }
                volume += at.dot(area) / 3.0;
            }
            assert!(used.values().all(|u| *u == [1, 1]), "an edge is not used once each way");
            // Corners, edges and faces of a closed surface (Euler).
            let mut corners: Vec<usize> = used.keys().flat_map(|e| [self.to(*e, 1), self.to(*e, 2)]).collect();
            corners.sort_unstable();
            corners.dedup();
            let faces = self.all(shell, 1);
            let holes: usize = faces.iter().map(|f| self.all(*f, 1).len() - 1).sum();
            let euler = corners.len() as i64 - used.len() as i64 + faces.len() as i64 - holes as i64;
            assert!(euler <= 2 && euler % 2 == 0, "{euler}");
        }
        volume
    }
}

fn shape(shape: Shape) -> TriMesh {
    build(&shape, &Fill::Solid, &NoFonts).unwrap().print_mesh()
}

fn one(mesh: &TriMesh) -> Reader {
    Reader::new(&export::bytes(Format::Step, &[("Part".into(), mesh)], &[]).unwrap())
}

#[test]
fn a_box_is_six_faces_and_twelve_edges() {
    let r = one(&shape(Shape::Box { size: [30.0, 20.0, 10.0] }));
    assert_eq!((r.of("ADVANCED_FACE").len(), r.of("EDGE_CURVE").len(), r.of("VERTEX_POINT").len()), (6, 12, 8));
    assert!((r.check() - 6000.0).abs() < 1e-3);
}

#[test]
fn cut_parts_have_flat_faces_with_holes() {
    let child = |shape, pos| Child { transform: Transform::at(pos), ..serde_json::from_value(serde_json::json!({"shape": shape, "fill": "Solid", "transform": Transform::default()})).unwrap() };
    let hole = |r: f64, x: f64| child(Shape::Cylinder { radius: r, top_radius: r, height: 30.0, segments: 48 }, [x, 0.0, -5.0]);
    let mesh = shape(Shape::Group { op: BoolOp::Subtract, children: vec![child(Shape::Box { size: [60.0, 20.0, 10.0] }, [0.0; 3]), hole(4.0, -15.0), hole(6.0, 15.0)] });
    let r = one(&mesh);
    // Six sides and the two holes of 48 narrow faces each.
    assert_eq!(r.of("ADVANCED_FACE").len(), 6 + 96);
    assert_eq!(r.of("FACE_BOUND").len(), 4);
    assert!((r.check() - mesh.report().volume).abs() < 0.05, "{} {}", r.check(), mesh.report().volume);
}

#[test]
fn a_hollow_and_a_part_in_two_pieces() {
    let closed = build(&Shape::Box { size: [20.0; 3] }, &Fill::Shell { wall: 2.0, open_top: false, infill: 0.0 }, &NoFonts).unwrap();
    let r = one(&closed.print_mesh());
    assert_eq!((r.of("BREP_WITH_VOIDS").len(), r.of("CLOSED_SHELL").len()), (1, 2));
    assert!((r.check() - closed.volume()).abs() < 1e-2);
    let two = closed.boolean(&closed.translated(DVec3::X * 40.0), BoolOp::Add).unwrap();
    let r = one(&two.print_mesh());
    assert_eq!((r.of("BREP_WITH_VOIDS").len(), r.of("CLOSED_SHELL").len()), (2, 4));
    r.check();
}

#[test]
fn plain_round_parts_are_truly_round() {
    let mut doc = Document::default();
    for (i, s) in [
        Shape::Cylinder { radius: 5.0, top_radius: 5.0, height: 12.0, segments: 48 },
        Shape::Cylinder { radius: 5.0, top_radius: 2.0, height: 12.0, segments: 48 },
        Shape::Cylinder { radius: 2.0, top_radius: 5.0, height: 12.0, segments: 48 },
        Shape::Cylinder { radius: 5.0, top_radius: 0.0, height: 12.0, segments: 48 },
        Shape::Sphere { radius: 7.0, segments: 48 },
        // Six sides are meant to be six sides.
        Shape::Cylinder { radius: 5.0, top_radius: 5.0, height: 12.0, segments: 6 },
    ].into_iter().enumerate() {
        doc.add(s, Fill::Solid, Transform { pos: [i as f64 * 20.0, 0.0, 0.0], rot_deg: [90.0, 0.0, 30.0] });
    }
    let solids: Vec<(String, TriMesh)> = doc.parts.iter().map(|p| (p.name.clone(), build(&p.shape, &p.fill, &NoFonts).unwrap().transformed(&doc.pose(p)).print_mesh())).collect();
    let refs: Vec<(String, &TriMesh)> = solids.iter().map(|(n, m)| (n.clone(), m)).collect();
    let exacts: Vec<_> = doc.parts.iter().map(|p| step::exact(p, doc.pose(p))).collect();
    assert_eq!(exacts.iter().filter(|e| e.is_some()).count(), 5);
    let r = Reader::new(&step::bytes(&refs, &[], &exacts).unwrap());
    r.check();
    assert_eq!((r.of("CYLINDRICAL_SURFACE").len(), r.of("CONICAL_SURFACE").len(), r.of("SPHERICAL_SURFACE").len()), (1, 3, 2));
    assert_eq!(r.of("PLANE").len(), 2 + 2 + 2 + 1 + 8);
    // A cone's surface runs through both of its circles.
    for cone in r.of("CONICAL_SURFACE") {
        let Item::Num(angle) = *r.arg(cone, 3) else { panic!() };
        let Item::Num(narrow) = *r.arg(cone, 2) else { panic!() };
        assert!((narrow + 12.0 * angle.tan() - 5.0).abs() < 1e-6);
    }
}

#[test]
fn names_colours_and_places_are_kept() {
    let mesh = shape(Shape::Box { size: [10.0; 3] });
    let mut moved = mesh.clone();
    moved.positions.iter_mut().for_each(|p| p[0] += 25.0);
    let parts = [("Крышка 'A'".to_string(), &mesh), ("Base".to_string(), &moved)];
    let r = Reader::new(&step::bytes(&parts, &[Finish::new([255, 0, 0], Some("PETG")), Finish::new([0, 0, 255], None)], &[]).unwrap());
    r.check();
    let names: Vec<&Item> = r.of("PRODUCT").into_iter().map(|p| r.arg(p, 0)).collect();
    assert_eq!(names[0], &Item::Text("\\X2\\041A0440044B0448043A0430\\X0\\ ''A''".into()));
    assert_eq!((names.len(), r.of("NEXT_ASSEMBLY_USAGE_OCCURRENCE").len(), r.of("STYLED_ITEM").len()), (3, 2, 2));
    let red = r.of("COLOUR_RGB")[0];
    assert_eq!([1, 2, 3].map(|i| r.arg(red, i).clone()), [Item::Num(1.0), Item::Num(0.0), Item::Num(0.0)]);
    let most = r.of("CARTESIAN_POINT").into_iter().map(|p| r.xyz(p).x).fold(0.0, f64::max);
    assert_eq!(most, 30.0);
}

/// Gears, threads, text-like and random turned cuts: whatever the design
/// holds comes out closed and with its volume.
#[test]
fn intricate_parts_stay_closed() {
    let gear = shape(Shape::Gear(Default::default()));
    let bolt = shape(serde_json::from_value(serde_json::json!({"Fastener": gp_kernel::fasteners::FastenerSpec::default()})).unwrap());
    let ball = build(&Shape::Sphere { radius: 9.0, segments: 40 }, &Fill::Solid, &NoFonts).unwrap();
    let mut cut = build(&Shape::Box { size: [30.0, 24.0, 16.0] }, &Fill::Solid, &NoFonts).unwrap();
    for i in 0..6 {
        let turn = DMat4::from_rotation_y(0.31 * f64::from(i)) * DMat4::from_rotation_x(0.17 * f64::from(i));
        cut = cut.boolean(&ball.transformed(&(DMat4::from_translation(DVec3::new(f64::from(i) * 5.0 - 12.0, 9.0, 2.0)) * turn)), if i % 2 == 0 { BoolOp::Subtract } else { BoolOp::Add }).unwrap();
    }
    for (name, mesh) in [("gear", gear), ("bolt", bolt), ("cut", cut.print_mesh())] {
        let bytes = export::bytes(Format::Step, &[(name.into(), &mesh)], &[]).unwrap();
        let r = Reader::new(&bytes);
        let (volume, want) = (r.check(), mesh.report().volume);
        println!("{name}: {} triangles, {} faces, {} kB", mesh.tris.len(), r.of("ADVANCED_FACE").len(), bytes.len() / 1024);
        assert!((volume - want).abs() < want * 1e-3, "{name}: {volume} {want}");
        assert!(r.of("ADVANCED_FACE").len() <= mesh.tris.len());
    }
}

/// Springs, flexible cups, belts, chains, bearings and rods: a chosen part is written even
/// when it is one that is bought, to design around in the other program.
#[test]
fn springs_cups_and_belts_are_closed_solids_too() {
    let mut s = gp_kernel::api::Session::new(Box::new(NoFonts), Vec::new());
    for (tool, args) in [
        ("add_coil_spring", serde_json::json!({})),
        ("add_wave_spring", serde_json::json!({})),
        ("add_belt_drive", serde_json::json!({"kind": "gt2"})),
        ("add_belt_drive", serde_json::json!({"kind": "round"})),
        ("add_chain_drive", serde_json::json!({})),
        ("add_component", serde_json::json!({"component": "608"})),
        ("add_component", serde_json::json!({"component": "shaft-8", "length": 120})),
        ("add_strain_wave_drive", serde_json::json!({})),
    ] {
        s.call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"));
    }
    let is = |f: fn(&Shape) -> bool| s.doc.parts.iter().filter(|p| f(&p.shape)).count();
    assert!(is(|s| matches!(s, Shape::Spring(_))) == 2 && is(|s| matches!(s, Shape::FlexCup(_))) == 1 && is(|s| s.is_bought()) == 5);
    for part in s.doc.parts.iter().filter(|p| matches!(p.shape, Shape::Spring(_) | Shape::FlexCup(_)) || p.shape.is_bought()) {
        let mesh = build(&part.shape, &part.fill, &NoFonts).unwrap().transformed(&s.doc.pose(part)).print_mesh();
        let r = one(&mesh);
        let want = mesh.report().volume;
        assert!((r.check() - want).abs() < want * 2e-3, "{}", part.name);
    }
}
