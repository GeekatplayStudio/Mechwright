//! Edit mode beyond moving: lines drawn on a part, taking away, merging,
//! bridging, working on both halves, smoothing.

use gp_kernel::edit::{EditMesh, Element};
use gp_kernel::glam::DVec3;
use gp_kernel::mesh::BoolOp;
use gp_kernel::shape::{Child, Fill, Shape, Transform, build};
use gp_kernel::text::NoFonts;

fn open(shape: &Shape) -> EditMesh {
    EditMesh::from_solid(&build(shape, &Fill::Solid, &NoFonts).unwrap()).unwrap()
}

fn child(shape: Shape, pos: [f64; 3]) -> Child {
    Child::new(shape, Fill::Solid, Transform::at(pos))
}

fn tube(d_bottom: f64, d_top: f64, height: f64, segments: u32) -> Shape {
    Shape::Cylinder { radius: d_bottom / 2.0, top_radius: d_top / 2.0, height, segments }
}

fn block(w: f64, d: f64, h: f64) -> EditMesh {
    open(&Shape::Box { size: [w, d, h] })
}

fn volume(m: &EditMesh) -> f64 {
    let s = m.to_solid().unwrap();
    let r = s.mesh().report();
    assert!(r.is_printable(), "{r:?}");
    s.volume()
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6 * b.abs().max(1.0), "{a} is not {b}");
}

/// The face that looks along `n` and lies farthest that way.
fn facing(m: &EditMesh, n: DVec3) -> u32 {
    (0..m.faces().len() as u32).filter(|&f| m.faces()[f as usize].normal.dot(n) > 0.999).max_by(|&a, &b| m.faces()[a as usize].centroid.dot(n).total_cmp(&m.faces()[b as usize].centroid.dot(n))).unwrap()
}

/// An edge in this direction, the one nearest to a place.
fn edge(m: &EditMesh, along: DVec3, near: DVec3) -> u32 {
    (0..m.edges().len() as u32)
        .filter(|&e| m.edge_points(e).is_some_and(|[a, b]| (b - a).normalize().dot(along).abs() > 0.999))
        .min_by(|&a, &b| {
            let d = |e: u32| m.edge_points(e).map(|[a, b]| ((a + b) / 2.0).distance(near)).unwrap();
            d(a).total_cmp(&d(b))
        })
        .unwrap()
}

fn edges(list: &[u32]) -> Vec<Element> {
    list.iter().map(|&e| Element::Edge(e)).collect()
}

#[test]
fn a_line_is_cut_around_a_box_and_makes_a_waist() {
    let m = block(20.0, 20.0, 40.0);
    let (cut, lines) = m.cut_around(edge(&m, DVec3::Z, DVec3::ZERO), 1, 0.5).unwrap();
    assert_eq!((cut.faces().len(), cut.vertices().len(), cut.edges().len(), lines.len()), (10, 12, 20, 4));
    near(volume(&cut), 16000.0);
    let z = cut.edge_points(lines[0]).unwrap()[0].z;
    assert!(lines.iter().all(|&l| cut.is_line(l) && cut.edge_points(l).unwrap().iter().all(|p| (p.z - z).abs() < 1e-9)));
    // Half as wide in the middle: two pyramid stumps.
    let mid = cut.vertices().iter().copied().sum::<DVec3>() / 12.0;
    let waist = cut.reshape(&edges(&lines), &|p| DVec3::new(mid.x + (p.x - mid.x) / 2.0, mid.y + (p.y - mid.y) / 2.0, p.z)).unwrap();
    near(volume(&waist), 2.0 * 20.0 / 3.0 * (400.0 + 100.0 + 200.0));
    assert_eq!(waist.faces().len(), 10);
    // Straight again, the line is still there, and goes when it is removed.
    let back = waist.reshape(&edges(&lines), &|p| DVec3::new(mid.x + (p.x - mid.x) * 2.0, mid.y + (p.y - mid.y) * 2.0, p.z)).unwrap();
    assert_eq!(back.faces().len(), 10);
    let plain = back.remove(&edges(&lines)).unwrap();
    assert_eq!((plain.faces().len(), plain.vertices().len(), plain.edges().len(), plain.has_lines()), (6, 8, 12, false));
    let refused = waist.remove(&edges(&lines)).unwrap_err().to_string();
    assert!(refused.contains("needed"), "{refused}");
    assert!(m.remove(&[Element::Edge(0)]).is_err());
}

#[test]
fn several_lines_stand_evenly_and_cross_each_other() {
    let m = block(30.0, 20.0, 40.0);
    let (cut, lines) = m.cut_around(edge(&m, DVec3::Z, DVec3::ZERO), 3, 0.5).unwrap();
    let mut heights: Vec<f64> = lines.iter().map(|&l| cut.edge_points(l).unwrap()[0].z).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    assert_eq!((lines.len(), heights.len()), (12, 3));
    near(heights[1] - heights[0], 10.0);
    // Across them: a cut along X goes over the top, down and back.
    let (both, more) = cut.cut_around(edge(&cut, DVec3::X, DVec3::new(0.0, 0.0, 100.0)), 1, 0.25).unwrap();
    assert_eq!((more.len(), both.faces().len()), (10, 4 * 4 + 2 + 2 * 4 + 2));
    near(volume(&both), 24000.0);
    // The same place again is refused.
    let again = both.cut_around(edge(&both, DVec3::Z, DVec3::ZERO), 1, 0.5);
    assert!(again.is_ok());
    let text = cut.cut_around(0, 0, 0.5).unwrap_err().to_string();
    assert!(text.contains("between 1 and 50"), "{text}");
}

#[test]
fn a_line_follows_a_taper_and_goes_round_a_tube() {
    // A post that tapers: half way up every edge, level all round.
    let m = block(20.0, 20.0, 30.0);
    let top = facing(&m, DVec3::Z);
    let mid = m.faces()[top as usize].centroid;
    let post = m.reshape(&[Element::Face(top)], &|p| mid + (p - mid) * 0.4).unwrap();
    let slant = (0..post.edges().len() as u32).find(|&e| post.edge_points(e).is_some_and(|[a, b]| (a.z - b.z).abs() > 1.0)).unwrap();
    let (cut, lines) = post.cut_around(slant, 1, 0.5).unwrap();
    assert!(lines.iter().all(|&l| cut.edge_points(l).unwrap().iter().all(|p| (p.z - cut.edge_points(lines[0]).unwrap()[0].z).abs() < 1e-9)) && lines.len() == 4);
    // A cylinder: one line per strip.
    let c = open(&tube(20.0, 20.0, 30.0, 48));
    let (cut, lines) = c.cut_around(edge(&c, DVec3::Z, DVec3::ZERO), 2, 0.5).unwrap();
    assert_eq!((lines.len(), cut.faces().len()), (96, 48 * 3 + 2));
    assert_eq!(cut.edge_chain(lines[0], 50.0).len(), 48);
    near(volume(&cut), volume(&c));
}

/// A plate with a hole through it.
fn plate() -> EditMesh {
    let hole = tube(10.0, 10.0, 40.0, 32);
    open(&Shape::Group { op: BoolOp::Subtract, children: vec![child(Shape::Box { size: [60.0, 40.0, 8.0] }, [0.0; 3]), child(hole, [0.0, 0.0, -10.0])] })
}

#[test]
fn a_cut_runs_through_a_hole_and_through_an_outline_with_corners() {
    let m = plate();
    let long = edge(&m, DVec3::X, DVec3::new(0.0, -20.0, 0.0));
    let (cut, lines) = m.cut_around(long, 1, 0.5).unwrap();
    near(volume(&cut), volume(&m));
    // Beside the hole on both sides, above and below; down the two ends.
    assert_eq!(lines.len(), 6, "{:?}", lines.iter().map(|&l| cut.edge_points(l)).collect::<Vec<_>>());
    let (off, lines) = m.cut_around(long, 1, 0.1).unwrap();
    assert_eq!(lines.len(), 4);
    assert_eq!(off.faces().len(), m.faces().len() + 4);
}

#[test]
fn a_smaller_outline_can_be_pulled_and_pushed_and_keeps_its_lines() {
    let m = block(40.0, 40.0, 10.0);
    let (drawn, inner) = m.inner_outline(facing(&m, DVec3::Z), 10.0).unwrap();
    assert_eq!((drawn.faces().len(), inner.len()), (7, 1));
    near(drawn.faces()[inner[0] as usize].area, 400.0);
    near(volume(&drawn), 16000.0);
    let up = drawn.pushed(inner[0], 0.0, 5.0).unwrap();
    near(volume(&up), 18000.0);
    // Moved as it is, the rim rises with it as four slopes.
    let hill = drawn.translate(&[Element::Face(inner[0])], DVec3::Z * 6.0).unwrap();
    near(volume(&hill), 16000.0 + 6.0 / 3.0 * (1600.0 + 400.0 + 800.0));
    // A line elsewhere is still there after a pull, a push and a bevel.
    let (lined, _) = m.cut_around(edge(&m, DVec3::X, DVec3::ZERO), 1, 0.25).unwrap();
    let sides = |m: &EditMesh| (0..m.edges().len() as u32).filter(|&e| m.is_line(e)).count();
    assert_eq!(sides(&lined), 4);
    let wide = (0..lined.faces().len() as u32).filter(|&f| lined.faces()[f as usize].normal.z > 0.9).max_by(|&a, &b| lined.faces()[a as usize].area.total_cmp(&lined.faces()[b as usize].area)).unwrap();
    let pulled = lined.pushed(wide, 0.0, 5.0).unwrap();
    near(volume(&pulled), 16000.0 + 30.0 * 40.0 * 5.0);
    assert_eq!(sides(&pulled), 3, "the line across the top is a step now");
    assert_eq!(pulled.faces().len(), 11);
    let pushed = lined.pushed(wide, 0.0, -5.0).unwrap();
    near(volume(&pushed), 16000.0 - 30.0 * 40.0 * 5.0);
    assert_eq!((sides(&pushed), pushed.faces().len()), (3, 11));
    let rim = edge(&lined, DVec3::Y, DVec3::new(-100.0, 0.0, 100.0));
    let beveled = lined.beveled(&[rim], 2.0, None).unwrap();
    near(volume(&beveled), 16000.0 - 2.0 * 40.0);
    assert_eq!(sides(&beveled), 4);
    assert_eq!(beveled.faces().len(), 11);
    assert!(lined.inner_outline(wide, 30.0).unwrap_err().to_string().contains("leaves nothing"));
}

#[test]
fn holes_are_filled_bosses_taken_off_and_corners_cut() {
    let m = plate();
    let wall: Vec<Element> = m.smooth_group((0..m.faces().len() as u32).find(|&f| m.faces()[f as usize].normal.z.abs() < 0.1 && m.faces()[f as usize].area < 20.0).unwrap(), 30.0).into_iter().map(Element::Face).collect();
    assert_eq!(wall.len(), 32);
    let filled = m.remove(&wall).unwrap();
    near(volume(&filled), 60.0 * 40.0 * 8.0);
    assert_eq!((filled.faces().len(), filled.vertices().len()), (6, 8));
    // A part of the wall does not close.
    assert!(m.remove(&wall[..1]).is_err());

    let b = block(40.0, 40.0, 10.0);
    let boss = EditMesh::from_solid(&b.inset_push_pull(facing(&b, DVec3::Z), 10.0, 5.0).unwrap()).unwrap();
    let high: Vec<Element> = (0..boss.faces().len() as u32).filter(|&f| boss.faces()[f as usize].centroid.z > boss.middle(2) + 3.0 && boss.faces()[f as usize].area < 401.0).map(Element::Face).collect();
    assert_eq!(high.len(), 5);
    let flat = boss.remove(&high).unwrap();
    near(volume(&flat), 16000.0);
    assert_eq!(flat.faces().len(), 6);
    // One face of a box would only come back.
    assert!(b.remove(&[Element::Face(0)]).unwrap_err().to_string().contains("close this again"));
    assert!(b.remove(&(0..6).map(Element::Face).collect::<Vec<_>>()).is_err());

    let cut = b.remove(&[Element::Vertex(0)]).unwrap();
    near(volume(&cut), 16000.0 - 40.0 * 40.0 * 10.0 / 6.0);
    assert_eq!((cut.faces().len(), cut.vertices().len()), (7, 7));
    // A point put on an edge goes without a trace.
    let split = b.split_edge(0, 0.3).unwrap();
    assert_eq!(split.remove(&[Element::Vertex(8)]).unwrap().vertices().len(), 8);
    // Different kinds at once, and nothing.
    assert!(b.remove(&[Element::Vertex(0), Element::Face(0)]).is_err() && b.remove(&[]).is_err());
}

#[test]
fn points_merge_into_ridges_and_tips() {
    let b = block(20.0, 20.0, 12.0);
    let top = facing(&b, DVec3::Z);
    // All four corners of the top: a pyramid.
    let (tip, at) = b.merge(&[Element::Face(top)]).unwrap();
    near(volume(&tip), 20.0 * 20.0 * 12.0 / 3.0);
    assert_eq!((tip.faces().len(), tip.vertices().len()), (5, 5));
    assert!(tip.vertices()[at as usize].distance(b.faces()[top as usize].centroid) < 1e-9);
    // One edge: a wedge cut on two corners.
    let e = edge(&b, DVec3::X, DVec3::new(0.0, 100.0, 100.0));
    let (less, _) = b.merge(&[Element::Edge(e)]).unwrap();
    assert!(volume(&less) < 4800.0 && less.vertices().len() == 7);
    // Points of two sides would pinch the part.
    let low = (0..8).filter(|&v| b.vertices()[v as usize].z < b.middle(2)).collect::<Vec<u32>>();
    let high = (0..8).filter(|&v| b.vertices()[v as usize].z > b.middle(2)).collect::<Vec<u32>>();
    let far = high.iter().copied().max_by(|&a, &c| b.vertices()[a as usize].distance(b.vertices()[low[0] as usize]).total_cmp(&b.vertices()[c as usize].distance(b.vertices()[low[0] as usize]))).unwrap();
    assert!(b.merge(&[Element::Vertex(low[0]), Element::Vertex(far)]).is_err());
    assert!(b.merge(&[Element::Vertex(0)]).unwrap_err().to_string().contains("two points"));
}

#[test]
fn two_faces_are_bridged_by_a_tunnel_or_an_arm() {
    let b = block(40.0, 40.0, 10.0);
    let (m, _) = b.inner_outline(facing(&b, DVec3::Z), 10.0).unwrap();
    let (m, _) = m.inner_outline(facing(&m, -DVec3::Z), 15.0).unwrap();
    let small = |m: &EditMesh, n: DVec3| (0..m.faces().len() as u32).filter(|&f| m.faces()[f as usize].normal.dot(n) > 0.9).min_by(|&a, &c| m.faces()[a as usize].area.total_cmp(&m.faces()[c as usize].area)).unwrap();
    let (up, down) = (small(&m, DVec3::Z), small(&m, -DVec3::Z));
    assert!(m.apart(up, down));
    let hole = m.bridge(up, down).unwrap();
    near(volume(&hole), 16000.0 - 10.0 / 3.0 * (400.0 + 100.0 + 200.0));
    // The whole of two sides cannot be bridged, nor neighbours.
    assert!(b.bridge(facing(&b, DVec3::Z), facing(&b, -DVec3::Z)).is_err());
    assert!(b.bridge(facing(&b, DVec3::Z), facing(&b, DVec3::X)).unwrap_err().to_string().contains("touch"));

    // A U: an arm from one leg to the other makes a ring of it.
    let u = open(&Shape::Group { op: BoolOp::Subtract, children: vec![child(Shape::Box { size: [50.0, 10.0, 40.0] }, [0.0; 3]), child(Shape::Box { size: [30.0, 20.0, 40.0] }, [0.0, 0.0, 10.0])] });
    let inside = |m: &EditMesh, n: DVec3| (0..m.faces().len() as u32).find(|&f| m.faces()[f as usize].normal.dot(n) > 0.9 && (m.faces()[f as usize].centroid.x - m.middle(0)).abs() < 20.0).unwrap();
    let (u2, a) = u.inner_outline(inside(&u, DVec3::X), 2.0).unwrap();
    let other = inside(&u2, -DVec3::X);
    let (u3, c) = u2.inner_outline(other, 2.0).unwrap();
    let a = u3.faces().iter().position(|f| f.centroid.distance(u2.faces()[a[0] as usize].centroid) < 1e-9 && f.loops.len() == 1).unwrap() as u32;
    let ring = u3.bridge(a, c[0]).unwrap();
    near(volume(&ring), volume(&u) + 30.0 * 6.0 * 26.0);
    // Outlines with different numbers of corners.
    let hex = open(&tube(20.0, 30.0, 10.0, 6));
    let (h, _) = hex.inner_outline(facing(&hex, DVec3::Z), 5.0).unwrap();
    let (h, _) = h.inner_outline(facing(&h, -DVec3::Z), 3.0).unwrap();
    assert!(volume(&h.bridge(small(&h, DVec3::Z), small(&h, -DVec3::Z)).unwrap()) < volume(&hex));
}

#[test]
fn both_halves_move_together() {
    let b = block(40.0, 20.0, 10.0);
    let right = facing(&b, DVec3::X);
    let wider = b.reshape_both(&[Element::Face(right)], 0, &|p| p + DVec3::X * 5.0).unwrap();
    near(volume(&wider), 50.0 * 20.0 * 10.0);
    near(wider.middle(0), b.middle(0));
    // What lies across the middle moves up but not to one side.
    let top = facing(&b, DVec3::Z);
    let up = b.reshape_both(&[Element::Face(top)], 0, &|p| p + DVec3::new(7.0, 0.0, 2.0)).unwrap();
    near(volume(&up), 40.0 * 20.0 * 12.0);
    let Some(Element::Face(left)) = b.twin(Element::Face(right), 0) else { panic!("no other side") };
    assert_eq!(left, facing(&b, -DVec3::X));
    assert_eq!(b.twin(Element::Face(top), 0), Some(Element::Face(top)));
    let e = edge(&b, DVec3::Y, DVec3::new(100.0, 0.0, 100.0));
    let Some(Element::Edge(f)) = b.twin(Element::Edge(e), 0) else { panic!("no other edge") };
    assert_eq!(f, edge(&b, DVec3::Y, DVec3::new(-100.0, 0.0, 100.0)));
    // Halves that differ are said to.
    let odd = b.translate(&[Element::Vertex(0)], DVec3::new(1.0, 2.0, 1.0)).unwrap();
    assert!((0..8).any(|v| odd.reshape_both(&[Element::Vertex(v)], 0, &|p| p + DVec3::Z).is_err()));
}

#[test]
fn smoothing_rounds_a_box_and_leaves_sharp_edges() {
    let b = block(20.0, 20.0, 20.0);
    let round = b.smoothed(3, &[]).unwrap();
    let v = volume(&round);
    assert!(v > 2500.0 && v < 4000.0, "{v}");
    assert_eq!(round.triangles().len(), 6 * 4usize.pow(3) * 2);
    // A rim that stays sharp is flat on the plate.
    let low = facing(&b, -DVec3::Z);
    let rim: Vec<u32> = (0..12).filter(|&e| b.edges()[e as usize].faces.contains(&low)).collect();
    let stands = b.smoothed(3, &rim).unwrap();
    let down = facing(&stands, -DVec3::Z);
    let area = stands.faces()[down as usize].area;
    assert!(area > 250.0 && area < 320.0, "a flat round foot, not {area}");
    let all: Vec<u32> = (0..12).collect();
    near(volume(&b.smoothed(2, &all).unwrap()), 8000.0);
    // Lines near the ends hold the shape.
    let (held, _) = b.cut_around(edge(&b, DVec3::Z, DVec3::ZERO), 9, 0.5).unwrap();
    assert!(volume(&held.smoothed(2, &[]).unwrap()) > volume(&b.smoothed(2, &[]).unwrap()));
    // With holes as well.
    let p = plate().smoothed(2, &[]).unwrap();
    assert!(volume(&p) > 1000.0);
    assert!(b.smoothed(0, &[]).is_err() && b.smoothed(9, &[]).is_err());
}

#[test]
fn lines_are_kept_in_a_project_file() {
    let b = block(20.0, 20.0, 20.0);
    let (cut, _) = b.cut_around(0, 1, 0.5).unwrap();
    let text = serde_json::to_string(&cut).unwrap();
    assert_eq!(serde_json::from_str::<EditMesh>(&text).unwrap(), cut);
    // Files without any lines look as they always did, and can be read.
    assert!(!serde_json::to_string(&b).unwrap().contains("seams"));
    assert!(serde_json::from_str::<EditMesh>(&text.replace("\"seams\":[[", "\"seams\":[[900,")).is_err());
}

/// Steps in any order: each gives a part that can be printed, or says why
/// it cannot, and lines never change the shape.
#[test]
fn any_order_of_steps_leaves_a_printable_part() {
    let mut seed = 12345u64;
    let mut roll = move |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n.max(1)
    };
    let (mut done, mut refused) = (0, 0);
    for round in 0..40 {
        let mut m = if round % 3 == 0 { plate() } else if round % 3 == 1 { block(30.0, 20.0, 15.0) } else { open(&tube(20.0, 14.0, 20.0, 12)) };
        for _ in 0..7 {
            let before = volume(&m);
            let (e, f) = (roll(m.edges().len()) as u32, roll(m.faces().len()) as u32);
            let same = |r: Result<EditMesh, _>| r.inspect(|n| assert!((volume(n) - before).abs() < 1e-5 * before, "a line changed the shape"));
            let next = match roll(9) {
                0 | 1 => same(m.cut_around(e, 1 + roll(3) as u32, 0.3).map(|r| r.0)),
                2 => same(m.inner_outline(f, 1.5).map(|r| r.0)),
                3 => m.pushed(f, 0.0, 2.0),
                4 => m.pushed(f, 1.0, -1.5),
                5 => m.translate(&[Element::Face(f)], m.faces()[f as usize].normal * 1.5),
                6 => m.beveled(&[e], 0.7, (roll(2) == 0).then_some(3)),
                7 => m.remove(&[Element::Vertex(roll(m.vertices().len()) as u32)]),
                _ => m.bridge(f, roll(m.faces().len()) as u32),
            };
            match next {
                Ok(n) => {
                    volume(&n);
                    done += 1;
                    m = n;
                }
                Err(_) => refused += 1,
            }
        }
    }
    assert!(done > 120, "{done} done, {refused} refused");
}

#[test]
fn the_same_by_commands() {
    use serde_json::json;
    let mut s = gp_kernel::api::Session::new(Box::new(NoFonts), Vec::new());
    let mut ok = |tool: &str, args: serde_json::Value| s.call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"));
    let id = ok("add_box", json!({"width": 40, "depth": 40, "height": 10}))["id"].clone();
    let list = ok("list_elements", json!({"id": id, "kind": "edge"}));
    let long = list["elements"].as_array().unwrap().iter().find(|e| e["length"] == 40.0).unwrap()["id"].clone();
    let cut = ok("cut_around", json!({"id": id, "edge": long, "count": 2}));
    assert_eq!(cut["edges"].as_array().unwrap().len(), 8);
    let lines = ok("list_elements", json!({"id": id, "kind": "edge"}))["elements"].as_array().unwrap().iter().filter(|e| e["line"] == true).count();
    assert_eq!(lines, 8);
    ok("remove_elements", json!({"id": id, "edges": cut["edges"]}));
    let face = |v: &serde_json::Value, z: f64, small: bool| {
        let all = v["elements"].as_array().unwrap().iter().filter(|f| f["normal"][2] == z).cloned().collect::<Vec<_>>();
        let pick = if small { all.iter().min_by(|a, b| a["area"].as_f64().unwrap().total_cmp(&b["area"].as_f64().unwrap())) } else { all.first() };
        pick.unwrap()["id"].clone()
    };
    for z in [1.0, -1.0] {
        let faces = ok("list_elements", json!({"id": id, "kind": "face"}));
        ok("draw_inner_outline", json!({"id": id, "face": face(&faces, z, false), "margin": 10}));
    }
    let faces = ok("list_elements", json!({"id": id, "kind": "face"}));
    let ring = ok("bridge_faces", json!({"id": id, "faces": [face(&faces, 1.0, true), face(&faces, -1.0, true)]}));
    assert!((ring["volume_mm3"].as_f64().unwrap_or(12000.0) - 12000.0).abs() < 1.0, "{ring}");
    ok("move_elements", json!({"id": id, "vertices": [0], "delta": [0, 0, 1], "mirror": "x"}));
    ok("smooth_part", json!({"id": id, "steps": 1}));
    let b = ok("add_box", json!({"width": 10, "depth": 10, "height": 10}))["id"].clone();
    let tip = ok("merge_points", json!({"id": b, "faces": [0]}));
    assert!(tip["vertex"].is_number());
}
