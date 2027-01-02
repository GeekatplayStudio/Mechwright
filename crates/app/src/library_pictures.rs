//! Pictures of the things in the Library, as their forms make them with the
//! usual values. They are drawn once by the test at the end of this file and
//! kept in one image; the program only reads it.

use eframe::egui::{self, ColorImage, Rect, TextureHandle, TextureOptions, Ui, pos2};
use gp_kernel::TriMesh;
use gp_kernel::snapshot::{View, render_marked};

/// Of one picture, twice as large as it is shown on a usual screen.
const SIZE: [usize; 2] = [196, 116];
const COLUMNS: usize = 10;
const ALL: &[u8] = include_bytes!("../assets/library/pictures.png");
/// The keys of what is in the image, row after row.
const LIST: &str = include_str!("../assets/library/pictures.txt");

/// Where the picture of this thing is; `None` for one that has only its icon.
fn place(key: &str) -> Option<usize> {
    LIST.lines().position(|l| l.trim() == key)
}

fn image(ui: &Ui) -> Option<TextureHandle> {
    let id = egui::Id::unique("library-pictures");
    if let Some(known) = ui.data(|d| d.get_temp::<Option<TextureHandle>>(id)) {
        return known;
    }
    let read = eframe::icon_data::from_png_bytes(ALL).ok().map(|i| {
        let image = ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
        ui.ctx().load_texture("library-pictures", image, TextureOptions::LINEAR)
    });
    ui.data_mut(|d| d.insert_temp(id, read.clone()));
    read
}

/// Draw it as large as fits, in the middle. False when there is none.
pub fn draw(ui: &Ui, rect: Rect, key: &str) -> bool {
    let (Some(at), Some(all)) = (place(key), image(ui)) else { return false };
    let whole = all.resolution_vec2();
    let [w, h] = SIZE.map(|v| v as f32);
    let corner = pos2((at % COLUMNS) as f32 * w, (at / COLUMNS) as f32 * h);
    let uv = Rect::from_min_max(pos2(corner.x / whole.x, corner.y / whole.y), pos2((corner.x + w) / whole.x, (corner.y + h) / whole.y));
    let scale = (rect.width() / w).min(rect.height() / h);
    egui::Image::from_texture(&all).uv(uv).paint_at(ui, Rect::from_center_size(rect.center(), egui::vec2(w, h) * scale));
    true
}

/// Parts on nothing, as RGBA: drawn on black and on white, what differs is
/// clear.
pub fn clear(meshes: &[(TriMesh, [u8; 3])], size: [usize; 2]) -> Vec<u8> {
    let view = View { azimuth_deg: -60.0, elevation_deg: 32.0, width: size[0] as u32, height: size[1] as u32, zoom: 1.0 };
    let [black, white] = [[0; 3], [255; 3]].map(|b| render_marked(meshes, &view, b).0);
    black.chunks(3).zip(white.chunks(3)).flat_map(|(b, w)| {
        let alpha = 255 - (0..3).map(|k| w[k].saturating_sub(b[k])).max().unwrap_or(0);
        let ink = |k: usize| if alpha == 0 { 0 } else { (u32::from(b[k]) * 255 / u32::from(alpha)).min(255) as u8 };
        [ink(0), ink(1), ink(2), alpha]
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::forms;
    use crate::library::THINGS;
    use gp_kernel::apart::{Piece, shifts};
    use gp_kernel::glam::{DMat4, DVec3};
    use gp_kernel::scene::Part;
    use gp_kernel::snapshot::png_with_alpha;

    /// They read a file, or give an answer and make nothing.
    const ICON_ONLY: [&str; 2] = ["add-board-outline", "add-belt"];

    /// The one that stands for all boards.
    const BOARD: &str = "arduino-uno-r3";

    #[test]
    fn everything_in_the_library_has_a_picture() {
        let image = eframe::icon_data::from_png_bytes(ALL).unwrap();
        let count = LIST.lines().count();
        assert_eq!((image.width as usize, image.height as usize), (SIZE[0] * COLUMNS, SIZE[1] * count.div_ceil(COLUMNS)));
        for t in &THINGS {
            let Some(at) = place(t.key) else {
                assert!(ICON_ONLY.contains(&t.key), "{} has no picture: run the test that draws them", t.key);
                continue;
            };
            // And something is to be seen in it.
            let (x0, y0) = (at % COLUMNS * SIZE[0], at / COLUMNS * SIZE[1]);
            let filled = (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y))).filter(|(x, y)| image.rgba[((y0 + y) * image.width as usize + x0 + x) * 4 + 3] > 128).count();
            assert!(filled > 400, "{} is nearly empty: {filled}", t.key);
        }
    }

    /// What the thing makes with the values its form opens with.
    fn parts(app: &mut App, key: &'static str) -> Vec<Part> {
        let before = app.doc.clone();
        // A follower says nothing without the cam it rides on.
        if key == "add-cam-follower" {
            app.doc = Default::default();
            app.run_command("add_cam", crate::forms_table::usual("add-cam")).unwrap();
            app.selection = vec![app.doc.parts[0].id];
            app.build_parts();
        }
        forms::open(app, key);
        if key == "add-device" {
            forms::set(app, "", BOARD);
        }
        if key == "add-case" {
            forms::set(app, "assembled", "true");
        }
        let photo = (key == crate::forms_photo::KEY).then(|| crate::forms_photo::tests::painted("library"));
        if let Some(path) = &photo {
            forms::set(app, "photo", path);
        }
        forms::tests::settle(app);
        forms::apply(app);
        photo.map(std::fs::remove_file);
        for j in 0..app.doc.joints.len() {
            let (id, open) = (app.doc.joints[j].id, app.doc.joints[j].open_at());
            if let Some(open) = open {
                app.doc.drive(id, open.min(115.0));
            }
        }
        let same = |p: &Part| before.part(p.id).is_some_and(|o| o.shape == p.shape && o.form == p.form);
        app.doc.parts.iter().filter(|p| !same(p)).cloned().collect()
    }

    /// The same as meshes, each part where it stands.
    fn made(app: &mut App, key: &'static str) -> Vec<(TriMesh, [u8; 3])> {
        let mut meshes: Vec<(TriMesh, [u8; 3])> = parts(app, key).iter().filter_map(|p| Some((p.solid(&app.fonts).ok()?.transformed(&app.doc.pose(p)).mesh(), p.color))).collect();
        // A closed gearbox looks like a tin: show what is inside.
        if ["add-planetary-gearbox", "add-gearbox"].contains(&key) {
            let boxes: Vec<Piece> = meshes.iter().map(|(m, _)| {
                let (lo, hi) = m.positions.iter().map(|p| DVec3::from_array(*p)).fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
                Piece { lo, hi, out: None }
            }).collect();
            for ((m, _), by) in meshes.iter_mut().zip(shifts(&boxes)) {
                let by = DMat4::from_translation(by);
                m.positions.iter_mut().for_each(|p| *p = by.transform_point3(DVec3::from_array(*p)).to_array());
            }
        }
        meshes
    }


    /// `cargo test -p mechwright draw_the_library -- --ignored` after
    /// something was added to the Library or looks different now.
    #[test]
    #[ignore = "writes the pictures of the Library"]
    fn draw_the_library() {
        let keys: Vec<&'static str> = THINGS.iter().map(|t| t.key).filter(|k| !ICON_ONLY.contains(k)).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let done = std::sync::Mutex::new(vec![Vec::new(); keys.len()]);
        std::thread::scope(|s| {
            for worker in 0..8 {
                let (keys, next, done) = (&keys, &next, &done);
                s.spawn(move || {
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(key) = keys.get(i) else { return };
                        let (mut app, _) = forms::tests::app(&format!("picture-{worker}-{i}"));
                        done.lock().unwrap()[i] = clear(&made(&mut app, key), SIZE);
                    }
                });
            }
        });
        let pictures = done.into_inner().unwrap();
        let (w, h) = (SIZE[0] * COLUMNS, SIZE[1] * keys.len().div_ceil(COLUMNS));
        let mut all = vec![0u8; w * h * 4];
        for (i, p) in pictures.iter().enumerate() {
            for y in 0..SIZE[1] {
                let to = ((i / COLUMNS * SIZE[1] + y) * w + i % COLUMNS * SIZE[0]) * 4;
                all[to..to + SIZE[0] * 4].copy_from_slice(&p[y * SIZE[0] * 4..(y + 1) * SIZE[0] * 4]);
            }
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/library");
        std::fs::write(dir.join("pictures.png"), png_with_alpha(&all, w as u32, h as u32)).unwrap();
        std::fs::write(dir.join("pictures.txt"), keys.join("\n") + "\n").unwrap();
    }

    /// One STEP file for every part of every thing, with the volume of its
    /// mesh, to ask another program what it thinks of them:
    /// `MECHWRIGHT_STEP=folder cargo test -p mechwright write_the_library -- --ignored`.
    #[test]
    #[ignore = "writes files to look at with another program"]
    fn write_the_library_as_step() {
        use std::fmt::Write;
        let folder = std::path::PathBuf::from(std::env::var("MECHWRIGHT_STEP").expect("MECHWRIGHT_STEP"));
        let next = std::sync::atomic::AtomicUsize::new(0);
        let list = std::sync::Mutex::new(String::new());
        std::thread::scope(|s| {
            for worker in 0..8 {
                let (next, list, folder) = (&next, &list, &folder);
                s.spawn(move || {
                    while let Some(thing) = THINGS.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let (mut app, _) = forms::tests::app(&format!("step-{worker}-{}", thing.key));
                        for (i, part) in parts(&mut app, thing.key).iter().enumerate() {
                            let Ok(solid) = part.solid(&app.fonts) else { continue };
                            let mesh = solid.transformed(&app.doc.pose(part)).print_mesh();
                            let start = std::time::Instant::now();
                            let parts = [(part.name.clone(), &mesh)];
                            let Ok(bytes) = gp_kernel::export::bytes(gp_kernel::export::Format::Step, &parts, &[]) else {
                                println!("{} {i} is not written", thing.key);
                                continue;
                            };
                            let name = format!("{}_{i}.step", thing.key);
                            writeln!(list.lock().unwrap(), "{name}\t{}\t{}\t{}", mesh.report().volume, mesh.tris.len(), start.elapsed().as_millis()).unwrap();
                            std::fs::write(folder.join(name), bytes).unwrap();
                        }
                    }
                });
            }
        });
        std::fs::write(folder.join("list.txt"), list.into_inner().unwrap()).unwrap();
    }
}
