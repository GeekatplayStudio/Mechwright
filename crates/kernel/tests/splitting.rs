//! Splitting a big part: every piece fits the printer, nothing is lost,
//! nothing overlaps, and what joins the pieces has its room.

use gp_kernel::glam::DVec3;
use gp_kernel::mesh::BoolOp;
use gp_kernel::shape::{Fill, Shape, build};
use gp_kernel::splitting::{Join, Made, Split};
use gp_kernel::text::NoFonts;
use gp_kernel::Solid;

fn solid(shape: Shape, fill: Fill) -> Solid {
    build(&shape, &fill, &NoFonts).unwrap()
}

fn boxed(size: [f64; 3]) -> Solid {
    solid(Shape::Box { size }, Fill::Solid)
}

/// A beam, a hollow case, a tall vase, a bracket and a part with two legs.
fn parts() -> Vec<(&'static str, Solid)> {
    let hollow = boxed([420.0, 300.0, 90.0]).boolean(&boxed([408.0, 288.0, 90.0]).translated(DVec3::Z * 5.0), BoolOp::Subtract).unwrap();
    let tube = |r: f64, h: f64| solid(Shape::Cylinder { radius: r, top_radius: r, height: h, segments: 96 }, Fill::Solid);
    let vase = tube(80.0, 420.0).boolean(&tube(72.0, 420.0).translated(DVec3::Z * 8.0), BoolOp::Subtract).unwrap();
    let bracket = boxed([360.0, 40.0, 30.0]).boolean(&boxed([40.0, 40.0, 330.0]).translated(DVec3::new(-160.0, 0.0, 0.0)), BoolOp::Add).unwrap();
    let legs = boxed([300.0, 60.0, 20.0]).translated(DVec3::Z * 200.0).boolean(&boxed([30.0, 60.0, 210.0]).translated(DVec3::X * 120.0), BoolOp::Add).unwrap();
    let legs = legs.boolean(&boxed([30.0, 60.0, 210.0]).translated(DVec3::X * -120.0), BoolOp::Add).unwrap();
    vec![("beam", boxed([500.0, 60.0, 40.0])), ("case", hollow), ("vase", vase), ("bracket", bracket), ("legs", legs)]
}

fn split(join: Join) -> Split {
    Split { room: [220.0, 220.0, 220.0], pieces: [0; 3], join, size: 0.0, magnet: 3.0, gap: 0.1, count: 0, numbers: true }
}

fn overlap(a: &Solid, b: &Solid) -> f64 {
    a.intersection_opt(b).map_or(0.0, |s| s.volume())
}

fn faults(name: &str, whole: &Solid, how: &Split, m: &Made) -> Vec<String> {
    let mut out = Vec::new();
    let mut say = |t: String| out.push(format!("{name}, {:?}: {t}", how.join));
    for b in &m.bits {
        let (lo, hi) = b.solid.bounds();
        let s = hi - lo;
        if s.x > how.room[0] + 0.01 || s.y > how.room[1] + 0.01 || s.z > how.room[2] + 0.01 {
            say(format!("piece {} is {s}", b.number));
        }
        if !b.solid.print_mesh().report().is_printable() || b.solid.pieces().len() != 1 {
            say(format!("piece {} is not one closed solid", b.number));
        }
        if !b.marked {
            say(format!("piece {} has no number", b.number));
        }
    }
    let all: Vec<(String, &Solid)> = m.bits.iter().map(|b| (format!("piece {}", b.number), &b.solid)).chain(m.loose.iter().enumerate().map(|(i, l)| (format!("{} {i}", l.name), &l.solid))).collect();
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            let v = overlap(a.1, b.1);
            if v > 0.001 {
                say(format!("{} and {} share {v:.3} mm³", a.0, b.0));
            }
        }
        let outside = a.1.volume() - overlap(a.1, whole);
        if outside > 0.01 {
            say(format!("{} stands {outside:.3} mm³ out of the part", a.0));
        }
    }
    for l in &m.loose {
        if !l.solid.print_mesh().report().is_printable() || l.solid.pieces().len() != 1 {
            say(format!("a {} is not one closed solid", l.name));
        }
        // Lying down it is lowest across its thinnest side.
        let (lo, hi) = l.solid.transformed(&l.lay).bounds();
        let s = hi - lo;
        if s.z > s.x.min(s.y) + 0.01 {
            say(format!("a {} does not lie down: {s}", l.name));
        }
    }
    for s in &m.seams {
        if s.joints == 0 && how.join != Join::None {
            say(format!("nothing joins {:?} ({:.0} mm² at {})", s.between, s.area, s.at));
        }
    }
    // Every piece is reached from the first.
    let mut reached = vec![1];
    for _ in &m.bits {
        for s in &m.seams {
            let [a, b] = s.between;
            if reached.contains(&a) != reached.contains(&b) {
                reached.push(if reached.contains(&a) { b } else { a });
            }
        }
    }
    if reached.len() != m.bits.len() {
        say(format!("only {} of {} pieces hang together", reached.len(), m.bits.len()));
    }
    out
}

#[test]
fn pieces_fit_the_printer_and_each_other() {
    let parts = parts();
    let mut wrong = Vec::new();
    std::thread::scope(|s| {
        let jobs: Vec<_> = [Join::None, Join::Pins, Join::Pegs, Join::Clips, Join::Dovetail, Join::Magnets]
            .into_iter()
            .map(|join| {
                let parts = &parts;
                s.spawn(move || {
                    let mut wrong = Vec::new();
                    for (name, whole) in parts {
                        let how = split(join);
                        let t = std::time::Instant::now();
                        match how.build(whole) {
                            Ok(m) => {
                                eprintln!("{name} {join:?}: {} pieces, {} loose, {:?}, {:?} ms", m.bits.len(), m.loose.len(), m.used, t.elapsed().as_millis());
                                wrong.extend(faults(name, whole, &how, &m));
                            }
                            Err(e) => wrong.push(format!("{name}, {join:?}: {e}")),
                        }
                    }
                    wrong
                })
            })
            .collect();
        wrong.extend(jobs.into_iter().flat_map(|j| j.join().unwrap()));
    });
    assert!(wrong.is_empty(), "{} faults\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn nothing_is_lost_without_joints() {
    for (name, whole) in parts() {
        let how = Split { numbers: false, ..split(Join::None) };
        let sum: f64 = how.build(&whole).unwrap().bits.iter().map(|b| b.solid.volume()).sum();
        assert!((sum - whole.volume()).abs() < 1e-3 * whole.volume(), "{name}: {sum} of {}", whole.volume());
    }
}

mod commands {
    use gp_kernel::api::Session;
    use gp_kernel::mesh::{BoolOp, Solid};
    use gp_kernel::text::NoFonts;
    use serde_json::{Value, json};

    fn fresh() -> Session {
        Session::new(Box::new(NoFonts), Vec::new())
    }

    fn at(s: &Session, id: u64) -> Solid {
        let p = s.doc.part(id).unwrap();
        gp_kernel::shape::build(&p.shape, &p.fill, &NoFonts).unwrap().transformed(&s.doc.pose(p))
    }

    /// Nothing sits in anything else.
    fn apart(s: &Session) -> bool {
        let all: Vec<_> = s.doc.parts.iter().map(|p| at(s, p.id)).collect();
        (0..all.len()).all(|i| (0..i).all(|j| all[i].boolean(&all[j], BoolOp::Intersect).map_or(0.0, |s| s.volume()) < 0.01))
    }

    fn call(s: &mut Session, tool: &str, args: Value) -> Value {
        s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
    }

    fn long_box(s: &mut Session) -> u64 {
        call(s, "add_box", json!({"width": 300, "depth": 40, "height": 30, "name": "Beam"}))["id"].as_u64().unwrap()
    }

    #[test]
    fn a_part_is_split_laid_out_and_put_together_again() {
        let mut s = fresh();
        let id = long_box(&mut s);
        let r = call(&mut s, "split_model", json!({"part": id, "printer": [180, 180, 180]}));
        assert_eq!(r["pieces"].as_array().unwrap().len(), 2, "{r}");
        assert!(r["bare"].as_array().unwrap().is_empty());
        let ids: Vec<u64> = r["pieces"].as_array().unwrap().iter().map(|p| p["id"].as_u64().unwrap()).collect();
        assert_eq!(ids[0], id, "the part itself becomes piece 1");
        assert!(!r["loose"].as_array().unwrap().is_empty());
        // Laid out: everything stands on the plate, nothing in anything else.
        for p in &s.doc.parts {
            let (lo, hi) = at(&s, p.id).bounds();
            assert!(lo.z.abs() < 1e-6, "{} at {}", p.name, lo.z);
            assert!(hi.x - lo.x < 180.0);
        }
        assert!(apart(&s));
        // Together: as long as before, still with nothing in anything else.
        let t = call(&mut s, "put_together", json!({}));
        assert_eq!(t["together"], json!(true));
        let reach = |s: &Session| ids.iter().map(|i| at(s, *i).bounds()).fold((f64::MAX, f64::MIN), |r, (lo, hi)| (r.0.min(lo.x), r.1.max(hi.x)));
        let (lo, hi) = reach(&s);
        assert!((hi - lo - 300.0).abs() < 1e-6, "{lo} {hi}");
        assert!(apart(&s));
        // And back, and it survives being saved.
        assert_eq!(call(&mut s, "put_together", json!({}))["together"], json!(false));
        assert!(serde_json::to_string(&s.doc).unwrap().contains("\"home\""));
    }

    #[test]
    fn a_turned_part_comes_together_where_it_was() {
        let mut s = fresh();
        let id = long_box(&mut s);
        call(&mut s, "update_part", json!({"id": id, "position": [20, 10, 40], "rotation_deg": [20, 30, 40]}));
        let before = at(&s, id).bounds();
        call(&mut s, "split_model", json!({"part": id, "printer": [150, 150, 150], "join": "dovetail", "assembled": true}));
        let after = s.doc.parts.iter().map(|p| at(&s, p.id).bounds()).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).unwrap();
        assert!((before.0 - after.0).length() < 1e-3 && (before.1 - after.1).length() < 1e-3, "{before:?} {after:?}");
    }

    #[test]
    fn every_joint_has_a_test_piece() {
        for join in ["pins", "pegs", "clips", "dovetail", "magnets"] {
            for size in [0.0, 6.0, 12.0] {
                let mut s = fresh();
                let r = call(&mut s, "add_join_test", json!({"join": join, "size": size}));
                assert_eq!(r["joints_made"][0]["kind"], json!(join), "{join} {size}: {r}");
                assert!(apart(&s), "{join} {size}");
                assert_eq!(r["buy"].as_array().unwrap().is_empty(), join != "magnets");
            }
        }
        assert!(fresh().call("add_join_test", &json!({"join": "none"})).is_err());
    }

    #[test]
    fn a_dovetail_slides_in_from_above() {
        let mut s = fresh();
        let id = long_box(&mut s);
        let r = call(&mut s, "split_model", json!({"part": id, "printer": [180, 180, 180], "join": "dovetail", "assembled": true}));
        let ids: Vec<u64> = r["pieces"].as_array().unwrap().iter().map(|p| p["id"].as_u64().unwrap()).collect();
        let (a, b) = (at(&s, ids[0]), at(&s, ids[1]));
        let free = |z: f64, x: f64| a.boolean(&b.translated(glam::DVec3::new(x, 0.0, z)), BoolOp::Intersect).map_or(0.0, |s| s.volume()) < 0.01;
        let up = [1.0, 5.0, 12.0, 25.0].iter().all(|z| free(*z, 0.0));
        let down = [1.0, 5.0, 12.0, 25.0].iter().all(|z| free(-*z, 0.0));
        assert!(up || down, "it cannot be slid in");
        assert!(!free(0.0, 2.0) && !free(0.0, -2.0), "it holds along the beam");
    }

    #[test]
    fn the_sheet_shows_pieces_where_they_belong() {
        let mut s = fresh();
        let id = long_box(&mut s);
        call(&mut s, "split_model", json!({"part": id, "printer": [120, 120, 120], "join": "pins"}));
        let path = std::env::temp_dir().join(format!("gp-sheet-{}.html", std::process::id()));
        let r = call(&mut s, "assembly_sheet", json!({"path": path, "title": "A <b> & c"}));
        let page = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let marks = page.matches("<circle").count();
        assert!((3..=s.doc.parts.len()).contains(&marks), "{marks} numbers");
        assert!(page.len() < 400_000, "{} bytes", page.len());
        assert!(page.contains("A &lt;b&gt; &amp; c") && !page.contains("<b>"));
        // Three pieces, and the pins share one row.
        assert_eq!(r["kinds"], json!(4), "{r}");
        assert!(s.call("assembly_sheet", &json!({"path": "sheet.txt"})).is_err());
    }
}
