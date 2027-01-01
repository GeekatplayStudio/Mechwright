//! The window in which the outline of a drawn part is changed: corners and
//! lines to drag, sizes to type, and rules that go on holding whatever is
//! changed. Every change goes straight to the part, so it is seen in the
//! views and each is one step of Undo.

use std::fmt::Write as _;

use eframe::egui::{self, Align, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::profile::Pt;
use gp_kernel::scene::Id;
use gp_kernel::pieces;
use gp_kernel::shape::Shape;
use gp_kernel::sizes::Field;
use gp_kernel::sketch::{self, Axis, MOST_BENT, Measure, Other, Rule, Sketch, Whole};

use crate::app::App;
use crate::i18n::{tr, trf};
use crate::skin::Skin;
use crate::variables::Book;

/// A line or a corner of the outline, by its number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Thing {
    Line(usize),
    Corner(usize),
    /// Of the other outline that is shown with this one.
    ThatLine(usize),
    ThatCorner(usize),
}
use Thing::{Corner, Line, ThatCorner, ThatLine};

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

/// What pulling does to what is held.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Move,
    Bend,
    Bore,
}

struct Drag {
    what: Thing,
    how: How,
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
    /// The part whose outline is shown with this one.
    pub beside: Option<Id>,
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
        let piece = crate::pieces::chosen(app).map(|c| c.1).unwrap_or_default();
        let beside = app.doc.part(id).and_then(|p| sketch::of(shape_of(&p.shape, &piece)?)).and_then(|s| s.0.others.first().map(|o| o.part));
        app.outline = State { of: Some(id), piece, beside, ..State::default() };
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
pub fn said(error: &str) -> String {
    const WORDS: &[(&str, &str)] = &[
        ("change it there", "outline-no-followed"),
        ("that far inside", "outline-no-far"),
        ("runs along a straight", "outline-why-along"),
        ("middle of a hole", "outline-why-hole"),
        ("follows this one already", "outline-no-loop"),
        ("follows another one already", "outline-no-second"),
        ("another piece of that part", "outline-no-second"),
        ("same direction", "outline-no-direction"),
        ("scaled or bent as a whole", "outline-no-formed"),
        ("no outline to follow", "outline-no-other"),
        ("can be followed as a whole", "outline-why-closed"),
        ("cannot all be kept", "outline-no-clash"),
        ("cross itself", "outline-no-cross"),
        ("no length", "outline-no-length"),
        ("does not fit on its lines", "outline-no-round"),
        ("can be bent by up to", "outline-no-bend"),
        ("at a bent line", "outline-why-round"),
        ("run into each other", "outline-why-smooth"),
        ("a radius must be", "outline-no-radius"),
        ("hole must be", "outline-no-hole"),
        ("outside the outline", "outline-no-outside"),
        ("leave nothing", "outline-no-nothing"),
        ("outline can have holes", "outline-why-filled"),
        ("a length must be", "outline-no-length"),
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
fn in_words(s: &Sketch, rule: &Rule, called: &dyn Fn(Id) -> String) -> String {
    let n = |i: usize| i + 1;
    let arc = |l: usize| s.bend(l) != 0.0;
    let c = |c: usize| plain_name(s, Corner(c));
    let words = match *rule {
        Rule::Equal { line, to } if arc(line) && arc(to) => trf("outline-is-alike", &[&n(line), &n(to)]),
        Rule::Length { line, mm } if arc(line) => trf("outline-is-span", &[&n(line), &short(mm)]),
        Rule::Radius { line, mm } => trf("outline-is-radius", &[&n(line), &short(mm)]),
        Rule::Smooth { line, to } => trf("outline-is-smooth", &[&n(line), &n(to)]),
        Rule::Mirror { corner, to, across } if corner == to => trf(if across == Axis::Y { "outline-is-centred-y" } else { "outline-is-centred-x" }, &[&c(corner)]),
        Rule::Mirror { corner, to, across } => trf(if across == Axis::Y { "outline-is-mirror-y" } else { "outline-is-mirror-x" }, &[&c(corner), &c(to)]),
        Rule::Level { line } => trf("outline-is-level", &[&n(line)]),
        Rule::Upright { line } => trf("outline-is-upright", &[&n(line)]),
        Rule::Parallel { line, to } => trf("outline-is-parallel", &[&n(line), &n(to)]),
        Rule::Square { line, to } => trf("outline-is-square", &[&n(line), &n(to)]),
        Rule::Equal { line, to } => trf("outline-is-equal", &[&n(line), &n(to)]),
        Rule::Length { line, mm } => trf("outline-is-long", &[&n(line), &short(mm)]),
        Rule::Angle { line, to, degrees } => trf("outline-is-angle", &[&n(line), &n(to), &short(degrees)]),
        Rule::Place { corner, .. } => trf("outline-is-kept", &[&c(corner)]),
        Rule::Distance { corner, to, mm } => trf("outline-is-apart", &[&c(corner), &c(to), &short(mm)]),
        Rule::Offset { corner, line, mm } => trf("outline-is-off", &[&c(corner), &n(line), &short(mm)]),
        Rule::Over { corner, part, of, mm } => {
            let that = s.others.iter().find(|o| o.part == part).map_or_else(String::new, |o| plain_name(&o.seen, Corner(of)));
            if mm == 0.0 { trf("outline-is-over", &[&c(corner), &that, &called(part)]) } else { trf("outline-is-over-by", &[&c(corner), &that, &called(part), &short(mm)]) }
        }
        Rule::Along { line, part, of, mm } => trf("outline-is-along", &[&n(line), &n(of), &called(part), &short(mm)]),
    };
    capital(&words)
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// Only what it is and its number, as a word within a sentence.
fn plain_name(s: &Sketch, thing: Thing) -> String {
    match thing {
        Line(l) => trf("outline-the-line", &[&(l + 1)]),
        Corner(c) => s.hole(c).map_or_else(|| trf("outline-the-corner", &[&(c + 1)]), |h| trf("outline-the-hole", &[&(h + 1)])),
        ThatLine(l) => plain_name(s, Line(l)),
        ThatCorner(c) => plain_name(s, Corner(c)),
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
        Rule::Radius { .. } => icon::CIRCLE_NOTCH,
        Rule::Smooth { .. } => icon::TILDE,
        Rule::Over { .. } => icon::TARGET,
        Rule::Along { .. } => icon::GIT_COMMIT,
        Rule::Mirror { corner, to, across: Axis::Y } if corner == to => icon::ALIGN_CENTER_HORIZONTAL_SIMPLE,
        Rule::Mirror { corner, to, .. } if corner == to => icon::ALIGN_CENTER_VERTICAL_SIMPLE,
        Rule::Mirror { across: Axis::Y, .. } => icon::FLIP_HORIZONTAL,
        Rule::Mirror { .. } => icon::FLIP_VERTICAL,
    }
}

fn name(s: &Sketch, thing: Thing) -> String {
    match thing {
        Line(l) if let Some(r) = s.bow(l) => trf("outline-arc", &[&(l + 1), &short(r)]),
        Line(l) => trf("outline-line", &[&(l + 1), &short(s.length(l))]),
        Corner(c) if let Some(h) = s.hole(c) => trf("outline-hole", &[&(h + 1), &short(s.holes[h]), &short(s.points[c][0]), &short(s.points[c][1])]),
        Corner(c) => trf("outline-corner", &[&(c + 1), &short(s.points[c][0]), &short(s.points[c][1])]),
        ThatLine(l) => name(s, Line(l)),
        ThatCorner(c) => name(s, Corner(c)),
    }
}

/// The outline that is shown with this one: as it is followed, or from
/// where both parts stand now.
fn beside(app: &App, s: &Sketch) -> Option<Result<Other, String>> {
    let (id, of) = (app.outline.of?, app.outline.beside?);
    app.doc.part(of)?;
    if let Some(o) = s.others.iter().find(|o| o.part == of) {
        return Some(Ok(o.clone()));
    }
    Some(gp_kernel::outlines::look(&app.doc, id, &app.outline.piece, of, None).map_err(|e| said(&e.to_string())))
}

/// Whether this line goes outward when it turns to the left, as 1 or -1. A
/// wall with two ends has no outside: to the left it is then.
fn outward(s: &Sketch, line: usize) -> f64 {
    if s.closed && s.area(line) < 0.0 { -1.0 } else { 1.0 }
}

/// The hole that has a handle for its width.
fn borable(s: &Sketch, chosen: &[Thing]) -> Option<(usize, usize)> {
    if let [Corner(c)] = *chosen { s.hole(c).map(|h| (c, h)) } else { None }
}

/// A round hole more, as wide as the last one, where there is room for it.
fn hole_more(s: &Sketch) -> gp_kernel::Result<Sketch> {
    let wide = s.holes.last().copied().unwrap_or(5.0);
    let wide = [1.0, 0.5, 0.2, 0.05].into_iter().map(|k| k * wide).find_map(|d| Some((s.room([1.5 * d; 2])?, d)));
    let (at, wide) = wide.unwrap_or((s.half(0), 1.0));
    // The room is half as wide again, enough to go to a whole millimetre.
    s.with_hole(if wide >= 2.0 { at.map(f64::round) } else { at }, wide)
}

/// A right-angled cutout more.
fn cutout_more(s: &Sketch) -> gp_kernel::Result<Sketch> {
    let reach = |k: usize| {
        let all = s.points[..s.corners()].iter().map(|p| p[k]);
        all.clone().fold(f64::MIN, f64::max) - all.fold(f64::MAX, f64::min)
    };
    let (w, h) = (reach(0), reach(1));
    let room = [0.4, 0.25, 0.15, 0.08, 0.04].into_iter().map(|k| [k * w, k * h]).find_map(|size| Some((s.room(size)?, size)));
    let (at, [w, h]) = room.ok_or_else(|| gp_kernel::KernelError::InvalidDimension("a cutout would be outside the outline".into()))?;
    let first = s.corners();
    let next = s.with_cutout(&[[-w, -h], [w, -h], [w, h], [-w, h]].map(|p| [at[0] + p[0] / 2.0, at[1] + p[1] / 2.0]))?;
    [Rule::Level { line: first }, Rule::Upright { line: first + 1 }, Rule::Level { line: first + 2 }, Rule::Upright { line: first + 3 }].into_iter().try_fold(next, |s, r| s.with(r))
}

/// The line that has a handle to bend it.
fn bendable(chosen: &[Thing]) -> Option<usize> {
    if let [Line(l)] = *chosen { Some(l) } else { None }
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
    /// The same, and what came is chosen.
    Add(gp_kernel::Result<Sketch>, fn(&Sketch) -> Thing),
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
    let other = beside(app, &s);
    let that = other.as_ref().and_then(|o| o.as_ref().ok());
    app.outline.chosen.retain(|t| match t {
        Line(l) => *l < s.lines(),
        Corner(c) => *c < s.points.len(),
        ThatLine(l) => that.is_some_and(|o| *l < o.seen.lines()),
        ThatCorner(c) => that.is_some_and(|o| *c < o.seen.points.len()),
    });
    let skin = app.skin.clone();
    let mut open = true;
    let mut done = false;
    let mut ask = None;
    let window = egui::Window::new(format!("{}  {}: {title}", icon::BEZIER_CURVE, tr("modify-outline").trim_end_matches('…'))).id(egui::Id::unique("outline-window"));
    window.default_pos(app.dialog_pos()).frame(skin.window()).collapsible(false).resizable(false).open(&mut open).show(ui.ctx(), |ui| crate::access::kept(ui, "outline", |ui| {
        let room = ui.ctx().content_rect();
        let wide = 780.0f32.min(room.width() - 60.0);
        ui.set_width(wide);
        let foot = ui.spacing().interact_size.y + 2.0 * ui.spacing().item_spacing.y + 8.0;
        crate::access::tall_over(ui, foot, |ui| {
            let beside = wide > 560.0;
            let side = 314.0;
            let size = if beside { Vec2::new(wide - side - 12.0, 484.0f32.min(room.height() - 170.0).max(200.0)) } else { Vec2::new(wide, 220.0) };
            let layout = if beside { Layout::left_to_right(Align::Min) } else { Layout::top_down(Align::Min) };
            ui.with_layout(layout, |ui| {
                let dragged = drawing(app, ui, &skin, (&s, that), width, size, locked);
                ui.allocate_ui_with_layout(Vec2::new(if beside { side } else { wide }, size.y), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(if beside { side } else { wide });
                    ask = controls(app, ui, &skin, (&s, other.as_ref()), width, locked);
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
        Some(Ask::Change(next)) => {
            change(app, next);
            // A copy that is pulled off stays in hand.
            if let Some(d) = &app.outline.drag {
                app.outline.chosen = vec![d.what];
            }
        }
        Some(Ask::Add(next, what)) => {
            let what = next.as_ref().ok().map(what);
            if change(app, next) {
                app.outline.chosen = what.into_iter().collect();
            }
        }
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
fn fitted(s: &Sketch, other: Option<&Other>, width: f64, rect: Rect) -> Map {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in other.iter().flat_map(|o| (0..o.seen.lines()).flat_map(|l| o.seen.course(l, 48))) {
        for k in 0..2 {
            (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
        }
    }
    for p in (0..s.lines()).flat_map(|l| s.course(l, 48)) {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] - width / 2.0);
            hi[k] = hi[k].max(p[k] + width / 2.0);
        }
    }
    for (p, wide) in s.points[s.corners()..].iter().zip(&s.holes) {
        for k in 0..2 {
            (lo[k], hi[k]) = (lo[k].min(p[k] - wide / 2.0), hi[k].max(p[k] + wide / 2.0));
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
fn drawing(app: &mut App, ui: &mut Ui, skin: &Skin, (s, other): (&Sketch, Option<&Other>), width: f64, size: Vec2, locked: bool) -> Option<gp_kernel::Result<Sketch>> {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, trf("outline-drawing", &[&s.lines()])));
    let mut map = fitted(s, other, width, rect);
    if let Some(d) = &app.outline.drag {
        // It does not run away under the pointer.
        (map.middle, map.scale) = d.map;
    }
    let (free, more) = ui.input(|i| (i.modifiers.command, i.modifiers.command || i.modifiers.shift));
    // What is its own comes before what lies under it, unless a second thing
    // is wanted with one of its own.
    let wanted = if let [t @ (Line(_) | Corner(_))] = app.outline.chosen[..] { Some(t).filter(|_| more) } else { None };
    let hit_that = |p: Pos2| {
        let o = &other?.seen;
        let corner = (0..o.points.len()).map(|c| (map.to(o.points[c]).distance(p), ThatCorner(c))).filter(|c| c.0 < 12.0).min_by(|a, b| a.0.total_cmp(&b.0));
        let line = (0..o.lines()).map(|l| (o.course(l, 48).windows(2).map(|w| near_line(p, map.to(w[0]), map.to(w[1]))).fold(f32::MAX, f32::min), ThatLine(l))).filter(|l| l.0 < 8.0).min_by(|a, b| a.0.total_cmp(&b.0));
        corner.or(line).map(|h| h.1)
    };
    let hit = |p: Pos2| {
        // A line wants a line, a corner a corner.
        if let (Some(own), Some(t)) = (wanted, hit_that(p)) && matches!((own, t), (Line(_), ThatLine(_)) | (Corner(_), ThatCorner(_))) {
            return Some(t);
        }
        let corner = (0..s.corners()).map(|c| (map.to(s.points[c]).distance(p), Corner(c))).filter(|c| c.0 < 10.0).min_by(|a, b| a.0.total_cmp(&b.0));
        let line = (0..s.lines()).map(|l| {
            let near = s.course(l, 48).windows(2).map(|w| near_line(p, map.to(w[0]), map.to(w[1]))).fold(f32::MAX, f32::min);
            (near, Line(l))
        }).filter(|l| l.0 < 8.0).min_by(|a, b| a.0.total_cmp(&b.0));
        // A hole anywhere in it, when nothing is nearer.
        let hole = s.holes.iter().enumerate().map(|(h, wide)| {
            let c = s.corners() + h;
            (map.to(s.points[c]).distance(p) - (wide / 2.0) as f32 * map.scale, Corner(c))
        }).filter(|h| h.0 < 8.0).min_by(|a, b| a.0.total_cmp(&b.0));
        corner.or(line).or(hole).map(|h| h.1).or_else(|| hit_that(p))
    };
    // Above all else the handle in the middle of the line that is chosen.
    let handle = bendable(&app.outline.chosen).filter(|_| !locked);
    let on_handle = |p: Pos2| handle.filter(|l| map.to(s.half(*l)).distance(p) < 9.0);
    let rim = borable(s, &app.outline.chosen).filter(|_| !locked).map(|(c, h)| {
        // Beside a small hole, which can then still be taken hold of.
        map.to(s.points[c]) + Vec2::new(((s.holes[h] / 2.0) as f32 * map.scale).max(20.0), 0.0)
    });
    let on_rim = |p: Pos2| rim.is_some_and(|r| r.distance(p) < 9.0);
    let over_rim = response.hover_pos().is_some_and(on_rim);
    let over_handle = response.hover_pos().and_then(on_handle).is_some();
    let over = response.hover_pos().and_then(hit);
    if response.clicked() {
        pick(&mut app.outline.chosen, response.interact_pointer_pos().and_then(hit), more);
    }
    let mut made = None;
    if response.drag_started() && !locked {
        let from = ui.input(|i| i.pointer.press_origin());
        let held = from.and_then(|p| match on_handle(p) {
            Some(l) => Some((Line(l), How::Bend, p)),
            None if on_rim(p) => Some((app.outline.chosen[0], How::Bore, p)),
            None => hit(p).filter(|t| matches!(t, Line(_) | Corner(_))).map(|t| (t, How::Move, p)),
        });
        if let Some((mut what, how, from)) = held {
            let mut start = s.clone();
            app.outline.chosen = vec![what];
            // Alt pulls off a copy of a hole. It is chosen once it is there.
            if let Corner(c) = what && let Some(h) = s.hole(c) && how == How::Move && ui.input(|i| i.modifiers.alt) && let Ok(more) = s.with_hole(s.points[c], s.holes[h]) {
                (what, start) = (Corner(more.points.len() - 1), more);
            }
            app.outline.drag = Some(Drag { what, how, from: map.from(from), start, map: (map.middle, map.scale) });
        }
    }
    if let (Some(Drag { what: Line(l), how: How::Bend, start, .. }), Some(p)) = (&app.outline.drag, response.interact_pointer_pos()) && response.dragged() {
        // By whole steps of 5 degrees, so that straight and half a circle are
        // easy to meet.
        let turn = start.bend_through(*l, map.from(p));
        let turn = if free { turn } else { (turn / 5.0).round() * 5.0 }.clamp(-MOST_BENT, MOST_BENT);
        if turn != start.bend(*l) || s != start {
            made = Some(start.bent(*l, turn));
        }
    } else if let (Some(Drag { what: Corner(c), how: How::Bore, start, from, .. }), Some(p)) = (&app.outline.drag, response.interact_pointer_pos()) && response.dragged() {
        let far = |p: Pt| (p[0] - start.points[*c][0]).hypot(p[1] - start.points[*c][1]);
        let more = 2.0 * (far(map.from(p)) - far(*from));
        let wide = start.hole(*c).map_or(0.0, |h| app.snap(start.holes[h] + more, free));
        if let Some(h) = start.hole(*c).filter(|h| wide > 0.0 && (wide != start.holes[*h] || s != start)) {
            made = Some(start.bored(h, wide));
        }
    } else if let (Some(d), Some(p)) = (&app.outline.drag, response.interact_pointer_pos()) && response.dragged() {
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
            ThatLine(_) | ThatCorner(_) => Vec::new(),
        };
        let held = d.start.rules.iter().any(|r| matches!(r, Rule::Place { corner, .. } if to.iter().any(|t| t.0 == *corner)));
        if to.iter().any(|t| d.start.is_followed(t.0)) {
            app.outline.refused = Some(tr("outline-no-followed"));
        } else if held {
            app.outline.refused = Some(tr("outline-no-held"));
        } else if to.iter().any(|(c, p)| *p != d.start.points[*c]) || *s != d.start {
            made = Some(d.start.moved(&to));
        }
    }
    if response.drag_stopped() {
        app.outline.drag = None;
    }
    if over.is_some() || over_handle || over_rim {
        ui.ctx().set_cursor_icon(if matches!(over, Some(ThatLine(_) | ThatCorner(_))) { egui::CursorIcon::PointingHand } else if locked { egui::CursorIcon::Default } else { egui::CursorIcon::Grab });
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
    // The other outline lies under this one.
    if let Some(o) = other.map(|o| &o.seen) {
        let on = |t: Thing| app.outline.chosen.contains(&t) || over == Some(t);
        for l in 0..o.lines() {
            let points: Vec<Pos2> = o.course(l, 48).into_iter().map(|p| map.to(p)).collect();
            let strong = on(ThatLine(l));
            let stroke = Stroke::new(if strong { 4.0 } else { 2.0 }, if app.outline.chosen.contains(&ThatLine(l)) { skin.accent_2 } else { skin.muted });
            if strong {
                paint.add(egui::Shape::line(points, stroke));
            } else {
                paint.extend(egui::Shape::dashed_line(&points, stroke, 5.0, 4.0));
            }
        }
        for c in 0..o.points.len() {
            let t = ThatCorner(c);
            let color = if app.outline.chosen.contains(&t) { skin.accent_2 } else { skin.muted };
            if let Some(h) = o.hole(c) {
                paint.circle_stroke(map.to(o.points[c]), (o.holes[h] / 2.0) as f32 * map.scale, Stroke::new(1.0, color));
            }
            paint.circle_stroke(map.to(o.points[c]), if on(t) { 8.0 } else { 6.0 }, Stroke::new(if on(t) { 2.0 } else { 1.0 }, color));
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
    let line = |l: usize, stroke: Stroke| {
        paint.add(egui::Shape::line(s.course(l, 48).into_iter().map(|p| map.to(p)).collect(), stroke));
    };
    // The middle lines that corners are mirrored at.
    for (k, across) in [Axis::Y, Axis::X].into_iter().enumerate() {
        if s.rules.iter().any(|r| matches!(r, Rule::Mirror { across: a, .. } if *a == across)) {
            let p = map.to(s.middle);
            let ends = if k == 0 { [Pos2::new(p.x, rect.top()), Pos2::new(p.x, rect.bottom())] } else { [Pos2::new(rect.left(), p.y), Pos2::new(rect.right(), p.y)] };
            paint.extend(egui::Shape::dashed_line(&ends, Stroke::new(1.0, skin.muted), 8.0, 5.0));
        }
    }
    for l in (0..s.lines()).filter(|l| !lit(*l)) {
        line(l, if round { Stroke::new(1.0, skin.lit(skin.input, 0.25)) } else { Stroke::new(2.0, skin.text) });
    }
    if round && let Ok(loops) = s.loops(48) {
        for points in loops {
            let points: Vec<Pos2> = points.into_iter().map(|p| map.to(p)).collect();
            let stroke = Stroke::new(2.0, skin.text);
            paint.add(if s.closed { egui::Shape::closed_line(points, stroke) } else { egui::Shape::line(points, stroke) });
        }
    }
    for l in (0..s.lines()).filter(|l| lit(*l)) {
        line(l, Stroke::new(3.0, if chosen(Line(l)) { skin.accent_2 } else { skin.text }));
    }
    // The sizes stand outside. An open line has no outside: away from its
    // middle.
    let middle = map.to(s.points.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / s.points.len() as f64, a[1] + p[1] / s.points.len() as f64]));
    let inside = |r: Rect| Vec2::new((rect.left() + 2.0 - r.left()).max(0.0) - (r.right() - rect.right() + 2.0).max(0.0), (rect.top() + 2.0 - r.top()).max(0.0) - (r.bottom() - rect.bottom() + 2.0).max(0.0));
    // With very many lines only those that matter carry their size.
    let many = s.lines() > 14;
    for l in 0..s.lines() {
        let marks: String = s.rules.iter().filter(|r| r.about().0.contains(&l)).map(glyph).collect::<Vec<_>>().concat();
        if many && marks.is_empty() && !chosen(Line(l)) && over != Some(Line(l)) {
            continue;
        }
        let [a, b] = s.ends(l).map(|c| map.to(s.points[c]));
        let mid = map.to(s.half(l));
        let mut out = (b - a).rot90().normalized();
        if if s.closed { out.dot((b - a).rot90()) * s.area(l) as f32 > 0.0 } else { out.dot(mid - middle) < 0.0 } {
            out = -out;
        }
        let set = s.rules.iter().any(|r| if s.bend(l) == 0.0 { matches!(r, Rule::Length { line, .. } if *line == l) } else { matches!(r, Rule::Radius { line, .. } if *line == l) });
        let size = s.bow(l).map_or_else(|| short(s.length(l)), |r| format!("R{}", short(r)));
        let text = format!("{} · {size} {marks}", l + 1);
        let color = if chosen(Line(l)) { skin.accent_2 } else if set { skin.text } else { skin.muted };
        let text = paint.layout_no_wrap(text.trim_end().to_owned(), skin.font(11.0), color);
        // Beside the line whichever way it runs.
        let away = 7.0 + out.x.abs() * text.size().x / 2.0 + out.y.abs() * text.size().y / 2.0;
        let place = Rect::from_center_size(mid + out * away, text.size());
        let place = place.translate(inside(place));
        // Not struck through by a middle line.
        paint.rect_filled(place, 0.0, skin.input);
        paint.galley(place.min, text, color);
    }
    for (h, wide) in s.holes.iter().enumerate() {
        let c = s.corners() + h;
        let (at, r) = (map.to(s.points[c]), (wide / 2.0) as f32 * map.scale);
        let (held, near) = (chosen(Corner(c)), over == Some(Corner(c)));
        let color = if held { skin.accent_2 } else { skin.text };
        paint.circle_stroke(at, r, Stroke::new(if held || near { 3.0 } else { 2.0 }, color));
        for d in [Vec2::new(3.0, 0.0), Vec2::new(0.0, 3.0)] {
            paint.line_segment([at - d, at + d], Stroke::new(1.0, color));
        }
        // The signs of its rules only when they matter: there is little room.
        let marks: String = s.rules.iter().filter(|r| (held || near) && r.about().1.contains(&c)).map(glyph).collect::<Vec<_>>().concat();
        if s.holes.len() <= 14 || held || near {
            let text = paint.layout_no_wrap(format!("{} · ⌀{} {marks}", h + 1, short(*wide)).trim_end().to_owned(), skin.font(11.0), if held { skin.accent_2 } else { skin.muted });
            // To the middle, away from the lines outside.
            let side = if at.y > middle.y { -1.0 } else { 1.0 };
            let place = Rect::from_center_size(at + Vec2::new(0.0, side * (r + 5.0 + text.size().y / 2.0)), text.size());
            paint.galley(place.min + inside(place), text, if held { skin.accent_2 } else { skin.muted });
        }
    }
    for c in 0..s.corners() {
        let at = map.to(s.points[c]);
        let (r, color) = if chosen(Corner(c)) { (6.0, skin.accent_2) } else if over == Some(Corner(c)) { (6.0, skin.text) } else { (4.0, skin.text) };
        paint.circle(at, r, color, Stroke::new(1.0, skin.input));
    }
    for c in 0..s.points.len() {
        let at = map.to(s.points[c]);
        if s.rules.iter().any(|r| matches!(r, Rule::Place { corner, .. } if *corner == c)) {
            paint.text(at + Vec2::new(8.0, -8.0), egui::Align2::LEFT_BOTTOM, icon::PUSH_PIN, skin.font(13.0), skin.accent_2);
        }
    }
    if let Some(l) = handle {
        let big = over_handle || app.outline.drag.as_ref().is_some_and(|d| d.how == How::Bend);
        paint.circle(map.to(s.half(l)), if big { 6.5 } else { 5.0 }, skin.input, Stroke::new(2.0, skin.accent_2));
    }
    if let Some(at) = rim {
        let big = over_rim || app.outline.drag.as_ref().is_some_and(|d| d.how == How::Bore);
        paint.circle(at, if big { 6.5 } else { 5.0 }, skin.input, Stroke::new(2.0, skin.accent_2));
    }
    if response.has_focus() {
        paint.rect_stroke(rect, skin.corner(), skin.focus_ring(), egui::StrokeKind::Inside);
    }
    if (over_handle || over_rim) && app.outline.drag.is_none() {
        response.on_hover_text_at_pointer(tr(if over_rim { "outline-rim" } else { "outline-handle" }));
    } else if let Some(t) = over.filter(|_| app.outline.drag.is_none()) {
        let text = match (t, other) {
            (ThatLine(_) | ThatCorner(_), Some(o)) => format!("{}: {}", app.doc.part(o.part).map_or("", |p| &p.name), name(&o.seen, t)),
            _ => name(s, t),
        };
        response.on_hover_text_at_pointer(text);
    }
    made
}

/// A number of the outline that can follow a formula. `of` is what it is in
/// the outline, `make` the outline with another value of it. None when it
/// stays as it is.
fn number(ui: &mut Ui, s: &Sketch, value: f64, (unit, range): (&str, std::ops::RangeInclusive<f64>), of: &dyn Fn(f64) -> Vec<Measure>, make: &dyn Fn(f64) -> gp_kernel::Result<Sketch>) -> Option<Ask> {
    // Only one field uses the name within its row.
    let field = Field::Hole(0);
    let formula = of(value).iter().map(|m| s.formula(m)).reduce(|a, b| a.filter(|a| Some(*a) == b)).flatten().map(str::to_owned);
    let mut book = Book::of_one(field, formula.as_deref());
    let mut v = value;
    let response = book.number(ui, field, &mut v, (unit, 0.1, 3), range);
    let with = |v: f64, text: &str| make(v).map(|s| of(v).into_iter().fold(s, |s, m| s.following(m, text)));
    match book.taken() {
        // The sum has been read as a number already.
        Some(Some(text)) => crate::number::by_unit(&text, unit).map(|v| Ask::Change(with(v, &text))),
        Some(None) => Some(Ask::Change(with(v, ""))),
        None => response.changed().then(|| Ask::Change(make(v))),
    }
}

/// A number with a lock beside it: typing the number sets the lock.
fn sized(ui: &mut Ui, label: &str, value: f64, unit: &str, set: Option<usize>, rule: impl Fn(f64) -> Rule, s: &Sketch) -> Option<Ask> {
    let mut out = None;
    let text = tr(label);
    crate::forms::row(ui, &text, None, |ui| {
        let most = if unit == " mm" { 10_000.0 } else { 179.9 };
        let of = |v: f64| {
            let now = set.and_then(|i| s.rules.get(i)).copied();
            // Of two lines or corners it does not matter which is the first.
            vec![Measure::Rule(now.filter(|r| r.number() == Some(v)).unwrap_or_else(|| rule(v)))]
        };
        let now = set.and_then(|i| s.rules.get(i)).and_then(Rule::number).unwrap_or(value);
        out = number(ui, s, now, (unit, if label == "outline-outside" { -most } else { 0.0 }..=most), &of, &|v| s.with(rule(v)));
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

/// A rule that is on or off. `why` is the reason when it cannot be set.
fn switch(ui: &mut Ui, s: &Sketch, rule: Rule, label: &str, why: Option<&str>) -> Option<Ask> {
    let on = s.rules.iter().position(|r| {
        let same = |(mut l, mut c): (Vec<usize>, Vec<usize>)| {
            l.sort_unstable();
            c.sort_unstable();
            (l, c)
        };
        let across = |r: &Rule| if let Rule::Mirror { across, .. } = r { Some(*across) } else { None };
        let over = |r: &Rule| if let Rule::Over { part, of, .. } = r { Some((*part, *of)) } else { None };
        over(r) == over(&rule) && across(r) == across(&rule) && std::mem::discriminant(r) == std::mem::discriminant(&rule) && same(r.about()) == same(rule.about())
    });
    let hint = tr(&format!("{label}-hint"));
    let button = egui::Button::new(format!("{}  {}", glyph(&rule), tr(label))).selected(on.is_some());
    let made = ui.add_enabled(why.is_none() || on.is_some(), button).on_hover_text(hint);
    let made = if let Some(why) = why { made.on_disabled_hover_text(tr(why)) } else { made };
    made.clicked().then(|| on.map_or_else(|| Ask::Change(s.with(rule)), Ask::Drop))
}

/// Which other outline is shown, and whether all of it is followed.
fn others(app: &mut App, ui: &mut Ui, s: &Sketch, other: Option<&Result<Other, String>>, width: f64, locked: bool) -> Option<Ask> {
    let mut ask = None;
    let called = |app: &App, id: Id| app.doc.part(id).map_or_else(String::new, |p| p.name.clone());
    let whole = s.others.iter().find_map(|o| o.whole.map(|w| (o.part, w)));
    crate::forms::row(ui, &tr("outline-other"), Some(&tr("outline-other-hint")), |ui| {
        let shown = app.outline.beside.filter(|id| app.doc.part(*id).is_some()).map_or_else(|| tr("outline-other-none"), |id| called(app, id));
        egui::ComboBox::from_id_salt("outline-other").width(ui.available_width() - 8.0).truncate().selected_text(shown).show_ui(ui, |ui| {
            let Some(own) = app.outline.of else { return };
            let can: Vec<Id> = app.doc.parts.iter().map(|p| p.id).filter(|of| s.others.iter().any(|o| o.part == *of) || gp_kernel::outlines::look(&app.doc, own, &app.outline.piece, *of, None).is_ok()).collect();
            let mut pick = app.outline.beside;
            ui.selectable_value(&mut pick, None, tr("outline-other-none"));
            for id in &can {
                ui.push_id(id, |ui| ui.selectable_value(&mut pick, Some(*id), called(app, *id)));
            }
            if can.is_empty() {
                ui.label(RichText::new(tr("outline-other-no")).weak());
            }
            if pick != app.outline.beside {
                app.outline.beside = pick;
                app.outline.chosen.retain(|t| matches!(t, Line(_) | Corner(_)));
            }
        });
    });
    let filled = width <= 0.0;
    ui.add_enabled_ui(!locked, |ui| match (whole, other) {
        (Some((part, w)), _) => {
            let set = |w: Whole| Ask::Change(s.following_all(part, w));
            crate::forms::row(ui, &tr("outline-outside"), Some(&tr("outline-outside-hint")), |ui| {
                // For a wall it is its outer edge.
                let mut mm = w.mm + width / 2.0;
                if ui.add(crate::number::mm(&mut mm).suffix(crate::i18n::units(" mm")).speed(0.1).range(-1000.0..=1000.0).max_decimals(3)).changed() {
                    ask = Some(set(Whole { mm: mm - width / 2.0, ..w }));
                }
                if ui.button(format!("{}  {}", icon::LINK_SIMPLE_BREAK, tr("outline-let-go"))).on_hover_text(tr("outline-let-go-hint")).clicked() {
                    ask = Some(Ask::Change(Ok(s.let_whole_go())));
                }
            });
            if filled {
                ui.horizontal_wrapped(|ui| {
                    let mut w = w;
                    let holes = crate::ui::checkbox(ui, &mut w.holes, tr("outline-with-holes")).changed();
                    if crate::ui::checkbox(ui, &mut w.cutouts, tr("outline-with-cutouts")).changed() || holes {
                        ask = Some(set(w));
                    }
                });
            }
        }
        (None, Some(Ok(o))) => {
            let can = s.closed && o.seen.closed;
            let button = ui.add_enabled(can, egui::Button::new(format!("{}  {}", icon::LINK_SIMPLE_HORIZONTAL, tr("outline-follow-all"))));
            if button.on_hover_text(tr("outline-follow-all-hint")).on_disabled_hover_text(tr("outline-why-closed")).clicked() {
                ask = Some(Ask::Change(s.with_other(o.clone()).and_then(|s| s.following_all(o.part, Whole { mm: -width / 2.0, holes: filled, cutouts: false }))));
            }
        }
        (None, Some(Err(why))) => drop(ui.add(egui::Label::new(RichText::new(why).weak().small()).wrap())),
        (None, None) => {}
    });
    ask
}

/// The numbers and rules for what is chosen, and the list of all rules.
fn controls(app: &mut App, ui: &mut Ui, skin: &Skin, (s, other): (&Sketch, Option<&Result<Other, String>>), width: f64, locked: bool) -> Option<Ask> {
    let mut ask = None;
    let that = other.and_then(|o| o.as_ref().ok());
    let of_that = |t: Thing| match (t, that) {
        (ThatLine(_) | ThatCorner(_), Some(o)) => &o.seen,
        _ => s,
    };
    let quiet = |ui: &mut Ui, text: String| drop(ui.add(egui::Label::new(RichText::new(text).color(skin.muted).small()).wrap()));
    let chosen = app.outline.chosen.clone();
    let title = match chosen[..] {
        [] => tr("outline-nothing"),
        [t] => name(of_that(t), t),
        [a, b, ..] => {
            let of = |t: Thing| match (t, that) {
                (ThatLine(_) | ThatCorner(_), Some(o)) => format!("{} ({})", plain_name(&o.seen, t), app.doc.part(o.part).map_or("", |p| &p.name)),
                _ => plain_name(s, t),
            };
            capital(&format!("{} + {}", of(a), of(b)))
        }
    };
    ui.horizontal(|ui| {
        ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| crate::ui::help_button(ui, "outlines-with-rules", &tr("modify-outline")));
    });
    crate::access::start(ui);
    // A word is not broken: what has no room goes to the next row.
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    // Every line and corner by key and by number.
    let more = ui.input(|i| i.modifiers.command || i.modifiers.shift);
    egui::ScrollArea::vertical().id_salt("outline-things").max_height(100.0).show(ui, |ui| {
        let under = that.map(|o| (app.doc.part(o.part).map_or_else(String::new, |p| p.name.clone()), &o.seen));
        let (lines, corners, first) = under.as_ref().map_or((0, 0, 0), |u| (u.1.lines(), u.1.corners(), u.1.corners()));
        let all: [(&str, usize, &dyn Fn(usize) -> Thing); 6] = [
            ("outline-lines", s.lines(), &Line),
            ("outline-corners", s.corners(), &Corner),
            ("outline-holes", s.holes.len(), &|h| Corner(s.corners() + h)),
            ("outline-that-lines", lines, &ThatLine),
            ("outline-that-corners", corners, &ThatCorner),
            ("outline-that-holes", under.as_ref().map_or(0, |u| u.1.holes.len()), &|h| ThatCorner(first + h)),
        ];
        for (key, count, thing) in all {
            if count == 0 {
                continue;
            }
            // Whose it is, for those of the other outline.
            let whose = under.as_ref().filter(|_| key.starts_with("outline-that")).map(|u| u.0.as_str());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                ui.label(RichText::new(whose.map_or_else(|| tr(key), |w| trf(key, &[&w]))).color(skin.muted));
                for i in 0..count {
                    let t = thing(i);
                    let r = crate::access::tip(ui.selectable_label(chosen.contains(&t), (i + 1).to_string()), whose.map_or_else(|| name(s, t), |w| format!("{w}: {}", name(of_that(t), t))));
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
    ask = others(app, ui, s, other, width, locked).or(ask.take());
    let solid = width <= 0.0;
    ui.horizontal_wrapped(|ui| {
        for (key, more, what) in [
            ("outline-add-hole", hole_more as fn(&Sketch) -> gp_kernel::Result<Sketch>, (|s| Corner(s.points.len() - 1)) as fn(&Sketch) -> Thing),
            ("outline-add-cutout", cutout_more, |s| Line(s.corners() - 4)),
        ] {
            let button = ui.add_enabled(solid && !locked, egui::Button::new(format!("{}  {}", if key == "outline-add-hole" { icon::CIRCLE } else { icon::SELECTION }, tr(key))));
            if button.on_hover_text(tr(&format!("{key}-hint"))).on_disabled_hover_text(tr(if locked { "why-locked" } else { "outline-why-filled" })).clicked() {
                ask = Some(Ask::Add(more(s), what));
            }
        }
    });
    let close_cutout = |ui: &mut Ui, c: usize| -> Option<Ask> {
        let cutout = s.cutout(c)?;
        ui.button(format!("{}  {}", icon::TRASH, tr("outline-close-cutout"))).on_hover_text(tr("outline-close-hint")).clicked().then(|| Ask::Change(s.without_cutout(cutout)))
    };
    ui.add_enabled_ui(!locked, |ui| {
        let at = |f: &dyn Fn(&Rule) -> bool| s.rules.iter().position(f);
        match chosen[..] {
            [] => quiet(ui, tr("outline-how")),
            [ThatLine(_) | ThatCorner(_)] => quiet(ui, tr("outline-that-second")),
            [Line(_), ThatLine(_)] | [ThatLine(_), Line(_)] | [Corner(_), ThatCorner(_)] | [ThatCorner(_), Corner(_)] => {}
            [ThatLine(_) | ThatCorner(_), ..] | [_, ThatLine(_) | ThatCorner(_), ..] => quiet(ui, tr("outline-that-kinds")),
            [Line(l)] => {
                let bend = s.bend(l);
                let out = outward(s, l);
                ask = sized(ui, if bend == 0.0 { "label-length" } else { "outline-span" }, s.length(l), " mm", at(&|r| matches!(r, Rule::Length { line, .. } if *line == l)), |mm| Rule::Length { line: l, mm }, s).or(ask.take());
                crate::forms::row(ui, &tr("outline-bend"), Some(&tr(if s.closed { "outline-bend-hint" } else { "outline-bend-hint-open" })), |ui| {
                    let mut v = out * bend + 0.0;
                    if ui.add(crate::number::plain(&mut v).speed(1.0).range(-MOST_BENT..=MOST_BENT).max_decimals(2).suffix("°")).changed() {
                        ask = Some(Ask::Change(s.bent(l, out * v)));
                    }
                });
                if let Some(r) = s.bow(l) {
                    ask = sized(ui, "outline-radius", r, " mm", at(&|r| matches!(r, Rule::Radius { line, .. } if *line == l)), |mm| Rule::Radius { line: l, mm }, s).or(ask.take());
                }
                ui.horizontal_wrapped(|ui| {
                    for (rule, label) in [(Rule::Level { line: l }, "outline-level"), (Rule::Upright { line: l }, "outline-upright")] {
                        ask = switch(ui, s, rule, label, None).or(ask.take());
                    }
                    if ui.button(format!("{}  {}", icon::PLUS, tr("outline-split"))).on_hover_text(tr("outline-split-hint")).clicked() {
                        ask = Some(Ask::Change(s.split(l)));
                    }
                    ask = close_cutout(ui, l).or(ask.take());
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
                let hole = s.hole(c);
                if let Some(h) = hole {
                    crate::forms::row(ui, &tr("outline-wide"), None, |ui| {
                        ask = number(ui, s, s.holes[h], (" mm", 0.01..=10_000.0), &|wide| vec![Measure::Hole { corner: c, wide }], &|wide| s.bored(h, wide)).or(ask.take());
                    });
                }
                let inner = hole.is_none() && (s.closed || c > 0 && c + 1 < s.corners());
                if inner {
                    let (a, b) = (s.before(c), c);
                    let bent = s.bend(a) != 0.0 || s.bend(b) != 0.0;
                    crate::forms::row(ui, &tr("outline-round"), None, |ui| {
                        let made = ui.add_enabled_ui(!bent, |ui| number(ui, s, s.radius(c), (" mm", 0.0..=10_000.0), &|radius| vec![Measure::Round { corner: c, radius }], &|radius| s.rounded(c, radius)));
                        made.response.on_disabled_hover_text(tr("outline-why-round"));
                        ask = made.inner.or(ask.take());
                    });
                    ask = sized(ui, "outline-angle", s.angle(a, b), "°", at(&|r| matches!(r, Rule::Angle { line, to, .. } if (*line, *to) == (a, b) || (*line, *to) == (b, a))), |degrees| Rule::Angle { line: a, to: b, degrees }, s).or(ask.take());
                }
                ui.horizontal_wrapped(|ui| {
                    ask = switch(ui, s, Rule::Place { corner: c, at: p }, "outline-hold", None).or(ask.take());
                    let few = hole.is_none() && s.rings().iter().any(|r| r.contains(&c) && r.len() <= if s.closed { 3 } else { 2 });
                    if let Some(h) = hole {
                        if ui.button(format!("{}  {}", icon::TRASH, tr("outline-close-hole"))).on_hover_text(tr("outline-close-hint")).clicked() {
                            ask = Some(Ask::Change(s.without_hole(h)));
                        }
                    } else {
                        ui.add_enabled_ui(!few, |ui| if ui.button(format!("{}  {}", icon::TRASH, tr("outline-remove"))).on_hover_text(tr("outline-remove-hint")).on_disabled_hover_text(tr("outline-no-few")).clicked() {
                            ask = Some(Ask::Change(s.without(c)));
                        });
                        ask = close_cutout(ui, c).or(ask.take());
                    }
                    for (across, label) in [(Axis::Y, "outline-centred-y"), (Axis::X, "outline-centred-x")] {
                        let none = !s.rules.iter().any(|r| matches!(r, Rule::Mirror { across: a, .. } if *a == across));
                        ask = switch(ui, s, Rule::Mirror { corner: c, to: c, across }, label, none.then_some("outline-why-centred")).or(ask.take());
                    }
                });
                quiet(ui, tr("outline-second-corner"));
            }
            [Line(a), Line(b), ..] => {
                ask = sized(ui, "outline-angle", s.angle(a, b), "°", at(&|r| matches!(r, Rule::Angle { line, to, .. } if (*line, *to) == (a, b) || (*line, *to) == (b, a))), |degrees| Rule::Angle { line: a, to: b, degrees }, s).or(ask.take());
                ui.horizontal_wrapped(|ui| {
                    let arcs = (s.bend(a) != 0.0, s.bend(b) != 0.0);
                    let apart = s.shared(a, b).is_none() || !arcs.0 && !arcs.1;
                    for (rule, label, why) in [
                        (Rule::Parallel { line: b, to: a }, "outline-parallel", None),
                        (Rule::Square { line: b, to: a }, "outline-square", None),
                        (Rule::Equal { line: b, to: a }, if arcs == (true, true) { "outline-alike" } else { "outline-equal" }, None),
                        (Rule::Smooth { line: a, to: b }, "outline-smooth", apart.then_some("outline-why-smooth")),
                    ] {
                        ask = switch(ui, s, rule, label, why).or(ask.take());
                    }
                });
            }
            [Corner(a), Corner(b), ..] => {
                let d = (s.points[a][0] - s.points[b][0]).hypot(s.points[a][1] - s.points[b][1]);
                ask = sized(ui, "outline-distance", d, " mm", at(&|r| matches!(r, Rule::Distance { corner, to, .. } if (*corner, *to) == (a, b) || (*corner, *to) == (b, a))), |mm| Rule::Distance { corner: a, to: b, mm }, s).or(ask.take());
                if let (Some(g), Some(h)) = (s.hole(a), s.hole(b)) {
                    crate::forms::row(ui, &tr("outline-wide-both"), None, |ui| {
                        let of = |wide| vec![Measure::Hole { corner: b, wide }, Measure::Hole { corner: a, wide }];
                        ask = number(ui, s, s.holes[h], (" mm", 0.01..=10_000.0), &of, &|wide| s.bored(g, wide).and_then(|s| s.bored(h, wide))).or(ask.take());
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    for (across, label) in [(Axis::Y, "outline-mirror-y"), (Axis::X, "outline-mirror-x")] {
                        ask = switch(ui, s, Rule::Mirror { corner: a, to: b, across }, label, None).or(ask.take());
                    }
                });
            }
            [Corner(c), Line(l), ..] | [Line(l), Corner(c), ..] => {
                if s.ends(l).contains(&c) {
                    quiet(ui, tr("outline-on-line"));
                } else {
                    ask = sized(ui, "outline-distance", s.offset(c, l), " mm", at(&|r| matches!(r, Rule::Offset { corner, line, .. } if (*corner, *line) == (c, l))), |mm| Rule::Offset { corner: c, line: l, mm }, s).or(ask.take());
                }
            }
        }
        // A corner over a corner of the other outline, a line along a line.
        if let Some(o) = that && let Ok(tied) = s.with_other(o.clone()) {
            match chosen[..] {
                [Line(l), ThatLine(of)] | [ThatLine(of), Line(l)] => {
                    let set = at(&|r| matches!(r, Rule::Along { line, part, of: n, .. } if (*line, *part, *n) == (l, o.part, of)));
                    ask = sized(ui, "outline-outside", s.outside(l, o, of).unwrap_or(0.0), " mm", set, |mm| Rule::Along { line: l, part: o.part, of, mm }, &tied).or(ask.take());
                }
                [Corner(c), ThatCorner(of)] | [ThatCorner(of), Corner(c)] => {
                    let set = at(&|r| matches!(r, Rule::Over { corner, part, of: n, .. } if (*corner, *part, *n) == (c, o.part, of)));
                    ask = switch(ui, &tied, Rule::Over { corner: c, part: o.part, of, mm: 0.0 }, "outline-over", None).or(ask.take());
                    if set.is_some() && o.seen.hole(of).is_none() {
                        ask = sized(ui, "outline-outside", 0.0, " mm", set, |mm| Rule::Over { corner: c, part: o.part, of, mm }, &tied).or(ask.take());
                    }
                }
                _ => {}
            }
        }
        if let Some(why) = &app.outline.refused {
            ui.add(egui::Label::new(RichText::new(format!("{}  {why}", icon::WARNING)).color(skin.danger)).wrap());
        }
        ui.add_space(6.0);
        // Following all of another outline is said above.
        let own: Vec<usize> = (0..s.rules.len()).filter(|i| !s.is_of_whole(&s.rules[*i])).collect();
        if own.is_empty() {
            quiet(ui, tr("outline-no-rules"));
            return;
        }
        ui.label(RichText::new(trf("outline-rules", &[&own.len()])).color(skin.muted));
        egui::ScrollArea::vertical().id_salt("outline-rules").max_height(ui.available_height().max(110.0)).auto_shrink([false, true]).show(ui, |ui| {
            for (i, rule) in own.iter().map(|i| (*i, &s.rules[*i])) {
                ui.horizontal(|ui| {
                    let mut words = in_words(s, rule, &|id| app.doc.part(id).map_or_else(String::new, |p| p.name.clone()));
                    if let Some(text) = rule.number().and_then(|_| s.formula(&Measure::Rule(*rule))) {
                        let _ = write!(words, " = {text}");
                    }
                    if crate::access::tip(ui.add(egui::Button::new(icon::X).frame(false)), crate::access::of(&words, &tr("outline-drop"))).clicked() {
                        ask = Some(Ask::Drop(i));
                    }
                    let (lines, corners) = rule.about();
                    let mut about: Vec<Thing> = corners.into_iter().map(Corner).chain(lines.into_iter().map(Line)).collect();
                    match *rule {
                        Rule::Over { part, of, .. } if app.outline.beside == Some(part) => about.push(ThatCorner(of)),
                        Rule::Along { part, of, .. } if app.outline.beside == Some(part) => about.push(ThatLine(of)),
                        _ => {}
                    }
                    if ui.add(egui::Button::selectable(about == chosen, format!("{}  {words}", glyph(rule))).truncate()).on_hover_text(words.as_str()).clicked() {
                        app.outline.chosen = about;
                    }
                });
            }
        });
    });
    ask
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::tests::Bench;
    use egui::{Event, Modifiers, pos2};
    use serde_json::json;

    fn outline_of(b: &Bench) -> Sketch {
        sketch::of(&b.app.doc.part(b.app.outline.of.unwrap()).unwrap().shape).unwrap().0
    }

    /// Where a point of the outline is on the screen.
    fn seen(b: &mut Bench, p: Pt) -> Pos2 {
        let label = trf("outline-drawing", &[&outline_of(b).lines()]);
        let nodes = b.settle();
        let at = nodes.iter().find(|n| n.1.label() == Some(label.as_str())).and_then(|n| n.1.bounds()).expect("no drawing");
        let rect = Rect::from_min_max(pos2(at.x0 as f32, at.y0 as f32), pos2(at.x1 as f32, at.y1 as f32));
        fitted(&outline_of(b), None, 0.0, rect).to(p)
    }

    fn drag(b: &mut Bench, from: Pos2, by: Vec2) {
        drag_with(b, from, by, Modifiers::NONE);
    }

    fn drag_with(b: &mut Bench, from: Pos2, by: Vec2, modifiers: Modifiers) {
        let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers };
        b.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(from)]);
        b.frame(vec![press(from, true)]);
        for i in 1..=4 {
            b.frame(vec![Event::PointerMoved(from + by * i as f32 / 4.0)]);
        }
        b.frame(vec![press(from + by, false), Event::ModifiersChanged(Modifiers::NONE)]);
        b.settle();
    }

    #[test]
    fn the_handle_in_the_middle_of_a_line_bends_it_and_the_line_beside_it_moves_it() {
        let mut b = Bench::new("outline-bend");
        let made = b.app.run_command("add_extrusion", json!({"rect": [40, 20], "height": 5})).unwrap();
        b.app.selection = vec![made["id"].as_u64().unwrap()];
        open(&mut b.app);
        b.app.outline.chosen = vec![Line(1)];
        let at = seen(&mut b, [20.0, 0.0]);
        let far = seen(&mut b, [30.0, 0.0]) - at;
        let steps = b.app.undo_steps();
        drag(&mut b, at, far);
        let s = outline_of(&b);
        // Half a circle, as the pointer went 10 mm out.
        assert_eq!((s.bend(1), b.app.undo_steps()), (180.0, steps + 1), "{:?}", b.app.outline.refused);
        assert!((s.half(1)[0] - 30.0).abs() < 1e-6);
        // Away from the handle the same line is moved as it is.
        let at = seen(&mut b, [20.0 + 10.0 * 0.6, 8.0]);
        let by = seen(&mut b, [5.0, 0.0]) - seen(&mut b, [0.0, 0.0]);
        drag(&mut b, at, by);
        let s = outline_of(&b);
        assert!((s.points[1][0] - 25.0).abs() < 1e-6 && (s.bend(1) - 180.0).abs() < 1e-3, "{s:?}");
        // Back to where it is straight, and nothing is left of the arc.
        let (from, to) = (seen(&mut b, s.half(1)), seen(&mut b, [25.0, 0.0]));
        b.app.outline.chosen = vec![Line(1)];
        drag(&mut b, from, to - from);
        assert!(outline_of(&b).bends.is_empty(), "{:?}", outline_of(&b).bends);
    }

    #[test]
    fn holes_are_put_where_there_is_room_and_pulled_wider_moved_and_copied() {
        let mut b = Bench::new("outline-holes");
        let made = b.app.run_command("add_extrusion", json!({"rect": [60, 40], "height": 5})).unwrap();
        b.app.selection = vec![made["id"].as_u64().unwrap()];
        open(&mut b.app);
        let s = outline_of(&b);
        assert!(change(&mut b.app, hole_more(&s)));
        let s = outline_of(&b);
        assert_eq!((s.holes.clone(), s.points[4]), (vec![5.0], [0.0, 0.0]));
        b.app.outline.chosen = vec![Corner(4)];
        let steps = { b.settle(); b.app.undo_steps() };
        // Wider by the ring at its side.
        let (from, to) = (seen(&mut b, [2.5, 0.0]), seen(&mut b, [5.0, 0.0]));
        drag(&mut b, from, to - from);
        assert_eq!((outline_of(&b).holes.clone(), b.app.undo_steps()), (vec![10.0], steps + 1));
        // Alt leaves it where it is and takes a copy along.
        let (from, to) = (seen(&mut b, [-2.0, 0.0]), seen(&mut b, [-20.0, 9.0]));
        drag_with(&mut b, from, to - from, Modifiers::ALT);
        let s = outline_of(&b);
        assert_eq!((s.holes.len(), s.points[4], s.points[5], b.app.undo_steps()), (2, [0.0, 0.0], [-18.0, 9.0], steps + 2));
        assert_eq!(b.app.outline.chosen, [Corner(5)]);
        // A cutout keeps clear of both, and its lines follow its corners.
        let t = cutout_more(&s).unwrap();
        assert!((t.lines(), t.rules.len()) == (8, 8) && t.cutout(4) == Some(0));
        assert!(change(&mut b.app, Ok(t)));
        let all = outline_of(&b).bored(0, 200.0);
        assert!(!change(&mut b.app, all) && b.app.outline.refused == Some(tr("outline-no-nothing")));
        // In a wall there is nothing to make a hole in.
        assert!(said(&Sketch { closed: false, ..s }.solved().unwrap_err().to_string()) == tr("outline-why-filled"));
    }

    #[test]
    fn every_rule_has_its_words_and_every_refusal_too() {
        let s = Sketch { points: vec![[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]], closed: true, bends: vec![(1, 90.0), (3, 90.0)], ..Sketch::default() };
        let rules = [Rule::Equal { line: 1, to: 3 }, Rule::Length { line: 1, mm: 9.0 }, Rule::Radius { line: 1, mm: 9.0 }, Rule::Smooth { line: 0, to: 1 }, Rule::Mirror { corner: 0, to: 1, across: Axis::Y }, Rule::Mirror { corner: 0, to: 3, across: Axis::X }, Rule::Mirror { corner: 0, to: 0, across: Axis::Y }, Rule::Mirror { corner: 0, to: 0, across: Axis::X }];
        let words: std::collections::HashSet<String> = rules.iter().map(|r| in_words(&s, r, &|_| "Box".into())).collect();
        assert_eq!(words.len(), rules.len());
        for refused in [s.bent(0, 341.0), s.with(Rule::Smooth { line: 1, to: 3 }), s.with(Rule::Radius { line: 1, mm: 0.0 }), s.with(Rule::Length { line: 0, mm: 0.0 }), s.rounded(1, 2.0)] {
            let why = refused.unwrap_err().to_string();
            assert!(!said(&why).contains(&why), "{why}");
        }
    }

    /// The outline of a box lies under that of its lid; the lid follows it
    /// by the button, and by single corners and lines that are clicked.
    #[test]
    fn a_lid_follows_the_box_that_is_shown_with_it() {
        let mut b = Bench::new("outline-other");
        let cube = b.app.run_command("add_box", json!({"width": 40, "depth": 30, "height": 20})).unwrap()["id"].as_u64().unwrap();
        let lid = b.app.run_command("add_sketch", json!({"points": [[-25, -25], [30, -25], [30, 20], [-25, 20]], "height": 2, "position": [0, 0, 20]})).unwrap()["id"].as_u64().unwrap();
        b.app.selection = vec![lid];
        open(&mut b.app);
        assert_eq!(b.app.outline.beside, None);
        b.app.outline.beside = Some(cube);
        b.settle();
        let at = |b: &mut Bench, p: Pt| {
            let label = trf("outline-drawing", &[&outline_of(b).lines()]);
            let nodes = b.settle();
            let r = nodes.iter().find(|n| n.1.label() == Some(label.as_str())).and_then(|n| n.1.bounds()).unwrap();
            let other = beside(&b.app, &outline_of(b)).unwrap().unwrap();
            fitted(&outline_of(b), Some(&other), 0.0, Rect::from_min_max(pos2(r.x0 as f32, r.y0 as f32), pos2(r.x1 as f32, r.y1 as f32))).to(p)
        };
        let click = |b: &mut Bench, pos: Pos2, modifiers: Modifiers| {
            let press = |pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers };
            b.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(pos)]);
            b.frame(vec![press(true)]);
            b.frame(vec![press(false)]);
            b.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
            b.settle();
        };
        let (own, its) = (at(&mut b, [30.0, 0.0]), at(&mut b, [20.0, 5.0]));
        click(&mut b, own, Modifiers::NONE);
        click(&mut b, its, Modifiers::COMMAND);
        assert_eq!(b.app.outline.chosen, [Line(1), ThatLine(1)]);
        let text: Vec<String> = b.settle().iter().filter_map(|n| n.1.label().map(str::to_owned)).collect();
        assert!(text.iter().any(|t| t.contains(&tr("outline-outside"))), "{text:?}");
        // What the two fields and buttons do.
        let s = outline_of(&b).with_other(beside(&b.app, &outline_of(&b)).unwrap().unwrap()).unwrap();
        assert!((s.outside(1, &s.others[0], 1).unwrap() - 10.0).abs() < 1e-9);
        assert!(change(&mut b.app, s.with(Rule::Along { line: 1, part: cube, of: 1, mm: 3.0 }).and_then(|s| s.with(Rule::Over { corner: 3, part: cube, of: 3, mm: 1.0 }))));
        let words: Vec<String> = outline_of(&b).rules.iter().map(|r| in_words(&outline_of(&b), r, &|_| "Box".into())).collect();
        assert!(words[0] == trf("outline-is-along", &[&2, &2, &"Box", &"3"]) && words[1].contains('1'), "{words:?}");
        b.app.run_command("update_part", json!({"id": cube, "shape": {"Box": {"size": [60, 30, 20]}}})).unwrap();
        b.settle();
        let s = outline_of(&b);
        assert!((s.points[1][0] - 33.0).abs() < 1e-6 && (s.points[3][0] + 31.0).abs() < 1e-6, "{:?}", s.points);
        // All round now, and what belongs to the box cannot be dragged.
        let s = s.following_all(cube, Whole { mm: -2.0, holes: true, cutouts: false });
        assert!(change(&mut b.app, s));
        let from = at(&mut b, [28.0, 5.0]);
        drag(&mut b, from, Vec2::new(40.0, 0.0));
        assert_eq!((b.app.outline.refused.clone(), outline_of(&b).points[1]), (Some(tr("outline-no-followed")), [28.0, -13.0]));
        for (refused, key) in [
            (outline_of(&b).split(0), "outline-no-followed"),
            (outline_of(&b).following_all(cube, Whole { mm: -20.0, ..Whole::default() }), "outline-no-far"),
            (outline_of(&b).let_whole_go().bent(0, 40.0).and_then(|s| s.with(Rule::Along { line: 0, part: cube, of: 0, mm: 0.0 })), "outline-why-along"),
        ] {
            assert_eq!(said(&refused.unwrap_err().to_string()), tr(key));
        }
        let loops = gp_kernel::outlines::look(&b.app.doc, lid, &[], lid, None).unwrap_err().to_string();
        assert!(loops.contains("itself"));
        let free = outline_of(&b).let_whole_go();
        assert!(change(&mut b.app, Ok(free)) && outline_of(&b).others.is_empty());
    }

    /// A number in the window follows a name that is typed into it, and
    /// another value of that name goes through the whole outline.
    #[test]
    fn numbers_follow_a_name_that_is_typed() {
        let mut b = Bench::new("outline-names");
        b.app.run_command("set_variable", json!({"name": "wide", "value": "30"})).unwrap();
        b.app.run_command("add_sketch", json!({"points": [[0, 0], [20, 0], [20, 20], [0, 20]], "height": 4, "holes": [[10, 10, 4]], "rules": [{"rule": "level", "line": 0}, {"rule": "upright", "line": 1}, {"rule": "level", "line": 2}, {"rule": "upright", "line": 3}]})).unwrap();
        b.app.selection = vec![b.app.doc.parts[0].id];
        open(&mut b.app);
        b.app.outline.chosen = vec![Line(0)];
        let typed = |b: &mut Bench, label: &str, text: &str| {
            let nodes = b.settle();
            let at = nodes.iter().rfind(|n| n.1.label().is_some_and(|l| l.contains(label)) && n.1.role() == egui::accesskit::Role::SpinButton).and_then(|n| n.1.bounds()).unwrap_or_else(|| panic!("no number {label}"));
            let at = pos2(((at.x0 + at.x1) / 2.0) as f32, ((at.y0 + at.y1) / 2.0) as f32);
            let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            b.frame(vec![Event::PointerMoved(at), press(true)]);
            b.frame(vec![press(false)]);
            b.press(Modifiers::COMMAND, egui::Key::A);
            b.frame(vec![Event::Text(text.into())]);
            b.press(Modifiers::NONE, egui::Key::Enter);
            b.settle();
        };
        b.settle();
        let steps = b.app.undo_steps();
        typed(&mut b, &tr("label-length"), "wide*2");
        let s = outline_of(&b);
        assert!((s.length(0) - 60.0).abs() < 1e-6 && s.rules.len() == 5, "{} {:?}", s.length(0), s.rules);
        assert_eq!((s.follows.len(), b.app.undo_steps()), (1, steps + 1));
        b.app.outline.chosen = vec![Corner(4)];
        typed(&mut b, &tr("outline-wide"), "wide/5");
        b.app.run_command("set_variable", json!({"name": "wide", "value": "40"})).unwrap();
        b.settle();
        let s = outline_of(&b);
        assert!((s.length(0) - 80.0).abs() < 1e-6 && s.holes == [8.0] && s.follows.len() == 2, "{:?}", s.follows);
        // A plain number ends it, also the same one.
        typed(&mut b, &tr("outline-wide"), "8");
        assert_eq!((outline_of(&b).holes[0], outline_of(&b).follows.len()), (8.0, 1));
    }
}
