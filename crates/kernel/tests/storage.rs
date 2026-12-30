//! Containers, holders, light channels and storage grids: every one is a
//! single printable solid, and what goes together does not overlap.

use glam::{DMat4, DVec3};
use gp_kernel::api::{Session, container, holder};
use gp_kernel::containers::Mount;
use gp_kernel::examples;
use gp_kernel::grids::{self, Bin};
use gp_kernel::holders;
use gp_kernel::mesh::Solid;
use gp_kernel::text::NoFonts;
use serde_json::{Value, json};

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn sound(s: &Solid, what: &str) {
    let report = s.mesh().report();
    assert!(report.is_printable(), "{what}: {report:?}");
    assert_eq!(s.pieces().len(), 1, "{what} is in pieces");
    assert!(s.bounds().0.z.abs() < 1e-6, "{what} does not stand on the plate");
}

fn overlap(a: &Solid, b: &Solid) -> f64 {
    a.intersection_opt(b).map_or(0.0, |s| s.volume())
}

fn close(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b} within {by}");
}

fn turned(s: &Solid, z: f64) -> Solid {
    s.transformed(&(DMat4::from_translation(DVec3::new(0.0, 0.0, z)) * DMat4::from_rotation_x(std::f64::consts::PI)))
}

const CONTAINERS: [&str; 16] = [
    r#"{}"#,
    r#"{"radius": 0, "columns": 4, "rows": 3}"#,
    r#"{"stack": true, "columns": 2, "scoop": true, "label": true}"#,
    r#"{"front": 18, "scoop": true, "label": true, "mount": "opengrid"}"#,
    r#"{"mount": "keyhole", "columns": 3}"#,
    r#"{"mount": "screws", "height": 12, "depth": 30}"#,
    r#"{"lid": "cap", "rows": 2}"#,
    r#"{"lid": "cap", "wall": 3, "radius": 12}"#,
    r#"{"lid": "slide", "wall": 2, "columns": 2}"#,
    r#"{"lid": "slide", "wall": 2, "radius": 0, "mount": "opengrid"}"#,
    r#"{"shape": "round", "width": 60, "lid": "screw", "height": 50}"#,
    r#"{"shape": "round", "width": 24, "lid": "screw", "height": 22, "wall": 1.2}"#,
    r#"{"shape": "round", "width": 90, "height": 16, "columns": 7, "lid": "cap"}"#,
    r#"{"shape": "round", "width": 70, "height": 100, "stack": true}"#,
    r#"{"shape": "hexagon", "width": 50, "lid": "cap"}"#,
    r#"{"shape": "hexagon", "width": 50, "stack": true}"#,
];

#[test]
fn every_container_prints_and_its_lid_fits() {
    for text in CONTAINERS {
        let args: Value = serde_json::from_str(text).unwrap();
        let c = container(&args).unwrap();
        let made = c.build().unwrap_or_else(|e| panic!("{text}: {e}"));
        sound(&made.body, text);
        assert!(made.inside.iter().all(|v| *v > 0.0));
        let Some((lid, z, over)) = made.lid else { continue };
        sound(&lid, &format!("lid of {text}"));
        let on = if over { turned(&lid, z) } else { lid.translated(DVec3::new(0.0, 0.0, z)) };
        // A cap rests on the rim, so touching is right; overlapping is not.
        assert!(overlap(&made.body, &on) < 0.05, "{text}: the lid overlaps by {}", overlap(&made.body, &on));
        // Lifted straight up it stays, if it screws on or slides.
        let lifted = on.translated(DVec3::new(0.0, 0.0, 1.0));
        let caught = overlap(&made.body, &lifted) > 0.5;
        let holds = matches!(args["lid"].as_str(), Some("screw" | "slide"));
        assert_eq!(caught, holds, "{text}: lifting the lid");
        if args["lid"] == "slide" {
            assert!(overlap(&made.body, &on.translated(DVec3::new(0.0, -30.0, 0.0))) < 1e-3, "{text}: it does not slide out");
        }
    }
}

#[test]
fn a_container_that_stacks_stands_in_the_one_below() {
    for text in CONTAINERS.iter().filter(|t| t.contains("stack")) {
        let c = container(&serde_json::from_str(text).unwrap()).unwrap();
        let body = c.build().unwrap().body;
        // The foot goes in until the slope meets the rim.
        let up = |by: f64| overlap(&body, &body.translated(DVec3::new(0.0, 0.0, c.height - by)));
        assert!(up(2.5) < 1e-3, "{text}: {}", up(2.5));
        assert!(up(2.5 + c.wall + c.gap + 0.5) > 1.0, "{text}: it falls through");
        // And it cannot slide off.
        assert!(overlap(&body, &body.translated(DVec3::new(1.0, 0.0, c.height - 2.4))) > 0.5);
    }
}

#[test]
fn what_cannot_be_made_is_refused_with_a_reason() {
    for text in [
        r#"{"wall": 0.2}"#, r#"{"height": 3}"#, r#"{"columns": 40}"#, r#"{"columns": 25}"#, r#"{"lid": "screw"}"#, r#"{"shape": "round", "lid": "slide"}"#,
        r#"{"lid": "slide", "wall": 1.2}"#, r#"{"stack": true, "lid": "cap"}"#, r#"{"shape": "round", "mount": "screws"}"#, r#"{"mount": "opengrid", "width": 20}"#, r#"{"front": 1}"#, r#"{"radius": 40}"#, r#"{"width": null, "depth": 5}"#, r#"{"shape": "star"}"#,
    ] {
        let args: Value = serde_json::from_str(text).unwrap();
        let e = container(&args).and_then(|c| c.build().map(|_| ())).unwrap_err().to_string();
        assert!(e.len() > 12, "{text}: {e}");
    }
}

const HOLDERS: [&str; 20] = [
    r#"{"kind": "hook"}"#,
    r#"{"kind": "hook", "size": 40, "mount": "opengrid"}"#,
    r#"{"kind": "hook", "size": 12, "thickness": 4, "mount": "screws"}"#,
    r#"{"kind": "pegs"}"#,
    r#"{"kind": "pegs", "count": 2, "gap": 32, "reach": 70, "mount": "opengrid"}"#,
    r#"{"kind": "pegs", "count": 6, "gap": 12, "lip": 0, "mount": "keyhole"}"#,
    r#"{"kind": "rack", "mount": "opengrid"}"#,
    r#"{"kind": "rack", "size": 8, "count": 8, "slot": 5, "mount": "screws"}"#,
    r#"{"kind": "rack", "size": 14, "count": 4, "rows": 2, "mount": "keyhole"}"#,
    r#"{"kind": "pockets", "cell": "aa", "rows": 2}"#,
    r#"{"kind": "pockets", "size": 6.35, "pocket": "hex", "depth": 12, "count": 10, "rows": 2, "mount": "opengrid"}"#,
    r#"{"kind": "ring", "size": 60, "ledge": 4, "mount": "opengrid"}"#,
    r#"{"kind": "ring", "size": 25, "mouth": 21, "mount": "screws"}"#,
    r#"{"kind": "ring", "size": 8, "height": 60}"#,
    r#"{"kind": "cradle", "mount": "opengrid"}"#,
    r#"{"kind": "cradle", "width": 60, "depth": 12, "height": 40, "border": 5, "cable": 14, "mount": "keyhole"}"#,
    r#"{"kind": "cradle", "width": 10, "depth": 6, "height": 12, "mount": "opengrid"}"#,
    r#"{"kind": "housing"}"#,
    r#"{"kind": "housing", "size": 40, "depth": 30}"#,
    r#"{"kind": "spool", "size": 30}"#,
];

#[test]
fn every_holder_prints() {
    for text in HOLDERS {
        let (solid, _) = holder(&serde_json::from_str(text).unwrap()).unwrap_or_else(|e| panic!("{text}: {e}"));
        sound(&solid, text);
    }
    for (corner, screws) in [(false, false), (false, true), (true, false)] {
        for strip in [8.0, 12.0] {
            let (body, cover) = holders::light_channel(strip, 100.0, corner, screws, 0.2).unwrap();
            sound(&body, "channel");
            sound(&cover, "cover");
            if !corner {
                // The cover lies in its groove, 0.2 mm free above and below.
                let z = body.bounds().1.z - 1.0 - 0.2 - 1.2;
                assert!(overlap(&body, &cover.translated(DVec3::new(0.0, 0.0, z))) < 1e-6);
                assert!(overlap(&body, &cover.translated(DVec3::new(0.0, 0.0, z + 1.0))) > 1.0, "it would fall out");
            }
        }
    }
    for text in [r#"{"kind": "hook", "size": 1}"#, r#"{"kind": "rack", "slot": 5, "rows": 2}"#, r#"{"kind": "housing", "mount": "screws"}"#, r#"{"kind": "spool", "mount": "screws"}"#, r#"{"kind": "pegs", "count": 0}"#, r#"{"kind": "shelf"}"#, r#"{"kind": "cradle", "border": 60}"#] {
        assert!(holder(&serde_json::from_str(text).unwrap()).is_err(), "{text}");
    }
}

/// Batteries and bits go in, and do not fall through.
#[test]
fn a_battery_stands_in_its_pocket() {
    let (h, _) = holder(&json!({"kind": "pockets", "cell": "aa", "count": 1})).unwrap();
    let mut s = session();
    let made = s.call("add_cylinder", &json!({"diameter": 14.5, "height": 50.5})).unwrap();
    let part = s.doc.part(made["id"].as_u64().unwrap()).unwrap();
    let cell = gp_kernel::shape::build(&part.shape, &part.fill, &NoFonts).unwrap();
    assert!(overlap(&h, &cell.translated(DVec3::new(0.0, 0.0, 2.01))) < 1e-6);
    assert!(overlap(&h, &cell.translated(DVec3::new(0.0, 0.0, 1.0))) > 1.0);
}

#[test]
fn a_snap_goes_into_a_board_and_carries_a_holder() {
    let snap = grids::opengrid_snap(true).unwrap();
    sound(&snap, "snap");
    sound(&grids::opengrid_snap(false).unwrap(), "plain snap");
    for (lite, thick) in [(false, grids::OPENGRID_FULL), (true, grids::OPENGRID_LITE)] {
        for screws in [false, true] {
            let board = grids::opengrid_board(3, 3, lite, screws).unwrap();
            sound(&board, "board");
            let (lo, hi) = board.bounds();
            close(hi.x - lo.x, 84.0, 1e-6);
            close(hi.z, thick, 1e-6);
            // Its front face lies level with that of the board. The nubs are
            // behind the lip then, clear of everything.
            let seated = snap.translated(DVec3::new(0.0, 0.0, thick - grids::SNAP));
            assert!(overlap(&board, &seated) < 0.05, "lite {lite}: {}", overlap(&board, &seated));
            // Pulled out, the nubs meet the lip.
            assert!(overlap(&board, &seated.translated(DVec3::new(0.0, 0.0, 0.9))) > 0.3, "nothing holds it");
        }
    }
    // The head in the slot of a back: the wall is at Y = 0, the head points
    // away from it.
    let back = Mount::OpenGrid.cutter(60.0, 60.0).unwrap().unwrap();
    let back = Solid::from_mesh(&{
        let block = gp_kernel::shape::build(&gp_kernel::shape::Shape::Box { size: [60.0, 6.5, 60.0] }, &gp_kernel::shape::Fill::Solid, &NoFonts).unwrap().translated(DVec3::new(0.0, -3.25, 0.0));
        gp_kernel::containers::cut(&block, &back).unwrap().mesh()
    }).unwrap();
    let out = DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2);
    let head = snap.translated(DVec3::new(0.0, 0.0, -grids::SNAP)).transformed(&out);
    for x in [-14.0, 14.0] {
        let hung = head.translated(DVec3::new(x, 0.0, 47.0));
        assert!(overlap(&back, &hung) < 1e-3, "the head does not fit: {}", overlap(&back, &hung));
        assert!(overlap(&back, &hung.translated(DVec3::new(0.0, 0.0, -30.0))) < 1e-3, "it does not slide");
        assert!(overlap(&back, &hung.translated(DVec3::new(0.0, 1.0, 0.0))) > 5.0, "it would come off");
        assert!(overlap(&back, &hung.translated(DVec3::new(0.0, 0.0, 1.0))) > 5.0, "it would slide through");
    }
}

/// Two boards and the piece between them.
#[test]
fn the_joiner_holds_two_boards_together() {
    let joiner = grids::opengrid_joiner().unwrap();
    sound(&joiner, "joiner");
    let board = grids::opengrid_board(2, 2, false, true).unwrap();
    let left = board.translated(DVec3::new(-28.0, 0.0, 0.0));
    let put = joiner.translated(DVec3::new(0.0, 0.0, 2.3));
    assert!(overlap(&left, &put) < 1e-6);
    assert!(overlap(&left, &put.translated(DVec3::new(1.0, 0.0, 0.0))) > 0.05, "it would pull out");
}

#[test]
fn bins_stand_in_the_plate_and_on_each_other() {
    let usual = Bin { columns: 2, rows: 1, units: 6, wall: 1.2, across: 1, along: 1, lip: true, label: false, scoop: false, magnets: false };
    let plate = grids::gridfinity_plate(2, 1, false).unwrap();
    sound(&plate, "plate");
    close(plate.bounds().1.x * 2.0, 84.0, 1e-6);
    let floored = grids::gridfinity_plate(2, 1, true).unwrap();
    sound(&floored, "plate with magnets");
    let (bin, _) = usual.build().unwrap();
    sound(&bin, "bin");
    let (lo, hi) = bin.bounds();
    close(hi.x - lo.x, 83.5, 1e-6);
    close(hi.y - lo.y, 41.5, 1e-6);
    close(hi.z, 42.0 + 4.05, 1e-6);
    assert!(overlap(&plate, &bin.translated(DVec3::new(0.0, 0.0, 0.05))) < 1e-3);
    assert!(overlap(&plate, &bin.translated(DVec3::new(1.0, 0.0, 0.05))) > 1.0, "it would slide about");
    assert!(overlap(&floored, &bin.translated(DVec3::new(0.0, 0.0, 3.45))) < 1e-3);
    assert!(overlap(&bin, &bin.translated(DVec3::new(0.0, 0.0, 42.0))) < 1e-3, "{}", overlap(&bin, &bin.translated(DVec3::new(0.0, 0.0, 42.0))));
    assert!(overlap(&bin, &bin.translated(DVec3::new(1.0, 0.0, 42.0))) > 0.5);
    for b in [
        Bin { across: 3, label: true, scoop: true, magnets: true, ..usual.clone() },
        Bin { units: 2, columns: 1, ..usual.clone() },
        Bin { units: 3, rows: 3, along: 4, wall: 2.6, ..usual.clone() },
        Bin { lip: false, across: 5, ..usual.clone() },
    ] {
        sound(&b.build().unwrap().0, &format!("{b:?}"));
    }
    assert!(Bin { units: 1, ..usual.clone() }.build().is_err());
    assert!(Bin { across: 12, ..usual }.build().is_err());
}

#[test]
fn the_commands_add_named_parts_and_lids_follow_the_printer() {
    let mut s = session();
    let made = s.call("add_container", &json!({"shape": "round", "width": 50, "lid": "screw", "fit": "slide", "name": "Jar"})).unwrap();
    assert_eq!(made["parts"][0]["name"], "Jar");
    assert_eq!(made["parts"][1]["name"], "Lid");
    let report = s.call("fit_report", &json!({})).unwrap();
    assert!(report.to_string().contains("\"lid\""), "{report}");
    // Another material, another gap: both are made anew.
    let was = s.doc.parts.clone();
    s.call("apply_fits", &json!({"material": "tpu-95a", "nozzle": 0.6})).unwrap();
    assert!(s.doc.parts.iter().zip(&was).any(|(a, b)| a.shape != b.shape), "nothing changed");
    // An open tray has nothing that fits into it.
    let mut s = session();
    s.call("add_container", &json!({"fit": "slide"})).unwrap();
    assert_eq!(s.doc.parts[0].fits.len(), 0);
    for (tool, args, parts) in [("add_grid_board", json!({"joiner": true}), 2), ("add_grid_snap", json!({"count": 4}), 4), ("add_grid_bin", json!({}), 1), ("add_light_channel", json!({}), 2), ("add_holder", json!({"kind": "hook"}), 1)] {
        let made = s.call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"));
        assert_eq!(made["parts"].as_array().unwrap().len(), parts, "{tool}");
    }
}

#[test]
fn every_example_says_what_shows_that_it_was_printed() {
    let all = examples::library();
    assert!(all.len() >= 60, "{}", all.len());
    for (i, e) in all.iter().enumerate() {
        assert!(!e.name.is_empty() && !e.about.is_empty() && !e.about_ru.is_empty(), "{}", e.name);
        assert!(e.evidence.len() > 20 && e.evidence_ru.len() > 20, "{}", e.name);
        for url in [&e.url, &e.evidence_url] {
            assert!(url.starts_with("https://") || url.starts_with("http://"), "{url}");
            assert!(!url.contains([' ', '"', '<']), "{url}");
        }
        assert!(all[..i].iter().all(|o| o.url != e.url), "{} twice", e.name);
    }
    for (word, name) in [("clock", "32 Day Clock - Easy Build"), ("часы", "Marble Clock"), ("tourbillon", "3D Printed Tourbillon Watch/Clock"), ("car differential", "Lizard RC Race Car"), ("OpenGrid", "openGrid")] {
        assert!(examples::search(word).iter().any(|e| e.name == name), "{word}");
    }
    let mut s = session();
    let found = s.call("list_examples", &json!({"category": "vehicles", "proof": "others"})).unwrap();
    assert!(found["count"].as_u64().unwrap() >= 2, "{found}");
    assert!(s.doc.parts.is_empty());
}
