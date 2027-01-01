use std::collections::HashSet;

use gp_kernel::Solid;
use gp_kernel::devices::{
    self, Accuracy, ComponentKind, Device, EMBEDDED, EnclosureOptions, Exit, LidStyle, PostStyle,
    Side, device_solid, enclosure, fit_into, posts_and_cutouts,
};
use gp_kernel::glam::DVec3;
use gp_kernel::mesh::BoolOp;
use gp_kernel::shape::{Fill, Shape, build};
use gp_kernel::text::NoFonts;

fn dev(id: &str) -> &'static Device {
    devices::find(id).unwrap_or_else(|| panic!("{id} is in the library"))
}

fn printable(s: &Solid) -> bool {
    let r = s.mesh().report();
    r.is_printable() && (r.volume - s.volume()).abs() < 1e-6 * r.volume.max(1.0)
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// Hole centres sorted, for comparing with a known pattern.
fn holes(d: &Device) -> Vec<(f64, f64)> {
    let mut v: Vec<(f64, f64)> = d.holes.iter().map(|h| (h.x, h.y)).collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v
}

fn assert_pattern(d: &Device, expected: &[(f64, f64)], tol: f64) {
    let mut want = expected.to_vec();
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let got = holes(d);
    assert_eq!(got.len(), want.len(), "{}: hole count", d.id);
    for (g, w) in got.iter().zip(&want) {
        assert!(close(g.0, w.0, tol) && close(g.1, w.1, tol), "{}: hole {g:?} should be {w:?}", d.id);
    }
}

#[test]
fn embedded_data_is_complete_and_valid() {
    let mut ids = HashSet::new();
    for (stem, text) in EMBEDDED {
        let list = devices::parse(text).unwrap_or_else(|e| panic!("{stem}.json: {e}"));
        assert_eq!(list.len(), 1, "{stem}.json holds one device");
        let d = &list[0];
        assert_eq!(&d.id, stem, "the id matches the file name");
        assert!(ids.insert(d.id.clone()), "{stem}: id used twice");
        let problems = devices::validate(d);
        assert!(problems.is_empty(), "{stem}: {problems:?}");
        assert!(d.source.starts_with("https://") || d.source.starts_with("http://"), "{stem}: source URL");
        assert!(!d.name.is_empty() && !d.maker.is_empty(), "{stem}: name and maker");
        // Anything not straight from a maker's drawing has to say what is uncertain.
        if d.accuracy != Accuracy::OfficialDrawing {
            assert!(d.notes.len() > 20, "{stem}: notes must explain the accuracy");
        }
    }
    assert_eq!(devices::library().len(), EMBEDDED.len(), "every embedded device is usable");
    assert!(EMBEDDED.len() >= 25);

    // Every file in the data folder is compiled in.
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/devices");
    let on_disk: HashSet<String> = std::fs::read_dir(&folder)
        .expect("data folder")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    let embedded: HashSet<String> = EMBEDDED.iter().map(|(s, _)| s.to_string()).collect();
    assert_eq!(on_disk, embedded, "data folder and embedded list differ");

    // The same files load from a folder at run time.
    let (loaded, problems) = devices::load_folder(&folder);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(loaded.len(), EMBEDDED.len());
}

#[test]
fn holes_and_components_lie_where_the_outline_allows() {
    for d in devices::library() {
        let b = &d.board;
        for h in &d.holes {
            let r = h.diameter / 2.0;
            assert!(
                h.x - r >= -0.05 && h.y - r >= -0.05 && h.x + r <= b.width + 0.05 && h.y + r <= b.depth + 0.05,
                "{}: hole at {}, {} leaves the outline",
                d.id, h.x, h.y
            );
        }
        for c in &d.components {
            let p = c.protrusion(b);
            let out = p.iter().copied().fold(0.0, f64::max);
            assert!(close(out, c.overhang, 0.05), "{}: {} overhang {} vs {}", d.id, c.name, out, c.overhang);
            assert!(p.iter().filter(|v| **v > 0.05).count() <= 1, "{}: {} leaves two edges", d.id, c.name);
            // Nothing sticks out further than a plug-in connector plausibly does.
            assert!(c.overhang <= 8.0, "{}: {} overhang {} is not believable", d.id, c.name, c.overhang);
        }
    }
}

#[test]
fn well_known_official_numbers() {
    // Raspberry Pi 4 Model B mechanical drawing: 85 x 56 mm, four 2.7 mm
    // holes on a 58 x 49 mm rectangle, 3.5 mm from the edges.
    let pi_pattern = [(3.5, 3.5), (61.5, 3.5), (3.5, 52.5), (61.5, 52.5)];
    for id in ["raspberry-pi-4b", "raspberry-pi-5", "raspberry-pi-3b-plus"] {
        let d = dev(id);
        assert_eq!((d.board.width, d.board.depth), (85.0, 56.0), "{id}");
        assert_pattern(d, &pi_pattern, 1e-9);
        assert!(d.holes.iter().all(|h| (2.7..=2.75).contains(&h.diameter)), "{id}: M2.5 holes");
        assert_eq!(d.accuracy, Accuracy::OfficialDrawing);
    }
    let pi4 = dev("raspberry-pi-4b");
    let usb_c = pi4.components.iter().find(|c| c.kind == ComponentKind::UsbC).expect("USB-C");
    assert!(close(usb_c.x + usb_c.w / 2.0, 11.2, 0.05), "USB-C centre line is 11.2 mm from the corner");
    assert_eq!(usb_c.exits, Exit::MinusY);

    // Raspberry Pi Zero: 65 x 30 mm, holes 3.5 mm from the edges.
    for id in ["raspberry-pi-zero-2w", "raspberry-pi-zero-w"] {
        let d = dev(id);
        assert_eq!((d.board.width, d.board.depth), (65.0, 30.0));
        assert_pattern(d, &[(3.5, 3.5), (61.5, 3.5), (3.5, 26.5), (61.5, 26.5)], 1e-9);
    }

    // Raspberry Pi Pico datasheet: 21 x 51 x 1 mm, four 2.1 mm holes,
    // 11.4 mm apart across the board and 2 mm from each end. Stored upright
    // as in the datasheet, USB at +y.
    for id in ["raspberry-pi-pico", "raspberry-pi-pico-w", "raspberry-pi-pico-2"] {
        let d = dev(id);
        assert_eq!((d.board.width, d.board.depth, d.board.thickness), (21.0, 51.0, 1.0), "{id}");
        assert_pattern(d, &[(4.8, 2.0), (16.2, 2.0), (4.8, 49.0), (16.2, 49.0)], 1e-9);
        assert!(d.holes.iter().all(|h| h.diameter == 2.1));
        let usb = d.components.iter().find(|c| c.kind == ComponentKind::UsbMicro).expect("USB");
        assert_eq!(usb.exits, Exit::PlusY);
        assert!(close(usb.overhang, 1.3, 1e-9), "the Pico's USB socket overhangs by 1.3 mm");
    }

    // Arduino Uno R3: 2.7 x 2.1 inch, holes on the classic 50 mil grid at
    // (550, 100), (600, 2000), (2600, 300), (2600, 1400) mil, 3.2 mm.
    let uno = [(13.97, 2.54), (15.24, 50.8), (66.04, 7.62), (66.04, 35.56)];
    for id in ["arduino-uno-r3", "arduino-uno-r4-minima", "arduino-uno-r4-wifi", "arduino-leonardo"] {
        let d = dev(id);
        assert!(close(d.board.width, 68.58, 0.05) && close(d.board.depth, 53.34, 0.05), "{id}");
        assert_pattern(d, &uno, 0.05);
        assert!(d.holes.iter().all(|h| close(h.diameter, 3.2, 0.05)), "{id}");
    }
    // The Mega shares the Uno's four holes and adds two.
    let mega = dev("arduino-mega-2560-r3");
    assert!(close(mega.board.width, 101.6, 0.05) && close(mega.board.depth, 53.34, 0.05));
    let mut mega_pattern = uno.to_vec();
    mega_pattern.extend([(90.17, 50.8), (96.52, 2.54)]);
    assert_pattern(mega, &mega_pattern, 0.05);

    // Feather: 2.0 x 0.9 inch.
    let feather = dev("adafruit-feather-huzzah32");
    assert!(close(feather.board.width, 50.8, 1e-6) && close(feather.board.depth, 22.86, 1e-6));

    // NEMA 17: M3 holes on a 31 mm square, centred on the 42.3 mm face.
    let nema = dev("nema17-face");
    let h = holes(nema);
    assert!(close(h[3].0 - h[0].0, 31.0, 0.02) && close(h[3].1 - h[0].1, 31.0, 0.02));
    assert!(close(h[0].0 + h[3].0, nema.board.width, 1e-6));
}

/// Everything the task asks of one device with one set of options. Returns
/// what went wrong instead of stopping, so one run shows every problem.
fn check_case(d: &Device, opts: &EnclosureOptions, label: &str) -> Vec<String> {
    let mut bad = Vec::new();
    let mut fail = |s: String| bad.push(format!("{} [{label}]: {s}", d.id));
    let model = match device_solid(d) {
        Ok(m) => m,
        Err(e) => return vec![format!("{}: device_solid: {e}", d.id)],
    };
    if !printable(&model) {
        fail("stand-in model is not printable".into());
    }
    let case = match enclosure(d, opts) {
        Ok(c) => c,
        Err(e) => {
            fail(format!("enclosure: {e}"));
            return bad;
        }
    };
    let want_parts = if opts.lid == LidStyle::None { 1 } else { 2 };
    if case.parts.len() < want_parts || !opts.caps && case.parts.len() > want_parts || case.parts[0].name != "base" {
        fail(format!("expected {want_parts} parts starting with the base"));
        return bad;
    }
    let seated = model.transformed(&case.board.matrix());
    let floor = opts.floor;
    for part in &case.parts {
        if !printable(&part.solid) {
            fail(format!("{} is not printable", part.name));
        }
        let (lo, _) = part.solid.bounds();
        if !close(lo.z, 0.0, 1e-6) {
            fail(format!("{} does not rest on the plate (z = {})", part.name, lo.z));
        }
        let placed = part.assembled();
        if let Some(overlap) = placed.intersection_opt(&seated)
            && overlap.volume() > 0.02 {
                fail(format!("board overlaps the {} by {:.3} mm3", part.name, overlap.volume()));
            }
    }
    let base = &case.parts[0].solid;
    let (blo, bhi) = base.bounds();
    let lid = case.parts.get(1).map(|p| p.assembled());
    if let Some(l) = &lid {
        let (llo, _) = l.bounds();
        if !close(llo.z, bhi.z, 1e-6) && opts.lid == LidStyle::Flat {
            fail(format!("flat lid sits at {} but the walls end at {}", llo.z, bhi.z));
        }
    }

    // Posts sit under the holes.
    let b = &d.board;
    let at = case.board.pos;
    if case.layout.posts.len() != d.holes.len() {
        fail("one post per mounting hole".into());
    }
    for (h, p) in d.holes.iter().zip(&case.layout.posts) {
        let (hx, hy) = (at[0] + h.x, at[1] + h.y);
        if (p.x - hx).hypot(p.y - hy) > 0.05 {
            fail(format!("post at {}, {} is off its hole at {hx}, {hy}", p.x, p.y));
        }
        let top = floor + p.height;
        if !close(top, at[2], 1e-9) {
            fail("post top is not where the board rests".into());
        }
        // Probe the ring of the post: straight down from above it must be hit at its top.
        let inner = p.hole_diameter.max(p.peg_diameter) / 2.0;
        let ring = (inner + p.outer_diameter / 2.0) / 2.0;
        let trimmed = case.layout.warnings.iter().any(|w| w.contains("cut back"));
        let (mut probes, mut hits) = (0, 0);
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let (x, y) = (hx + dx * ring, hy + dy * ring);
            // Skip probes that land on a wall instead of in the cavity.
            if x.abs() > case.inner[0] / 2.0 - 0.3 || y.abs() > case.inner[1] / 2.0 - 0.3 {
                continue;
            }
            probes += 1;
            match base.ray_cast(DVec3::new(x, y, bhi.z + 5.0), DVec3::new(x, y, -5.0)) {
                Some((hit, _)) if close(hit.z, top, 1e-6) => hits += 1,
                // A post cut back for a part under the board is missing on that side.
                _ if trimmed => {}
                other => fail(format!("no post top under the hole at {hx:.2}, {hy:.2}: {other:?}")),
            }
        }
        if probes == 0 || hits == 0 {
            fail(format!("nothing carries the board at the hole at {hx:.2}, {hy:.2}"));
        }
        // The middle is a screw hole (or carries a peg).
        let centre = base.ray_cast(DVec3::new(hx, hy, bhi.z + 5.0), DVec3::new(hx, hy, -5.0));
        match p.style {
            PostStyle::PilotHole => {
                if !centre.is_some_and(|(hit, _)| hit.z < top - 1.0) {
                    fail(format!("pilot hole missing at {hx:.2}, {hy:.2}: {centre:?}"));
                }
            }
            PostStyle::ThroughHoleForBolt => {
                if centre.is_some() {
                    fail(format!("bolt hole at {hx:.2}, {hy:.2} is blocked"));
                }
            }
            PostStyle::PegSnap => {
                // The peg ends inside the hole when a part lies over it, above the board otherwise.
                if !centre.is_some_and(|(hit, _)| hit.z > top + b.thickness / 2.0) {
                    fail(format!("peg missing at {hx:.2}, {hy:.2}: {centre:?}"));
                }
            }
        }
    }

    // Every connector that exits sideways has an opening in front of it, and
    // everything that exits upward has one in the lid.
    let opened = |k: ComponentKind| opts.cutouts.as_ref().is_none_or(|kinds| kinds.contains(&k));
    for c in d.components.iter().filter(|c| c.exits != Exit::None && opened(c.kind)) {
        let z = match c.side {
            Side::Top => b.thickness + c.z + c.h / 2.0,
            Side::Bottom => -c.z - c.h / 2.0,
        };
        let from = DVec3::new(at[0] + c.x + c.w / 2.0, at[1] + c.y + c.d / 2.0, at[2] + z);
        let far = 60.0 + b.width.max(b.depth);
        let dir = match c.exits {
            Exit::PlusX => DVec3::X,
            Exit::MinusX => -DVec3::X,
            Exit::PlusY => DVec3::Y,
            Exit::MinusY => -DVec3::Y,
            Exit::Up => DVec3::Z,
            Exit::None => continue,
        };
        if c.exits == Exit::Up {
            let Some(l) = &lid else { continue };
            let a = c.active.unwrap_or(devices::Area { x: c.x, y: c.y, w: c.w, d: c.d });
            let from = DVec3::new(at[0] + a.x + a.w / 2.0, at[1] + a.y + a.d / 2.0, from.z);
            if let Some((hit, _)) = l.ray_cast(from, from + dir * far) {
                fail(format!("lid is closed above \"{}\" (hit at z {:.2})", c.name, hit.z));
            }
            continue;
        }
        if let Some((hit, _)) = base.ray_cast(from, from + dir * far) {
            fail(format!("wall is closed in front of \"{}\" (hit at {hit:.2})", c.name));
        }
        if let Some(l) = &lid
            && l.ray_cast(from, from + dir * far).is_some() {
                fail(format!("lid rim blocks \"{}\"", c.name));
            }
        // The opening is no bigger than asked: just outside it the wall is
        // there. One for a plug is larger, and has tests of its own.
        if opts.plug_room {
            continue;
        }
        let m = opts.cutout_margin + 0.6;
        let beside = match c.exits {
            Exit::PlusX | Exit::MinusX => DVec3::new(0.0, c.d / 2.0 + m, 0.0),
            _ => DVec3::new(c.w / 2.0 + m, 0.0, 0.0),
        };
        let start = from + beside;
        let inside_cavity = start.x.abs() < case.inner[0] / 2.0 && start.y.abs() < case.inner[1] / 2.0;
        let sideways_free = d.components.iter().any(|o| {
            // Another opening may adjoin this one; only test a clear stretch.
            !std::ptr::eq(o, c) && o.exits == c.exits
        });
        if inside_cavity && !sideways_free && base.ray_cast(start, start + dir * far).is_none() {
            fail(format!("opening for \"{}\" is wider than its margin", c.name));
        }
    }
    let _ = blo;
    bad
}

#[test]
fn every_device_gets_a_printable_case_with_posts_and_openings() {
    let mut problems = Vec::new();
    for d in devices::library() {
        problems.extend(check_case(d, &EnclosureOptions::default(), "default"));
        problems.extend(check_case(d, &EnclosureOptions { plug_room: false, ..Default::default() }, "as the connectors"));
    }
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.join("\n"));
}

#[test]
fn every_device_builds_with_other_post_and_lid_styles() {
    let bolted = EnclosureOptions {
        post_style: PostStyle::ThroughHoleForBolt,
        lid: LidStyle::Flat,
        lid_screws: true,
        vents: true,
        corner_radius: 4.0,
        ..Default::default()
    };
    let pegged = EnclosureOptions {
        post_style: PostStyle::PegSnap,
        lid: LidStyle::None,
        vents: true,
        wall: 1.2,
        floor: 1.2,
        corner_radius: 0.0,
        ..Default::default()
    };
    let screwed_lip = EnclosureOptions { lid_screws: true, vents: true, clearance: 0.3, ..Default::default() };
    let mut problems = Vec::new();
    for d in devices::library() {
        problems.extend(check_case(d, &bolted, "bolted, flat lid"));
        problems.extend(check_case(d, &pegged, "pegs, no lid"));
        problems.extend(check_case(d, &screwed_lip, "lipped lid with screws"));
    }
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.join("\n"));
}

/// Every cap and light pipe of a case: where it is, it touches nothing, it
/// cannot fall out, and a cap that is pressed meets its button.
fn check_caps(d: &Device, opts: &EnclosureOptions, label: &str) -> (usize, usize, Vec<String>) {
    let mut bad = Vec::new();
    let case = enclosure(d, opts).unwrap();
    let board = device_solid(d).unwrap().transformed(&case.board.matrix());
    let placed: Vec<Solid> = case.parts.iter().map(|p| p.assembled()).collect();
    let (_, lid_top) = placed[1].bounds();
    let shared = |a: &Solid, b: &Solid| a.intersection_opt(b).map_or(0.0, |o| o.volume());
    for (i, cap) in placed.iter().enumerate().skip(2) {
        let name = &case.parts[i].name;
        let mut fail = |s: String| bad.push(format!("{} [{label}] {name}: {s}", d.id));
        for (j, other) in placed.iter().enumerate().filter(|o| o.0 != i) {
            if shared(cap, other) > 1e-4 {
                fail(format!("is {:.3} mm3 inside {}", shared(cap, other), case.parts[j].name));
            }
        }
        if shared(cap, &board) > 1e-4 {
            fail("is inside the board".into());
        }
        let (lo, hi) = cap.bounds();
        let light = name.starts_with("light pipe");
        if !close(hi.z - lid_top.z, if light { 0.0 } else { 1.0 }, 1e-6) {
            fail(format!("ends {} over the lid", hi.z - lid_top.z));
        }
        if shared(&cap.translated(DVec3::Z * 0.5), &placed[1]) < 0.3 {
            fail("is not held by the lid".into());
        }
        if !light && shared(&cap.translated(-DVec3::Z * 0.4), &board) < 0.1 {
            fail("does not press its button".into());
        }
        // Whoever stands beside it is not touched either when it is pressed.
        if !light {
            let down = cap.translated(-DVec3::Z * 0.4);
            let (a, b) = down.bounds();
            let touched = d.components.iter().filter(|c| {
                let at = case.board.pos;
                let high = at[2] + d.board.thickness + c.z + c.h;
                c.side == Side::Top && high > a.z + 1e-6 && at[0] + c.x < b.x && at[0] + c.x + c.w > a.x && at[1] + c.y < b.y && at[1] + c.y + c.d > a.y
            }).count();
            let hit = shared(&down, &board);
            let own = d.components.iter().find(|c| name.ends_with(&c.name)).unwrap();
            if touched > 1 && hit > 0.2 * own.w * own.d + 1e-6 + 0.2 * 9.0 {
                fail(format!("presses more than its button: {hit:.2} mm3"));
            }
        }
        if lo.z < 0.0 {
            fail("starts below the floor".into());
        }
    }
    let wanted = d.components.iter().filter(|c| c.exits == Exit::Up && matches!(c.kind, ComponentKind::Button | ComponentKind::Led)).count();
    let plain = case.layout.warnings.iter().filter(|w| w.contains("keeps a plain opening")).count();
    if placed.len() - 2 + plain != wanted {
        bad.push(format!("{} [{label}]: {} caps and {plain} plain openings for {wanted}", d.id, placed.len() - 2));
    }
    (placed.len() - 2, plain, bad)
}

#[test]
fn buttons_get_caps_and_lamps_light_pipes_wherever_there_is_room() {
    let kinds = [
        (EnclosureOptions { caps: true, ..Default::default() }, "lipped"),
        (EnclosureOptions { caps: true, lid: LidStyle::Flat, lid_screws: true, vents: true, wall: 3.0, floor: 3.0, ..Default::default() }, "flat with slots"),
        (EnclosureOptions { caps: true, top_clearance: 4.0, clearance: 1.5, ..Default::default() }, "roomy"),
    ];
    let mut problems = Vec::new();
    for (o, label) in &kinds {
        let (mut made, mut plain) = (0, 0);
        for d in devices::library() {
            problems.extend(check_case(d, o, label));
            let (m, p, bad) = check_caps(d, o, label);
            if p > 0 {
                println!("{label} {}: {:?}", d.id, enclosure(d, o).unwrap().layout.warnings.iter().filter(|w| w.contains("plain")).collect::<Vec<_>>());
            }
            (made, plain) = (made + m, plain + p);
            problems.extend(bad);
        }
        println!("{label}: {made} made, {plain} without room");
        assert!(made > plain, "{label}: {made} made, {plain} without room");
    }
    assert!(problems.is_empty(), "{} problems:\n{}", problems.len(), problems.join("\n"));
    // Without a lid there is nothing to hold them, and with too low a lid no room.
    let uno = dev("arduino-uno-r3");
    assert_eq!(enclosure(uno, &EnclosureOptions { caps: true, lid: LidStyle::None, ..Default::default() }).unwrap().parts.len(), 1);
    // They lie in front of the case to print, and go along when it is closed.
    let mut doc = gp_kernel::scene::Document::default();
    let (ids, _, _) = doc.add_enclosure(uno, &kinds[0].0, [0.0; 3], false, false).unwrap();
    assert!(ids.len() > 2 && doc.parts[2..].iter().all(|p| p.transform.pos[1] < -25.0 && p.transform.pos[2] == 0.0));
}

#[test]
fn case_dimensions_follow_the_options() {
    let pi = dev("raspberry-pi-4b");
    let o = EnclosureOptions { plug_room: false, ..Default::default() };
    let case = enclosure(pi, &o).unwrap();
    // Every part that overhangs has an opening, so the cavity is board plus clearance.
    assert!(close(case.inner[0], 85.0 + 2.0 * o.clearance, 1e-9));
    assert!(close(case.inner[1], 56.0 + 2.0 * o.clearance, 1e-9));
    let standoff = case.layout.standoff_height;
    assert!(close(standoff, 3.0, 1e-9), "2 mm under the board plus 1 gives the 3 mm minimum");
    assert!(close(case.inner[2], standoff + 1.4 + pi.top_height() + o.top_clearance, 1e-9));
    assert!(close(case.board.pos[2], o.floor + standoff, 1e-9));
    let (lo, hi) = case.parts[0].solid.bounds();
    assert!(close(hi.x - lo.x, case.outer[0], 1e-6) && close(hi.z, o.floor + case.inner[2], 1e-6));
    // M2.5 screws are chosen for the 2.7 mm holes.
    assert!(case.layout.posts.iter().all(|p| p.screw == 2.5 && close(p.hole_diameter, 2.05, 1e-9)));

    // The USB-C opening is the connector plus the margin, at connector height.
    let usb = pi.components.iter().find(|c| c.kind == ComponentKind::UsbC).unwrap();
    let cut = case.layout.cutouts.iter().find(|c| c.component == usb.name).unwrap();
    assert_eq!(cut.face, Exit::MinusY);
    assert!(close(cut.max[0] - cut.min[0], usb.w + 2.0 * o.cutout_margin, 1e-9));
    assert!(close(cut.min[2], standoff + 1.4 - o.cutout_margin, 1e-9));
    assert!(close(cut.max[2], standoff + 1.4 + usb.h + o.cutout_margin, 1e-9));
    assert!(close((cut.min[0] + cut.max[0]) / 2.0, -42.5 + 11.2, 0.05));

    // Only the kinds asked for are opened; the rest get room inside instead.
    let only_usb = EnclosureOptions { cutouts: Some(vec![ComponentKind::UsbC]), ..Default::default() };
    let closed = enclosure(pi, &only_usb).unwrap();
    assert_eq!(closed.layout.cutouts.len(), 1);
    assert!(closed.inner[0] > case.inner[0] + 2.0, "the Ethernet jack's overhang is kept inside");
    let problems = check_case(pi, &only_usb, "usb only");
    assert!(problems.is_empty(), "{problems:?}");

    // A screen gets a window the size of its active area.
    let lcd = dev("lcd1602");
    let screen = lcd.components.iter().find(|c| c.kind == ComponentKind::Screen).unwrap();
    let active = screen.active.expect("active area");
    let case = enclosure(lcd, &o).unwrap();
    let win = case.layout.cutouts.iter().find(|c| c.component == screen.name).unwrap();
    assert_eq!(win.face, Exit::Up);
    assert!(close(win.max[0] - win.min[0], active.w + 1.0, 1e-9));
    assert!(close(win.max[1] - win.min[1], active.d + 1.0, 1e-9));
}

#[test]
fn fitting_into_an_existing_box() {
    let pi = dev("raspberry-pi-4b");
    let o = EnclosureOptions { wall: 2.0, floor: 2.0, plug_room: false, ..Default::default() };
    let (iw, id, ih) = (100.0, 70.0, 30.0);
    let fit = fit_into(iw, id, ih, pi, &o).unwrap();
    assert!(close(fit.margins[0], 7.5, 1e-9) && close(fit.margins[2], 7.0, 1e-9));
    assert!(close(fit.board.pos[0], -42.5, 1e-9) && close(fit.board.pos[1], -28.0, 1e-9));
    assert_eq!(fit.posts.len(), 4);
    assert!(close(fit.posts[0].x, -42.5 + 3.5, 1e-9) && close(fit.posts[0].y, -28.0 + 3.5, 1e-9));
    assert!(fit.headroom > 0.0);
    assert!(fit.warnings.iter().any(|w| w.contains("behind the wall")), "{:?}", fit.warnings);

    // Apply the features to a box drawn with the ordinary tools.
    let outer = Shape::Box { size: [iw + 4.0, id + 4.0, ih + 2.0] };
    let tray = build(&outer, &Fill::Shell { wall: 2.0, open_top: true, infill: 0.0 }, &NoFonts).unwrap();
    let f = posts_and_cutouts(iw, id, ih, pi, &o).unwrap();
    assert_eq!(f.report, fit);
    // The features are relative to the inner floor centre: 2 mm up in the tray.
    let up = DVec3::new(0.0, 0.0, 2.0);
    let add = f.add.expect("posts").translated(up);
    let cut = f.subtract.expect("openings").translated(up);
    let done = tray.boolean(&add, BoolOp::Add).unwrap().boolean(&cut, BoolOp::Subtract).unwrap();
    assert!(printable(&done));
    assert!(done.volume() > tray.volume() - cut.volume());
    let seated = device_solid(pi).unwrap().translated(DVec3::from_array(fit.board.pos) + up);
    let overlap = done.intersection_opt(&seated).map(|s| s.volume()).unwrap_or(0.0);
    assert!(overlap < 0.02, "board overlaps the modified box by {overlap}");
    // The USB-C opening goes through the wall of the existing box.
    let usb = pi.components.iter().find(|c| c.kind == ComponentKind::UsbC).unwrap();
    let from = DVec3::new(-42.5 + usb.x + usb.w / 2.0, -28.0, 2.0 + fit.standoff_height + 1.4 + usb.h / 2.0);
    assert!(done.ray_cast(from, from - DVec3::Y * 40.0).is_none());
    assert!(tray.ray_cast(from, from - DVec3::Y * 40.0).is_some());

    // An exact fit leaves no warning about clearance.
    let need = fit.required_inner;
    let snug = fit_into(need[0], need[1], need[2], pi, &o).unwrap();
    assert!(snug.warnings.iter().all(|w| !w.contains("clearance")), "{:?}", snug.warnings);
}

#[test]
fn bad_input_gives_a_sentence_not_a_panic() {
    let pi = dev("raspberry-pi-4b");
    let o = EnclosureOptions::default();
    let msg = |r: gp_kernel::Result<devices::FitReport>| r.expect_err("should fail").to_string();
    let small = msg(fit_into(60.0, 40.0, 30.0, pi, &o));
    assert!(small.contains("too small") && small.contains("at least"), "{small}");
    let low = msg(fit_into(100.0, 70.0, 8.0, pi, &o));
    assert!(low.contains("too low"), "{low}");
    assert!(msg(fit_into(f64::NAN, 70.0, 30.0, pi, &o)).contains("greater than 0"));

    let fails = |o: EnclosureOptions, expect: &str| {
        let e = enclosure(pi, &o).err().expect("should fail").to_string();
        assert!(e.contains(expect), "`{e}` should mention `{expect}`");
        assert!(posts_and_cutouts(100.0, 70.0, 30.0, pi, &o).is_err());
    };
    fails(EnclosureOptions { wall: -1.0, ..Default::default() }, "wall thickness must be greater than 0");
    fails(EnclosureOptions { floor: 0.0, ..Default::default() }, "floor thickness");
    fails(EnclosureOptions { clearance: -0.5, ..Default::default() }, "clearance cannot be negative");
    fails(EnclosureOptions { cutout_margin: f64::NAN, ..Default::default() }, "cutout margin");
    fails(EnclosureOptions { standoff_height: Some(0.0), ..Default::default() }, "standoff height");
    fails(EnclosureOptions { screw: Some(3.0), ..Default::default() }, "choose M2.5 or smaller");
    let e = enclosure(pi, &EnclosureOptions { top_clearance: 0.2, ..Default::default() }).err().unwrap();
    assert!(e.to_string().contains("top clearance"), "{e}");

    // Broken device data is refused with the reason.
    let mut broken = pi.clone();
    broken.board.thickness = 0.0;
    assert!(device_solid(&broken).is_err());
    assert!(enclosure(&broken, &o).err().unwrap().to_string().contains("thickness"));
    let mut off = pi.clone();
    off.holes[0].x = 200.0;
    assert!(devices::validate(&off)[0].contains("outside the board outline"));

    // A panel cutout exists only for panel-mounted parts.
    assert!(devices::panel_cutout_solid(pi, 2.0, 0.1).is_err());
    let led = devices::panel_cutout_solid(dev("led-5mm"), 2.0, 0.1).unwrap();
    assert!(printable(&led));
}

#[test]
fn lookup_and_search() {
    assert_eq!(devices::find("raspberry-pi-4b").unwrap().id, "raspberry-pi-4b");
    assert_eq!(devices::find("Raspberry Pi 4 Model B").unwrap().id, "raspberry-pi-4b");
    assert_eq!(devices::find("RPi4").unwrap().id, "raspberry-pi-4b");
    assert!(devices::find("no such board").is_none());
    assert!(devices::find("").is_none());
    let found = devices::search("arduino uno");
    assert!(found.len() >= 3 && found.iter().all(|d| d.id.contains("uno")), "{:?}", found.iter().map(|d| &d.id).collect::<Vec<_>>());
    assert!(devices::search("display").iter().any(|d| d.id == "lcd1602"));
    assert_eq!(devices::search("").len(), devices::library().len());
    assert!(devices::search("zzzz").is_empty());
}

#[test]
fn user_folder_reports_problems_in_sentences() {
    let dir = std::env::temp_dir().join(format!("gp_devices_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut mine = dev("raspberry-pi-pico").clone();
    mine.id = "my-board".into();
    let mut second = mine.clone();
    second.id = "my-other-board".into();
    std::fs::write(dir.join("a-good.json"), serde_json::to_string(&mine).unwrap()).unwrap();
    std::fs::write(dir.join("b-list.json"), serde_json::to_string(&vec![&second, &mine]).unwrap()).unwrap();
    std::fs::write(dir.join("c-broken.json"), "{ \"id\": \"x\"").unwrap();
    let mut wrong = mine.clone();
    wrong.id = "wrong-hole".into();
    wrong.holes[0].y = -4.0;
    std::fs::write(dir.join("d-wrong.json"), serde_json::to_string(&wrong).unwrap()).unwrap();
    std::fs::write(dir.join("ignored.txt"), "not a device").unwrap();

    let (loaded, problems) = devices::load_folder(&dir);
    let ids: Vec<&str> = loaded.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["my-board", "my-other-board"]);
    assert_eq!(loaded[0], mine, "a device survives the round trip through JSON");
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems.iter().any(|p| p.contains("b-list.json") && p.contains("used twice")));
    assert!(problems.iter().any(|p| p.contains("c-broken.json") && p.contains("not a valid device file")));
    assert!(problems.iter().any(|p| p.contains("d-wrong.json") && p.contains("outside the board outline")));
    assert_eq!(devices::find_in(&loaded, "my other board").unwrap().id, "my-other-board");
    std::fs::remove_dir_all(&dir).unwrap();

    let (none, why) = devices::load_folder(dir.join("missing"));
    assert!(none.is_empty() && why.len() == 1 && why[0].contains("could not be read"));
}

#[test]
fn every_device_gets_a_case_in_a_document() {
    use gp_kernel::scene::Document;
    let mut failures = Vec::new();
    for device in gp_kernel::devices::library() {
        let mut doc = Document::default();
        if let Err(e) = doc.add_enclosure(device, &EnclosureOptions::default(), [0.0; 3], true, true) {
            failures.push(format!("{}: {e}", device.id));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
