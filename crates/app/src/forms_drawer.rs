//! The bins of a drawer, seen from above: walls are dragged, bins are
//! joined and halved. Everything can be typed and reached by keys as well.

use eframe::egui::{self, Align2, CursorIcon, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;
use gp_kernel::drawers::{LEAST, Layout, Wall};
use serde_json::{Value, json};

use crate::forms_table::{Values, num};
use crate::i18n::{tr, trf};
use crate::skin::Skin;

/// Kept with the values, but not sent: the drawer and the columns and rows
/// that own bins were made for, and the bins that are chosen.
const FOR: &str = "(bins for)";
const CHOSEN: &str = "(bins chosen)";
/// The most height the picture takes, so that the button stays in reach.
const HIGH: f32 = 170.0;
/// A dragged wall jumps to another one that is this close, in points.
const NEAR: f32 = 5.0;

fn shape(v: &Values) -> [f64; 4] {
    [num(v, "width"), num(v, "depth"), num(v, "columns"), num(v, "rows")]
}

/// Own bins follow the size of the drawer. New columns or rows begin again.
pub fn follow(v: &mut Values) {
    let now = shape(v);
    let Some(made) = v.get(FOR).and_then(|f| serde_json::from_value::<[f64; 4]>(f.clone()).ok()) else {
        if v.contains_key("bins") {
            v.insert(FOR.into(), json!(now));
        }
        return;
    };
    if made == now {
        return;
    }
    if made[2..] != now[2..] {
        for name in [FOR, CHOSEN, "bins"] {
            v.remove(name);
        }
    } else if let Ok(bins) = serde_json::from_value(v["bins"].clone()) {
        let l = Layout { width: made[0], depth: made[1], bins }.fitted(now[0], now[1]);
        v.insert("bins".into(), json!(l.bins));
        v.insert(FOR.into(), json!(now));
    }
}

fn keep(v: &mut Values, l: &Layout, chosen: &[usize]) {
    v.insert("bins".into(), json!(l.bins));
    v.insert(FOR.into(), json!(shape(v)));
    v.insert(CHOSEN.into(), json!(chosen));
}

fn chosen(v: &Values, l: &Layout) -> Vec<usize> {
    let list: Vec<usize> = v.get(CHOSEN).and_then(|c| serde_json::from_value(c.clone()).ok()).unwrap_or_default();
    list.into_iter().filter(|i| *i < l.bins.len()).collect()
}

fn size(v: f64) -> String {
    format!("{:.0}", v)
}

/// The picture and what is under it. Its height does not change while
/// walls move or bins are chosen.
pub fn show(ui: &mut Ui, skin: &Skin, v: &mut Values) {
    follow(v);
    let mut l = match gp_kernel::api::layout(&Value::Object(v.clone())) {
        Ok(l) if l.check().is_ok() => l,
        _ => return,
    };
    let mut picked = chosen(v, &l);
    let before = (l.clone(), picked.clone());
    ui.vertical(|ui| {
        picture(ui, skin, &mut l, &mut picked);
        ui.label(egui::RichText::new(tr("drawer-front")).size(skin.small_size()).color(skin.muted));
        tools(ui, &mut l, &mut picked, v);
    });
    if l != before.0 {
        keep(v, &l, &picked);
    } else if picked != before.1 {
        v.insert(CHOSEN.into(), json!(picked));
    }
}

fn picture(ui: &mut Ui, skin: &Skin, l: &mut Layout, picked: &mut Vec<usize>) {
    let wide = (ui.available_width() - 8.0).clamp(80.0, 460.0);
    // Whole in view, whatever its shape.
    let scale = (f64::from(wide) / l.width).min(f64::from(skin.sized(HIGH)) / l.depth);
    let (area, _) = ui.allocate_exact_size(vec2((l.width * scale) as f32, (l.depth * scale) as f32), Sense::hover());
    let id = ui.make_persistent_id("drawer");
    let at = |x: f64, y: f64| pos2(area.left() + (x * scale) as f32, area.bottom() - (y * scale) as f32);
    let place = |b: &[f64; 4]| Rect::from_two_pos(at(b[0], b[1]), at(b[0] + b[2], b[1] + b[3])).shrink(1.5);
    let paint = ui.painter_at(area.expand(2.0));
    paint.rect_filled(area, skin.corner(), skin.track());

    // Bins first, so that the walls between them are on top.
    for (i, b) in l.bins.iter().enumerate() {
        let rect = place(b);
        let name = trf("drawer-bin", &[&(i + 1), &size(b[2]), &size(b[3])]);
        let hit = ui.interact(rect, id.with(i), Sense::click()).on_hover_text(name.as_str()).accessible_name(name);
        let on = picked.contains(&i);
        paint.rect_filled(rect, skin.small_radius(), if on { skin.lit(skin.elevated, 0.25) } else if hit.hovered() { skin.hover } else { skin.elevated });
        paint.rect_stroke(rect, skin.small_radius(), if hit.has_focus() { skin.focus_ring() } else if on { egui::Stroke::new(skin.line * 2.0, skin.accent) } else { skin.outline() }, egui::StrokeKind::Inside);
        label(&paint, skin, rect, i + 1, b, on);
        if hit.clicked() {
            // Ctrl adds, as everywhere.
            if ui.input(|i| i.modifiers.command) {
                if on { picked.retain(|p| *p != i) } else { picked.push(i) }
            } else if on && picked.len() == 1 {
                picked.clear();
            } else {
                *picked = vec![i];
            }
        }
    }

    let walls = l.walls();
    let mut moved: Option<(Wall, f64)> = None;
    for (n, w) in walls.iter().enumerate() {
        let (a, b) = if w.axis == 0 { (at(w.at, w.from), at(w.at, w.to)) } else { (at(w.from, w.at), at(w.to, w.at)) };
        let grip = Rect::from_two_pos(a, b).expand2(if w.axis == 0 { vec2(4.0, -3.0) } else { vec2(-3.0, 4.0) });
        let hit = ui.interact(grip, id.with(("wall", n)), Sense::DRAG).on_hover_cursor(if w.axis == 0 { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
        if hit.hovered() || hit.dragged() {
            paint.line_segment([a, b], egui::Stroke::new(skin.line * 3.0, skin.accent));
        }
        // The wall that was taken hold of stays in hand, also when another
        // one comes to stand in line with it.
        let held = id.with("held");
        if hit.drag_started() {
            ui.data_mut(|d| d.insert_temp(held, (w.axis, w.before.clone(), w.after.clone())));
        }
        if hit.dragged() && let Some(p) = hit.interact_pointer_pos() {
            let (axis, before, after) = ui.data(|d| d.get_temp(held)).unwrap_or((w.axis, w.before.clone(), w.after.clone()));
            let free = ui.input(|i| i.modifiers.command);
            let to = along(&area, p, axis, scale);
            let wall = Wall { axis, before, after, ..w.clone() };
            let line = walls.iter().filter(|o| o.axis == axis && o.before != wall.before).map(|o| o.at).find(|o| (o - to).abs() * scale < f64::from(NEAR));
            moved = Some((wall, if free { to } else { line.unwrap_or(to.round()) }));
        }
    }
    if let Some((wall, to)) = moved {
        l.slide(&wall, to);
    }
}

fn along(area: &Rect, p: Pos2, axis: usize, scale: f64) -> f64 {
    f64::from(if axis == 0 { p.x - area.left() } else { area.bottom() - p.y }) / scale
}

/// The number of a bin, and its size where there is room for it.
fn label(paint: &egui::Painter, skin: &Skin, rect: Rect, number: usize, b: &[f64; 4], on: bool) {
    let color = if on { skin.text } else { skin.muted };
    let say = |at: Pos2, text: String, font: egui::FontId, color| paint.with_clip_rect(rect).text(at, Align2::CENTER_CENTER, text, font, color);
    let small = skin.font(skin.small_size());
    if rect.height() > 34.0 && rect.width() > 52.0 {
        say(rect.center() - Vec2::Y * 8.0, number.to_string(), skin.font(skin.text_size), skin.text);
        say(rect.center() + Vec2::Y * 8.0, format!("{} × {}", size(b[2]), size(b[3])), small, color);
    } else {
        say(rect.center(), number.to_string(), small, skin.text);
    }
}

fn tools(ui: &mut Ui, l: &mut Layout, picked: &mut Vec<usize>, v: &mut Values) {
    let one = match picked[..] {
        [i] => Some(i),
        _ => None,
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(match (one, picked.len()) {
            (Some(i), _) => trf("drawer-one", &[&(i + 1)]),
            (None, 0) => tr("drawer-choose"),
            (None, n) => trf("drawer-many", &[&n]),
        });
        for (axis, name) in [(0, "label-width"), (1, "label-depth")] {
            // In its place already, so that nothing moves when a bin is chosen.
            let mut n = one.map_or(0.0, |i| l.bins[i][axis + 2]);
            let most = if axis == 0 { l.width } else { l.depth };
            let field = crate::number::mm(&mut n).speed(0.5).range(if one.is_some() { LEAST } else { 0.0 }..=most).max_decimals(1);
            let hit = ui.add_enabled(one.is_some(), field).on_hover_text(tr(name)).on_disabled_hover_text(tr("drawer-choose-one")).accessible_name(tr(name));
            if let (Some(i), true) = (one, hit.changed()) {
                l.resize(i, axis, n);
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (axis, mark, name) in [(0, icon::COLUMNS, "drawer-halve-x"), (1, icon::ROWS, "drawer-halve-y")] {
            let can = one.is_some_and(|i| l.can_split(i, axis));
            let why = if one.is_none() { tr("drawer-choose-one") } else { trf("drawer-too-small", &[&(2.0 * LEAST)]) };
            if crate::access::tip(ui.add_enabled(can, egui::Button::new(mark)), tr(name)).on_disabled_hover_text(why).clicked() && let Some(i) = one {
                l.split(i, axis);
            }
        }
        let can = l.joined(picked).is_some();
        if ui.add_enabled(can, egui::Button::new(format!("{}  {}", icon::ARROWS_MERGE, tr("drawer-join")))).on_hover_text(tr("drawer-join-hint")).on_disabled_hover_text(tr("drawer-join-why")).clicked() && let Some(i) = l.merge(picked) {
            *picked = vec![i];
        }
        let own = v.contains_key(FOR);
        if ui.add_enabled(own, egui::Button::new(tr("drawer-even"))).on_hover_text(tr("drawer-even-hint")).on_disabled_hover_text(tr("drawer-even-why")).clicked() {
            for name in [FOR, "bins"] {
                v.remove(name);
            }
            picked.clear();
            if let Ok(even) = gp_kernel::api::layout(&Value::Object(v.clone())) {
                *l = even;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Values {
        json!({"width": 300, "depth": 200, "columns": 3, "rows": 2}).as_object().cloned().unwrap()
    }

    #[test]
    fn own_bins_follow_the_drawer_and_new_columns_begin_again() {
        let mut v = values();
        follow(&mut v);
        assert!(!v.contains_key("bins"));
        let mut l = Layout::even(300.0, 200.0, 3, 2);
        l.merge(&[0, 1]);
        keep(&mut v, &l, &[0]);
        v.insert("width".into(), json!(600));
        follow(&mut v);
        assert_eq!(v["bins"][0], json!([0.0, 0.0, 400.0, 100.0]));
        v.insert("rows".into(), json!(1));
        follow(&mut v);
        assert_eq!(v, json!({"width": 600, "depth": 200, "columns": 3, "rows": 1}).as_object().cloned().unwrap());
    }

    #[test]
    fn a_wall_is_dragged_and_bins_are_chosen_with_the_mouse() {
        let ctx = egui::Context::default();
        let skin = Skin::new(&gp_theme::built_in()[0]);
        let mut v = values();
        let frame = |events: Vec<egui::Event>, v: &mut Values| {
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 500.0))), ..Default::default() };
            let mut area = Rect::NOTHING;
            ctx.run_ui(input, |ui| {
                area = ui.cursor();
                show(ui, &skin, v);
            }).textures_delta.clear();
            area
        };
        let area = frame(vec![], &mut v);
        let scale = ((area.width() - 8.0).min(460.0) / 300.0).min(skin.sized(HIGH) / 200.0);
        let at = |x: f32, y: f32| pos2(area.left() + x * scale, area.top() + (200.0 - y) * scale);
        let press = |p: Pos2, pressed: bool| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let from = at(100.0, 50.0);
        for events in [vec![egui::Event::PointerMoved(from)], vec![press(from, true)], vec![egui::Event::PointerMoved(at(115.0, 50.0))], vec![egui::Event::PointerMoved(at(140.0, 50.0))], vec![press(at(140.0, 50.0), false)]] {
            frame(events, &mut v);
        }
        assert_eq!(v["bins"][0], json!([0.0, 0.0, 140.0, 100.0]), "{v:?}");
        assert_eq!(v["bins"][3][2], json!(100.0), "the row behind stays");
        let middle = at(50.0, 150.0);
        for events in [vec![egui::Event::PointerMoved(middle)], vec![press(middle, true)], vec![press(middle, false)]] {
            frame(events, &mut v);
        }
        assert_eq!(v[CHOSEN], json!([3]));
    }
}
