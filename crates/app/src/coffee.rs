//! "Buy me a coffee": a welcome card when the program starts, a cup that
//! walks along the bottom while files are opened and written, and a button
//! in About. None of it is there while a commercial licence is held.

use eframe::egui::{self, Area, ColorImage, Id, Key, Order, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use egui_phosphor::regular as icon;

use crate::app::App;
use crate::i18n::tr;
use crate::skin::{Depth, Skin};

const PAGE: &str = "https://geekatplay.gumroad.com/coffee";
/// Eight drawings of one walk, side by side.
const STRIP: &[u8] = include_bytes!("../assets/coffee/walk.png");
const DRAWINGS: usize = 8;
/// How tall the cup is.
const TALL: f32 = 116.0;
/// Seconds for the eight drawings, which are two steps, and how far these go.
const STEPS: f64 = 0.66;
const STRIDE: f64 = 92.0;
/// How long the cup waits for an answer.
const WAITS: f64 = 7.0;
/// Over the line at the bottom of the window.
const LINE: f32 = 28.0;

struct Walk {
    /// From the left side of the window to the cup.
    x: f64,
    /// Seconds on the way.
    time: f64,
    /// Standing with its question, for this many seconds more.
    asks: Option<f64>,
}

#[derive(Default)]
pub struct State {
    started: bool,
    /// The card of the start is shown.
    pub card: bool,
    walk: Option<Walk>,
    /// A file was opened or written in this frame.
    called: bool,
}

/// For nobody who holds a licence.
fn wanted(app: &App) -> bool {
    !app.licence.held()
}

/// Nothing walks into a picture that a script takes.
fn scripted() -> bool {
    ["MECHWRIGHT_PLAY", "MECHWRIGHT_SHOW"].iter().any(|v| std::env::var_os(v).is_some())
}

/// A file is opened or written: the cup goes across once, and again for as
/// long as there is work.
pub fn walk(app: &mut App) {
    app.coffee.called = !scripted();
}

/// For pictures of the manual and for trying it.
pub fn pretend(app: &mut App, what: &str) {
    app.coffee.started = true;
    match what {
        "card" => app.coffee.card = true,
        _ => app.coffee.walk = Some(Walk { x: 420.0, time: 0.0, asks: Some(1e9) }),
    }
}

/// Esc closes the card, or sends the cup on. Says whether there was one.
pub fn escape(app: &mut App) -> bool {
    let c = &mut app.coffee;
    std::mem::take(&mut c.card) || c.walk.as_mut().is_some_and(|w| w.asks.take().is_some())
}

/// The button that opens the page.
fn button(ui: &mut Ui, skin: &Skin) -> bool {
    let pressed = crate::ui::primary_button(ui, skin, &format!("{}  {}", icon::COFFEE, tr("coffee-buy"))).on_hover_text(tr("coffee-buy-hint")).clicked();
    if pressed {
        ui.ctx().open_url(egui::OpenUrl::new_tab(PAGE));
    }
    pressed
}

/// In About.
pub fn line(held: bool, skin: &Skin, ui: &mut Ui) {
    if !held {
        ui.add_space(8.0);
        button(ui, skin);
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.coffee.started {
        app.coffee.started = true;
        // Not in the way of scripts and tests.
        app.coffee.card = !cfg!(test) && !scripted();
    }
    let called = std::mem::take(&mut app.coffee.called);
    if !wanted(app) {
        (app.coffee.card, app.coffee.walk) = (false, None);
        return;
    }
    if called && app.coffee.walk.is_none() {
        app.coffee.walk = Some(Walk { x: f64::from(ctx.content_rect().width()), time: 0.0, asks: None });
    }
    cup(app, ctx);
    if app.coffee.card {
        card(app, ctx);
    }
}

fn card(app: &mut App, ctx: &egui::Context) {
    let skin = app.skin.clone();
    let mut bought = false;
    let shown = egui::Modal::new(Id::unique("coffee-card")).frame(skin.window()).show(ctx, |ui| {
        ui.set_width(skin.sized(400.0).min(ctx.content_rect().width() - 60.0));
        crate::access::kept(ui, "coffee", |ui| {
            ui.vertical_centered(|ui| {
                let words = |ui: &mut Ui, text: String| ui.add(egui::Label::new(RichText::new(text).color(skin.muted)).wrap());
                ui.add_space(4.0);
                ui.label(crate::fonts::strong(tr("app-name"), skin.sized(22.0)));
                words(ui, format!("{} {}", tr("about-version"), env!("CARGO_PKG_VERSION")));
                ui.add_space(10.0);
                ui.add(egui::Label::new(tr("about-body")).wrap());
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                words(ui, tr("coffee-support"));
                ui.add_space(6.0);
                bought = button(ui, &skin);
                ui.add_space(12.0);
                words(ui, tr("coffee-licence"));
                ui.add_space(8.0);
                words(ui, tr("coffee-start"));
            });
        });
    });
    // A click anywhere but on the button, and any key but those that move to
    // the button and press it. What the key does, it still does.
    let button_has_it = ctx.memory(|m| m.focused().is_some());
    let key = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, .. } if *key != Key::Tab && !(button_has_it && matches!(key, Key::Enter | Key::Space)))));
    let clicked = ctx.input(|i| i.pointer.any_click());
    if !bought && (key || clicked || shown.backdrop_response.clicked()) {
        app.coffee.card = false;
    }
}

fn strip(ctx: &egui::Context) -> Option<TextureHandle> {
    let id = Id::unique("coffee-strip");
    if let Some(known) = ctx.data(|d| d.get_temp::<Option<TextureHandle>>(id)) {
        return known;
    }
    let read = eframe::icon_data::from_png_bytes(STRIP).ok().map(|i| {
        let image = ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba);
        ctx.load_texture("coffee-strip", image, TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(id, read.clone()));
    read
}

/// One step of the way. Says whether the cup is still there.
fn go(w: &mut Walk, dt: f64, wide: f64, from: f64, busy: bool) -> bool {
    if let Some(left) = &mut w.asks {
        *left -= dt;
        if *left <= 0.0 {
            w.asks = None;
        }
        return true;
    }
    w.time += dt;
    w.x -= STRIDE / STEPS * dt;
    if w.x < -wide {
        w.x = from;
        return busy;
    }
    true
}

fn cup(app: &mut App, ctx: &egui::Context) {
    let busy = app.writing.is_some();
    let Some(w) = &mut app.coffee.walk else { return };
    let Some(strip) = strip(ctx) else { return };
    let skin = app.skin.clone();
    let screen = ctx.content_rect();
    let all = strip.resolution_vec2();
    let size = vec2(TALL * all.x / DRAWINGS as f32 / all.y, TALL);
    let dt = f64::from(ctx.input(|i| i.stable_dt)).min(0.1);
    let calm = crate::access::calm();
    let there = if calm && w.asks.is_none() {
        // It stands in the corner for a moment instead.
        w.x = f64::from(screen.width() - size.x - 12.0);
        w.time += dt;
        w.time < WAITS || busy
    } else {
        go(w, dt, f64::from(size.x), f64::from(screen.width()), busy)
    };
    if !there {
        app.coffee.walk = None;
        return;
    }
    // As many pictures a second as the walk needs, not as the screen can.
    ctx.request_repaint_after(std::time::Duration::from_millis(33));

    let at = Rect::from_min_size(pos2(screen.left() + w.x as f32, screen.bottom() - LINE - TALL), size);
    let drawing = if calm { 0 } else { (w.time / STEPS * DRAWINGS as f64) as usize % DRAWINGS };
    let pressed = Area::new(Id::unique("coffee-cup")).order(Order::Middle).fixed_pos(at.min).constrain(false).show(ctx, |ui| {
        let (rect, cup) = ui.allocate_exact_size(size, Sense::click());
        let uv = Rect::from_min_max(pos2(drawing as f32 / DRAWINGS as f32, 0.0), pos2((drawing + 1) as f32 / DRAWINGS as f32, 1.0));
        egui::Image::from_texture(&strip).uv(uv).paint_at(ui, rect);
        if cup.has_focus() {
            ui.painter().rect_stroke(rect, skin.corner(), skin.focus_ring(), egui::StrokeKind::Inside);
        }
        cup.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("coffee-cup")));
        let cup = if w.asks.is_none() { cup.on_hover_text(tr("coffee-cup")) } else { cup };
        cup.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    });
    let mut over = pressed.response.rect;
    let asked = w.asks.is_some();
    if pressed.inner {
        w.asks = (!asked).then_some(WAITS);
    }
    if !asked {
        return;
    }
    let (said, balloon) = balloon(ctx, &skin, at, screen);
    over = over.union(balloon);
    if said {
        ctx.open_url(egui::OpenUrl::new_tab(PAGE));
    }
    let beside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !over.contains(p)));
    if said || beside {
        w.asks = None;
    }
}

/// What the cup says. Pressed anywhere, it opens the page.
fn balloon(ctx: &egui::Context, skin: &Skin, cup: Rect, screen: Rect) -> (bool, Rect) {
    const TAIL: f32 = 14.0;
    let id = Id::unique("coffee-balloon");
    let size: Vec2 = ctx.data(|d| d.get_temp(id)).unwrap_or(vec2(skin.sized(190.0), skin.sized(80.0)));
    let left = (cup.center().x - size.x / 2.0).clamp(screen.left() + 8.0, (screen.right() - size.x - 8.0).max(screen.left() + 8.0));
    let shown = Area::new(id).order(Order::Middle).fixed_pos(pos2(left, cup.top() - TAIL - size.y)).constrain(false).show(ctx, |ui| {
        let edge = Stroke::new(2.0, skin.accent);
        let frame = egui::Frame::new().fill(skin.elevated).stroke(edge).corner_radius(skin.sized(18.0)).inner_margin(egui::Margin::symmetric(18, 12)).shadow(skin.cast(Depth::Float));
        let inner = frame.show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(skin.sized(190.0));
                let text = |ui: &mut Ui, text: RichText| ui.add(egui::Label::new(text).selectable(false));
                text(ui, RichText::new(tr("coffee-enjoying")).color(skin.text));
                text(ui, crate::fonts::strong(tr("coffee-offer"), skin.sized(15.0)).color(skin.text));
                text(ui, RichText::new(PAGE.trim_start_matches("https://")).color(skin.accent_2).small());
            });
        });
        let rect = inner.response.rect;
        // The tail goes down to the cup; its top hides the edge over it.
        let tip: Pos2 = pos2(cup.center().x.clamp(rect.left() + 24.0, rect.right() - 24.0), rect.bottom() + TAIL - 2.0);
        let (a, b) = (pos2(tip.x - 9.0, rect.bottom() - 2.0), pos2(tip.x + 9.0, rect.bottom() - 2.0));
        ui.painter().add(egui::Shape::convex_polygon(vec![a, b, tip], skin.elevated, Stroke::NONE));
        ui.painter().line_segment([a + vec2(0.0, 2.0), tip], edge);
        ui.painter().line_segment([b + vec2(0.0, 2.0), tip], edge);
        let whole = ui.interact(rect, id.with("press"), Sense::click());
        whole.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("coffee-offer")));
        if whole.has_focus() {
            ui.painter().rect_stroke(rect, skin.sized(18.0), skin.focus_ring(), egui::StrokeKind::Outside);
        }
        (whole.on_hover_cursor(egui::CursorIcon::PointingHand).clicked(), rect)
    });
    let (said, rect) = shown.inner;
    ctx.data_mut(|d| d.insert_temp(id, rect.size()));
    (said, rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cup_goes_across_once_and_again_while_there_is_work() {
        let mut w = Walk { x: 1000.0, time: 0.0, asks: None };
        let mut frames = 0;
        while go(&mut w, 0.05, 120.0, 1000.0, false) {
            frames += 1;
            assert!(frames < 1000);
        }
        // 1120 points at the pace of its feet.
        assert!((f64::from(frames) * 0.05 - 1120.0 * STEPS / STRIDE).abs() < 0.2, "{frames}");
        w.x = -119.0;
        assert!(go(&mut w, 0.05, 120.0, 1000.0, true) && w.x == 1000.0, "there is still work");
    }

    #[test]
    fn it_stands_while_it_asks_and_goes_on_by_itself() {
        let mut w = Walk { x: 500.0, time: 1.0, asks: Some(WAITS) };
        for _ in 0..69 {
            assert!(go(&mut w, 0.1, 120.0, 1000.0, false));
        }
        assert!(w.x == 500.0 && w.asks.is_some());
        for _ in 0..3 {
            go(&mut w, 0.1, 120.0, 1000.0, false);
        }
        assert!(w.x < 500.0 && w.asks.is_none());
    }

    #[test]
    fn a_licence_takes_all_of_it_away() {
        let mut bench = crate::access::tests::Bench::new("coffee");
        for what in ["card", "cup"] {
            pretend(&mut bench.app, what);
        }
        bench.settle();
        assert!(bench.app.coffee.card && bench.app.coffee.walk.is_some());
        crate::licence::pretend(&mut bench.app, "held");
        bench.app.licence.open = false;
        walk(&mut bench.app);
        bench.settle();
        assert!(!bench.app.coffee.card && bench.app.coffee.walk.is_none());
        // One that has ended does not count.
        crate::licence::pretend(&mut bench.app, "ended");
        bench.app.licence.open = false;
        walk(&mut bench.app);
        bench.settle();
        assert!(bench.app.coffee.walk.is_some());
    }

    #[test]
    fn a_key_closes_the_card() {
        let mut bench = crate::access::tests::Bench::new("coffee");
        pretend(&mut bench.app, "card");
        bench.settle();
        assert!(escape(&mut bench.app) && !bench.app.coffee.card && !escape(&mut bench.app));
    }
}
