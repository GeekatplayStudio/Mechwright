//! The window in which the outline of a drawn part is changed: corners and
//! lines to drag, sizes to type, and rules that go on holding whatever is
//! changed. Every change goes straight to the part, so it is seen in the
//! views and each is one step of Undo.

use eframe::egui::{self, Align, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::profile::Pt;
use gp_kernel::scene::Id;
use gp_kernel::pieces;
use gp_kernel::shape::Shape;
use gp_kernel::sketch::{self, Rule, Sketch};

use crate::app::App;
use crate::i18n::{tr, trf};
use crate::skin::Skin;

/// A line or a corner of the outline, by its number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Thing {
    Line(usize),
    Corner(usize),
}
use Thing::{Corner, Line};

/// How the outline lies in the drawing: what is in the middle, and points
/// of the screen for a millimetre.
#[derive(Clone, Copy)]
struct Map {
    middle: Pt,
    scale: f32,
    at: Pos2,
}

impl Map {
    fn to(&self, p: Pt) -> Pos2 {
        self.at + Vec2::new((p[0] - self.middle[0]) as f32, -(p[1] - self.middle[1]) as f32) * self.scale
    }
    fn from(&self, p: Pos2) -> Pt {
        let d = (p - self.at) / self.scale;
        [self.middle[0] + f64::from(d.x), self.middle[1] - f64::from(d.y)]
    }
}

struct Drag {
    what: Thing,
    from: Pt,
    start: Sketch,
    map: (Pt, f32),
}

#[derive(Default)]
pub struct State {
    /// The part whose outline is open, or that of a piece of it.
    pub of: Option<Id>,
    piece: Vec<usize>,
    pub chosen: Vec<Thing>,
    /// Why the last change was refused.
    pub refused: Option<String>,
    drag: Option<Drag>,
}

/// The part whose outline would be opened.
pub fn candidate(app: &App) -> Option<Id> {
    let [id] = app.selection[..] else { return None };
    let piece = crate::pieces::chosen(app).map(|c| c.1).unwrap_or_default();
    sketch::of(shape_of(&app.doc.part(id)?.shape, &piece)?).map(|_| id)
}

/// The shape of a part, or of a piece of it.
fn shape_of<'a>(shape: &'a Shape, piece: &[usize]) -> Option<&'a Shape> {
    if piece.is_empty() { Some(shape) } else { pieces::get(shape, piece).map(|c| &c.shape) }
}

pub fn open(app: &mut App) {
    if let Some(id) = candidate(app) {
        app.outline = State { of: Some(id), piece: crate::pieces::chosen(app).map(|c| c.1).unwrap_or_default(), ..State::default() };
    }
}

pub fn close(app: &mut App) {
    app.outline = State::default();
}

/// Give the part another outline, or keep the old one and say why.
pub fn change(app: &mut App, next: gp_kernel::Result<Sketch>) -> bool {
    let Some(part) = app.outline.of.and_then(|id| app.doc.parts.iter_mut().find(|p| p.id == id)) else { return false };
    let piece = &app.outline.piece;
    let Some((old, width)) = shape_of(&part.shape, piece).and_then(sketch::of) else { return false };
    let tried = next.and_then(|s| {
        let mut shape = part.shape.clone();
        match piece[..] {
            [] => sketch::put(&mut shape, s, width),
            _ => pieces::get_mut(&mut shape, piece).into_iter().for_each(|c| sketch::put(&mut c.shape, s.clone(), width)),
        };
        // What cannot be built, such as a hollow without room, is refused.
        gp_kernel::guarded(|| gp_kernel::shape::build(&shape, &part.fill, &app.fonts)).map(|_| shape)
    });
    match tried {
        Ok(shape) => {
            app.outline.refused = None;
            let corners = shape_of(&shape, piece).and_then(sketch::of).map_or(0, |s| s.0.points.len());
            if corners != old.points.len() {
                app.outline.chosen.clear();
            }
            part.shape = shape;
            true
        }
        Err(e) => {
            app.outline.refused = Some(said(&e.to_string()));
            false
        }
    }
}

/// A refusal of the kernel in the words of the window.
fn said(error: &str) -> String {
    const WORDS: &[(&str, &str)] = &[
        ("cannot all be kept", "outline-no-clash"),
        ("cross itself", "outline-no-cross"),
        ("no length", "outline-no-length"),
        ("does not fit on its lines", "outline-no-round"),
        ("up to", "outline-no-many"),
        ("at least", "outline-no-few"),
        ("more than 0 and less than 180", "outline-no-angle"),
    ];
    WORDS.iter().find(|w| error.contains(w.0)).map_or_else(|| trf("outline-no-build", &[&error]), |w| tr(w.1))
}

fn short(v: f64) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A rule in words. Lines and corners count from 1 here.
fn in_words(rule: &Rule) -> String {
    let n = |i: usize| i + 1;
    match *rule {
        Rule::Level { line } => trf("outline-is-level", &[&n(line)]),
        Rule::Upright { line } => trf("outline-is-upright", &[&n(line)]),
        Rule::Parallel { line, to } => trf("outline-is-parallel", &[&n(line), &n(to)]),
        Rule::Square { line, to } => trf("outline-is-square", &[&n(line), &n(to)]),
        Rule::Equal { line, to } => trf("outline-is-equal", &[&n(line), &n(to)]),
        Rule::Length { line, mm } => trf("outline-is-long", &[&n(line), &short(mm)]),
        Rule::Angle { line, to, degrees } => trf("outline-is-angle", &[&n(line), &n(to), &short(degrees)]),
        Rule::Place { corner, .. } => trf("outline-is-kept", &[&n(corner)]),
        Rule::Distance { corner, to, mm } => trf("outline-is-apart", &[&n(corner), &n(to), &short(mm)]),
        Rule::Offset { corner, line, mm } => trf("outline-is-off", &[&n(corner), &n(line), &short(mm)]),
    }
}

fn glyph(rule: &Rule) -> &'static str {
    match rule {
        Rule::Level { .. } => icon::ARROWS_HORIZONTAL,
        Rule::Upright { .. } => icon::ARROWS_VERTICAL,
        Rule::Parallel { .. } => icon::PARALLELOGRAM,
        Rule::Square { .. } => icon::SQUARE,
        Rule::Equal { .. } => icon::EQUALS,
        Rule::Length { .. } => icon::LOCK_SIMPLE,
        Rule::Angle { .. } => icon::ANGLE,
        Rule::Place { .. } => icon::PUSH_PIN,
        Rule::Distance { .. } => icon::LINE_SEGMENT,
        Rule::Offset { .. } => icon::RULER,
    }
}

fn name(s: &Sketch, thing: Thing) -> String {
    match thing {
        Line(l) => trf("outline-line", &[&(l + 1), &short(s.length(l))]),
        Corner(c) => trf("outline-corner", &[&(c + 1), &short(s.points[c][0]), &short(s.points[c][1])]),
    }
}

/// What a click on `thing` leaves chosen.
fn pick(chosen: &mut Vec<Thing>, thing: Option<Thing>, more: bool) {
    match thing {
        None if !more => chosen.clear(),
        None => {}
        Some(t) if more => match chosen.iter().position(|c| *c == t) {
            Some(i) => drop(chosen.remove(i)),
            None => {
                // Rules are about two things at most.
                if chosen.len() > 1 {
                    chosen.remove(0);
                }
                chosen.push(t);
            }
        },
        Some(t) => *chosen = vec![t],
    }
}

/// What the user asked for in this frame.
enum Ask {
    Change(gp_kernel::Result<Sketch>),
    Drop(usize),
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(id) = app.outline.of else { return };
    let Some((s, width)) = app.doc.part(id).and_then(|p| sketch::of(shape_of(&p.shape, &app.outline.piece)?)) else { return close(app) };
    let locked = app.doc.part(id).is_some_and(|p| p.locked);
    let title = app.doc.part(id).map_or_else(String::new, |p| match pieces::get(&p.shape, &app.outline.piece) {
        Some(c) if !c.name.is_empty() => format!("{}, {}", p.name, c.name),
        _ => p.name.clone(),
    });
    app.outline.chosen.retain(|t| match t {
        Line(l) => *l < s.lines(),
        Corner(c) => *c < s.points.len(),
    });
    let skin = app.skin.clone();
    let mut open = true;
    let mut done = false;
    let mut ask = None;
    let window = egui::Window::new(format!("{}  {}: {title}", icon::BEZIER_CURVE, tr("modify-outline").trim_end_matches('…'))).id(egui::Id::unique("outline-window"));
    window.default_pos(app.dialog_pos()).frame(skin.window()).collapsible(false).resizable(false).open(&mut open).show(ui.ctx(), |ui| crate::access::kept(ui, "outline", |ui| {
        let room = ui.ctx().content_rect();
        let wide = 670.0f32.min(room.width() - 60.0);
        ui.set_width(wide);
        let foot = ui.spacing().interact_size.y + 2.0 * ui.spacing().item_spacing.y + 8.0;
        crate::access::tall_over(ui, foot, |ui| {
            let beside = wide > 560.0;
            let side = 280.0;
            let size = if beside { Vec2::new(wide - side - 12.0, 392.0f32.min(room.height() - 170.0).max(200.0)) } else { Vec2::new(wide, 220.0) };
            let layout = if beside { Layout::left_to_right(Align::Min) } else { Layout::top_down(Align::Min) };
            ui.with_layout(layout, |ui| {
                let dragged = drawing(app, ui, &skin, &s, width, size, locked);
                ui.allocate_ui_with_layout(Vec2::new(if beside { side } else { wide }, size.y), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(if beside { side } else { wide });
                    ask = controls(app, ui, &skin, &s, locked);
                });
                ask = dragged.map(Ask::Change).or(ask.take());
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            done = crate::ui::primary_button(ui, &skin, &tr("action-done")).clicked();
            let free = s.free();
            let text = if free == 0 { tr("outline-all-set") } else { trf("outline-free", &[&free]) };
            ui.label(RichText::new(text).color(skin.muted)).on_hover_text(tr("outline-free-hint"));
            // Only a wall can have two ends.
            if width > 0.0 {
                let mut closed = s.closed;
                let few = s.points.len() < 3;
                if ui.add_enabled_ui(!locked && !few, |ui| crate::ui::checkbox(ui, &mut closed, tr("label-closed"))).inner.on_disabled_hover_text(tr(if locked { "why-locked" } else { "outline-no-few" })).changed() {
                    ask = Some(Ask::Change(s.joined(closed)));
                }
            }
        });
    }));
    match ask {
        Some(Ask::Change(next)) => drop(change(app, next)),
        Some(Ask::Drop(i)) => {
            let mut next = s;
            next.rules.remove(i);
            change(app, Ok(next));
        }
        None => {}
    }
    if !open || done {
        close(app);
    }
}

/// How the outline fits into the drawing.
fn fitted(s: &Sketch, width: f64, rect: Rect) -> Map {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &s.points {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] - width / 2.0);
            hi[k] = hi[k].max(p[k] + width / 2.0);
        }
    }
    // Room at the sides for the sizes beside the lines.
    let inside = rect.shrink2(Vec2::new(84.0, 32.0));
    let scale = (f64::from(inside.width()) / (hi[0] - lo[0]).max(1.0)).min(f64::from(inside.height()) / (hi[1] - lo[1]).max(1.0));
    Map { middle: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0], scale: scale as f32, at: rect.center() }
}

fn near_line(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    let t = ((p - a).dot(d) / d.length_sq().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + d * t)
}

/// The outline itself. Gives back what dragging makes of it.
fn drawing(app: &mut App, ui: &mut Ui, skin: &Skin, s: &Sketch, width: f64, size: Vec2, locked: bool) -> Option<gp_kernel::Result<Sketch>> {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, trf("outline-drawing", &[&s.lines()])));
    let mut map = fitted(s, width, rect);
    if let Some(d) = &app.outline.drag {
        // It does not run away under the pointer.
        (map.middle, map.scale) = d.map;
    }
    let (free, more) = ui.input(|i| (i.modifiers.command, i.modifiers.command || i.modifiers.shift));
    let hit = |p: Pos2| {
        let corner = (0..s.points.len()).map(|c| (map.to(s.points[c]).distance(p), Corner(c))).filter(|c| c.0 < 10.0).min_by(|a, b| a.0.total_cmp(&b.0));
        let line = (0..s.lines()).map(|l| {
            let [a, b] = s.ends(l).map(|c| map.to(s.points[c]));
            (near_line(p, a, b), Line(l))
        }).filter(|l| l.0 < 8.0).min_by(|a, b| a.0.total_cmp(&b.0));
        corner.or(line).map(|h| h.1)
    };
    let over = response.hover_pos().and_then(hit);
    if response.clicked() {
        pick(&mut app.outline.chosen, response.interact_pointer_pos().and_then(hit), more);
    }
    let mut made = None;
    if response.drag_started() && !locked {
        let from = ui.input(|i| i.pointer.press_origin());
        if let Some((what, from)) = from.and_then(|p| Some((hit(p)?, map.from(p)))) {
            app.outline.chosen = vec![what];
            app.outline.drag = Some(Drag { what, from, start: s.clone(), map: (map.middle, map.scale) });
        }
    }
    if let (Some(d), Some(p)) = (&app.outline.drag, response.interact_pointer_pos()) && response.dragged() {
        let now = map.from(p);
        let by = [now[0] - d.from[0], now[1] - d.from[1]];
        // The corner goes to the grid; a line goes by whole steps.
        let to = match d.what {
            Corner(c) => {
                let at = d.start.points[c];
                vec![(c, [app.snap(at[0] + by[0], free), app.snap(at[1] + by[1], free)])]
            }
            Line(l) => {
                let by = by.map(|v| app.snap(v, free));
                d.start.ends(l).map(|c| (c, [d.start.points[c][0] + by[0], d.start.points[c][1] + by[1]])).to_vec()
            }
        };
        let held = d.start.rules.iter().any(|r| matches!(r, Rule::Place { corner, .. } if to.iter().any(|t| t.0 == *corner)));
        if held {
            app.outline.refused = Some(tr("outline-no-held"));
        } else if to.iter().any(|(c, p)| *p != d.start.points[*c]) || *s != d.start {
            made = Some(d.start.moved(&to));
        }
    }
    if response.drag_stopped() {
        app.outline.drag = None;
    }
    if over.is_some() {
        ui.ctx().set_cursor_icon(if locked { egui::CursorIcon::Default } else { egui::CursorIcon::Grab });
    }

    let paint = ui.painter_at(rect);
    paint.rect_filled(rect, skin.corner(), skin.input);
    // The grid, as coarse as it has to be to stay quiet.
    let mut step = app.settings.grid_step.max(0.01);
    while (step as f32) * map.scale < 9.0 {
        step *= if (step as f32) * map.scale < 2.0 { 10.0 } else { 5.0 };
    }
    let thin = Stroke::new(1.0, skin.lit(skin.input, 0.06));
    let (low, high) = (map.from(rect.left_bottom()), map.from(rect.right_top()));
    for k in 0..2 {
        let mut at = (low[k] / step).ceil() * step;
        while at < high[k] {
            let p = map.to([at, at]);
            paint.line_segment(if k == 0 { [Pos2::new(p.x, rect.top()), Pos2::new(p.x, rect.bottom())] } else { [Pos2::new(rect.left(), p.y), Pos2::new(rect.right(), p.y)] }, thin);
            at += step;
        }
    }
    if width > 0.0 && let Ok(wall) = s.profile(width, 48) {
        for edge in wall.outline(48) {
            paint.add(egui::Shape::closed_line(edge.iter().map(|p| map.to(*p)).collect(), Stroke::new(1.0, skin.muted)));
        }
    }
    let round = !s.rounds.is_empty();
    let chosen = |t: Thing| app.outline.chosen.contains(&t);
    let lit = |l: usize| chosen(Line(l)) || over == Some(Line(l));
    let line = |l: usize, stroke| {
        paint.line_segment(s.ends(l).map(|c| map.to(s.points[c])), stroke);
    };
    for l in (0..s.lines()).filter(|l| !lit(*l)) {
        line(l, if round { Stroke::new(1.0, skin.lit(skin.input, 0.25)) } else { Stroke::new(2.0, skin.text) });
    }
    if round && let Ok(points) = s.drawn(48) {
        let points: Vec<Pos2> = points.into_iter().map(|p| map.to(p)).collect();
        let stroke = Stroke::new(2.0, skin.text);
        paint.add(if s.closed { egui::Shape::closed_line(points, stroke) } else { egui::Shape::line(points, stroke) });
    }
    for l in (0..s.lines()).filter(|l| lit(*l)) {
        line(l, Stroke::new(3.0, if chosen(Line(l)) { skin.accent_2 } else { skin.text }));
    }
    // The sizes stand outside. An open line has no outside: away from its
    // middle.
    let n = s.points.len();
    let area: f64 = (0..n).map(|i| s.points[i][0] * s.points[(i + 1) % n][1] - s.points[(i + 1) % n][0] * s.points[i][1]).sum();
    let middle = map.to(s.points.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / s.points.len() as f64, a[1] + p[1] / s.points.len() as f64]));
    // With very many lines only those that matter carry their size.
    let many = s.lines() > 14;
    for l in 0..s.lines() {
        let marks: String = s.rules.iter().filter(|r| r.about().0.contains(&l)).map(glyph).collect::<Vec<_>>().concat();
        if many && marks.is_empty() && !chosen(Line(l)) && over != Some(Line(l)) {
            continue;
        }
        let [a, b] = s.ends(l).map(|c| map.to(s.points[c]));
        let mid = a + (b - a) * 0.5;
        let mut out = (b - a).rot90().normalized();
        if if s.closed { out.dot((b - a).rot90()) * area as f32 > 0.0 } else { out.dot(mid - middle) < 0.0 } {
            out = -out;
        }
        let set = s.rules.iter().any(|r| matches!(r, Rule::Length { line, .. } if *line == l));
        let text = format!("{} · {} {marks}", l + 1, short(s.length(l)));
        let color = if chosen(Line(l)) { skin.accent_2 } else if set { skin.text } else { skin.muted };
        let text = paint.layout_no_wrap(text.trim_end().to_owned(), skin.font(11.0), color);
        // Beside the line whichever way it runs.
        let away = 7.0 + out.x.abs() * text.size().x / 2.0 + out.y.abs() * text.size().y / 2.0;
        let place = Rect::from_center_size(mid + out * away, text.size());
        let shift = Vec2::new((rect.left() + 2.0 - place.left()).max(0.0) - (place.right() - rect.right() + 2.0).max(0.0), (rect.top() + 2.0 - place.top()).max(0.0) - (place.bottom() - rect.bottom() + 2.0).max(0.0));
        paint.galley(place.min + shift, text, color);
    }
    for c in 0..s.points.len() {
        let at = map.to(s.points[c]);
        let (r, color) = if chosen(Corner(c)) { (6.0, skin.accent_2) } else if over == Some(Corner(c)) { (6.0, skin.text) } else { (4.0, skin.text) };
        paint.circle(at, r, color, Stroke::new(1.0, skin.input));
        if s.rules.iter().any(|r| matches!(r, Rule::Place { corner, .. } if *corner == c)) {
            paint.text(at + Vec2::new(8.0, -8.0), egui::Align2::LEFT_BOTTOM, icon::PUSH_PIN, skin.font(13.0), skin.accent_2);
        }
    }
    if response.has_focus() {
        paint.rect_stroke(rect, skin.corner(), skin.focus_ring(), egui::StrokeKind::Inside);
    }
    if let Some(t) = over.filter(|_| app.outline.drag.is_none()) {
        response.on_hover_text_at_pointer(name(s, t));
    }
    made
}

/// A number with a lock beside it: typing the number sets the lock.
fn sized(ui: &mut Ui, label: &str, value: f64, unit: &str, set: Option<usize>, rule: impl Fn(f64) -> Rule, s: &Sketch) -> Option<Ask> {
    let mut out = None;
    let text = tr(label);
    crate::forms::row(ui, &text, None, |ui| {
        let mut v = value;
        let field = crate::number::in_unit(&mut v, unit).speed(0.1).range(0.0..=if unit == " mm" { 10_000.0 } else { 179.9 }).max_decimals(3).suffix(unit);
        if ui.add(field).changed() {
            out = Some(Ask::Change(s.with(rule(v))));
        }
        let mut keep = set.is_some();
        let lock = crate::ui::checkbox(ui, &mut keep, tr("outline-keep")).on_hover_text(tr("outline-keep-hint"));
        lock.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, keep, crate::access::of(&text, &tr("outline-keep"))));
        if lock.changed() {
            out = Some(match set {
                Some(i) => Ask::Drop(i),
                None => Ask::Change(s.with(rule(value))),
            });
        }
    });
    out
}

/// A rule that is on or off.
fn switch(ui: &mut Ui, s: &Sketch, rule: Rule, label: &str) -> Option<Ask> {
    let on = s.rules.iter().position(|r| {
        let same = |a: (Vec<usize>, Vec<usize>)| {
            let mut l = a.0;
            l.sort_unstable();
            (l, a.1)
        };
        std::mem::discriminant(r) == std::mem::discriminant(&rule) && same(r.about()) == same(rule.about())
    });
    let hint = tr(&format!("{label}-hint"));
    let button = egui::Button::new(format!("{}  {}", glyph(&rule), tr(label))).selected(on.is_some());
    ui.add(button).on_hover_text(hint).clicked().then(|| on.map_or_else(|| Ask::Change(s.with(rule)), Ask::Drop))
}

/// The numbers and rules for what is chosen, and the list of all rules.
fn controls(app: &mut App, ui: &mut Ui, skin: &Skin, s: &Sketch, locked: bool) -> Option<Ask> {
    let mut ask = None;
    let quiet = |ui: &mut Ui, text: String| drop(ui.add(egui::Label::new(RichText::new(text).color(skin.muted).small()).wrap()));
    let chosen = app.outline.chosen.clone();
    let title = match chosen[..] {
        [] => tr("outline-nothing"),
        [t] => name(s, t),
        [a, b, ..] => format!("{} + {}", name(s, a), name(s, b)),
    };
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| crate::ui::help_button(ui, "outlines-with-rules", &tr("modify-outline")));
    });
    crate::access::start(ui);
    // Every line and corner by key and by number.
    let more = ui.input(|i| i.modifiers.command || i.modifiers.shift);
    egui::ScrollArea::vertical().id_salt("outline-things").max_height(64.0).show(ui, |ui| {
        for (key, count, thing) in [("outline-lines", s.lines(), Line as fn(usize) -> Thing), ("outline-corners", s.points.len(), Corner as fn(usize) -> Thing)] {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.label(RichText::new(tr(key)).color(skin.muted));
                for i in 0..count {
                    let t = thing(i);
                    let r = crate::access::tip(ui.selectable_label(chosen.contains(&t), (i + 1).to_string()), name(s, t));
                    if r.clicked() {
                        pick(&mut app.outline.chosen, Some(t), more);
                    }
                }
            });
        }
    });
    ui.add_space(4.0);
    if locked {
        quiet(ui, tr("why-locked"));
    }
    ui.add_enabled_ui(!locked, |ui| {
        let at = |f: &dyn Fn(&Rule) -> bool| s.rules.iter().position(f);
        match chosen[..] {
            [] => quiet(ui, tr("outline-how")),
            [Line(l)] => {
                ask = sized(ui, "label-length", s.length(l), " mm", at(&|r| matches!(r, Rule::Length { line, .. } if *line == l)), |mm| Rule::Length { line: l, mm }, s);
                ui.horizontal_wrapped(|ui| {
                    for (rule, label) in [(Rule::Level { line: l }, "outline-level"), (Rule::Upright { line: l }, "outline-upright")] {
                        ask = switch(ui, s, rule, label).or(ask.take());
                    }
                    if ui.button(format!("{}  {}", icon::PLUS, tr("outline-split"))).on_hover_text(tr("outline-split-hint")).clicked() {
                        ask = Some(Ask::Change(s.split(l)));
                    }
                });
                quiet(ui, tr("outline-second-line"));
            }
            [Corner(c)] => {
                let p = s.points[c];
                let held = at(&|r| matches!(r, Rule::Place { corner, .. } if *corner == c));
                crate::forms::row(ui, &tr("outline-place"), None, |ui| {
                    for k in 0..2 {
                        let mut v = p[k];
                        let axis = ["X ", "Y "][k];
                        if ui.add(crate::number::mm(&mut v).speed(0.1).range(-10_000.0..=10_000.0).max_decimals(3).prefix(axis)).changed() {
                            let mut to = p;
                            to[k] = v;
                            ask = Some(Ask::Change(if held.is_some() { s.with(Rule::Place { corner: c, at: to }) } else { s.moved(&[(c, to)]) }));
                        }
                    }
                });
                let inner = s.closed || c > 0 && c + 1 < s.points.len();
                if inner {
                    crate::forms::row(ui, &tr("outline-round"), None, |ui| {
                        let mut r = s.radius(c);
                        if crate::ui::mm(ui, &mut r).changed() {
                            ask = Some(Ask::Change(s.rounded(c, r)));
                        }
                    });
                    let n = s.points.len();
                    let (a, b) = ((c + n - 1) % n, c);
                    ask = sized(ui, "outline-angle", s.angle(a, b), "°", at(&|r| matches!(r, Rule::Angle { line, to, .. } if (*line, *to) == (a, b) || (*line, *to) == (b, a))), |degrees| Rule::Angle { line: a, to: b, degrees }, s).or(ask.take());
                }
                ui.horizontal_wrapped(|ui| {
                    ask = switch(ui, s, Rule::Place { corner: c, at: p }, "outline-hold").or(ask.take());
                    let few = s.points.len() <= if s.closed { 3 } else { 2 };
                    ui.add_enabled_ui(!few, |ui| {
                        if ui.button(format!("{}  {}", icon::TRASH, tr("outline-remove"))).on_hover_text(tr("outline-remove-hint")).on_disabled_hover_text(tr("outline-no-few")).clicked() {
                            ask = Some(Ask::Change(s.without(c)));
                        }
                    });
                });
                quiet(ui, tr("outline-second-corner"));
            }
            [Line(a), Line(b), ..] => {
                ask = sized(ui, "outline-angle", s.angle(a, b), "°", at(&|r| matches!(r, Rule::Angle { line, to, .. } if (*line, *to) == (a, b) || (*line, *to) == (b, a))), |degrees| Rule::Angle { line: a, to: b, degrees }, s);
                ui.horizontal_wrapped(|ui| {
                    for (rule, label) in [(Rule::Parallel { line: b, to: a }, "outline-parallel"), (Rule::Square { line: b, to: a }, "outline-square"), (Rule::Equal { line: b, to: a }, "outline-equal")] {
                        ask = switch(ui, s, rule, label).or(ask.take());
                    }
                });
            }
            [Corner(a), Corner(b), ..] => {
                let d = (s.points[a][0] - s.points[b][0]).hypot(s.points[a][1] - s.points[b][1]);
                ask = sized(ui, "outline-distance", d, " mm", at(&|r| matches!(r, Rule::Distance { corner, to, .. } if (*corner, *to) == (a, b) || (*corner, *to) == (b, a))), |mm| Rule::Distance { corner: a, to: b, mm }, s);
            }
            [Corner(c), Line(l), ..] | [Line(l), Corner(c), ..] => {
                if s.ends(l).contains(&c) {
                    quiet(ui, tr("outline-on-line"));
                } else {
                    ask = sized(ui, "outline-distance", s.offset(c, l), " mm", at(&|r| matches!(r, Rule::Offset { corner, line, .. } if (*corner, *line) == (c, l))), |mm| Rule::Offset { corner: c, line: l, mm }, s);
                }
            }
        }
        if let Some(why) = &app.outline.refused {
            ui.add(egui::Label::new(RichText::new(format!("{}  {why}", icon::WARNING)).color(skin.danger)).wrap());
        }
        ui.add_space(6.0);
        if s.rules.is_empty() {
            quiet(ui, tr("outline-no-rules"));
            return;
        }
        ui.label(RichText::new(trf("outline-rules", &[&s.rules.len()])).color(skin.muted));
        egui::ScrollArea::vertical().id_salt("outline-rules").max_height(ui.available_height().max(110.0)).auto_shrink([false, true]).show(ui, |ui| {
            for (i, rule) in s.rules.iter().enumerate() {
                ui.horizontal(|ui| {
                    let words = in_words(rule);
                    if crate::access::tip(ui.add(egui::Button::new(icon::X).frame(false)), crate::access::of(&words, &tr("outline-drop"))).clicked() {
                        ask = Some(Ask::Drop(i));
                    }
                    let (lines, corners) = rule.about();
                    let about: Vec<Thing> = corners.into_iter().map(Corner).chain(lines.into_iter().map(Line)).collect();
                    if ui.add(egui::Button::selectable(about == chosen, format!("{}  {words}", glyph(rule))).truncate()).on_hover_text(words.as_str()).clicked() {
                        app.outline.chosen = about;
                    }
                });
            }
        });
    });
    ask
}
