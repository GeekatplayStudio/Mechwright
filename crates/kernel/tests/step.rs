//! STEP files are read back by a small reader of their own: every line that
//! is referred to exists, shells are closed, and the volume is right.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use gp_kernel::edit::EditMesh;
use gp_kernel::export::{self, Finish, Format};
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::mesh::{BoolOp, Solid};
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

    fn num(&self, id: usize, i: usize) -> f64 {
        let Item::Num(n) = *self.arg(id, i) else { panic!("#{id} {i}: {:?}", self.0[&id]) };
        n
    }
    /// The middle and the three directions of a place.
    fn frame(&self, id: usize) -> (DVec3, [DVec3; 3]) {
        let [at, z, x] = [1, 2, 3].map(|i| self.xyz(self.to(id, i)));
        assert!((z.length() - 1.0).abs() < 1e-9 && (x.length() - 1.0).abs() < 1e-9 && z.dot(x).abs() < 1e-9);
        (at, [x, z.cross(x), z])
    }

    /// Points along an edge from its start to its end, both included.
    fn points(&self, edge: usize) -> Vec<DVec3> {
        let [a, b] = [1, 2].map(|k| self.xyz(self.to(self.to(edge, k), 1)));
        assert_eq!(*self.arg(edge, 4), Item::Name(".T.".into()));
        let curve = self.to(edge, 3);
        let kind = self.0[&curve].0.as_str();
        let points: Vec<DVec3> = match kind {
            "LINE" => {
                let (from, way) = (self.xyz(self.to(curve, 1)), self.xyz(self.to(self.to(curve, 2), 1)));
                [a, b].map(|p| from + way * (p - from).dot(way)).to_vec()
            }
            "CIRCLE" | "ELLIPSE" => {
                let (at, [x, y, _]) = self.frame(self.to(curve, 1));
                let (long, short) = (self.num(curve, 2), self.num(curve, if kind == "CIRCLE" { 2 } else { 3 }));
                assert!(long >= short);
                let angle = |p: DVec3| ((p - at).dot(y) / short).atan2((p - at).dot(x) / long);
                let (from, mut by) = (angle(a), (angle(b) - angle(a)).rem_euclid(TAU));
                if by < 1e-9 {
                    by = TAU;
                }
                (0..=400).map(|i| from + by * f64::from(i) / 400.0).map(|t| at + x * long * t.cos() + y * short * t.sin()).collect()
            }
            "B_SPLINE_CURVE_WITH_KNOTS" => {
                let poles: Vec<DVec3> = self.all(curve, 2).into_iter().map(|p| self.xyz(p)).collect();
                let numbers = |i: usize| if let Item::List(l) = self.arg(curve, i) { l.iter().map(|n| if let Item::Num(n) = n { *n } else { panic!() }).collect::<Vec<f64>>() } else { panic!() };
                let knots: Vec<f64> = numbers(6).iter().zip(numbers(7)).flat_map(|(n, k)| std::iter::repeat_n(k, *n as usize)).collect();
                assert_eq!((self.num(curve, 1), knots.len()), (3.0, poles.len() + 4));
                assert!(knots.windows(2).all(|k| k[0] <= k[1]));
                let n = 40 * poles.len();
                (0..=n).map(|i| {
                    let t = knots[poles.len()] * i as f64 / n as f64;
                    let k = (3..poles.len()).rev().find(|k| knots[*k] <= t && knots[*k] < knots[*k + 1]).unwrap();
                    let mut d: [DVec3; 4] = std::array::from_fn(|j| poles[j + k - 3]);
                    for r in 1..4 {
                        for j in (r..4).rev() {
                            let (from, to) = (knots[j + k - 3], knots[j + 1 + k - r]);
                            d[j] = d[j - 1].lerp(d[j], (t - from) / (to - from));
                        }
                    }
                    d[3]
                }).collect()
            }
            _ => panic!("{kind}"),
        };
        assert!(points[0].distance(a) < 5e-5 && points[points.len() - 1].distance(b) < 5e-5, "#{edge} {kind} misses its ends: {} {}", points[0].distance(a), points[points.len() - 1].distance(b));
        points
    }

    /// Every edge of every shell is used twice, once each way; loops close;
    /// edges lie on both of their faces, and the solid is inside of them.
    /// Returns the volume, with round faces as round as they are said to be.
    fn check(&self) -> f64 {
        let mut volume = 0.0;
        let hollows: Vec<usize> = self.of("ORIENTED_CLOSED_SHELL").into_iter().filter(|o| *self.arg(*o, 3) == Item::Name(".F.".into())).map(|o| self.to(o, 2)).collect();
        for shell in self.of("CLOSED_SHELL") {
            let side = if hollows.contains(&shell) { -1.0 } else { 1.0 };
            let mut used: HashMap<usize, [u32; 2]> = HashMap::new();
            for face in self.all(shell, 1) {
                assert_eq!(self.0[&face].0, "ADVANCED_FACE");
                let surface = self.to(face, 2);
                let bounds = self.all(face, 1);
                assert_eq!(bounds.iter().filter(|b| self.0[b].0 == "FACE_OUTER_BOUND").count(), 1);
                let mut rings: Vec<Vec<DVec3>> = Vec::new();
                for bound in &bounds {
                    let (mut ring, mut points) = (Vec::new(), Vec::new());
                    for oriented in self.all(self.to(*bound, 1), 1) {
                        let edge = self.to(oriented, 3);
                        let with = *self.arg(oriented, 4) == Item::Name(".T.".into());
                        used.entry(edge).or_default()[usize::from(with)] += 1;
                        let mut ends = [1, 2].map(|k| self.to(edge, k));
                        let mut along = self.points(edge);
                        if !with {
                            ends.reverse();
                            along.reverse();
                        }
                        ring.push(ends);
                        points.extend(along);
                    }
                    for k in 0..ring.len() {
                        assert_eq!(ring[k][1], ring[(k + 1) % ring.len()][0], "the loop is open");
                    }
                    points.push(points[0]);
                    rings.push(points);
                }
                let out = match self.arg(face, 3) {
                    Item::Name(n) if n == ".T." => 1.0,
                    Item::Name(n) if n == ".F." => -1.0,
                    other => panic!("{other:?}"),
                };
                volume += side * self.inside(surface, out, &rings);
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

    /// What a face adds to the volume: a third of the sum of p * n over it.
    /// Seen from a middle on its own axis that is simple for every kind of
    /// face, and the rest follows from its edges alone.
    fn inside(&self, surface: usize, out: f64, rings: &[Vec<DVec3>]) -> f64 {
        let (at, [x, y, up]) = self.frame(self.to(surface, 1));
        let kind = self.0[&surface].0.as_str();
        let area: DVec3 = rings.iter().flat_map(|r| r.windows(2)).map(|w| (w[0] - at).cross(w[1] - at) / 2.0).sum();
        if kind == "PLANE" {
            assert!(rings.iter().flatten().all(|p| (*p - at).dot(up).abs() < 5e-4));
            for (i, ring) in rings.iter().enumerate() {
                let own: DVec3 = ring.windows(2).map(|w| (w[0] - at).cross(w[1] - at) / 2.0).sum();
                assert_eq!(own.dot(up) * out > 0.0, i == 0, "a loop runs the wrong way");
            }
            return at.dot(area) / 3.0;
        }
        let radius = self.num(surface, 2);
        let second = if kind == "SPHERICAL_SURFACE" || kind == "CYLINDRICAL_SURFACE" { 0.0 } else { self.num(surface, 3) };
        // Round the loops: the sum of a function of the height (or of the
        // angle round the tube) times the turn about the axis.
        let (mut sum, mut turns, mut high) = (0.0, 0.0, f64::NAN);
        for ring in rings {
            let mut last: Option<(f64, f64)> = None;
            for p in ring {
                let d = *p - at;
                let (r, h) = (d.dot(x).hypot(d.dot(y)), d.dot(up));
                let (miss, height) = match kind {
                    "CYLINDRICAL_SURFACE" => (r - radius, h),
                    "CONICAL_SURFACE" => ((r - radius - h * second.tan()) * second.cos(), h),
                    "SPHERICAL_SURFACE" => (d.length() - radius, h / radius),
                    "TOROIDAL_SURFACE" => {
                        let t = h.atan2(r - radius);
                        let t = if high.is_nan() { t } else { high + (t - high + PI).rem_euclid(TAU) - PI };
                        high = t;
                        let (a, b) = (radius, second);
                        ((r - a).hypot(h) - b, b * (1.5 * a * b * t + (a * a + b * b) * t.sin() + a * b * (2.0 * t).sin() / 4.0))
                    }
                    _ => panic!("{kind}"),
                };
                assert!(miss.abs() < 6e-4, "an edge is {miss} off its {kind}");
                let angle = d.dot(y).atan2(d.dot(x));
                if let Some((was, low)) = last.filter(|_| r > 1e-6) {
                    let by = (angle - was + PI).rem_euclid(TAU) - PI;
                    turns += by / TAU;
                    sum -= by * (height + low) / 2.0 * out;
                }
                last = Some((angle, height));
            }
        }
        let own = match kind {
            "CYLINDRICAL_SURFACE" => {
                assert!(turns.abs() < 1e-6 && sum > 0.0, "a loop runs the wrong way: {turns} {sum}");
                sum * radius * radius
            }
            "TOROIDAL_SURFACE" => {
                assert!(turns.abs() < 1e-6 && sum > 0.0, "a loop runs the wrong way: {turns} {sum}");
                sum
            }
            "SPHERICAL_SURFACE" => (TAU * turns.round().abs() + sum).rem_euclid(2.0 * TAU) * radius.powi(3),
            // Seen from its tip a cone has no height.
            _ => return (at - up * (radius / second.tan())).dot(area) / 3.0,
        };
        (own * out + at.dot(area)) / 3.0
    }
}

fn shape(shape: Shape) -> TriMesh {
    build(&shape, &Fill::Solid, &NoFonts).unwrap().print_mesh()
}

/// A true round is up to this much fuller than its flat facets, and a hole
/// as much emptier.
fn close(volume: f64, facets: f64) -> bool {
    (volume - facets).abs() < facets * 0.01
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
    // Six sides and the two holes, each in two halves.
    assert_eq!((r.of("PLANE").len(), r.of("CYLINDRICAL_SURFACE").len(), r.of("ADVANCED_FACE").len()), (6, 4, 10));
    assert_eq!(r.of("FACE_BOUND").len(), 4);
    let want = 12000.0 - PI * (16.0 + 36.0) * 10.0;
    assert!((r.check() - want).abs() < 0.05, "{} {want}", r.check());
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
    let cone = |a: f64, b: f64| PI * 12.0 * (a * a + a * b + b * b) / 3.0;
    let want = cone(5.0, 5.0) + 2.0 * cone(5.0, 2.0) + cone(5.0, 0.0) + 4.0 * PI * 343.0 / 3.0 + 12.0 * 25.0 * 1.5 * 3_f64.sqrt();
    assert!((r.check() - want).abs() < 0.2, "{} {want}", r.check());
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
        assert!(close(volume, want), "{name}: {volume} {want}");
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
        assert!(close(r.check(), want), "{}", part.name);
    }
}

/// Round surfaces are found again among the facets of a cut part, and what
/// is written is the shape that the facets stand for: its volume is that of
/// the same part made very finely.
#[test]
fn round_surfaces_are_found_again_in_cut_parts() {
    let made = |s: Shape| build(&s, &Fill::Solid, &NoFonts).unwrap();
    let block = || made(Shape::Box { size: [40.0, 30.0, 20.0] });
    let rod = |r: f64, top: f64, h: f64, n: u32| made(Shape::Cylinder { radius: r, top_radius: top, height: h, segments: n });
    let ball = |r: f64, n: u32| made(Shape::Sphere { radius: r, segments: n });
    let moved = |s: &Solid, x: f64, y: f64, z: f64| s.translated(DVec3::new(x, y, z));
    let lying = |s: &Solid, z: f64| s.transformed(&(DMat4::from_translation(DVec3::Z * z) * DMat4::from_rotation_x(PI / 2.0)));
    let cut = |a: &Solid, b: &Solid| a.boolean(b, BoolOp::Subtract).unwrap();
    let with = |a: &Solid, b: &Solid| a.boolean(b, BoolOp::Add).unwrap();
    let rounded = |s: &Solid, r: f64, n: u32| {
        let m = EditMesh::from_solid(s).unwrap();
        let level = |e: u32| {
            let [a, b] = m.edges()[e as usize].verts.map(|v| m.vertices()[v as usize]);
            m.edges().len() < 20 || (a.z - b.z).abs() < 1e-6
        };
        let all: Vec<u32> = (0..m.edges().len() as u32).filter(|e| level(*e)).collect();
        m.fillet(&all, r, n).unwrap()
    };
    type Made<'a> = Box<dyn Fn(u32) -> Solid + 'a>;
    // Flat, cylinder, cone, ball and ring faces of each. Surfaces that go
    // all the way round come in halves.
    let cases: Vec<(&str, [usize; 5], Made)> = vec![
        ("a hole across a shaft", [2, 4, 0, 0, 0], Box::new(|n| cut(&rod(8.0, 8.0, 40.0, n), &lying(&moved(&rod(3.0, 3.0, 60.0, n), 0.0, 0.0, -30.0), 20.0)))),
        ("a tee of two equal shafts", [3, 4, 0, 0, 0], Box::new(|n| with(&rod(8.0, 8.0, 40.0, n), &lying(&rod(8.0, 8.0, 30.0, n), 20.0)))),
        ("a shaft with a flat side", [4, 2, 0, 0, 0], Box::new(|n| cut(&rod(8.0, 8.0, 40.0, n), &moved(&block(), 26.1, 0.0, 20.0)))),
        ("a shaft cut at an angle", [2, 2, 0, 0, 0], Box::new(|n| cut(&rod(8.0, 8.0, 40.0, n), &block().transformed(&(DMat4::from_translation(DVec3::Z * 32.0) * DMat4::from_rotation_y(0.5)))))),
        ("a bored ball", [0, 2, 0, 1, 0], Box::new(|n| cut(&ball(12.0, n), &moved(&rod(3.0, 3.0, 60.0, n), 2.0, 0.0, -25.0)))),
        ("a ball on a rod", [1, 2, 0, 1, 0], Box::new(|n| with(&ball(12.0, n), &moved(&rod(5.0, 5.0, 30.0, n), 0.0, 0.0, 12.0)))),
        ("half a ball", [1, 0, 0, 1, 0], Box::new(|n| cut(&ball(12.0, n), &moved(&block(), 0.0, 0.0, -8.0)))),
        ("a hole across a cone", [2, 2, 2, 0, 0], Box::new(|n| cut(&rod(10.0, 4.0, 20.0, n), &lying(&moved(&rod(2.0, 2.0, 60.0, n), 0.0, 0.0, -30.0), 8.0)))),
        ("a block with round edges", [6, 12, 0, 0, 0], Box::new(|n| rounded(&block(), 3.0, n / 8))),
        ("a rounded knob", [2, 2, 0, 0, 4], Box::new(|n| rounded(&rod(8.0, 8.0, 20.0, n), 2.0, n / 8))),
    ];
    for (name, faces, make) in &cases {
        let mesh = make(64).print_mesh();
        let r = one(&mesh);
        let found = ["PLANE", "CYLINDRICAL_SURFACE", "CONICAL_SURFACE", "SPHERICAL_SURFACE", "TOROIDAL_SURFACE"].map(|k| r.of(k).len());
        assert_eq!(found, *faces, "{name}");
        let (volume, fine) = (r.check(), make(512).volume());
        assert!((volume - fine).abs() < fine * 3e-4, "{name}: {volume}, very fine {fine}, facets {}", mesh.report().volume);
    }
}

/// Where the facets do not say clearly what is meant they stay, and the
/// solid is closed all the same.
#[test]
fn doubtful_facets_stay_flat() {
    let made = |s: Shape| build(&s, &Fill::Solid, &NoFonts).unwrap();
    let hole = |n: u32, turn: f64| made(Shape::Cylinder { radius: 5.0, top_radius: 5.0, height: 30.0, segments: n }).transformed(&(DMat4::from_translation(DVec3::Z * -5.0) * DMat4::from_rotation_z(turn)));
    let block = |wide: f64| made(Shape::Box { size: [wide, 30.0, 10.0] });
    let drilled = |wide: f64, hole: &Solid| {
        let r = one(&block(wide).boolean(hole, BoolOp::Subtract).unwrap().print_mesh());
        r.check();
        (r.of("PLANE").len(), r.of("CYLINDRICAL_SURFACE").len())
    };
    assert_eq!(drilled(40.0, &hole(16, 0.0)), (6, 2));
    // Twelve sides are meant to be twelve sides.
    assert_eq!(drilled(40.0, &hole(12, 0.0)), (6 + 12, 0));
    // The flat facets pass the side of the block by 0.04 mm; a true circle
    // would break through it.
    assert_eq!(drilled(9.9, &hole(16, PI / 16.0)), (6 + 16, 0));
    // Two rings of facets that do not stand on each other.
    let two = made(Shape::Cylinder { radius: 5.0, top_radius: 5.0, height: 8.0, segments: 48 });
    let two = two.boolean(&two.transformed(&(DMat4::from_translation(DVec3::Z * 8.0) * DMat4::from_rotation_z(PI / 48.0))), BoolOp::Add).unwrap();
    let r = one(&two.print_mesh());
    assert!((r.check() - PI * 25.0 * 16.0).abs() < 0.5, "{}", r.check());
    assert_eq!(r.of("PLANE").len(), 2);
}
