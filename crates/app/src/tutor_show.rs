//! How a lesson looks: the card with the step, the arrows with their words,
//! the hand that shows, and the list of lessons. What it does is in
//! `tutor.rs`.

use eframe::egui::{self, Align, Align2, Id, LayerId, Layout, Order, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use egui_phosphor::regular as icon;

use crate::app::App;
use crate::i18n::{tr, trf};
use crate::lessons::{self, Mark, Say};
use crate::skin::{Depth, Skin, faded};
use crate::start::note;
use crate::tutor::{self, BUTTONS, Hand, Phase, Press, aim};

/// The widest an explanation at an arrow gets.
const TELL: f32 = 210.0;
const CARD: f32 = 350.0;
/// How long the arrows move after a step has begun.
const LIVELY: f64 = 5.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    list(app, &ctx);
    if !tutor::runs(app) {
        return;
    }
    // A question that waits for an answer has the word.
    if app.confirm_discard.is_some() {
        return;
    }
    let taken = arrows(app, &ctx);
    card(app, &ctx, &taken);
    hand(app, &ctx);
}

// ---- arrows -----------------------------------------------------------------

/// What an arrow says, and the sign before it.
fn words(step: &str, say: Say) -> (Option<&'static str>, String) {
    match say {
        Say::Click => (Some(icon::CURSOR_CLICK), tr("mark-click")),
        Say::CtrlClick => (Some(icon::CURSOR_CLICK), tr("mark-ctrl-click")),
        Say::Adjust => (Some(icon::SLIDERS_HORIZONTAL), tr("mark-adjust")),
        Say::Type => (Some(icon::KEYBOARD), tr("mark-type")),
        Say::Drag => (Some(icon::HAND_GRABBING), tr("mark-drag")),
        Say::AltDrag => (Some(icon::HAND_GRABBING), tr("mark-alt-drag")),
        Say::Twice => (Some(icon::CURSOR_CLICK), tr("mark-twice")),
        Say::Tell(what) => (None, tr(&format!("{step}-{what}"))),
    }
}

/// Where a bubble stands beside what it points at: where it covers least of
/// what is taken already.
fn place(target: Rect, size: Vec2, room: Rect, taken: &[Rect], controls: &[Rect]) -> Rect {
    let gap = 46.0;
    let c = target.center();
    let (right, left) = (target.right() + gap, target.left() - gap - size.x);
    let (below, above) = (target.bottom() + gap, target.top() - gap - size.y);
    let (mid_x, mid_y) = (c.x - size.x / 2.0, c.y - size.y / 2.0);
    let near = [(right, mid_y), (left, mid_y), (mid_x, below), (mid_x, above), (right, below), (left, below), (right, above), (left, above), (right, below + size.y), (left, below + size.y), (right, above - size.y), (left, above - size.y)];
    // In a panel the free place is beside all of it.
    let beside = [60.0, 120.0, 200.0].into_iter().flat_map(|far| [mid_y, c.y, c.y - size.y, below, above].map(|y| (left - far, y)));
    let inside = room.shrink(8.0);
    let cost = |r: &Rect| {
        let over = |t: &Rect| Some(t.intersect(*r)).filter(Rect::is_positive).map_or(0.0, |i| i.area());
        let covered: f32 = taken.iter().chain([&target]).map(|t| over(&t.expand(6.0))).sum();
        // Other controls may be wanted too; a little of one is better seen
        // than all of it.
        let controls: f32 = controls.iter().map(over).sum();
        covered * 2.0 + controls + (r.center() - c).length() * 0.8
    };
    near.into_iter()
        .chain(beside)
        .map(|(x, y)| Rect::from_min_size(Pos2::new(x.clamp(inside.left(), (inside.right() - size.x).max(inside.left())), y.clamp(inside.top(), (inside.bottom() - size.y).max(inside.top()))), size))
        .min_by(|a, b| cost(a).total_cmp(&cost(b)))
        .unwrap_or(Rect::from_min_size(Pos2::new(right, mid_y), size))
}

/// The point of `rect` that is nearest to `to`.
fn edge(rect: Rect, to: Pos2) -> Pos2 {
    rect.clamp(to)
}

/// The same with a dark or light rim, to be seen on a part of its colour.
fn arrow(painter: &egui::Painter, skin: &Skin, from: Pos2, to: Pos2, wide: f32) {
    let rim = Stroke::new(wide + 2.5, faded(skin.background, 0.8));
    stroke_arrow(painter, from, to, rim, 13.5);
    stroke_arrow(painter, from, to, Stroke::new(wide, skin.accent), 11.0);
}

fn stroke_arrow(painter: &egui::Painter, from: Pos2, to: Pos2, stroke: Stroke, head: f32) {
    let way = to - from;
    let length = way.length();
    if length < 6.0 {
        return;
    }
    // A little round, so that it is not taken for a line of the drawing.
    let bend = way.rot90() * (0.16f32).min(18.0 / length);
    let control = from + way * 0.5 + bend;
    let end = (to - control).normalized();
    painter.add(egui::epaint::QuadraticBezierShape::from_points_stroke([from, control, to - end * head * 0.7], false, egui::Color32::TRANSPARENT, stroke));
    painter.add(Shape::convex_polygon(vec![to, to - end * head + end.rot90() * head * 0.55, to - end * head - end.rot90() * head * 0.55], stroke.color, Stroke::NONE));
}

/// Draw what the step points at. Gives back what the card must not cover.
fn arrows(app: &App, ctx: &egui::Context) -> Vec<Rect> {
    let Some(run) = &app.tutor.run else { return Vec::new() };
    let mut taken: Vec<Rect> = run.step().acts.iter().flat_map(|d| match *d {
        tutor::Do::Click(s) | tutor::Do::Add(s) | tutor::Do::Set(s, _) | tutor::Do::Write(s, _) => vec![s],
        tutor::Do::Drag(a, b) => vec![a, b],
        tutor::Do::Slide(grip, axis, _) | tutor::Do::Pull(grip, axis, _) => vec![tutor::Spot::Handle(grip, axis)],
        _ => Vec::new(),
    }).filter_map(|s| s.rect(app, ctx)).map(|r| r.expand(24.0)).collect();
    taken.extend(crate::start::spot(ctx, "size-card").map(|r| r.expand(8.0)));
    if run.phase == Phase::Done {
        return taken;
    }
    // The views and what covers all of a panel are no controls to keep clear.
    let controls: Vec<Rect> = crate::access::controls(ctx).into_iter().filter(|r| r.height() < 80.0 && r.width() < 400.0).collect();
    let skin = &app.skin;
    let room = ctx.content_rect();
    let now = ctx.input(|i| i.time);
    let lively = !crate::access::calm() && now - run.since < LIVELY && run.phase == Phase::Read;
    let bob = if lively { ((now - run.since) * 5.0).sin() as f32 * 3.0 + 3.0 } else { 0.0 };
    if lively {
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("tutor-arrows")));
    let step = format!("lesson-{}-{}", run.lesson.key, run.at + 1);
    // The way across the plate, with the base it makes.
    if let Some((a, b)) = run.step().acts.iter().find_map(|d| if let tutor::Do::Drag(a, b) = *d { Some((a, b)) } else { None }).filter(|_| !run.hand.down) {
        if let (tutor::Spot::Plate(x0, y0), tutor::Spot::Plate(x1, y1), true) = (a, b, !matches!(app.tool, crate::app::Tool::Pen | crate::app::Tool::Select)) {
            let corners: Vec<Pos2> = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].into_iter().filter_map(|(x, y)| tutor::Spot::Plate(x, y).rect(app, ctx)).map(|r| r.center()).collect();
            if corners.len() == 4 {
                painter.add(Shape::convex_polygon(corners.clone(), skin.tint(), Stroke::new(1.5, faded(skin.accent, 0.6))));
                arrow(&painter, skin, corners[0], corners[2], 2.2);
                taken.push(Rect::from_points(&corners));
            }
        } else if let (Some(a), Some(b)) = (a.rect(app, ctx), b.rect(app, ctx)) {
            arrow(&painter, skin, a.center(), b.center(), 2.2);
        }
    }
    // And how far a handle goes.
    let slide = run.step().acts.iter().find_map(|d| if let tutor::Do::Slide(grip, axis, mm) | tutor::Do::Pull(grip, axis, mm) = *d { Some((grip, axis, mm)) } else { None });
    if let Some((grip, axis, mm)) = slide.filter(|_| !run.hand.down) {
        let from = tutor::Spot::Handle(grip, axis).rect(app, ctx).map(|r| r.center());
        if let Some((from, to)) = from.and_then(|a| Some((a, tutor::along(app, a, axis, mm)?))) {
            arrow(&painter, skin, from, to, 2.2);
            taken.push(Rect::from_two_pos(from, to).expand(6.0));
        }
    }
    // What is to be done is placed first, explanations around it.
    let mut marks: Vec<&Mark> = run.step().marks.iter().collect();
    marks.sort_by_key(|m| matches!(m.say, Say::Tell(_)));
    // What is only on the way to a field is clicked, not written in.
    let said = |m: &Mark, there: bool| if there || matches!(m.say, Say::Tell(_)) { m.say } else { Say::Click };
    let aims: Vec<(Say, Rect)> = marks.into_iter().filter_map(|m| aim(app, ctx, m.at).map(|(rect, there)| (said(m, there), rect))).collect();
    taken.extend(aims.iter().map(|a| a.1).filter(|r| r.width() < 400.0 || r.height() < 300.0));
    for (say, rect) in aims {
        let tell = matches!(say, Say::Tell(_));
        let (glyph, text) = words(&step, say);
        let ink = if tell { skin.text } else { skin.on_accent };
        let text = glyph.map_or_else(|| text.clone(), |g| format!("{g}  {text}"));
        let galley = painter.layout(text, skin.font(13.5), ink, if tell { TELL } else { f32::INFINITY });
        let size = galley.size() + Vec2::new(22.0, 14.0);
        // Something large is pointed at in its middle.
        let large = rect.width() > 300.0 && rect.height() > 200.0;
        let target = if large { Rect::from_center_size(rect.center(), Vec2::splat(8.0)) } else { rect };
        if !large {
            let edge = Stroke::new(if tell { 1.5 } else { 2.5 }, skin.accent);
            painter.rect_stroke(target.expand(3.0), skin.radius, Stroke::new(edge.width + 2.5, faded(skin.background, 0.8)), StrokeKind::Outside);
            painter.rect_stroke(target.expand(3.5), skin.radius, edge, StrokeKind::Outside);
            if !tell && lively {
                painter.rect_stroke(target.expand(4.0 + bob), skin.radius + bob, Stroke::new(2.0, faded(skin.accent, 0.35)), StrokeKind::Outside);
            }
        }
        let bubble = place(target, size, room, &taken, &controls);
        taken.push(bubble);
        let from = edge(bubble, target.center());
        let to = edge(target.expand(6.0), from);
        let back = (from - to).normalized() * if tell { 0.0 } else { bob };
        arrow(&painter, skin, from, to + back, if tell { 1.8 } else { 2.8 });
        painter.add(skin.cast(Depth::Float).as_shape(bubble, skin.panel_radius));
        let (fill, line) = if tell { (skin.elevated, Stroke::new(1.5, skin.accent)) } else { (skin.accent, Stroke::NONE) };
        painter.rect(bubble, skin.panel_radius, fill, line, StrokeKind::Inside);
        painter.galley(bubble.min + Vec2::new(11.0, 7.0), galley, ink);
    }
    taken
}

// ---- the card ---------------------------------------------------------------

/// A corner or an edge of the views where the card covers least. It stays
/// where it is as long as that place is as good as any.
fn card_place(app: &App, ctx: &egui::Context, size: Vec2, taken: &[Rect]) -> Pos2 {
    let screen = ctx.content_rect();
    let view = crate::start::spot(ctx, "views").filter(|v| v.width() > size.x + 24.0 && v.height() > size.y + 60.0).unwrap_or(screen);
    let inside = Rect::from_min_max(view.min + Vec2::new(12.0, 48.0), view.max - Vec2::splat(12.0)).intersect(screen.shrink(8.0));
    let (right, bottom) = ((inside.right() - size.x).max(inside.left()), (inside.bottom() - size.y).max(inside.top()));
    let mid = (inside.center().x - size.x / 2.0).clamp(inside.left(), right);
    let window = if app.library.open { ctx.memory(|m| m.area_rect(Id::unique("library"))) } else { None };
    let cost = |p: &Pos2| -> f32 {
        let card = Rect::from_min_size(*p, size);
        taken.iter().chain(window.as_ref()).map(|t| t.expand(8.0).intersect(card)).filter(Rect::is_positive).map(|i| i.area()).sum()
    };
    let at = Id::unique("tutor-card-at");
    let last: Option<Pos2> = ctx.data(|d| d.get_temp(at)).filter(|p| screen.contains_rect(Rect::from_min_size(*p, size)));
    let places = [Pos2::new(inside.left(), bottom), Pos2::new(mid, bottom), Pos2::new(right, bottom), Pos2::new(inside.left(), inside.top()), Pos2::new(right, inside.top()), Pos2::new(mid, inside.top())];
    let best = last.into_iter().chain(places).min_by(|a, b| cost(a).total_cmp(&cost(b))).unwrap_or(places[0]);
    ctx.data_mut(|d| d.insert_temp(at, best));
    best
}

fn card(app: &mut App, ctx: &egui::Context, taken: &[Rect]) {
    let Some(run) = &app.tutor.run else { return };
    let (lesson, at, showing, phase, lost) = (run.lesson, run.at, run.showing, run.phase, run.lost);
    let to_do = run.step().until.is_some() && phase != Phase::Done;
    let waited = ((ctx.input(|i| i.time) - run.since) as f32 / tutor::reading(run)).clamp(0.0, 1.0);
    let skin = app.skin.clone();
    let screen = ctx.content_rect();
    let size_id = Id::unique("tutor-card-size");
    let size: Vec2 = ctx.data(|d| d.get_temp(size_id)).unwrap_or(Vec2::new(CARD, 190.0));
    let pos = card_place(app, ctx, size, taken);
    let key = format!("lesson-{}-{}", lesson.key, at + 1);
    let last = at + 1 == lesson.steps.len();
    let mut pressed = None;
    let area = egui::Area::new(Id::unique("tutor-card")).order(Order::Foreground).fixed_pos(pos).constrain_to(screen);
    let shown = area.show(ctx, |ui| {
        egui::Frame::new().fill(skin.elevated).stroke(Stroke::new(1.5, skin.accent)).corner_radius(skin.panel_radius).inner_margin(egui::Margin { left: 14, right: 10, top: 6, bottom: 12 }).shadow(skin.cast(Depth::Float)).show(ui, |ui| {
            ui.set_width((screen.width() - 40.0).clamp(200.0, CARD) - 24.0);
            let small = |ui: &mut Ui, glyph: &str, name: &str, what: Press| {
                let button = ui.add(egui::Button::new(RichText::new(glyph).color(skin.muted)).frame(false).min_size(Vec2::splat(crate::skin::CONTROL)));
                let button = crate::access::tip(button, tr(name));
                noted(&button, what);
                button.clicked().then_some(what)
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}  {}", lesson.icon, tr(&format!("lesson-{}", lesson.key)))).color(skin.muted).size(skin.small_size()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    pressed = pressed.or(small(ui, icon::X, "tutor-leave", Press::Leave));
                    pressed = pressed.or(small(ui, icon::ARROW_COUNTER_CLOCKWISE, "tutor-again", Press::Again));
                    ui.label(RichText::new(trf("tutor-count", &[&(at + 1), &lesson.steps.len()])).color(skin.muted).size(skin.small_size()));
                });
            });
            dots(ui, &skin, at, lesson.steps.len());
            ui.add_space(6.0);
            ui.label(RichText::new(tr(&key)).strong().size(skin.sized(16.0)).color(skin.text));
            ui.add(egui::Label::new(RichText::new(tr(&format!("{key}-text"))).color(skin.text)).wrap());
            if phase == Phase::Done {
                ui.label(RichText::new(format!("{}  {}", icon::CHECK_CIRCLE, tr("tutor-done"))).color(skin.success));
            } else if lost {
                ui.add(egui::Label::new(RichText::new(format!("{}  {}", icon::WARNING, tr("tutor-lost"))).color(skin.warning)).wrap());
            } else if to_do && !showing {
                ui.label(RichText::new(tr("tutor-your-turn")).color(skin.accent_2).size(skin.small_size()));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let button = |ui: &mut Ui, text: String, main: bool, what: Press| {
                    let ink = if main { skin.on_accent } else { skin.text };
                    let mut button = egui::Button::new(RichText::new(text).color(ink)).min_size(Vec2::new(0.0, crate::skin::CONTROL));
                    if main {
                        button = button.fill(skin.accent);
                    }
                    let button = ui.add(button);
                    noted(&button, what);
                    button.clicked().then_some(what)
                };
                let back = ui.add_enabled_ui(at > 0, |ui| button(ui, format!("{}  {}", icon::CARET_LEFT, tr("tutor-back")), false, Press::Back)).inner;
                let (glyph, name) = if showing { (icon::PAUSE, "tutor-pause") } else { (icon::PLAY, "tutor-show") };
                let play = button(ui, format!("{glyph}  {}", tr(name)), to_do && !showing, Press::Show);
                let next = button(ui, format!("{}  {}", tr(if last { "tutor-finish" } else { "tutor-next" }), icon::CARET_RIGHT), !to_do && !showing, Press::Next);
                pressed = pressed.or(back).or(play).or(next);
            });
            if showing && phase == Phase::Read {
                // How long this step is still shown to be read.
                let (line, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 3.0), Sense::hover());
                ui.painter().rect_filled(Rect::from_min_size(line.min, Vec2::new(line.width() * waited, line.height())), 1.5, skin.accent_2);
            }
        });
    });
    let rect = shown.response.rect;
    note(ctx, "tutor-card", rect);
    if (rect.size() - size).length() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(size_id, rect.size()));
        ctx.request_repaint();
    }
    if let Some(what) = pressed {
        tutor::press(app, what);
        ctx.request_repaint();
    }
}

/// Remember where a button of the card is: while a step is shown, the real
/// mouse finds it by that.
fn noted(button: &egui::Response, what: Press) {
    if let Some((_, name)) = BUTTONS.iter().find(|b| b.0 == what).filter(|_| button.enabled()) {
        note(&button.ctx, name, button.rect);
    }
}

/// How far the lesson is: one short line for each step.
fn dots(ui: &mut Ui, skin: &Skin, at: usize, all: usize) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 4.0, 4.0), Sense::hover());
    let gap = 3.0;
    let wide = (rect.width() + gap) / all as f32 - gap;
    for n in 0..all {
        let bar = Rect::from_min_size(rect.min + Vec2::new(n as f32 * (wide + gap), 0.0), Vec2::new(wide, rect.height()));
        ui.painter().rect_filled(bar, 2.0, if n <= at { skin.accent } else { skin.track() });
    }
}

// ---- the hand ---------------------------------------------------------------

fn hand(app: &App, ctx: &egui::Context) {
    let Some(run) = app.tutor.run.as_ref().filter(|r| r.showing) else { return };
    let skin = &app.skin;
    let now = ctx.input(|i| i.time);
    let painter = ctx.layer_painter(LayerId::new(Order::Debug, Id::unique("tutor-hand")));
    let Hand { at, down, clicked, .. } = run.hand;
    let since = (now - clicked) as f32;
    if down || (0.0..0.5).contains(&since) {
        let part = if down { 0.3 } else { since / 0.5 };
        painter.circle(at, 8.0 + 16.0 * part, faded(skin.accent, 0.25 * (1.0 - part)), Stroke::new(2.5, faded(skin.accent, 1.0 - part * 0.8)));
    }
    // The usual arrow, larger, with an edge that is seen on any ground.
    let k = 1.5;
    let point = |x: f32, y: f32| at + Vec2::new(x, y) * k;
    let (left, right) = ([(0.0, 0.0), (0.0, 16.5), (3.9, 12.9)], [(0.0, 0.0), (3.9, 12.9), (6.6, 12.1), (11.9, 12.0)]);
    let tail = [(3.9, 12.9), (6.5, 19.0), (9.2, 17.9), (6.6, 12.1)];
    let outline = [(0.0, 0.0), (0.0, 16.5), (3.9, 12.9), (6.5, 19.0), (9.2, 17.9), (6.6, 12.1), (11.9, 12.0)];
    let (ink, rim) = if skin.dark { (skin.text, skin.background) } else { (skin.background, skin.text) };
    for shape in [&left[..], &right[..], &tail[..]] {
        painter.add(Shape::convex_polygon(shape.iter().map(|p| point(p.0, p.1)).collect(), ink, Stroke::NONE));
    }
    painter.add(Shape::closed_line(outline.iter().map(|p| point(p.0, p.1)).collect(), Stroke::new(1.6, rim)));
    if now - run.typed.1 < 1.2 && !run.typed.0.is_empty() {
        let galley = painter.layout_no_wrap(format!("{}  {}", icon::KEYBOARD, run.typed.0), skin.font(16.0), skin.on_accent);
        let rect = Align2::LEFT_TOP.anchor_size(at + Vec2::new(26.0, 26.0), galley.size() + Vec2::new(18.0, 10.0));
        painter.rect_filled(rect, skin.radius, skin.accent);
        painter.galley(rect.min + Vec2::new(9.0, 5.0), galley, skin.on_accent);
    }
    ctx.set_cursor_icon(egui::CursorIcon::None);
}

// ---- the list ---------------------------------------------------------------

/// About how many minutes a lesson takes when it is shown.
fn minutes(lesson: &lessons::Lesson) -> u32 {
    let letters: usize = (0..lesson.steps.len()).flat_map(|n| lesson.texts(n)).map(|k| tr(&k).chars().count()).sum();
    ((letters as f32 / 16.0 + lesson.steps.len() as f32 * 6.0) / 60.0).ceil().max(1.0) as u32
}

fn list(app: &mut App, ctx: &egui::Context) {
    if !app.tutor.list {
        return;
    }
    let skin = app.skin.clone();
    let mut open = true;
    let mut begin = None;
    let room = ctx.content_rect();
    let window = egui::Window::new(format!("{}  {}", icon::GRADUATION_CAP, tr("help-lessons").trim_end_matches('…'))).id(Id::unique("lessons-window"));
    window.pivot(Align2::CENTER_CENTER).default_pos(room.center()).frame(skin.window()).collapsible(false).resizable(false).open(&mut open).show(ctx, |ui| crate::access::kept(ui, "lessons", |ui| {
        ui.set_width(460.0f32.min(room.width() - 60.0));
        ui.horizontal_top(|ui| {
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                crate::ui::help_button(ui, "tutorials", &tr("help-lessons"));
                ui.with_layout(Layout::top_down(Align::Min), |ui| ui.add(egui::Label::new(RichText::new(tr("lessons-how")).color(skin.muted)).wrap()));
            });
        });
        crate::access::start(ui);
        let high = (room.height() - 200.0).clamp(120.0, 520.0);
        egui::ScrollArea::vertical().id_salt("lessons-list").max_height(high).min_scrolled_height(high).show(ui, |ui| {
            for group in lessons::GROUPS {
                ui.add_space(8.0);
                ui.label(RichText::new(tr(group)).strong().color(skin.muted));
                for lesson in lessons::all().filter(|l| l.group == group) {
                    let done = app.settings.lessons_done.iter().any(|k| k == lesson.key);
                    if row(ui, &skin, lesson, done) {
                        begin = Some(lesson);
                    }
                }
            }
            crate::access::follow(ui);
        });
    }));
    if let Some(lesson) = begin {
        tutor::begin(app, lesson);
    } else if !open {
        app.tutor.list = false;
    }
}

/// One lesson: its sign, its name and what is learned, and whether it is done.
fn row(ui: &mut Ui, skin: &Skin, lesson: &'static lessons::Lesson, done: bool) -> bool {
    let name = tr(&format!("lesson-{}", lesson.key));
    let (side, right) = (48.0, 70.0);
    let wide = ui.available_width();
    let about = ui.painter().layout(tr(&format!("lesson-{}-about", lesson.key)), skin.font(12.0), skin.muted, wide - side - right);
    let title = ui.painter().layout_no_wrap(name.clone(), skin.font(14.5), skin.text);
    let high = title.size().y + about.size().y + 20.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(wide, high), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let said = if done { crate::access::of(&name, &tr("lessons-done")) } else { name };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
    note(ui.ctx(), lesson.key, rect);
    let painter = ui.painter();
    painter.rect(rect, skin.radius, if response.hovered() || response.has_focus() { skin.hover } else { skin.elevated }, skin.outline(), StrokeKind::Inside);
    painter.text(Pos2::new(rect.left() + side / 2.0, rect.center().y), Align2::CENTER_CENTER, lesson.icon, skin.font(24.0), skin.accent_2);
    let top = rect.top() + 9.0;
    let under = top + title.size().y + 2.0;
    painter.galley(Pos2::new(rect.left() + side, top), title, skin.text);
    painter.galley(Pos2::new(rect.left() + side, under), about, skin.muted);
    let edge = Pos2::new(rect.right() - 12.0, rect.center().y);
    if done {
        painter.text(edge, Align2::RIGHT_CENTER, icon::CHECK_CIRCLE, skin.font(18.0), skin.success);
    } else {
        painter.text(edge, Align2::RIGHT_CENTER, trf("lessons-minutes", &[&minutes(lesson)]), skin.font(12.0), skin.muted);
    }
    ui.add_space(4.0);
    response.clicked()
}
