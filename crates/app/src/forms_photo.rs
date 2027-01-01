//! The photo a tray is traced from: the corners of the sheet of paper are
//! dragged, and a click on a tool leaves it out or takes it back. Both are
//! reached by keys as well.

use std::path::Path;
use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, CursorIcon, Key, Pos2, Rect, Sense, TextureHandle, Ui, pos2, vec2};
use egui_phosphor::regular as icon;
use gp_kernel::trace::Photo;
use serde_json::{Value, json};

use crate::app::App;
use crate::forms::{Body, Job};
use crate::forms_table::Values;
use crate::i18n::{tr, trf};
use crate::skin::Skin;

pub const KEY: &str = "add-traced-tray";
/// The photos that can be read.
pub const ENDINGS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];
/// Kept with the values, but not sent: what was found last in the photo.
const FOUND: &str = "(found)";
/// The most height the photo takes.
const HIGH: f32 = 260.0;
/// The longer side of the photo on the screen, in its own pixels: enough for
/// the magnifier.
const FINE: usize = 1600;

type Corners = [[f64; 2]; 4];

/// Another photo: nothing that was set for the last one suits it.
pub fn choose(v: &mut Values, path: &Path) {
    for name in ["corners", "leave_out", FOUND] {
        v.remove(name);
    }
    v.insert("photo".into(), json!(path.display().to_string()));
}

/// A photo was dropped on the window.
pub fn dropped(app: &mut App, path: &Path) {
    if app.form.as_ref().is_none_or(|f| f.key != KEY) {
        crate::forms::open(app, KEY);
    }
    if let Some(Body::Fields(_, v)) = app.form.as_mut().map(|f| &mut f.body) {
        choose(v, path);
    }
}

/// Keep what was found, to draw it on the photo.
pub fn keep(v: &mut Values, job: &Job, answer: Option<&Value>) {
    let Job::Tool(_, asked, _) = job else { return };
    if asked.get("photo") != v.get("photo") {
        return;
    }
    let found = answer.map(|a| json!({"asked": asked.get("corners"), "corners": a["corners"], "outlines": a["outlines"]}));
    match found {
        Some(found) => v.insert(FOUND.into(), found),
        None => v.remove(FOUND),
    };
}

fn read<T: serde::de::DeserializeOwned>(v: Option<&Value>) -> Option<T> {
    serde_json::from_value(v?.clone()).ok()
}

/// The corners as they are shown: where they were put, or, once they have
/// been found or moved onto the edges of the sheet, there.
fn corners(v: &Values) -> (Corners, bool) {
    let own: Option<Corners> = read(v.get("corners"));
    let found = v.get(FOUND);
    let fresh = found.is_some_and(|f| f["asked"] == v.get("corners").cloned().unwrap_or(Value::Null));
    match (read(found.and_then(|f| f.get("corners"))).filter(|_| fresh), own) {
        (Some(c), _) | (None, Some(c)) => (c, true),
        _ => ([[0.15, 0.15], [0.85, 0.15], [0.85, 0.85], [0.15, 0.85]], false),
    }
}

struct Tool {
    number: u64,
    size: [f64; 2],
    line: Vec<[f64; 2]>,
}

fn tools(v: &Values) -> Vec<Tool> {
    let all = v.get(FOUND).and_then(|f| f["outlines"].as_array());
    all.into_iter().flatten().filter_map(|o| Some(Tool { number: o["number"].as_u64()?, size: read(o.get("size_mm"))?, line: read(o.get("on_photo"))? })).collect()
}

fn inside(line: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut on = false;
    for (i, a) in line.iter().enumerate() {
        let b = line[(i + 1) % line.len()];
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            on = !on;
        }
    }
    on
}

impl Tool {
    /// A place on it: its middle, or a point of its outline when it is bent
    /// around its middle.
    fn place(&self) -> [f64; 2] {
        let n = self.line.len().max(1) as f64;
        let mid = [0, 1].map(|k| self.line.iter().map(|p| p[k]).sum::<f64>() / n);
        if inside(&self.line, mid) { mid } else { self.line.first().copied().unwrap_or(mid) }
    }
}

/// The photo on the graphics card, made once.
fn texture(ui: &Ui, photo: &Arc<Photo>) -> TextureHandle {
    let id = egui::Id::unique("traced photo");
    let now = Arc::as_ptr(photo) as usize;
    if let Some((_, t)) = ui.data(|d| d.get_temp::<(usize, TextureHandle)>(id)).filter(|k| k.0 == now) {
        return t;
    }
    let step = photo.width.max(photo.height).div_ceil(FINE);
    let (w, h) = (photo.width / step, photo.height / step);
    let at = |x: usize, y: usize| {
        let i = 3 * (y * step * photo.width + x * step);
        Color32::from_rgb(photo.rgb[i], photo.rgb[i + 1], photo.rgb[i + 2])
    };
    let pixels = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect();
    let t = ui.ctx().load_texture("traced photo", egui::ColorImage::new([w, h], pixels), egui::TextureOptions::LINEAR);
    ui.data_mut(|d| d.insert_temp(id, (now, t.clone())));
    t
}

/// The photo and what is under it.
pub fn show(ui: &mut Ui, skin: &Skin, v: &mut Values) {
    let path = v.get("photo").and_then(Value::as_str).unwrap_or("").to_owned();
    let note = |ui: &mut Ui, key: &str| ui.label(egui::RichText::new(tr(key)).size(skin.small_size()).color(skin.muted));
    if path.is_empty() {
        note(ui, "photo-none");
        return;
    }
    let Some(photo) = Photo::ready(Path::new(&path)) else {
        // It is read by the thread that works the form out.
        note(ui, "photo-reading");
        return;
    };
    ui.vertical(|ui| {
        picture(ui, skin, v, &photo);
        note(ui, "photo-hint");
        ui.horizontal_wrapped(|ui| {
            let own = v.contains_key("corners");
            if ui.add_enabled(own, egui::Button::new(format!("{}  {}", icon::CORNERS_OUT, tr("photo-find")))).on_hover_text(tr("photo-find-hint")).on_disabled_hover_text(tr("photo-find-why")).clicked() {
                v.remove("corners");
            }
            let out = v.get("leave_out").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
            if ui.add_enabled(out, egui::Button::new(tr("photo-all"))).on_hover_text(tr("photo-all-hint")).on_disabled_hover_text(tr("photo-all-why")).clicked() {
                v.remove("leave_out");
            }
        });
    });
}

fn picture(ui: &mut Ui, skin: &Skin, v: &mut Values, photo: &Arc<Photo>) {
    let (w, h) = (photo.width as f32, photo.height as f32);
    let wide = (ui.available_width() - 8.0).clamp(80.0, 460.0);
    let scale = (wide / w).min(skin.sized(HIGH) / h);
    let (area, hit) = ui.allocate_exact_size(vec2(w * scale, h * scale), Sense::click());
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("form-sheet-corners")));
    let id = ui.make_persistent_id("photo");
    let paint = ui.painter_at(area);
    let texture = texture(ui, photo);
    let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    paint.image(texture.id(), area, whole, Skin::AS_IT_IS);
    let at = |p: [f64; 2]| area.min + vec2(p[0] as f32, p[1] as f32) * area.size();
    let back = |p: Pos2| [f64::from((p.x - area.left()) / area.width()), f64::from((p.y - area.top()) / area.height())];

    let mut left_out: Vec<[f64; 2]> = read(v.get("leave_out")).unwrap_or_default();
    let before = left_out.clone();
    let all = tools(v);
    let pointer = hit.hover_pos().map(back);
    for t in &all {
        let hot = pointer.is_some_and(|p| inside(&t.line, p));
        let mut line: Vec<Pos2> = t.line.iter().map(|p| at(*p)).collect();
        line.extend(line.first().copied());
        // Two colours, so that it is seen on any photo.
        paint.line(line.clone(), egui::Stroke::new(skin.line * 4.0, skin.scrim()));
        paint.line(line, egui::Stroke::new(skin.line * if hot { 3.0 } else { 2.0 }, skin.accent));
        if hot && hit.clicked() {
            left_out.push(t.place());
        }
    }
    let (four, known) = corners(v);
    let edge = if known { skin.accent_2 } else { skin.warning };
    for i in 0..4 {
        paint.line_segment([at(four[i]), at(four[(i + 1) % 4])], egui::Stroke::new(skin.line * 2.0, edge));
    }
    // A badge on each tool, and on each that is left out.
    let badge = |ui: &mut Ui, n: egui::Id, place: [f64; 2], text: String, name: String, on: bool| {
        let r = skin.sized(9.0);
        let hit = ui.interact(Rect::from_center_size(at(place), vec2(2.0 * r, 2.0 * r)), n, Sense::click()).on_hover_text(name.as_str()).accessible_name(name);
        let paint = ui.painter_at(area.expand(2.0));
        paint.circle(at(place), r, if on { skin.accent } else { skin.elevated }, if hit.has_focus() { skin.focus_ring() } else { skin.outline() });
        paint.text(at(place), Align2::CENTER_CENTER, text, skin.font(skin.small_size()), if on { skin.on_accent } else { skin.text });
        hit.clicked()
    };
    for (i, t) in all.iter().enumerate() {
        let name = trf("photo-tool", &[&t.number, &format!("{:.0}", t.size[0]), &format!("{:.0}", t.size[1])]);
        if badge(ui, id.with(("tool", i)), t.place(), t.number.to_string(), name, true) {
            left_out.push(t.place());
        }
    }
    for (i, p) in before.iter().enumerate() {
        if badge(ui, id.with(("out", i)), *p, icon::PLUS.into(), tr("photo-take-back"), false) {
            left_out.retain(|q| q != p);
        }
    }
    if left_out != before {
        v.insert("leave_out".into(), json!(left_out));
    }

    let mut moved = four;
    let mut held = None;
    for (i, p) in four.iter().enumerate() {
        let r = skin.sized(7.0);
        let grip = Rect::from_center_size(at(*p), vec2(3.0 * r, 3.0 * r));
        let hit = ui.interact(grip, id.with(("corner", i)), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Move);
        let hit = crate::access::tip(hit, trf("photo-corner", &[&(i + 1)]));
        ui.painter_at(area.expand(r)).circle(at(*p), if hit.hovered() { r } else { 0.75 * r }, edge, if hit.has_focus() { skin.focus_ring() } else { egui::Stroke::new(skin.line * 2.0, skin.scrim()) });
        if hit.dragged() && let Some(to) = hit.interact_pointer_pos() {
            moved[i] = back(to).map(|x| x.clamp(0.0, 1.0));
        }
        if hit.dragged() {
            held = Some(moved[i]);
        }
        if hit.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(hit.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
            let step = ui.input(|i| {
                let by = |more: Key, less: Key| i.num_presses(more) as f64 - i.num_presses(less) as f64;
                let far = if i.modifiers.shift { 20.0 } else { 2.0 };
                [by(Key::ArrowRight, Key::ArrowLeft) * far / f64::from(w), by(Key::ArrowDown, Key::ArrowUp) * far / f64::from(h)]
            });
            if step != [0.0; 2] {
                moved[i] = [0, 1].map(|k| (moved[i][k] + step[k]).clamp(0.0, 1.0));
            }
        }
    }
    if moved != four {
        v.insert("corners".into(), json!(moved));
    }
    // What is under the pointer, larger, out of its way.
    if let Some(p) = held {
        let side = skin.sized(96.0).min(area.height() * 0.6);
        let to = Rect::from_min_size(pos2(if p[0] < 0.5 { area.right() - side } else { area.left() }, area.top()), vec2(side, side));
        let half = vec2(side / 2.0 / 5.0 / area.width(), side / 2.0 / 5.0 / area.height());
        let mid = pos2(p[0] as f32, p[1] as f32);
        paint.image(texture.id(), to, Rect::from_min_max(mid - half, mid + half), Skin::AS_IT_IS);
        let c = to.center();
        for d in [vec2(8.0, 0.0), vec2(0.0, 8.0)] {
            paint.line_segment([c - d, c + d], egui::Stroke::new(skin.line * 2.0, edge));
        }
        paint.rect_stroke(to, 0.0, egui::Stroke::new(skin.line * 2.0, edge), egui::StrokeKind::Inside);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::forms::tests::settle;
    use crate::forms::{open, set};

    /// A painted photo: a sheet on a dark table with a spanner, a driver and
    /// a coin. Width and height of the photo 900 and 700; 2.5 pixels a mm.
    pub(crate) fn painted(name: &str) -> String {
        let (w, h) = (900usize, 700usize);
        let rect = |x: f64, y: f64, a: [f64; 4]| x > a[0] && x < a[0] + a[2] && y > a[1] && y < a[1] + a[3];
        let round = |x: f64, y: f64, c: [f64; 3]| (x - c[0]).hypot(y - c[1]) < c[2];
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                // Millimetres from the corner of the sheet.
                let (x, y) = ((x as f64 - 78.0) / 2.5, (y as f64 - 87.0) / 2.5);
                let spanner = (rect(x, y, [40.0, 46.0, 170.0, 13.0]) || round(x, y, [40.0, 52.5, 15.0]) || round(x, y, [212.0, 52.5, 17.0])) && !rect(x, y, [18.0, 47.0, 20.0, 11.0]) && !round(x, y, [212.0, 52.5, 8.0]);
                let driver = rect(x, y, [40.0, 112.0, 80.0, 24.0]) || rect(x, y, [118.0, 120.5, 90.0, 7.0]);
                let c = if spanner { [120, 124, 130] } else if driver && x < 120.0 { [200, 60, 40] } else if driver { [90, 92, 98] } else if round(x, y, [250.0, 150.0, 14.0]) { [170, 120, 50] } else if rect(x, y, [0.0, 0.0, 297.0, 210.0]) { [240, 238, 230] } else { [92, 66, 46] };
                rgba.extend([c[0], c[1], c[2], 255u8]);
            }
        }
        let path = std::env::temp_dir().join(format!("mechwright-photo-{}-{name}.png", std::process::id()));
        std::fs::write(&path, gp_kernel::snapshot::png_with_alpha(&rgba, w as u32, h as u32)).unwrap();
        path.display().to_string()
    }

    fn values(app: &mut App) -> &mut Values {
        let Some(Body::Fields(_, v)) = app.form.as_mut().map(|f| &mut f.body) else { panic!() };
        v
    }

    #[test]
    fn a_dropped_photo_is_traced_and_put_right_with_the_mouse_and_keys() {
        let (mut app, ctx) = crate::command::tests::app("photo");
        let path = painted("form");
        app.open_any(Path::new(&path).to_path_buf(), &ctx);
        settle(&mut app);
        let found = |app: &App| app.form.as_ref().unwrap().answer(app).unwrap()["outlines"].as_array().unwrap().len();
        assert_eq!(found(&app), 3);
        let skin = app.skin.clone();
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 600.0))), ..Default::default() };
            let mut area = Rect::NOTHING;
            ctx.run_ui(input, |ui| {
                area = ui.cursor();
                show(ui, &skin, values(app));
            }).textures_delta.clear();
            area
        };
        let area = frame(&mut app, vec![]);
        let scale = ((area.width() - 8.0).clamp(80.0, 460.0) / 900.0).min(skin.sized(HIGH) / 700.0);
        // Millimetres on the sheet to the screen.
        let at = |x: f32, y: f32| area.min + vec2(78.0 + 2.5 * x, 87.0 + 2.5 * y) * scale;
        let press = |p: Pos2, pressed: bool| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        // The coin gets no pocket, and then one again.
        for count in [2, 3] {
            for events in [vec![egui::Event::PointerMoved(at(250.0, 150.0))], vec![press(at(250.0, 150.0), true)], vec![press(at(250.0, 150.0), false)]] {
                frame(&mut app, events);
            }
            settle(&mut app);
            assert_eq!(found(&app), count);
        }
        // A corner that is dragged a little way off goes back onto the sheet.
        let to = at(3.0, 3.0);
        for events in [vec![egui::Event::PointerMoved(at(0.0, 0.0))], vec![press(at(0.0, 0.0), true)], vec![egui::Event::PointerMoved(at(6.0, 6.0))], vec![egui::Event::PointerMoved(to)], vec![press(to, false)]] {
            frame(&mut app, events);
        }
        assert!(values(&mut app).contains_key("corners"));
        settle(&mut app);
        let (c, _) = corners(values(&mut app));
        assert!((c[0][0] * 900.0 - 78.0).abs() < 1.5 && (c[0][1] * 700.0 - 87.0).abs() < 1.5, "{c:?}");
        // Another photo begins again.
        choose(values(&mut app), Path::new("other.jpg"));
        assert!(!values(&mut app).contains_key("corners") && !values(&mut app).contains_key(FOUND));
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn what_is_wrong_with_a_photo_is_said_at_its_field() {
        let (mut app, _) = crate::command::tests::app("photo-wrong");
        open(&mut app, KEY);
        assert_eq!(app.form.as_ref().unwrap().wrong(&app).unwrap().0, "photo");
        set(&mut app, "photo", "nowhere.jpg");
        settle(&mut app);
        let spec = crate::forms_table::find(KEY);
        let said = crate::forms_table::explain(spec, app.form.as_ref().unwrap().failed().unwrap());
        assert_eq!(said, ("photo", tr("err-read-photo")));
        let path = painted("wrong");
        set(&mut app, "photo", &path.replace('\\', "/"));
        set(&mut app, "width", "100");
        settle(&mut app);
        let said = crate::forms_table::explain(spec, app.form.as_ref().unwrap().failed().unwrap());
        assert_eq!(said.0, "width", "{said:?}");
        std::fs::remove_file(path).ok();
    }
}
