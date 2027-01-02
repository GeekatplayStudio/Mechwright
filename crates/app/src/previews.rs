//! Pictures of single things: of a board or a bought part from its own
//! shape, of a design of somebody else from the page of its maker. They are
//! made or fetched beside the window when they come into sight, and kept.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, ColorImage, Rect, Response, RichText, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use gp_kernel::pictures::{Picture, small};
use gp_kernel::shape::{Fill, Shape};
use gp_kernel::components;

use crate::skin::Skin;

/// How many are worked on at the same time.
const AT_ONCE: usize = 4;
/// The largest that is kept, pixels: twice what is shown on a usual screen.
const KEPT: [u32; 2] = [800, 600];
/// Of a drawn one.
const DRAWN: [usize; 2] = [392, 232];

/// The colour of boards here.
const BOARD: [u8; 3] = gp_kernel::scene::PALETTE[3];

/// What a picture is wanted of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Of<'a> {
    Board(&'a str),
    Component(&'a str),
    /// A picture at an address of the list of proven designs.
    Web(&'a str),
}

/// What is there of it.
#[derive(Clone)]
pub enum Look {
    Coming,
    Ready(TextureHandle),
    Nothing,
}

#[derive(Default)]
struct Shelf {
    looks: HashMap<String, Look>,
    coming: usize,
}

fn shelf(ctx: &egui::Context) -> Arc<Mutex<Shelf>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Shelf>>>(egui::Id::unique("previews")).clone())
}

/// Whether pages of makers may be asked. A test and a script of the manual
/// never do: what is photographed for the manual is not taken from others.
fn web() -> bool {
    let own = ["MECHWRIGHT_PLAY", "MECHWRIGHT_HOME"].iter().any(|v| std::env::var_os(v).is_some());
    !cfg!(test) && (!own || std::env::var("MECHWRIGHT_SHOW").is_ok_and(|s| s.split(',').any(|w| w.trim() == "web")))
}

/// Ask for a picture. Call it only for what is in sight.
pub fn of(ctx: &egui::Context, what: Of) -> Look {
    if matches!(what, Of::Web(a) if !a.starts_with("https://") || !web()) {
        return Look::Nothing;
    }
    let all = shelf(ctx);
    let mut on = all.lock().unwrap_or_else(|e| e.into_inner());
    let key = format!("{what:?}");
    if let Some(look) = on.looks.get(&key) {
        return look.clone();
    }
    // The others are asked for again in the next frame.
    if on.coming >= AT_ONCE {
        return Look::Coming;
    }
    on.coming += 1;
    on.looks.insert(key.clone(), Look::Coming);
    drop(on);
    let (ctx, work) = (ctx.clone(), match what {
        Of::Board(id) => Work::Draw(Shape::Device(id.to_owned())),
        Of::Component(id) => components::by_id(id).map_or(Work::Nothing, |c| Work::Draw(Shape::Device(c.key(40.0)))),
        Of::Web(address) => Work::Fetch(address.to_owned()),
    });
    std::thread::spawn(move || {
        // Whatever goes wrong with one shape, the place is free again.
        let picture = std::panic::catch_unwind(|| work.done()).ok().flatten();
        let look = picture.map_or(Look::Nothing, |p| Look::Ready(ctx.load_texture(&key, ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba), TextureOptions::LINEAR)));
        let mut on = all.lock().unwrap_or_else(|e| e.into_inner());
        on.looks.insert(key, look);
        on.coming -= 1;
        drop(on);
        ctx.request_repaint();
    });
    Look::Coming
}

enum Work {
    Draw(Shape),
    Fetch(String),
    Nothing,
}

impl Work {
    fn done(&self) -> Option<Picture> {
        match self {
            Work::Draw(shape) => drawn(shape),
            Work::Fetch(address) => fetched(address),
            Work::Nothing => None,
        }
    }
}

fn drawn(shape: &Shape) -> Option<Picture> {
    let solid = gp_kernel::shape::build(shape, &Fill::Solid, &gp_kernel::text::NoFonts).ok()?;
    let color = match shape {
        Shape::Device(key) => components::resolve(key).map(|c| c.0.color()),
        _ => None,
    };
    let rgba = crate::library_pictures::clear(&[(solid.mesh(), color.unwrap_or(BOARD))], DRAWN);
    Some(Picture { width: DRAWN[0], height: DRAWN[1], rgba })
}

/// Where a picture from elsewhere is kept, so that it is asked for once.
fn place(address: &str) -> PathBuf {
    let name = address.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    crate::app::data_dir().join("previews").join(format!("{name:016x}.png"))
}

fn fetched(address: &str) -> Option<Picture> {
    let kept = place(address);
    if let Some(picture) = std::fs::read(&kept).ok().and_then(|b| small(&b, KEPT[0], KEPT[1])) {
        return Some(picture);
    }
    let bytes = crate::update::curl_with(&["--max-time", "25", "--fail", "--max-filesize", "8000000", "--proto-redir", "=https", address], "").ok()?;
    let picture = small(&bytes, KEPT[0], KEPT[1])?;
    // Without a place to keep it, it is fetched again the next time.
    let _ = kept.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(&kept, gp_kernel::snapshot::png_with_alpha(&picture.rgba, picture.width as u32, picture.height as u32));
    Some(picture)
}

/// Draw it into a place: all of it, or so that it fills the place.
pub fn paint(ui: &Ui, rect: Rect, picture: &TextureHandle, fill: bool) {
    let size = picture.resolution_vec2();
    let (x, y) = (rect.width() / size.x, rect.height() / size.y);
    if fill {
        let seen = vec2(rect.width(), rect.height()) / x.max(y) / size;
        let uv = Rect::from_center_size(pos2(0.5, 0.5), seen);
        egui::Image::from_texture(picture).uv(uv).paint_at(ui, rect);
    } else {
        egui::Image::from_texture(picture).paint_at(ui, Rect::from_center_size(rect.center(), size * x.min(y).min(1.5)));
    }
}

/// The place where a picture comes or is missing.
pub fn empty(ui: &Ui, skin: &Skin, rect: Rect, look: &Look, glyph: &str) {
    let ink = if matches!(look, Look::Coming) { skin.border } else { skin.muted };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, glyph, skin.font(rect.height().min(44.0) * 0.6), ink);
}

/// What shows beside the pointer: it large, and some words about it.
pub fn tip(ui: &mut Ui, skin: &Skin, what: Of, glyph: &str, words: &str) {
    ui.set_max_width(290.0);
    let (rect, _) = ui.allocate_exact_size(vec2(280.0, 166.0), egui::Sense::hover());
    match of(ui.ctx(), what) {
        Look::Ready(picture) => paint(ui, rect, &picture, false),
        look => empty(ui, skin, rect, &look, glyph),
    }
    ui.add(egui::Label::new(words).wrap());
}

/// A line of a list with its picture before it, and a large one beside the
/// pointer.
pub fn row(ui: &mut Ui, skin: &Skin, what: Of, glyph: &str, name: &str, on: bool, words: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 42.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    if ui.is_rect_visible(rect) {
        let lit = response.hovered() || response.has_focus();
        if on || lit {
            ui.painter().rect_filled(rect, skin.corner(), if on { skin.tint() } else { skin.hover });
        }
        let place = Rect::from_min_size(rect.min + vec2(3.0, 3.0), Vec2::new(60.0, 36.0));
        match of(ui.ctx(), what) {
            Look::Ready(picture) => paint(ui, place, &picture, false),
            look => empty(ui, skin, place, &look, glyph),
        }
        let left = place.right() + 8.0;
        let text = egui::WidgetText::from(RichText::new(name)).into_galley(ui, Some(egui::TextWrapMode::Truncate), rect.right() - left - 4.0, egui::TextStyle::Button);
        ui.painter().galley(pos2(left, rect.center().y - text.size().y / 2.0), text, skin.text);
    }
    response.on_hover_ui(|ui| tip(ui, skin, what, glyph, words))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp_kernel::devices;

    #[test]
    fn every_board_and_bought_part_has_a_picture() {
        let shapes = devices::library().iter().map(|d| Shape::Device(d.id.clone())).chain(components::library().iter().map(|c| Shape::Device(c.key(40.0)))).collect::<Vec<_>>();
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    while let Some(shape) = shapes.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let picture = drawn(shape).unwrap_or_else(|| panic!("{shape:?} is not drawn"));
                        let seen = picture.rgba.chunks(4).filter(|p| p[3] > 128).count();
                        assert!(seen > 900, "{shape:?} is nearly empty: {seen}");
                    }
                });
            }
        });
    }

    #[test]
    fn a_picture_is_drawn_beside_the_window_and_kept() {
        let ctx = egui::Context::default();
        let board = devices::library()[0].id.clone();
        assert!(matches!(of(&ctx, Of::Board(&board)), Look::Coming));
        let start = std::time::Instant::now();
        while matches!(of(&ctx, Of::Board(&board)), Look::Coming) {
            assert!(start.elapsed().as_secs() < 60, "it never comes");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(of(&ctx, Of::Board(&board)), Look::Ready(_)));
        assert_eq!(shelf(&ctx).lock().unwrap().coming, 0);
        // What is not known says so, and the web is not asked in a test.
        assert!(matches!(of(&ctx, Of::Web("https://a.example/b.png")), Look::Nothing));
        assert!(matches!(of(&ctx, Of::Web("file:///c:/b.png")), Look::Nothing));
    }

    #[test]
    fn every_address_has_a_place_of_its_own() {
        let all: Vec<PathBuf> = gp_kernel::examples::library().iter().filter(|e| !e.picture.is_empty()).map(|e| place(&e.picture)).collect();
        assert!(all.len() > 40);
        assert_eq!(all.iter().collect::<std::collections::BTreeSet<_>>().len(), all.len());
    }
}
