//! Tools traced from photos. The photos are painted here, so that the true
//! sizes are known: a sheet on a wooden table, seen at an angle, in uneven
//! light, with soft shadows and grain.

use gp_kernel::api::Session;
use gp_kernel::glam::{DMat3, DVec2, DVec3};
use gp_kernel::scene::Id;
use gp_kernel::text::NoFonts;
use image::{Rgb, RgbImage};
use serde_json::{Value, json};

/// Something flat: whether a place, mm from the top left of the sheet, is on
/// it, and its colour.
struct Thing {
    on: Box<dyn Fn(DVec2) -> bool>,
    color: [f64; 3],
}

fn bar(at: [f64; 2], turn: f64, long: f64, wide: f64, color: [f64; 3]) -> Thing {
    let way = DVec2::from_angle(turn.to_radians());
    let on = move |p: DVec2| {
        let d = p - DVec2::from_array(at);
        d.dot(way).abs() < long / 2.0 && d.dot(way.perp()).abs() < wide / 2.0
    };
    Thing { on: Box::new(on), color }
}

fn disc(at: [f64; 2], d: f64, hole: f64, color: [f64; 3]) -> Thing {
    let on = move |p: DVec2| (hole / 2.0..d / 2.0).contains(&p.distance(DVec2::from_array(at)));
    Thing { on: Box::new(on), color }
}

const DARK: [f64; 3] = [45.0, 45.0, 50.0];
const STEEL: [f64; 3] = [150.0, 152.0, 158.0];
const RED: [f64; 3] = [200.0, 40.0, 30.0];

struct Scene {
    /// Width and height of the sheet as it lies.
    sheet: [f64; 2],
    /// From millimetres on the sheet to pixels.
    view: DMat3,
    table: [f64; 3],
    things: Vec<Thing>,
}

/// A camera over the sheet that leans by this much.
fn camera(sheet: [f64; 2], lean: f64, turn: f64) -> DMat3 {
    let (focal, high) = (1700.0, 2.1 * sheet[1]);
    let spin = DMat3::from_rotation_x(lean.to_radians()) * DMat3::from_rotation_z(turn.to_radians());
    let middle = DVec3::new(sheet[0] / 2.0, sheet[1] / 2.0, 0.0);
    // The plane of the sheet only: its X, its Y and where it begins.
    let plane = DMat3::from_cols(spin.x_axis, spin.y_axis, spin * -middle + DVec3::Z * high);
    DMat3::from_cols(DVec3::X * focal, DVec3::Y * focal, DVec3::new(800.0, 600.0, 1.0)) * plane
}

impl Scene {
    fn paint(&self, name: &str) -> String {
        let back = self.view.inverse();
        let [w, h] = self.sheet;
        let mut grain = 12345u32;
        let mut noise = || {
            grain = grain.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(grain >> 16) / 65536.0 - 0.5
        };
        let picture = RgbImage::from_fn(1600, 1200, |x, y| {
            let mut sum = DVec3::ZERO;
            for (u, v) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let q = back * DVec3::new(f64::from(x) + u, f64::from(y) + v, 1.0);
                let p = DVec2::new(q.x / q.z, q.y / q.z);
                let on_sheet = p.x > 0.0 && p.x < w && p.y > 0.0 && p.y < h;
                let base = if on_sheet { DVec3::new(238.0, 234.0, 224.0) } else { DVec3::from_array(self.table) * (1.0 + 0.12 * (p.y * 0.35 + (p.x * 0.03).sin() * 4.0).sin()) };
                let mut c = base;
                if let Some(t) = self.things.iter().find(|t| (t.on)(p)) {
                    c = DVec3::from_array(t.color);
                } else {
                    // A soft shadow below and to the right.
                    let shade = (1..=6).filter(|k| self.things.iter().any(|t| (t.on)(p - DVec2::splat(0.5 * f64::from(*k))))).count();
                    c *= 1.0 - 0.025 * shade as f64;
                }
                // Light from the upper left.
                sum += c * (1.0 - 0.28 * (p.x / w * 0.6 + p.y / h * 0.4).clamp(-0.5, 1.5));
            }
            let c = sum / 4.0 + DVec3::splat(9.0 * noise());
            Rgb([c.x, c.y, c.z].map(|v| v.round().clamp(0.0, 255.0) as u8))
        });
        let dir = std::env::temp_dir().join("mechwright-trace-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}-{name}", std::process::id()));
        picture.save(&path).unwrap();
        path.display().to_string()
    }

    fn corners(&self) -> [DVec2; 4] {
        let [w, h] = self.sheet;
        [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]].map(|p| {
            let q = self.view * DVec3::new(p[0], p[1], 1.0);
            DVec2::new(q.x / q.z / 1600.0, q.y / q.z / 1200.0)
        })
    }
}

fn session() -> Session {
    Session::new(Box::new(NoFonts), Vec::new())
}

fn call(s: &mut Session, args: Value) -> Value {
    s.call("add_traced_tray", &args).unwrap_or_else(|e| panic!("{e}"))
}

fn tools() -> Vec<Thing> {
    vec![bar([60.0, 60.0], 20.0, 70.0, 14.0, DARK), disc([150.0, 50.0], 30.0, 0.0, STEEL), disc([230.0, 60.0], 50.0, 30.0, RED), bar([150.0, 150.0], -8.0, 200.0, 9.0, STEEL)]
}

fn sizes(out: &Value) -> Vec<[f64; 2]> {
    out["outlines"].as_array().unwrap().iter().map(|o| serde_json::from_value(o["size_mm"].clone()).unwrap()).collect()
}

/// Every wanted size is there, each once.
fn check(out: &Value, want: &[[f64; 2]], off: f64) {
    let mut have = sizes(out);
    assert_eq!(have.len(), want.len(), "{have:?}");
    for w in want {
        let i = have.iter().position(|h| (h[0] - w[0]).abs() < off && (h[1] - w[1]).abs() < off).unwrap_or_else(|| panic!("no {w:?} in {have:?}"));
        have.remove(i);
    }
}

const WANT: [[f64; 2]; 4] = [[70.0, 14.0], [30.0, 30.0], [50.0, 50.0], [200.0, 9.0]];

#[test]
fn tools_on_a_sheet_are_found_with_their_sizes() {
    let sheet = [297.0, 210.0];
    for (lean, turn, name) in [(0.0, 0.0, "flat.png"), (14.0, 9.0, "leaning.png"), (-20.0, -25.0, "far.jpg")] {
        let scene = Scene { sheet, view: camera(sheet, lean, turn), table: [120.0, 84.0, 52.0], things: tools() };
        let photo = scene.paint(name);
        let mut s = session();
        let out = call(&mut s, json!({"photo": photo}));
        assert_eq!(out["sheet_mm"], json!([297.0, 210.0]));
        let corners: [[f64; 2]; 4] = serde_json::from_value(out["corners"].clone()).unwrap();
        for c in scene.corners() {
            let off = corners.iter().map(|q| ((c - DVec2::from_array(*q)) * DVec2::new(1600.0, 1200.0)).length()).fold(f64::MAX, f64::min);
            assert!(off < 1.5, "{name}: a corner is off by {off:.1} pixels");
        }
        check(&out, &WANT, 0.8);
        // One closed tray, with a pocket deeper than its floor.
        let id = out["id"].as_u64().unwrap() as Id;
        let solid = s.doc.part(id).unwrap().solid(&NoFonts).unwrap();
        assert!(solid.print_mesh().report().is_printable() && solid.pieces().len() == 1);
        let (lo, hi) = solid.bounds();
        assert!((hi.z - 13.6).abs() < 1e-6 && lo.z.abs() < 1e-6);
        std::fs::remove_file(photo).ok();
    }
}

#[test]
fn the_tools_go_into_their_pockets_as_they_lay() {
    let sheet = [210.0, 297.0];
    let things = vec![bar([60.0, 80.0], 90.0, 90.0, 20.0, DARK), disc([150.0, 200.0], 40.0, 0.0, RED)];
    let scene = Scene { sheet, view: camera(sheet, 6.0, 4.0), table: [70.0, 72.0, 78.0], things };
    let photo = scene.paint("pockets.png");
    let mut s = session();
    let out = call(&mut s, json!({"photo": photo, "clearance": 0.8, "finger": 0}));
    assert_eq!(out["sheet_mm"], json!([210.0, 297.0]));
    let tray = s.doc.part(out["id"].as_u64().unwrap()).unwrap().solid(&NoFonts).unwrap();
    // The bar stands at the back left: what was up in the photo is the back.
    let size: [f64; 3] = serde_json::from_value(out["size_mm"].clone()).unwrap();
    assert!((size[0] - (120.0 + 1.6 + 12.0)).abs() < 0.8 && (size[1] - (185.0 + 1.6 + 12.0)).abs() < 0.8, "{size:?}");
    // From the middle of both, with Y up.
    let middle = DVec2::new((50.0 + 170.0) / 2.0, (35.0 + 220.0) / 2.0);
    let low = |x: f64, y: f64| {
        let p = DVec2::new(x - middle.x, middle.y - y);
        tray.ray_cast(DVec3::new(p.x, p.y, 50.0), DVec3::new(p.x, p.y, -1.0)).map_or(0.0, |h| h.0.z)
    };
    for (x, y, deep) in [(60.0, 80.0, true), (50.0, 35.0, true), (69.8, 124.8, true), (150.0, 200.0, true), (131.0, 200.0, true), (47.5, 80.0, false), (60.0, 128.0, false), (150.0, 223.0, false), (150.0, 80.0, false)] {
        assert!((low(x, y) - if deep { 1.6 } else { 13.6 }).abs() < 1e-6, "{x} {y}: {}", low(x, y));
    }
    // Places for fingers take more away, and a larger tray can be had.
    let with = call(&mut s, json!({"photo": photo, "width": 180, "depth": 240}));
    assert_eq!(with["size_mm"], json!([180.0, 240.0, 13.6]));
    let e = s.call("add_traced_tray", &json!({"photo": photo, "width": 100})).unwrap_err().to_string();
    assert!(e.contains("`width` must be at least 13"), "{e}");
    std::fs::remove_file(photo).ok();
}

#[test]
fn what_was_found_wrongly_is_put_right() {
    let sheet = [297.0, 210.0];
    // On a white table no sheet can be told apart.
    let scene = Scene { sheet, view: camera(sheet, 5.0, 3.0), table: [232.0, 230.0, 222.0], things: tools() };
    let photo = scene.paint("white.png");
    let mut s = session();
    let e = s.call("add_traced_tray", &json!({"photo": photo})).unwrap_err().to_string();
    assert!(e.contains("no sheet of paper"), "{e}");
    // In any order.
    let c = scene.corners();
    let given = json!([c[2].to_array(), c[0].to_array(), c[3].to_array(), c[1].to_array()]);
    let out = call(&mut s, json!({"photo": photo, "corners": given}));
    check(&out, &WANT, 0.8);
    // The disc is not wanted.
    let q = scene.view * DVec3::new(150.0, 50.0, 1.0);
    let out = call(&mut s, json!({"photo": photo, "corners": given, "leave_out": [[q.x / q.z / 1600.0, q.y / q.z / 1200.0]]}));
    check(&out, &[WANT[0], WANT[2], WANT[3]], 0.8);
    // Loose pieces, one for each.
    let out = call(&mut s, json!({"photo": photo, "corners": given, "make": "outlines", "pocket_depth": 20}));
    assert_eq!(out["parts"].as_array().unwrap().len(), 4);
    std::fs::remove_file(photo).ok();
}

#[test]
fn a_tool_over_the_edge_is_named_and_bad_files_are_refused() {
    let sheet = [297.0, 210.0];
    let things = vec![bar([290.0, 100.0], 0.0, 90.0, 16.0, DARK), disc([100.0, 100.0], 40.0, 0.0, STEEL)];
    let scene = Scene { sheet, view: camera(sheet, 3.0, 0.0), table: [110.0, 80.0, 60.0], things };
    let photo = scene.paint("edge.png");
    let mut s = session();
    let out = call(&mut s, json!({"photo": photo}));
    let cut: Vec<bool> = out["outlines"].as_array().unwrap().iter().map(|o| o["cut_off"].as_bool().unwrap()).collect();
    assert_eq!(cut, [false, true]);
    std::fs::remove_file(&photo).ok();
    let text = std::env::temp_dir().join(format!("mechwright-{}.jpg", std::process::id()));
    std::fs::write(&text, "not a photo").unwrap();
    for (path, why) in [(text.display().to_string(), "JPEG, PNG or WebP"), (photo, "cannot be read")] {
        let e = s.call("add_traced_tray", &json!({"photo": path})).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    }
    std::fs::remove_file(text).ok();
}

#[test]
fn a_glint_along_an_edge_does_not_make_it_ragged() {
    let sheet = [297.0, 210.0];
    // Along its upper side the bar is about as bright as the paper.
    let glint = [224.0, 227.0, 236.0];
    let things = vec![bar([150.0, 94.0], 3.0, 200.0, 2.0, glint), bar([150.0, 100.0], 3.0, 200.0, 12.0, STEEL)];
    let scene = Scene { sheet, view: camera(sheet, 4.0, -5.0), table: [110.0, 80.0, 60.0], things };
    let photo = scene.paint("glint.png");
    let out = call(&mut session(), json!({"photo": photo}));
    check(&out, &[[200.0, 13.0]], 1.0);
    // Straight sides need few points.
    let points = out["outlines"][0]["on_photo"].as_array().unwrap().len();
    assert!(points < 90, "{points} points");
    std::fs::remove_file(photo).ok();
}
