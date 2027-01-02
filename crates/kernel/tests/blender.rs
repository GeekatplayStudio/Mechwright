//! The script for Blender: what is in it, and, where Blender is at hand,
//! whether the real program builds the same design from it.

use std::path::Path;
use std::sync::Arc;

use gp_kernel::api::Session;
use gp_kernel::blender::{self, Step};
use gp_kernel::glam::DVec3;
use gp_kernel::mesh::BoolOp;
use gp_kernel::profile::Profile;
use gp_kernel::scene::{Document, JointKind, Link};
use gp_kernel::shape::{Child, Fill, Shape, Transform};
use gp_kernel::text::{FontProvider, TextStyle};
use serde_json::{Value, json};

struct AnyFont(Option<Arc<Vec<u8>>>);
impl FontProvider for AnyFont {
    fn font(&self, _: &str) -> Option<Arc<Vec<u8>>> {
        self.0.clone()
    }
}

fn fonts() -> AnyFont {
    let places = ["C:/Windows/Fonts/arial.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"];
    AnyFont(places.iter().find_map(|p| std::fs::read(p).ok()).map(Arc::new))
}

fn session() -> Session {
    Session::new(Box::new(fonts()), Vec::new())
}

fn ok(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

const SHELL: Fill = Fill::Shell { wall: 1.6, open_top: true, infill: 0.0 };

/// Every kind of shape and fill, laid out in a row.
fn shapes() -> Document {
    let mut s = session();
    for (tool, args) in [
        ("add_gear", json!({"module": 1.5, "teeth": 17, "thickness": 6, "bore": 5})),
        ("add_gear", json!({"module": 1.5, "teeth": 17, "thickness": 6, "kind": "helical", "helix_deg": 20})),
        ("add_fastener", json!({"kind": "bolt", "size": "M6", "length": 16})),
        ("add_fastener", json!({"kind": "washer", "size": "M6"})),
        ("add_coil_spring", json!({})),
        ("add_hull", json!({"points": [[0, 0, 0], [10, 0, 0], [0, 10, 0], [0, 0, 10]]})),
        ("add_component", json!({"component": "bearing-608"})),
        ("add_strain_wave_drive", json!({"ratio": 25})),
        ("add_test_print", json!({"test": "slide"})),
    ] {
        if let Err(e) = s.call(tool, &args) {
            // A tool may name its inputs otherwise; the kinds are checked below.
            eprintln!("{tool}: {e}");
        }
    }
    let mut doc = s.doc.clone();
    let mut add = |name: &str, shape: Shape, fill: Fill| {
        let id = doc.add(shape, fill, Transform { pos: [0.0; 3], rot_deg: [10.0, -20.0, 30.0] });
        doc.part_mut(id).unwrap().name = name.into();
        id
    };
    let extrude = |profile: Profile, top: f64, twist: f64| Shape::Extrude { profile, height: 12.0, top_scale: top, twist_deg: twist, segments: 48 };
    let ell = || Profile::Polygon { points: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 5.0], [5.0, 5.0], [5.0, 20.0], [0.0, 20.0]] };
    for (kind, shape) in [
        ("box", Shape::Box { size: [20.0, 30.0, 12.5] }),
        ("cylinder", Shape::Cylinder { radius: 8.0, top_radius: 8.0, height: 10.0, segments: 64 }),
        ("cone", Shape::Cylinder { radius: 8.0, top_radius: 3.0, height: 10.0, segments: 33 }),
        ("point", Shape::Cylinder { radius: 8.0, top_radius: 0.0, height: 10.0, segments: 32 }),
        ("pyramid", Shape::Pyramid { sides: 4, radius: 10.0, top_scale: 0.0, height: 9.0 }),
        ("prism", Shape::Pyramid { sides: 7, radius: 10.0, top_scale: 1.0, height: 9.0 }),
        ("sphere", Shape::Sphere { radius: 9.0, segments: 48 }),
        ("ellipsoid", Shape::Ellipsoid { radii: [12.0, 7.0, 5.0], segments: 38 }),
        ("rounded", extrude(Profile::Rect { w: 20.0, h: 14.0, radius: 3.0 }, 1.0, 0.0)),
        ("ell", extrude(ell(), 1.0, 0.0)),
        ("ell-taper", extrude(ell(), 0.6, 0.0)),
        ("ell-twist", extrude(ell(), 1.2, 75.0)),
        ("ell-point", extrude(ell(), 0.0, 0.0)),
        ("oval", extrude(Profile::Ellipse { rx: 10.0, ry: 6.0 }, 1.0, 0.0)),
        ("wall", extrude(Profile::Path { points: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 15.0]], width: 2.0, closed: false }, 1.0, 0.0)),
        ("ring-wall", extrude(Profile::Path { points: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 15.0]], width: 2.0, closed: true }, 1.0, 0.0)),
    ] {
        add(kind, shape.clone(), Fill::Solid);
        add(&format!("{kind} open"), shape.clone(), SHELL);
        add(&format!("{kind} ribs"), shape, Fill::Shell { wall: 1.2, open_top: false, infill: 0.3 });
    }
    let cube = |size: [f64; 3], at: [f64; 3], turn: [f64; 3]| Child::new(Shape::Box { size }, Fill::Solid, Transform { pos: at, rot_deg: turn });
    let round = |r: f64, at: [f64; 3], turn: [f64; 3]| Child::new(Shape::Cylinder { radius: r, top_radius: r, height: 40.0, segments: 48 }, Fill::Solid, Transform { pos: at, rot_deg: turn });
    for (name, op) in [("cut", BoolOp::Subtract), ("joined", BoolOp::Add), ("kept", BoolOp::Intersect)] {
        add(name, Shape::Group { op, children: vec![cube([20.0; 3], [0.0; 3], [0.0; 3]), round(6.0, [0.0, 0.0, -5.0], [0.0; 3]), round(5.0, [20.0, 1.0, 10.0], [0.0, -90.0, 12.0])] }, Fill::Solid);
    }
    let inner = Shape::Group { op: BoolOp::Add, children: vec![cube([30.0, 10.0, 5.0], [0.0; 3], [0.0; 3]), cube([10.0, 30.0, 5.0], [0.0; 3], [0.0; 3])] };
    add("nested", Shape::Group { op: BoolOp::Subtract, children: vec![Child::new(inner.clone(), Fill::Solid, Transform::default()), round(2.0, [10.0, 0.0, -1.0], [0.0; 3])] }, Fill::Solid);
    let form = gp_kernel::form::Form { twist: [0.0, 0.0, 40.0], ..Default::default() };
    add("formed inside", Shape::Group { op: BoolOp::Add, children: vec![Child::new(Shape::Formed { base: Box::new(inner), fill: Fill::Solid, form }, Fill::Solid, Transform::default())] }, Fill::Solid);
    let bent = add("bent", Shape::Box { size: [10.0, 10.0, 40.0] }, Fill::Solid);
    let solid = gp_kernel::shape::build(&Shape::Sphere { radius: 5.0, segments: 24 }, &Fill::Solid, &fonts()).unwrap();
    add("editable", Shape::from_solid(&solid), Fill::Solid);
    add("fixed", Shape::Fixed(solid.mesh().into()), Fill::Solid);
    add("device", Shape::Device(gp_kernel::devices::library()[0].id.clone()), Fill::Solid);
    if fonts().0.is_some() {
        for (name, style) in [("letters", TextStyle::default()), ("letters shaped", serde_json::from_value(json!({"bevel": 0.4})).unwrap_or_default())] {
            add(name, Shape::Text { text: "Böx 8".into(), font: "any".into(), size: 12.0, height: 2.0, style }, Fill::Solid);
        }
    }
    doc.part_mut(bent).unwrap().form = gp_kernel::form::Form { bend: [40.0, 0.0], ..Default::default() };
    for (i, p) in doc.parts.iter_mut().enumerate() {
        p.transform.pos = [(i % 10) as f64 * 60.0, (i / 10) as f64 * 60.0, 5.0];
    }
    doc
}

/// Parts with painted surfaces: made from steps, cut, round, and kept as a
/// surface.
fn painted() -> Document {
    let mut s = session();
    let cube = ok(&mut s, "add_box", json!({"width": 20, "depth": 20, "height": 10}))["id"].clone();
    ok(&mut s, "paint_surface", json!({"id": cube, "side": "top", "color": "#ff0000", "material": "petg"}));
    ok(&mut s, "paint_surface", json!({"id": cube, "side": "left", "color": "#0000ff"}));
    let drum = ok(&mut s, "add_cylinder", json!({"diameter": 16, "height": 12, "position": [40, 0, 0]}))["id"].clone();
    ok(&mut s, "paint_surface", json!({"id": drum, "point": [48, 0, 5], "color": "#ff0000"}));
    let body = ok(&mut s, "add_box", json!({"width": 30, "depth": 30, "height": 10, "position": [80, 0, 0]}))["id"].clone();
    let hole = ok(&mut s, "add_cylinder", json!({"diameter": 10, "height": 30, "position": [80, 0, -5]}))["id"].clone();
    let holed = ok(&mut s, "combine", json!({"ids": [body, hole], "operation": "cut"}))["id"].clone();
    ok(&mut s, "paint_surface", json!({"id": holed, "side": "top", "color": "#00ff00"}));
    ok(&mut s, "paint_surface", json!({"id": holed, "point": [85, 0, 5], "color": "#ffff00"}));
    let ball = ok(&mut s, "add_sphere", json!({"diameter": 18, "position": [120, 0, 0]}))["id"].clone();
    ok(&mut s, "paint_surface", json!({"id": ball, "side": "top", "color": "#00ffff"}));
    ok(&mut s, "mirror_parts", json!({"ids": [ball], "normal": [0, 0, 1], "keep_original": false}));
    s.doc.clone()
}

#[test]
fn painted_surfaces_go_along() {
    let doc = painted();
    let w = blender::script(&doc, "Painted", None, &fonts()).unwrap();
    assert_eq!(w.text.matches("{\"on\": ").count(), 6);
    assert!(w.text.contains("\"looks\": (0, 0, 1), \"color\": \"#ff0000\", \"material\": \"petg\"}"));
    assert_eq!(w.text.matches("\"painted\": [").count(), 4);
}

/// Designs that move.
fn moving() -> Vec<(&'static str, Document)> {
    let made = |calls: &[(&str, Value)]| {
        let mut s = session();
        for (tool, args) in calls {
            ok(&mut s, tool, args.clone());
        }
        s
    };
    let mut cam = session();
    let c = ok(&mut cam, "add_cam", json!({"kind": "eccentric", "base_radius": 10, "lift": 6}));
    ok(&mut cam, "add_cam_follower", json!({"cam": c["parts"][0]["id"], "direction": [0, 1, 0]}));
    let mut out = vec![
        ("gears", made(&[("add_gear_pair", json!({"module": 1.5, "teeth": 16, "mate_teeth": 40, "thickness": 6}))]).doc.clone()),
        ("planetary", made(&[("add_planetary_gears", json!({"module": 1.5, "sun_teeth": 12, "planet_teeth": 18}))]).doc.clone()),
        ("cam", cam.doc.clone()),
        ("four-bar", made(&[("add_four_bar", json!({"crank": 20, "coupler": 60, "rocker": 45, "ground": 65}))]).doc.clone()),
        ("crank", made(&[("add_crank_slider", json!({"crank": 12, "rod": 50}))]).doc.clone()),
        ("escapement", made(&[("add_escapement", json!({"diameter": 50}))]).doc.clone()),
        ("strain-wave", made(&[("add_strain_wave_drive", json!({"ratio": 25}))]).doc.clone()),
        ("cycloidal", made(&[("add_cycloidal_drive", json!({}))]).doc.clone()),
        ("lid", made(&[("add_box_with_lid", json!({"width": 60, "depth": 40, "height": 25}))]).doc.clone()),
        ("container", made(&[("add_container", json!({}))]).doc.clone()),
    ];
    // A leg: a hip that turns, a knee on it that turns and slides about
    // odd axes, and a foot fixed to the shin.
    let mut leg = Document::default();
    let bar = |leg: &mut Document, z: f64| leg.add(Shape::Box { size: [6.0, 8.0, 30.0] }, Fill::Solid, Transform { pos: [3.0, 1.0, z], rot_deg: [5.0, 15.0, 40.0] });
    let (hip, shin, foot) = (bar(&mut leg, 60.0), bar(&mut leg, 30.0), bar(&mut leg, 0.0));
    leg.set_parent(shin, Some(hip)).unwrap();
    leg.set_parent(foot, Some(shin)).unwrap();
    let a = leg.add_joint(hip, JointKind::Hinge, [3.0, 1.0, 90.0], [1.0, 2.0, -0.5]);
    let b = leg.add_joint(shin, JointKind::Hinge, [4.0, 2.0, 60.0], [-1.0, 0.0, 0.0]);
    let c = leg.add_another_joint(shin, JointKind::Slider, [4.0, 2.0, 60.0], [0.3, -0.2, -1.0]);
    leg.links.push(Link { offset: 12.0, swing: 8.0, cycles: 2.0, phase: 30.0, ..Link::plain(a, b, -0.7) });
    leg.links.push(Link { curve: vec![0.0, 3.0, 5.0, 1.0, -2.0], ..Link::plain(b, c, 0.0) });
    // Closes a circle: left out.
    leg.links.push(Link::plain(c, a, 0.1));
    leg.drive(a, 25.0);
    leg.links.pop();
    out.push(("leg", leg));
    out
}

#[test]
fn every_shape_is_written_and_told_apart() {
    let doc = shapes();
    let kinds: std::collections::BTreeSet<&str> = doc.parts.iter().map(|p| p.shape.kind()).collect();
    for kind in ["box", "cone", "cylinder", "prism", "pyramid", "sphere", "ellipsoid", "wall", "extrusion", "gear", "fastener", "spring", "mesh", "device", "flex-cup", "hull", "group"] {
        assert!(kinds.contains(kind), "{kind} is not in the sample: {kinds:?}");
    }
    let w = blender::script(&doc, "Shapes", None, &fonts()).unwrap();
    assert_eq!((w.parts, w.left_out.len()), (doc.parts.len(), 0));
    assert_eq!(w.from_steps + w.as_surface, w.parts);
    assert!(w.from_steps > w.as_surface, "{} {}", w.from_steps, w.as_surface);
    for p in &doc.parts {
        assert_eq!(w.text.matches(&format!("def part_{}():", p.id)).count(), 1);
        assert!(w.text.contains(&format!("\"make\": part_{},", p.id)));
    }
    for word in ["box(20, 30, 12.5)", "cylinder(8, 10, 64)", "cone(8, 3, 10, 33)", "cone(8, 0, 10, 32)", "pyramid(4, 10, 9)", "pyramid(7, 10, 9, top=1)", "sphere(9, 48)", "ellipsoid(12, 7, 5, 38)", "twist=75", "packed(", "surface("] {
        assert!(w.text.contains(word), "{word}");
    }
    let design = w.text.split("# ---- Tools").next().unwrap();
    assert!(!design.contains("NaN") && !design.contains("inf"));
    // Only what was asked for, and nothing that does not exist.
    let one = blender::script(&doc, "", Some(&[doc.parts[0].id]), &fonts()).unwrap();
    assert_eq!(one.parts, 1);
    assert!(one.text.contains("TITLE = \"Mechwright design\""));
    assert!(blender::script(&doc, "", Some(&[]), &fonts()).is_err());
}

#[test]
fn straight_shapes_are_found_from_their_mesh_alone() {
    let mesh = |shape: Shape| gp_kernel::shape::build(&shape, &Fill::Solid, &fonts()).unwrap().mesh();
    let hollow = mesh(Shape::Extrude { profile: Profile::Path { points: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 15.0]], width: 2.0, closed: true }, height: 7.0, top_scale: 1.0, twist_deg: 0.0, segments: 8 });
    let (lines, low, height) = blender::as_extrusion(&hollow).unwrap();
    assert_eq!((lines.len(), low, height), (2, 0.0, 7.0));
    let gear = session().call("add_gear", &json!({"module": 1.5, "teeth": 17, "thickness": 6, "bore": 5})).is_ok();
    assert!(gear);
    let doc = shapes();
    let spur = doc.parts.iter().find(|p| p.shape.kind() == "gear").unwrap();
    let mesh_of = spur.solid(&fonts()).unwrap();
    let (lines, _, height) = blender::as_extrusion(&mesh_of.mesh()).unwrap();
    let area: f64 = lines.iter().map(|l| (0..l.len()).map(|i| l[i][0] * l[(i + 1) % l.len()][1] - l[(i + 1) % l.len()][0] * l[i][1]).sum::<f64>() / 2.0).sum();
    assert!((area * height - mesh_of.volume()).abs() < 1e-6 * mesh_of.volume());
    // Slanted, turned and round ones are not.
    for shape in [
        Shape::Cylinder { radius: 8.0, top_radius: 7.999, height: 10.0, segments: 32 },
        Shape::Extrude { profile: Profile::rect(10.0, 10.0), height: 10.0, top_scale: 1.0, twist_deg: 1.0, segments: 8 },
        Shape::Sphere { radius: 4.0, segments: 4 },
    ] {
        assert!(blender::as_extrusion(&mesh(shape.clone())).is_none(), "{shape:?}");
    }
    // Two boxes that touch along an edge: outlines alone cannot fill it.
    let cube = |x: f64| Child::new(Shape::Box { size: [10.0; 3] }, Fill::Solid, Transform::at([x, x, 0.0]));
    let pinched = Shape::Group { op: BoolOp::Add, children: vec![cube(0.0), cube(10.0)] };
    if let Ok(solid) = gp_kernel::shape::build(&pinched, &Fill::Solid, &fonts()) {
        assert!(blender::as_extrusion(&solid.mesh()).is_none());
    }
    assert_eq!(blender::steps(&Shape::Box { size: [1.0, 2.0, 3.0] }, &Fill::Solid, &fonts()).unwrap(), Step::Box([1.0, 2.0, 3.0]));
}

#[test]
fn names_cannot_break_the_script() {
    let mut doc = Document::default();
    let names = ["\"quoted\" \\ back\\slash", "line\nbreak\r\u{2028}x", "Крышка коробки", "'''\"\"\" # {0} %s", "tab\tend"];
    for name in names {
        let id = doc.add(Shape::Box { size: [1.0; 3] }, Fill::Solid, Transform::default());
        doc.part_mut(id).unwrap().name = name.into();
    }
    doc.group_parts(&doc.parts.iter().map(|p| p.id).collect::<Vec<_>>(), "Grp \"1\"\n");
    let w = blender::script(&doc, "My \"box\"\n\\", None, &fonts()).unwrap();
    assert!(w.text.contains("\"name\": \"\\\"quoted\\\" \\\\ back\\\\slash\""));
    assert!(w.text.contains("\"name\": \"line\\nbreak\\r\\u2028x\""));
    assert!(w.text.contains("\"name\": \"Крышка коробки\""));
    assert!(w.text.contains("TITLE = \"My \\\"box\\\"\\n\\\\\""));
    // Every line that starts with a name in a comment is still a comment.
    assert!(w.text.lines().filter(|l| l.contains("line") && l.contains("break")).all(|l| l.starts_with('#') || l.trim_start().starts_with("\"name\"")));
}

#[test]
fn joints_and_links_go_along_and_only_those_needed() {
    let (_, doc) = moving().pop().unwrap();
    let w = blender::script(&doc, "Leg", None, &fonts()).unwrap();
    assert_eq!(w.joints, 3);
    let ids: Vec<_> = doc.joints.iter().map(|j| j.id).collect();
    // The knee's first joint is carried by its second, that by the hip.
    assert!(w.text.contains(&format!("\"carried_by\": {}", ids[2])) && w.text.contains(&format!("\"carried_by\": {}", ids[0])));
    assert!(w.text.contains("\"swing\": 8, \"cycles\": 2, \"phase\": 30") && w.text.contains("\"curve\": ["));
    assert!(w.text.contains(&format!("DRIVES = {}\n", ids[0])));
    let hip = blender::script(&doc, "Hip", Some(&[doc.parts[0].id]), &fonts()).unwrap();
    assert_eq!((hip.parts, hip.joints), (1, 1));
    assert!(hip.text.contains("LINKS = [\n]"));
    let foot = blender::script(&doc, "Foot", Some(&[doc.parts[2].id]), &fonts()).unwrap();
    assert_eq!((foot.parts, foot.joints), (1, 3));
}

#[test]
fn the_tool_writes_the_file_and_refuses_other_places() {
    let mut s = session();
    let id = ok(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5, "wall": 1}))["id"].clone();
    let file = std::env::temp_dir().join(format!("mechwright-{}-blender.py", std::process::id()));
    let v = ok(&mut s, "export_blender_script", json!({"path": file, "parts": [id], "title": "Tray"}));
    assert_eq!((&v["parts"], &v["from_steps"], &v["as_surface"], &v["joints"]), (&json!(1), &json!(1), &json!(0), &json!(0)));
    let text = std::fs::read_to_string(&file).unwrap();
    let _ = std::fs::remove_file(&file);
    assert!(text.contains("TITLE = \"Tray\"") && text.contains("cut(\n        box(5, 5, 5),"), "{}", &text[..3000]);
    for bad in [json!({"path": "tray.py"}), json!({"path": file.with_extension("txt")}), json!({"path": file, "parts": [99]})] {
        assert!(s.call("export_blender_script", &bad).is_err(), "{bad}");
    }
    assert!(Session::new(Box::new(AnyFont(None)), Vec::new()).call("export_blender_script", &json!({"path": file})).is_err(), "nothing to write");
}

fn surface(m: &gp_kernel::TriMesh) -> f64 {
    m.tris.iter().map(|t| (m.p(t[1]) - m.p(t[0])).cross(m.p(t[2]) - m.p(t[0])).length() / 2.0).sum()
}

/// What every part must be like in Blender, for some places of the joints.
fn expected(doc: &Document) -> Value {
    let mut doc = doc.clone();
    let lead: Vec<_> = doc.joints.iter().filter(|j| !doc.links.iter().any(|l| l.driven == j.id)).map(|j| (j.id, j.value)).collect();
    let mut all = Vec::new();
    for by in [0.0, 77.3, -200.0] {
        for (id, value) in &lead {
            doc.drive(*id, value + by);
        }
        let parts: serde_json::Map<String, Value> = doc
            .parts
            .iter()
            // What bends as it moves is written as it is now.
            .filter(|p| by == 0.0 || !matches!(p.shape, Shape::FlexCup(_) | Shape::Spring(_)))
            .filter_map(|p| {
                let solid = p.solid(&fonts()).ok()?;
                let pose = doc.pose(p);
                let (lo, hi) = solid.mesh().positions.iter().map(|v| pose.transform_point3(DVec3::from_array(*v))).fold((DVec3::MAX, DVec3::MIN), |(l, h), v| (l.min(v), h.max(v)));
                let mesh = solid.print_mesh();
                let mut painted = std::collections::BTreeMap::<String, f64>::new();
                let all = gp_kernel::surfaces::finishes(p);
                for (t, of) in mesh.tris.iter().zip(gp_kernel::surfaces::per_triangle(p, &mesh).unwrap_or_default()).filter(|x| x.1 > 0) {
                    let [r, g, b] = all[of].color;
                    *painted.entry(format!("#{r:02x}{g:02x}{b:02x}")).or_default() += (mesh.p(t[1]) - mesh.p(t[0])).cross(mesh.p(t[2]) - mesh.p(t[0])).length() / 2.0;
                }
                Some((p.id.to_string(), json!({"painted": painted, "volume": solid.volume(), "area": if by == 0.0 { surface(&solid.print_mesh()) } else { 0.0 }, "low": lo.to_array(), "high": hi.to_array()})))
            })
            .collect();
        let joints: serde_json::Map<String, Value> = doc.joints.iter().map(|j| (j.id.to_string(), json!(j.value))).collect();
        all.push(json!({"set": lead.iter().map(|(id, _)| (id.to_string(), joints[&id.to_string()].clone())).collect::<serde_json::Map<_, _>>(), "joints": joints, "parts": parts}));
    }
    json!(all)
}

/// Runs the scripts in the real program. Give its path in
/// MECHWRIGHT_BLENDER, and projects to add in MECHWRIGHT_PROJECTS (a folder
/// of .gpb files):
/// `cargo test -p gp_kernel --test blender -- --ignored --nocapture`
#[test]
#[ignore = "needs Blender"]
fn blender_builds_the_same() {
    let Some(blender) = std::env::var_os("MECHWRIGHT_BLENDER") else { panic!("set MECHWRIGHT_BLENDER to the program") };
    let dir = std::env::temp_dir().join(format!("mechwright-blender-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut all: Vec<(String, Document)> = moving().into_iter().map(|(n, d)| (n.to_string(), d)).collect();
    all.push(("shapes".into(), shapes()));
    all.push(("painted".into(), painted()));
    if let Some(folder) = std::env::var_os("MECHWRIGHT_PROJECTS") {
        for file in std::fs::read_dir(folder).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "gpb")) {
            all.push((file.path().file_stem().unwrap().to_string_lossy().into_owned(), Document::from_json(&std::fs::read_to_string(file.path()).unwrap()).unwrap()));
        }
    }
    let only = std::env::var("MECHWRIGHT_ONLY").unwrap_or_default();
    let mut names = Vec::new();
    for (name, mut doc) in all.into_iter().filter(|(n, _)| only.is_empty() || *n == only) {
        for (id, value) in doc.joints.iter().map(|j| (j.id, j.value)).collect::<Vec<_>>() {
            if !doc.links.iter().any(|l| l.driven == id) {
                doc.drive_past(id, value);
            }
        }
        let started = std::time::Instant::now();
        let w = blender::script(&doc, &name, None, &fonts()).unwrap();
        println!("{name}: {} parts, {} from steps, {} as surface, {} joints, {} KB, written in {:.1} s", w.parts, w.from_steps, w.as_surface, w.joints, w.text.len() / 1024, started.elapsed().as_secs_f64());
        std::fs::write(dir.join(format!("{name}.py")), &w.text).unwrap();
        std::fs::write(dir.join(format!("{name}.json")), expected(&doc).to_string()).unwrap();
        names.push(name);
    }
    let check = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/blender_check.py");
    let out = std::process::Command::new(blender).args(["--factory-startup", "-b", "--python-exit-code", "3", "--python"]).arg(check).arg("--").arg(&dir).args(&names).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    println!("{said}");
    println!("{}", String::from_utf8_lossy(&out.stderr));
    println!("kept in {}", dir.display());
    assert!(out.status.success() && said.contains("ALL THE SAME"));
}
