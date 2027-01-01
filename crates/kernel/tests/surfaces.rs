//! Single surfaces with a filament of their own: found again on a changed
//! part, taken along, and written to files.

use std::io::Read;

use gp_kernel::api::Session;
use gp_kernel::export::{self, Finish, Format};
use gp_kernel::form::Form;
use gp_kernel::glam::{DMat4, DVec3};
use gp_kernel::mesh::TriMesh;
use gp_kernel::scene::{Document, Id, Part};
use gp_kernel::shape::{Fill, Shape, Transform};
use gp_kernel::surfaces;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const UP: [f64; 3] = [0.0, 0.0, 1.0];

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}

fn refused(s: &mut Session, tool: &str, args: Value) -> String {
    match s.call(tool, &args) {
        Ok(v) => panic!("{tool} {args} was done: {v}"),
        Err(e) => e.to_string(),
    }
}

fn mesh(part: &Part) -> TriMesh {
    part.solid(&NoFonts).unwrap().mesh()
}

fn part(shape: Shape) -> Part {
    let mut doc = Document::default();
    let id = doc.add(shape, Fill::Solid, Transform::default());
    doc.part(id).unwrap().clone()
}

/// 20 x 30 x 10, with its base in the middle of 0, 0.
fn cube() -> Part {
    part(Shape::Box { size: [20.0, 30.0, 10.0] })
}

fn area(m: &TriMesh, tris: &[usize]) -> f64 {
    tris.iter().map(|i| m.tris[*i].map(|v| m.p(v))).map(|[a, b, c]| (b - a).cross(c - a).length() / 2.0).sum()
}

/// How much of a part is painted in each colour, mm2.
fn painted(p: &Part) -> Vec<([u8; 3], f64)> {
    let m = mesh(p);
    let all = surfaces::finishes(p);
    let of = surfaces::per_triangle(p, &m).unwrap_or_else(|| vec![0; m.tris.len()]);
    (1..all.len()).map(|n| (all[n].color, area(&m, &(0..of.len()).filter(|i| of[*i] == n).collect::<Vec<_>>()))).collect()
}

fn near(got: f64, want: f64) {
    assert!((got - want).abs() < 1e-3 * want.abs().max(1.0), "{got} is not {want}");
}

fn only(p: &Part, color: [u8; 3], want: f64) {
    let all = painted(p);
    assert!(all.len() == 1 && all[0].0 == color, "{all:?}");
    near(all[0].1, want);
}

fn id(v: &Value) -> Id {
    v["id"].as_u64().unwrap()
}

/// The model in a 3MF.
fn model(bytes: Vec<u8>) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let name = zip.file_names().flatten().find(|n| n.ends_with(".model")).unwrap().to_string();
    let mut text = String::new();
    zip.by_name(&name).unwrap().read_to_string(&mut text).unwrap();
    text
}

#[test]
fn the_top_of_a_box_is_two_triangles() {
    let mut p = cube();
    let m = mesh(&p);
    assert!(surfaces::found(&p, &m).is_empty() && surfaces::per_triangle(&p, &m).is_none());
    assert!(surfaces::paint(&mut p, &m, [3.0, 4.0, 10.0], UP, RED, Some("petg")));
    let found = surfaces::found(&p, &m);
    let top = found[0].as_ref().unwrap();
    assert_eq!((found.len(), top.len()), (1, 2));
    assert!(top.iter().all(|i| m.face_normal(m.tris[*i]).z > 0.999));
    assert_eq!(surfaces::per_triangle(&p, &m).unwrap().iter().filter(|n| **n == 1).count(), 2);
    let all = surfaces::finishes(&p);
    assert_eq!((all.len(), all[0].color, all[1].color), (2, p.color, RED));
    assert!(all[1].material.is_some() && all[0].material.is_none());
    assert_eq!(surfaces::under(&p, &m, [-9.0, 14.0, 10.0], UP), Some(0));
    // Nothing is there, or it looks another way.
    for (at, normal) in [([3.0, 4.0, 9.0], UP), ([3.0, 4.0, 10.0], [0.0, 0.0, -1.0]), ([30.0, 4.0, 10.0], UP)] {
        assert!(!surfaces::paint(&mut p, &m, at, normal, BLUE, None), "{at:?} {normal:?}");
        assert_eq!(surfaces::under(&p, &m, at, normal), None);
    }
    assert_eq!(p.surfaces.len(), 1);
}

#[test]
fn a_surface_is_found_again_after_changes() {
    let mut p = cube();
    let m = mesh(&p);
    surfaces::paint(&mut p, &m, [3.0, 4.0, 10.0], UP, RED, None);
    surfaces::paint(&mut p, &m, [10.0, 4.0, 2.0], [1.0, 0.0, 0.0], BLUE, None);
    for size in [[20.0, 30.0, 10.0], [200.0, 300.0, 100.0], [4.0, 5.0, 1.0], [20.0, 30.0, 11.0], [90.0, 2.0, 10.0]] {
        p.shape = Shape::Box { size };
        let all = painted(&p);
        near(all[0].1, size[0] * size[1]);
        near(all[1].1, size[1] * size[2]);
    }
    // Another form of the same box.
    p.shape = Shape::Box { size: [20.0, 30.0, 10.0] };
    p.form = Form { scale: [2.0, 1.0, 3.0], ..Form::default() };
    near(painted(&p)[0].1, 40.0 * 30.0);
    near(painted(&p)[1].1, 30.0 * 30.0);
    // Where the part stands is no matter.
    p.form = Form::default();
    p.transform = Transform { pos: [50.0, -7.0, 3.0], rot_deg: [90.0, 20.0, 5.0] };
    near(painted(&p)[0].1, 600.0);
}

#[test]
fn a_surface_that_is_gone_is_said_to_be_gone() {
    let mut p = cube();
    let m = mesh(&p);
    surfaces::paint(&mut p, &m, [3.0, 4.0, 10.0], UP, RED, None);
    // A roof and a cone have no level top; no other surface is painted.
    for shape in [Shape::Pyramid { sides: 4, radius: 20.0, top_scale: 0.0, height: 10.0 }, Shape::Cylinder { radius: 10.0, top_radius: 0.0, height: 10.0, segments: 48 }] {
        p.shape = shape;
        let m = mesh(&p);
        assert_eq!(surfaces::found(&p, &m), [None]);
        assert_eq!(surfaces::gone(&p, &m), 1);
        assert!(surfaces::per_triangle(&p, &m).is_none());
    }
    // It is not forgotten: the box is back, and so is the colour.
    p.shape = Shape::Box { size: [20.0, 30.0, 10.0] };
    only(&p, RED, 600.0);
    p.shape = Shape::Pyramid { sides: 4, radius: 20.0, top_scale: 0.0, height: 10.0 };
    let m = mesh(&p);
    assert_eq!((surfaces::forget_gone(&mut p, &m), p.surfaces.len()), (1, 0));
}

#[test]
fn a_curved_side_is_one_surface() {
    let mut p = part(Shape::Cylinder { radius: 8.0, top_radius: 8.0, height: 12.0, segments: 48 });
    let m = mesh(&p);
    let side = m.tris.iter().position(|t| m.face_normal(*t).z.abs() < 0.1).unwrap();
    let (n, t) = (m.face_normal(m.tris[side]), m.tris[side].map(|v| m.p(v)));
    assert!(surfaces::paint(&mut p, &m, ((t[0] + t[1] + t[2]) / 3.0).to_array(), n.to_array(), RED, None));
    assert_eq!(surfaces::found(&p, &m)[0].as_ref().unwrap().len(), 2 * 48);
    // Also with other flats, and with another size.
    for (radius, height, segments) in [(8.0, 12.0, 31), (8.0, 12.0, 96), (20.0, 5.0, 48), (3.0, 40.0, 64)] {
        p.shape = Shape::Cylinder { radius, top_radius: radius, height, segments };
        let m = mesh(&p);
        let side = m.tris.iter().filter(|t| m.face_normal(**t).z.abs() < 0.1).count();
        assert_eq!(surfaces::found(&p, &m)[0].as_ref().map(Vec::len), Some(side), "{radius} {height} {segments}");
    }
}

#[test]
fn what_is_painted_later_lies_on_top() {
    let mut p = cube();
    let m = mesh(&p);
    surfaces::paint(&mut p, &m, [3.0, 4.0, 10.0], UP, RED, None);
    surfaces::paint(&mut p, &m, [-3.0, -4.0, 10.0], UP, BLUE, None);
    assert_eq!(p.surfaces.len(), 1, "the same surface: in place of the first");
    only(&p, BLUE, 600.0);
    // Two that have become one.
    let mut later = p.surfaces[0].clone();
    later.color = RED;
    p.surfaces.push(later);
    let all = surfaces::per_triangle(&p, &m).unwrap();
    assert_eq!(all.iter().filter(|n| **n == 2).count(), 2);
    assert!(!all.contains(&1));
    assert_eq!(surfaces::under(&p, &m, [0.0, 0.0, 10.0], UP), Some(1));
    assert!(surfaces::unpaint(&mut p, &m, [0.0, 0.0, 10.0], UP));
    assert!(p.surfaces.is_empty() && !surfaces::unpaint(&mut p, &m, [0.0, 0.0, 10.0], UP));
}

/// A box with a red top and a blue right side.
fn two_sides(s: &mut Session) -> Id {
    let b = id(&call(s, "add_box", json!({"width": 20, "depth": 30, "height": 10, "color": "#808080"})));
    call(s, "paint_surface", json!({"id": b, "side": "top", "color": "#ff0000", "material": "petg"}));
    call(s, "paint_surface", json!({"id": b, "side": "right", "color": "#0000ff"}));
    b
}

fn at<'a>(v: &'a Value, color: &str) -> &'a Value {
    v["painted_surfaces"].as_array().unwrap().iter().find(|s| s["color"] == color).unwrap()
}

#[test]
fn copies_mirrors_and_undo_take_them_along() {
    let mut s = session();
    let b = two_sides(&mut s);
    let copy = call(&mut s, "duplicate_parts", json!({"ids": [b], "offset": [100, 0, 0]}))["ids"][0].as_u64().unwrap();
    assert_eq!(s.doc.part(copy).unwrap().surfaces, s.doc.part(b).unwrap().surfaces);
    let linked = call(&mut s, "duplicate_parts", json!({"ids": [b], "linked": true, "offset": [0, 100, 0]}))["ids"][0].as_u64().unwrap();
    assert_eq!(s.doc.part(linked).unwrap().surfaces.len(), 2);
    // As with their colour, each is painted for itself.
    call(&mut s, "clear_surfaces", json!({"id": linked, "side": "top"}));
    assert_eq!((s.doc.part(linked).unwrap().surfaces.len(), s.doc.part(b).unwrap().surfaces.len()), (1, 2));

    call(&mut s, "update_part", json!({"id": b, "position": [5, 6, 7], "rotation": [0, 90, 0]}));
    let told = call(&mut s, "get_part", json!({"id": b}));
    assert_eq!(at(&told, "#ff0000")["normal"], json!([1.0, 0.0, 0.0]));
    assert_eq!(at(&told, "#ff0000")["area_mm2"], json!(600.0));
    call(&mut s, "undo", json!({}));

    let image = call(&mut s, "mirror_parts", json!({"ids": [b], "normal": [1, 0, 0], "point": [-50, 0, 0]}))["ids"][0].as_u64().unwrap();
    let told = call(&mut s, "get_part", json!({"id": image}));
    assert_eq!(at(&told, "#0000ff")["normal"], json!([-1.0, 0.0, 0.0]), "what was right is left");
    assert_eq!(at(&told, "#ff0000")["normal"], json!([0.0, 0.0, 1.0]));
    assert_eq!(at(&told, "#0000ff")["area_mm2"], json!(300.0));
    assert!(at(&told, "#0000ff")["point"][0].as_f64().unwrap() < -100.0);

    call(&mut s, "clear_surfaces", json!({"id": b}));
    assert!(s.doc.part(b).unwrap().surfaces.is_empty());
    call(&mut s, "undo", json!({}));
    assert_eq!(s.doc.part(b).unwrap().surfaces.len(), 2);
}

#[test]
fn they_are_saved_and_files_without_them_stay_as_they_were() {
    let mut s = session();
    let b = two_sides(&mut s);
    let text = s.doc.to_json().unwrap();
    let back = Document::from_json(&text).unwrap();
    assert_eq!(back.part(b).unwrap().surfaces, s.doc.part(b).unwrap().surfaces);
    assert_eq!(painted(back.part(b).unwrap()).len(), 2);
    call(&mut s, "clear_surfaces", json!({"id": b}));
    assert!(!s.doc.to_json().unwrap().contains("surfaces"));
}

#[test]
fn a_hole_or_a_groove_leaves_the_rest_painted() {
    // The hole takes the very point the surface was known by.
    let mut s = session();
    let b = id(&call(&mut s, "add_box", json!({"width": 20, "depth": 30, "height": 10})));
    call(&mut s, "paint_surface", json!({"id": b, "point": [0, 0, 10], "normal": [0, 0, 1], "color": "#ff0000"}));
    let hole = call(&mut s, "add_cylinder", json!({"diameter": 6, "height": 30, "segments": 360, "position": [0, 0, -5]}))["id"].clone();
    let holed = id(&call(&mut s, "combine", json!({"ids": [b, hole], "operation": "cut"})));
    let round = std::f64::consts::PI * 9.0;
    near(painted(s.doc.part(holed).unwrap())[0].1, 600.0 - round);
    // A groove across: both halves of the top.
    let tool = call(&mut s, "add_box", json!({"width": 2, "depth": 50, "height": 10, "position": [5, 0, 8]}))["id"].clone();
    let split = id(&call(&mut s, "combine", json!({"ids": [holed, tool], "operation": "cut"})));
    let p = s.doc.part(split).unwrap();
    near(painted(p)[0].1, 600.0 - 60.0 - round);
    assert_eq!(surfaces::gone(p, &mesh(p)), 0);
    // And taken apart again, the box has its top.
    let parts = call(&mut s, "separate", json!({"id": split}))["ids"].clone();
    let first = s.doc.part(parts[0].as_u64().unwrap()).unwrap();
    assert_eq!(painted(first).len(), 1);
}

#[test]
fn joined_parts_keep_the_paint_of_the_first() {
    let mut s = session();
    let b = two_sides(&mut s);
    call(&mut s, "update_part", json!({"id": b, "position": [40, 0, 0]}));
    let other = id(&call(&mut s, "add_box", json!({"width": 10, "depth": 10, "height": 30, "position": [40, 0, 0]})));
    call(&mut s, "paint_surface", json!({"id": other, "side": "top", "color": "#00ff00"}));
    let whole = id(&call(&mut s, "combine", json!({"ids": [b, other], "operation": "join"})));
    let all = painted(s.doc.part(whole).unwrap());
    assert_eq!(all.iter().map(|a| a.0).collect::<Vec<_>>(), [RED, BLUE]);
    near(all[0].1, 500.0);
    near(all[1].1, 300.0);
    let back = call(&mut s, "separate", json!({"id": whole}))["ids"].clone();
    let colours: Vec<Vec<[u8; 3]>> = back.as_array().unwrap().iter().map(|i| painted(s.doc.part(i.as_u64().unwrap()).unwrap()).iter().map(|a| a.0).collect()).collect();
    assert_eq!(colours, [vec![RED, BLUE], vec![[0, 255, 0]]]);
}

#[test]
fn pieces_keep_what_is_on_them() {
    let mut s = session();
    let b = two_sides(&mut s);
    call(&mut s, "cut_plane", json!({"part": b, "normal": [0, 0, 1], "offset": 4}));
    let mut all: Vec<Vec<([u8; 3], f64)>> = s.doc.parts.iter().map(painted).collect();
    all.sort_by_key(Vec::len);
    assert_eq!(all.iter().map(Vec::len).collect::<Vec<_>>(), [1, 2], "{all:?}");
    near(all[0][0].1, 30.0 * 4.0);
    near(all[1][0].1, 600.0);
    near(all[1][1].1, 30.0 * 6.0);
    assert!(s.doc.parts.iter().all(|p| surfaces::gone(p, &mesh(p)) == 0), "none is missed where it never was");

    let mut s = session();
    let b = two_sides(&mut s);
    call(&mut s, "split_model", json!({"part": b, "pieces_x": 2, "pieces_y": 1, "pieces_z": 1, "numbers": false}));
    let sum = |color: [u8; 3]| -> f64 { s.doc.parts.iter().flat_map(painted).filter(|a| a.0 == color).map(|a| a.1).sum() };
    near(sum(RED), 600.0);
    near(sum(BLUE), 300.0);
}

#[test]
fn slicers_write_a_filament_like_this() {
    for (n, code) in [(1, "4"), (2, "8"), (3, "0C"), (4, "1C"), (12, "9C"), (13, "AC"), (17, "EC"), (18, "0FC"), (19, "1FC"), (32, "EFC")] {
        assert_eq!(export::paint_code(n).as_deref(), Some(code));
    }
    assert!(export::paint_code(0).is_none() && export::paint_code(33).is_none());
}

#[test]
fn a_3mf_has_the_filaments_and_the_painted_triangles() {
    let mut s = session();
    let b = two_sides(&mut s);
    call(&mut s, "set_material", json!({"ids": [b], "material": "pla"}));
    let other = id(&call(&mut s, "add_box", json!({"width": 5, "depth": 5, "height": 5, "position": [60, 0, 0], "color": "#0000ff"})));
    call(&mut s, "set_material", json!({"ids": [other], "material": "pla"}));
    // Turned and moved: paint is found on the part as it is written.
    call(&mut s, "update_part", json!({"id": b, "position": [5, 6, 30], "rotation": [30, 40, 50]}));
    // That gives the other part the colour of the material again or not:
    // both blues must be one filament.
    call(&mut s, "update_part", json!({"id": other, "color": "#0000ff"}));
    call(&mut s, "update_part", json!({"id": b, "color": "#808080"}));
    let file = std::env::temp_dir().join(format!("mechwright-{}-painted.3mf", std::process::id()));
    let said = call(&mut s, "export", json!({"path": file}));
    assert!(said["note"].is_null(), "{said}");
    let text = model(std::fs::read(&file).unwrap());
    let _ = std::fs::remove_file(&file);
    assert_eq!(text.matches("<base ").count(), 3, "{text}");
    for color in ["#808080", "#FF0000", "#0000FF"] {
        assert_eq!(text.to_uppercase().matches(&format!("DISPLAYCOLOR=\"{color}")).count(), 1, "{color} {text}");
    }
    assert_eq!(text.matches(" p1=\"1\" paint_color=\"8\"/>").count(), 2, "{text}");
    assert_eq!(text.matches(" p1=\"2\" paint_color=\"0C\"/>").count(), 2, "{text}");
    assert_eq!(text.matches("paint_color").count(), 4);
    assert!(text.to_uppercase().contains("PETG"), "the material of the top is named: {text}");
}

#[test]
fn a_glb_has_a_piece_for_each_colour() {
    let mut p = cube();
    let m = mesh(&p);
    surfaces::paint(&mut p, &m, [0.0, 0.0, 10.0], UP, RED, None);
    let finish = p.finish_on(&m, &DMat4::IDENTITY);
    let parts = [("Cube".to_string(), &m), ("Plain".to_string(), &m)];
    let bytes = export::glb_bytes(&parts, &[finish, p.finish()]).unwrap();
    let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let text: Value = serde_json::from_slice(&bytes[20..20 + length]).unwrap();
    let pieces = text["meshes"][0]["primitives"].as_array().unwrap();
    assert_eq!((pieces.len(), text["meshes"][1]["primitives"].as_array().unwrap().len()), (2, 1));
    let count = |i: usize| text["accessors"][pieces[i]["indices"].as_u64().unwrap() as usize]["count"].as_u64().unwrap();
    assert_eq!((count(0), count(1)), (30, 6));
    let red = &text["materials"][pieces[1]["material"].as_u64().unwrap() as usize]["pbrMetallicRoughness"]["baseColorFactor"];
    assert_eq!(red, &json!([1.0, 0.0, 0.0, 1.0]));
}

#[test]
fn other_files_say_what_they_leave_out() {
    let mut s = session();
    let b = two_sides(&mut s);
    let dir = std::env::temp_dir().join(format!("mechwright-{}-left-out", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for end in ["stl", "obj", "ply", "step"] {
        let said = call(&mut s, "export", json!({"path": dir.join(format!("a.{end}"))}));
        assert!(said["note"].as_str().is_some_and(|n| n.contains("left out") && n.contains(&end.to_uppercase())), "{end}: {said}");
    }
    for end in ["3mf", "glb"] {
        let said = call(&mut s, "export", json!({"path": dir.join(format!("a.{end}"))}));
        assert!(said["note"].is_null(), "{said}");
    }
    let said = call(&mut s, "export_by_colour", json!({"folder": dir.join("colours")}));
    assert!(said["note"].as_str().is_some_and(|n| n.contains("ainted")), "{said}");
    let list = call(&mut s, "parts_list", json!({})).to_string();
    assert!(list.contains("painted_surfaces"), "{list}");
    // One that is gone is missing in every file.
    call(&mut s, "update_part", json!({"id": b, "shape": {"Cylinder": {"radius": 10.0, "top_radius": 0.0, "height": 10.0, "segments": 48}}}));
    let said = call(&mut s, "export", json!({"path": dir.join("a.3mf")}));
    assert!(said["note"].as_str().is_some_and(|n| n.contains("no longer")), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_picture_shows_them() {
    let mut s = session();
    let b = two_sides(&mut s);
    let reds = |s: &mut Session, mut args: Value| {
        let file = std::env::temp_dir().join(format!("mechwright-{}-painted.png", std::process::id()));
        args["path"] = json!(file);
        assert_eq!(call(s, "snapshot", args)["parts"], 1);
        let seen = image::open(&file).unwrap().to_rgb8().pixels().filter(|p| p.0[0] > 100 && p.0[1] < 60 && p.0[2] < 60).count();
        let _ = std::fs::remove_file(&file);
        seen
    };
    assert!(reds(&mut s, json!({"elevation": 89})) > 1000);
    // Cut open below the top: what is seen is not the painted surface.
    assert_eq!(reds(&mut s, json!({"elevation": 89, "cut_axis": "z", "cut_at": 5})), 0);
    call(&mut s, "clear_surfaces", json!({"id": b, "side": "top"}));
    assert_eq!(reds(&mut s, json!({"elevation": 89})), 0);
}

#[test]
fn the_tools_paint_and_clear() {
    let cone = json!({"Cylinder": {"radius": 10.0, "top_radius": 0.0, "height": 10.0, "segments": 48}});
    let mut s = session();
    let b = id(&call(&mut s, "add_box", json!({"width": 20, "depth": 30, "height": 10, "color": "#808080"})));
    let said = call(&mut s, "paint_surface", json!({"id": b, "side": "top", "material": "petg"}));
    assert_eq!((&said["surface"]["color"], &said["surface"]["material"], &said["surface"]["triangles"]), (&json!("#808080"), &json!("petg"), &json!(2)));
    // Only the colour is said: the material stays.
    let said = call(&mut s, "paint_surface", json!({"id": b, "point": [2, 2, 10], "color": "#ff0000"}));
    assert_eq!((&said["surface"]["color"], &said["surface"]["material"], &said["painted_surfaces"]), (&json!("#ff0000"), &json!("petg"), &json!(1)));
    let said = call(&mut s, "paint_surface", json!({"id": b, "side": "top", "material": ""}));
    assert_eq!((&said["surface"]["color"], &said["surface"]["material"]), (&json!("#ff0000"), &Value::Null));
    for side in ["bottom", "left", "right", "front", "back"] {
        call(&mut s, "paint_surface", json!({"id": b, "side": side, "color": "#0000ff"}));
    }
    assert_eq!(call(&mut s, "get_part", json!({"id": b}))["painted_surfaces"].as_array().unwrap().len(), 6);
    // At an edge the way it looks says which.
    call(&mut s, "paint_surface", json!({"id": b, "point": [10, 0, 10], "normal": [1, 0, 0], "color": "#00ff00"}));
    let told = call(&mut s, "get_part", json!({"id": b}));
    assert_eq!(at(&told, "#00ff00")["normal"], json!([1.0, 0.0, 0.0]));
    let said = call(&mut s, "clear_surfaces", json!({"id": b, "side": "left"}));
    assert_eq!((&said["cleared"], &said["painted_surfaces"]), (&json!(1), &json!(5)));
    let said = call(&mut s, "clear_surfaces", json!({"id": b}));
    assert_eq!((&said["cleared"], &said["painted_surfaces"]), (&json!(5), &json!(0)));
    // A cone keeps its base; the others are forgotten when that is asked.
    let b = two_sides(&mut s);
    call(&mut s, "paint_surface", json!({"id": b, "side": "bottom", "color": "#00ff00"}));
    call(&mut s, "update_part", json!({"id": b, "shape": cone}));
    let told = call(&mut s, "get_part", json!({"id": b}));
    assert_eq!(at(&told, "#ff0000")["gone"], true);
    let said = call(&mut s, "clear_surfaces", json!({"id": b, "gone": true}));
    assert_eq!((&said["cleared"], &said["painted_surfaces"]), (&json!(2), &json!(1)));
}

#[test]
fn refusals_say_why() {
    let mut s = session();
    let b = id(&call(&mut s, "add_box", json!({"width": 20, "depth": 30, "height": 10})));
    let red = "#ff0000";
    for (args, why) in [
        (json!({"id": b, "side": "top"}), "give a `color`, a `material`, or both"),
        (json!({"id": b, "color": red}), "say which surface"),
        (json!({"id": b, "color": red, "side": "up"}), "up"),
        (json!({"id": b, "color": red, "side": "top", "point": [0, 0, 10]}), "not both"),
        (json!({"id": b, "color": red, "normal": [0, 0, 1]}), "`normal` goes with `point`"),
        (json!({"id": b, "color": red, "point": [0, 0, 10], "normal": [0, 0, 0]}), "`normal` has no length"),
        (json!({"id": b, "color": red, "point": [0, 0, 10], "normal": [1, 1, 1]}), "no surface that looks this way"),
        (json!({"id": b, "color": red, "point": [0, 0, 15]}), "5 mm away"),
        (json!({"id": b, "color": red, "point": [10, 0, 10]}), "two surfaces meet"),
        (json!({"id": b, "color": "red", "side": "top"}), "red"),
        (json!({"id": b, "material": "cheese", "side": "top"}), "cheese"),
        (json!({"id": 99, "color": red, "side": "top"}), "99"),
    ] {
        let said = refused(&mut s, "paint_surface", args.clone());
        assert!(said.contains(why), "{args}: {said}");
    }
    assert!(refused(&mut s, "clear_surfaces", json!({"id": b})).contains("no surface of this part is painted"));
    call(&mut s, "paint_surface", json!({"id": b, "side": "top", "color": red}));
    assert!(refused(&mut s, "clear_surfaces", json!({"id": b, "side": "left"})).contains("this surface is not painted"));
    assert!(refused(&mut s, "clear_surfaces", json!({"id": b, "side": "top", "gone": true})).contains("leave the place out"));
    let cone = id(&call(&mut s, "add_cylinder", json!({"diameter": 20, "top_diameter": 0, "height": 20})));
    assert!(refused(&mut s, "paint_surface", json!({"id": cone, "side": "top", "color": red})).contains("no surface of the part looks to this side"));
    call(&mut s, "add_component", json!({"component": "bearing-608"}));
    let bought = s.doc.parts.last().unwrap().id;
    assert!(refused(&mut s, "paint_surface", json!({"id": bought, "side": "top", "color": red})).contains("bought part"));
    assert_eq!(s.doc.part(b).unwrap().surfaces.len(), 1);
}

#[test]
fn the_mesh_that_is_written_is_painted_like_the_part() {
    // It has fewer triangles than the part itself, and stands elsewhere.
    let mut s = session();
    let b = two_sides(&mut s);
    let hole = call(&mut s, "add_cylinder", json!({"diameter": 6, "height": 30, "position": [0, 0, -5]}))["id"].clone();
    let id = id(&call(&mut s, "combine", json!({"ids": [b, hole], "operation": "cut"})));
    let p = s.doc.part(id).unwrap().clone();
    let pose = DMat4::from_rotation_x(0.7) * DMat4::from_translation(DVec3::new(300.0, -20.0, 5.0));
    let written = p.solid(&NoFonts).unwrap().transformed(&pose).print_mesh();
    let finish = p.finish_on(&written, &pose);
    let paint = finish.painted.as_ref().unwrap();
    assert_eq!(paint.with.len(), 2);
    for (n, with) in paint.with.iter().enumerate() {
        let got = area(&written, &(0..paint.of.len()).filter(|i| paint.of[*i] == n + 1).collect::<Vec<_>>());
        near(got, painted(&p).iter().find(|a| a.0 == with.color).unwrap().1);
    }
    // Paint made for one mesh is not put on another.
    let other = mesh(&cube());
    let text = model(export::bytes(Format::ThreeMf, &[("Other".into(), &other)], &[finish]).unwrap());
    assert!(!text.contains("paint_color"));
}

#[test]
fn a_large_mesh_with_several_surfaces_is_quick() {
    // A plate with a waved top and 400 000 triangles.
    let (n, size) = (316_u32, 100.0);
    let mut m = TriMesh::default();
    for level in 0..2 {
        for j in 0..=n {
            for i in 0..=n {
                let (x, y) = (f64::from(i) * size / f64::from(n), f64::from(j) * size / f64::from(n));
                m.positions.push([x, y, if level == 0 { 0.0 } else { 10.0 + (x * 0.3).sin() * (y * 0.3).cos() }]);
            }
        }
    }
    let v = |level: u32, i: u32, j: u32| (level * (n + 1) + j) * (n + 1) + i;
    for (i, j) in (0..n).flat_map(|j| (0..n).map(move |i| (i, j))) {
        let [a, b, c, d] = [v(1, i, j), v(1, i + 1, j), v(1, i + 1, j + 1), v(1, i, j + 1)];
        m.tris.extend([[a, b, c], [a, c, d]]);
        let [a, b, c, d] = [v(0, i, j), v(0, i + 1, j), v(0, i + 1, j + 1), v(0, i, j + 1)];
        m.tris.extend([[a, c, b], [a, d, c]]);
    }
    let ring: Vec<(u32, u32)> = (0..n).map(|i| (i, 0)).chain((0..n).map(|j| (n, j))).chain((0..n).map(|i| (n - i, n))).chain((0..n).map(|j| (0, n - j))).collect();
    for k in 0..ring.len() {
        let ((a, b), (c, d)) = (ring[k], ring[(k + 1) % ring.len()]);
        m.tris.extend([[v(0, a, b), v(0, c, d), v(1, c, d)], [v(0, a, b), v(1, c, d), v(1, a, b)]]);
    }
    assert!(m.tris.len() > 400_000);
    let mut p = cube();
    let started = std::time::Instant::now();
    for (at, normal) in [([50.0, 50.0, 0.0], [0.0, 0.0, -1.0]), ([0.0, 50.0, 5.0], [-1.0, 0.0, 0.0]), ([100.0, 50.0, 5.0], [1.0, 0.0, 0.0]), ([50.0, 0.0, 5.0], [0.0, -1.0, 0.0])] {
        assert!(surfaces::paint(&mut p, &m, at, normal, RED, None));
    }
    let took = started.elapsed();
    let started = std::time::Instant::now();
    let of = surfaces::per_triangle(&p, &m).unwrap();
    let again = started.elapsed();
    println!("{} triangles: 4 surfaces painted in {took:?}, all found in {again:?}", m.tris.len());
    near(area(&m, &(0..of.len()).filter(|i| of[*i] == 1 && m.face_normal(m.tris[*i]).z < -0.5).collect::<Vec<_>>()), 10_000.0);
    assert!(again.as_secs_f64() < 2.0 && took.as_secs_f64() < 8.0, "{took:?} {again:?}");
}

#[test]
fn another_size_is_not_painting() {
    let (a, mut c) = (cube(), cube());
    let m = mesh(&c);
    surfaces::paint(&mut c, &m, [0.0, 0.0, 10.0], UP, RED, None);
    assert!(surfaces::same_paint(&a, &cube()) && !surfaces::same_paint(&a, &c));
    let mut d = c.clone();
    d.shape = Shape::Box { size: [9.0, 9.0, 9.0] };
    d.surfaces[0].at = [0.0, 0.0, 9.0];
    assert!(surfaces::same_paint(&c, &d));
    assert_eq!(Finish::new(RED, None), surfaces::finishes(&c)[1]);
}
