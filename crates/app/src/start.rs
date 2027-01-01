//! The first minutes: the start screen of an empty project, the guided first
//! part, and the line at the pointer the first time a tool is picked. All of
//! it watches what the app does; none of it draws a shape of its own.

use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui::{self, Color32, Id, LayerId, Order, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::glam::DVec3;
use gp_kernel::scene::Document;
use gp_kernel::shape::{Fill, Shape};

use crate::app::{App, Draft, Mode, Pending, ToastKind, Tool, tool_info};
use crate::i18n::{tr, trf};
use crate::skin::{Depth, Skin, mix};
use crate::typing::Size;

/// The board the case card begins with: a common one with four holes.
const BOARD: &str = "raspberry-pi-4b";

#[derive(Default)]
pub struct State {
    /// Nothing here shows by itself: for scripts that check other things.
    pub quiet: bool,
    /// Projects, by their number, that the start screen has left for good.
    left: HashSet<u64>,
    /// Projects it was called back to, whatever the setting says.
    called: HashSet<u64>,
    /// The project in front, and the tool in hand when it came there.
    front: Option<(u64, Tool)>,
    /// The project whose gears turn as soon as they are made.
    turn: Option<u64>,
    guide: Option<Guide>,
    /// What there was a frame ago, to see what a tool has done.
    before: Before,
    /// The tool that was picked and has not been used yet.
    hint: Option<Tool>,
    /// The recent files that are still there, and the list they came from.
    recent: (Vec<String>, Vec<PathBuf>),
}

#[derive(Default, Clone, PartialEq)]
struct Before {
    tab: u64,
    tool: Option<Tool>,
    parts: usize,
    chosen: Vec<u64>,
    measured: usize,
}

/// The guided first part: what of it has been done.
#[derive(Default)]
struct Guide {
    /// The project it runs in.
    tab: u64,
    /// The box, once it is made.
    part: Option<u64>,
    /// How many parts there were, to see the box come.
    parts: usize,
    /// The height when the pull began, or when the box was made.
    from: Option<f64>,
    pulled: bool,
    typed: bool,
    /// Properties has been brought into sight once.
    opened: Option<Stage>,
    /// The last line has been reached; `changed` once the work was unsaved.
    done: bool,
    changed: bool,
}

/// Where the person is in the guided part.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Pick,
    Drag,
    LetGo,
    Pull,
    Type,
    Wall,
    /// The box is made but something else is selected.
    Select,
    Height,
    Hollow,
    /// Hollow, but the walls are so thick that they meet.
    Thin,
    Done,
}

impl Stage {
    /// Which of the four steps it belongs to, its title and its sentence.
    fn words(self, typed: bool) -> (usize, &'static str, &'static str) {
        match self {
            Stage::Pick => (1, "guide-step-1", "guide-pick"),
            Stage::Drag => (1, "guide-step-1", "guide-drag"),
            Stage::LetGo => (1, "guide-step-1", "guide-let-go"),
            Stage::Pull => (2, "guide-step-2", "guide-pull"),
            Stage::Type => (3, "guide-step-3", "guide-type"),
            Stage::Height => (3, "guide-step-3", "guide-height"),
            Stage::Wall => (4, "guide-step-4", "guide-wall"),
            Stage::Hollow => (4, "guide-step-4", "guide-hollow"),
            Stage::Thin => (4, "guide-step-4", "guide-thin"),
            Stage::Select if typed => (4, "guide-step-4", "guide-select"),
            Stage::Select => (3, "guide-step-3", "guide-select"),
            Stage::Done => (0, "guide-done-title", "guide-done"),
        }
    }

    /// The thing to use, by the name it is seen under.
    fn mark(self) -> Option<&'static str> {
        match self {
            Stage::Pick => Some("solid"),
            Stage::Height => Some("label-height"),
            Stage::Hollow => Some("fill-hollow"),
            Stage::Thin => Some("label-wall"),
            _ => None,
        }
    }
}

/// A project nothing has been done in.
fn empty(app: &App) -> bool {
    app.doc.parts.is_empty() && app.path.is_none() && !app.dirty && !app.can_undo() && !app.can_redo()
}

/// Whether the start screen stands in place of the views.
pub fn shows(app: &App) -> bool {
    let s = &app.start;
    let uid = app.tab_uid();
    let wanted = s.called.contains(&uid) || (!s.quiet && app.settings.start_screen);
    wanted && app.gpu_ok && !s.left.contains(&uid) && empty(app) && app.form.is_none() && app.draft == Draft::None && !s.guide.as_ref().is_some_and(|g| g.tab == uid)
}

/// Bring the start screen back, in a new project when this one has work in it.
pub fn call(app: &mut App) {
    if !empty(app) {
        app.new_tab(Document::default(), None);
    }
    crate::forms::close(app);
    app.set_tool(Tool::Select);
    let uid = app.tab_uid();
    app.start.left.remove(&uid);
    app.start.called.insert(uid);
    app.start.front = Some((uid, app.tool));
    if app.start.guide.as_ref().is_some_and(|g| g.tab == uid) {
        app.start.guide = None;
    }
}

/// Begin the guided first part, in a new project when this one has work in
/// it, so that nothing of the user's is touched.
pub fn begin_guide(app: &mut App) {
    if !empty(app) {
        app.new_tab(Document::default(), None);
    }
    crate::forms::close(app);
    crate::library::close(app);
    app.set_tool(Tool::Select);
    // The first click on Shapes takes the box, whatever was drawn last.
    app.family_last.insert("solid", Tool::Box);
    let uid = app.tab_uid();
    app.start.left.insert(uid);
    app.start.front = Some((uid, app.tool));
    app.start.guide = Some(Guide { tab: uid, ..Default::default() });
}

/// Once a frame, before anything is drawn: see what has happened.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let uid = app.tab_uid();
    if app.start.front.is_none_or(|(tab, _)| tab != uid) {
        app.start.front = Some((uid, app.tool));
    }
    // Something made, a tool picked or a file opened: the screen has done
    // its work in this project.
    let tool_then = app.start.front.map_or(app.tool, |f| f.1);
    if !empty(app) || app.tool != tool_then || app.draft != Draft::None || app.mode != Mode::Object {
        app.start.left.insert(uid);
    }
    // The gears of the card turn as soon as they are there.
    if let Some(tab) = app.start.turn {
        if tab != uid {
            app.start.turn = None;
        } else if app.form.is_none() {
            app.start.turn = None;
            if !app.doc.links.is_empty() && app.play_joint.is_some() {
                app.playing = true;
            }
        }
    }
    let stage = follow(app);
    if app.start.guide.as_ref().is_some_and(|g| g.done) != (stage == Some(Stage::Done)) {
        ctx.request_repaint();
    }
    // The frame around what the step uses is drawn where that thing is drawn.
    let mark = stage.and_then(Stage::mark).map(|name| Mark { name, stroke: Stroke::new(2.0, app.skin.ring()), radius: app.skin.radius });
    ctx.data_mut(|d| match mark {
        Some(mark) => drop(d.insert_temp(Id::unique("start-mark"), mark)),
        None => {
            d.remove::<Mark>(Id::unique("start-mark"));
            d.remove::<&'static str>(Id::unique("start-brought"));
        }
    });
    if !app.start.quiet {
        learn(app);
    }
}

/// Esc leaves the guided part at any step. Whatever else Esc does, it
/// still does: a shape that is being drawn is given up with it.
pub fn keys(app: &mut App, ctx: &egui::Context, events: &[egui::Event]) {
    let here = app.start.guide.as_ref().is_some_and(|g| g.tab == app.tab_uid());
    let esc = events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Escape, pressed: true, .. }));
    if here && esc && !crate::typing::busy(app, ctx) {
        app.start.guide = None;
    }
}

/// Take in what has been done since the last frame. Says where the guided
/// part stands, when it runs in the project in front.
fn follow(app: &mut App) -> Option<Stage> {
    let mut g = app.start.guide.take()?;
    if !app.has_tab(g.tab) {
        return None;
    }
    if g.tab != app.tab_uid() {
        // It waits behind the project in front.
        app.start.guide = Some(g);
        return None;
    }
    if g.done {
        // The last line stays until the person goes on with something.
        g.changed |= app.dirty;
        let gone = g.part.is_none_or(|id| app.doc.part(id).is_none());
        if gone || app.tool != Tool::Select || (g.changed && !app.dirty) {
            return None;
        }
        app.start.guide = Some(g);
        return Some(Stage::Done);
    }
    // The box was deleted or undone: the steps begin again.
    if g.part.is_some_and(|id| app.doc.part(id).is_none()) {
        g = Guide { tab: g.tab, opened: g.opened, parts: app.doc.parts.len(), ..Default::default() };
    }
    if g.part.is_none() && app.doc.parts.len() > g.parts {
        if let [id] = app.selection[..] {
            if let Some(Shape::Box { size }) = app.doc.part(id).map(|p| &p.shape) {
                g.part = Some(id);
                g.from = Some(size[2]);
            }
        }
    }
    g.parts = app.doc.parts.len();
    match (g.part.and_then(|id| app.doc.part(id)), &app.draft) {
        (Some(part), _) => {
            // A height typed in Properties counts as well as one typed while drawing.
            if let (Shape::Box { size }, Some(from)) = (&part.shape, g.from) {
                g.typed |= (size[2] - from).abs() > 1e-6;
            }
        }
        (None, Draft::Pull { kind: Tool::Box, height, .. }) => {
            let from = *g.from.get_or_insert(*height);
            g.pulled |= (height - from).abs() >= 2.0;
            if app.typing.fixed(Size::Height).is_some() {
                (g.pulled, g.typed) = (true, true);
            }
        }
        // A base that is drawn again is pulled again.
        (None, _) => (g.from, g.pulled, g.typed) = (None, false, false),
    }
    let stage = stage(app, &g);
    g.done = stage == Stage::Done;
    app.start.guide = Some(g);
    Some(stage)
}

fn stage(app: &App, g: &Guide) -> Stage {
    if let Some(part) = g.part.and_then(|id| app.doc.part(id)) {
        let selected = app.selection[..] == [part.id];
        let wall = if let Fill::Shell { wall, .. } = part.fill { Some(wall) } else { None };
        // Walls that meet in the middle leave nothing hollow to see.
        let thick = match (&part.shape, wall) {
            (Shape::Box { size }, Some(wall)) => wall * 2.0 >= size[0].min(size[1]) || wall >= size[2],
            _ => false,
        };
        return match (g.typed, wall.is_some(), selected) {
            (true, true, _) if !thick => Stage::Done,
            (_, _, false) => Stage::Select,
            (false, _, _) => Stage::Height,
            (true, true, _) => Stage::Thin,
            (true, false, _) => Stage::Hollow,
        };
    }
    match (&app.draft, app.tool) {
        (Draft::Pull { kind: Tool::Box, .. }, _) if !g.pulled => Stage::Pull,
        (Draft::Pull { kind: Tool::Box, .. }, _) if !g.typed => Stage::Type,
        (Draft::Pull { kind: Tool::Box, .. }, _) => Stage::Wall,
        (Draft::Footprint { .. }, Tool::Box) => Stage::LetGo,
        (Draft::None, Tool::Box) => Stage::Drag,
        _ => Stage::Pick,
    }
}

// ---- the first hint of a tool ---------------------------------------------

fn learned(app: &App, tool: Tool) -> bool {
    app.settings.tools_learned.iter().any(|k| k == tool_info(tool).key)
}

/// See whether the tool in hand has been used, and which one was picked.
fn learn(app: &mut App) {
    let now = Before { tab: app.tab_uid(), tool: Some(app.tool), parts: app.doc.parts.len(), chosen: app.selection.clone(), measured: app.measure.len() };
    let was = std::mem::replace(&mut app.start.before, now.clone());
    let (Some(tool), true) = (was.tool, was.tab == now.tab) else {
        app.start.hint = None;
        return;
    };
    let made = now.parts > was.parts;
    let used = match tool {
        Tool::Measure => now.measured >= 2,
        Tool::Select | Tool::Lasso => now.chosen != was.chosen && !now.chosen.is_empty() && !made,
        _ => made,
    };
    if used && !learned(app, tool) {
        app.settings.tools_learned.push(tool_info(tool).key.to_owned());
    }
    if app.tool != tool {
        // Going back to selecting after a shape is made is no one's choice.
        app.start.hint = (!(made && app.tool == Tool::Select)).then_some(app.tool);
    }
    if app.start.hint.is_some_and(|t| learned(app, t)) {
        app.start.hint = None;
    }
}

/// One line at the pointer, the first time a tool is in hand. While a shape
/// is drawn the sizes are there instead, so the two never meet.
fn first_hint(app: &App, ctx: &egui::Context) {
    let s = &app.start;
    let Some(tool) = s.hint.filter(|t| *t == app.tool) else { return };
    let guided = s.guide.as_ref().is_some_and(|g| g.tab == app.tab_uid());
    // With nothing on the plate there is nothing to select or to measure.
    let idle = matches!(tool, Tool::Select | Tool::Lasso | Tool::Measure) && app.doc.parts.is_empty();
    if s.quiet || guided || idle || app.draft != Draft::None || app.mode != Mode::Object || app.pie.is_some() || app.form.as_ref().is_some_and(|f| f.pick.is_some()) || shows(app) {
        return;
    }
    let (Some(at), false) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_down())) else { return };
    let set = &app.settings;
    let in_view = |i: usize| !set.views_out[i] && if set.four_views { set.view_layout.views().contains(&i) } else { i == app.active_view };
    if !(0..4).any(|i| in_view(i) && app.view_rects[i].contains(at)) || ctx.layer_id_at(at).is_some_and(|l| l.order != Order::Background) {
        return;
    }
    let skin = &app.skin;
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("first-hint")));
    let screen = ctx.content_rect().shrink(4.0);
    let galley = painter.layout(tr(&format!("{}-hint", tool_info(tool).key)), skin.font(12.0), skin.text, (screen.width() - 24.0).clamp(80.0, 300.0));
    let size = galley.size() + Vec2::new(16.0, 10.0);
    // Below the pointer and to the right, where the sizes will come too.
    let mut min = at + Vec2::new(18.0, 22.0);
    if min.x + size.x > screen.right() {
        min.x = at.x - 18.0 - size.x;
    }
    if min.y + size.y > screen.bottom() {
        min.y = at.y - 14.0 - size.y;
    }
    let rect = Rect::from_min_size(min.max(screen.min), size);
    painter.add(skin.cast(Depth::Float).as_shape(rect, skin.small_radius()));
    painter.rect(rect, skin.small_radius(), skin.elevated, skin.outline(), StrokeKind::Inside);
    painter.galley(rect.min + Vec2::new(8.0, 5.0), galley, skin.text);
}

/// The start screen switch of Settings, and the way to see the first hints again.
pub fn settings(app: &mut App, ui: &mut Ui) {
    crate::menus::item(app, ui, "settings-start");
    ui.add_space(4.0);
    if ui.button(tr("start-hints-again")).on_hover_text(tr("start-hints-again-hint")).clicked() {
        app.settings.tools_learned.clear();
        app.start.hint = Some(app.tool);
        app.toast(tr("start-hints-fresh"), ToastKind::Info);
    }
}

// ---- where things are -----------------------------------------------------

/// The frame around the thing a step uses.
#[derive(Clone, Copy)]
struct Mark {
    name: &'static str,
    stroke: Stroke,
    radius: f32,
}

#[derive(Clone, Copy)]
struct Seen {
    frame: u64,
    window: egui::ViewportId,
    rect: Rect,
}

/// Remember where something is this frame, by name.
pub fn note(ctx: &egui::Context, name: &str, rect: Rect) {
    let seen = Seen { frame: ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT), window: ctx.viewport_id(), rect };
    ctx.data_mut(|d| d.insert_temp(Id::unique(("start-spot", name)), seen));
}

/// Where something was drawn in the main window, if it is there now.
pub fn spot(ctx: &egui::Context, name: &str) -> Option<Rect> {
    let seen: Seen = ctx.data(|d| d.get_temp(Id::unique(("start-spot", name))))?;
    let now = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
    (seen.window == egui::ViewportId::ROOT && now.saturating_sub(seen.frame) <= 1).then_some(seen.rect)
}

/// Pass a control the guided part points at through this: its place is
/// remembered, and it gets a frame while a step asks for it.
pub fn seen_in<R>(ui: &mut Ui, name: &'static str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let made = ui.scope(add);
    seen(made.response, name);
    made.inner
}

/// The same for a control that is at hand itself.
pub fn seen(response: egui::Response, name: &'static str) -> egui::Response {
    // What can be seen of it; nothing when it is scrolled out of sight.
    let visible = response.interact_rect.intersect(response.rect);
    let ctx = &response.ctx;
    let mark: Option<Mark> = ctx.data(|d| d.get_temp(Id::unique("start-mark")));
    let mark = mark.filter(|m| m.name == name);
    if mark.is_some() && visible.height() < response.rect.height() - 1.0 {
        // Asked for and scrolled out of sight: brought into sight, once, so
        // that scrolling away afterwards is not fought.
        let brought_id = Id::unique("start-brought");
        if ctx.data(|d| d.get_temp::<&'static str>(brought_id)) != Some(name) {
            ctx.data_mut(|d| d.insert_temp(brought_id, name));
            response.scroll_to_me(Some(egui::Align::Center));
        }
    }
    if !visible.is_positive() {
        return response;
    }
    note(ctx, name, response.rect);
    if let Some(mark) = mark {
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("start-mark"))).with_clip_rect(visible.expand(5.0));
        painter.rect_stroke(response.rect.expand(3.0), mark.radius, mark.stroke, StrokeKind::Outside);
    }
    response
}

/// For the log of a script: what of the first start is on the screen.
pub fn describe(app: &App) -> String {
    let s = &app.start;
    let guide = s.guide.as_ref().filter(|g| g.tab == app.tab_uid()).map(|g| format!("guide {:?}", stage(app, g)));
    let screen = shows(app).then(|| "start screen".to_owned());
    let hint = s.hint.filter(|t| *t == app.tool && !s.quiet).map(|t| format!("hint {}", tool_info(t).key));
    format!("{}{} | learned {:?}", screen.or(guide).or(hint).unwrap_or_else(|| "nothing".into()), if app.playing { ", turning" } else { "" }, app.settings.tools_learned)
}

// ---- the guided part on the screen ----------------------------------------

/// Beside `spot`, on the first side that has room. On the left `clear` is
/// kept free, for the name that stands before a field.
fn beside(spot: Rect, size: Vec2, screen: Rect, clear: f32) -> Pos2 {
    let gap = 12.0;
    let inside = screen.shrink(8.0);
    let (across, down) = (spot.center().x - size.x / 2.0, spot.center().y - size.y / 2.0);
    let (across, down) = (across.clamp(inside.left(), (inside.right() - size.x).max(inside.left())), down.clamp(inside.top(), (inside.bottom() - size.y).max(inside.top())));
    if spot.right() + gap + size.x <= inside.right() {
        Pos2::new(spot.right() + gap, down)
    } else if spot.left() - gap - size.x >= inside.left() {
        Pos2::new((spot.left() - gap - clear - size.x).max(inside.left()), down)
    } else if spot.bottom() + gap + size.y <= inside.bottom() {
        Pos2::new(across, spot.bottom() + gap)
    } else {
        Pos2::new(across, (spot.top() - gap - size.y).max(inside.top()))
    }
}

/// A place for the card in the view where it covers nothing that is worked
/// on: `about` is what the step is about, `busy` what must stay in sight.
/// When the view is full the card stands beside it.
fn clear_place(size: Vec2, home: Rect, screen: Rect, about: Option<Rect>, busy: &[Rect], last: Option<Pos2>) -> Pos2 {
    let gap = 16.0;
    let out = screen.shrink(8.0);
    // The buttons of the view are at its top.
    let inside = Rect::from_min_max(home.min + Vec2::new(8.0, 44.0), home.max - Vec2::splat(8.0)).intersect(out);
    let (right, bottom) = ((inside.right() - size.x).max(inside.left()), (inside.bottom() - size.y).max(inside.top()));
    let mid = (inside.center().x - size.x / 2.0).clamp(inside.left(), right);
    let mut places: Vec<Pos2> = last.into_iter().collect();
    if let Some(r) = about {
        let (across, down) = ((r.center().x - size.x / 2.0).clamp(inside.left(), right), (r.center().y - size.y / 2.0).clamp(inside.top(), bottom));
        // First to the left: the pointer and the sizes at it are on the
        // right and above.
        places.extend([Pos2::new(r.left() - gap - size.x, down), Pos2::new(across, r.bottom() + gap), Pos2::new(r.right() + gap, down), Pos2::new(across, r.top() - gap - size.y)]);
    }
    places.extend([Pos2::new(mid, inside.top()), Pos2::new(mid, bottom), inside.left_top(), Pos2::new(inside.left(), bottom), Pos2::new(right, inside.top()), Pos2::new(right, bottom)]);
    let view_places = places.len();
    places.extend([Pos2::new(home.right() + 8.0, inside.top()), Pos2::new(home.left() - 8.0 - size.x, inside.top())]);
    let covered = |p: &Pos2| {
        let card = Rect::from_min_size(*p, size);
        busy.iter().map(|b| b.intersect(card)).filter(Rect::is_positive).map(|r| r.area()).sum::<f32>()
    };
    let fits = |(n, p): &(usize, Pos2)| if *n < view_places { inside.expand(0.5) } else { out }.contains_rect(Rect::from_min_size(*p, size));
    let possible: Vec<Pos2> = places.into_iter().enumerate().filter(fits).map(|(_, p)| p).collect();
    possible.iter().find(|p| covered(p) == 0.0).or_else(|| possible.iter().min_by(|a, b| covered(a).total_cmp(&covered(b)))).copied().unwrap_or(Pos2::new(mid, inside.top()))
}

/// Where the base is asked for: the corners of a frame on the plate as the
/// view shows them, and the way to drag across it.
fn plate(app: &App, view: Rect) -> Option<([Pos2; 4], Pos2, Pos2)> {
    let cam = app.views[app.active_view];
    let corners = [(-25.0, -18.0), (25.0, -18.0), (25.0, 18.0), (-25.0, 18.0)].map(|(x, y)| cam.project(view, DVec3::new(x, y, 0.0)));
    let [Some(a), Some(b), Some(c), Some(d)] = corners else { return None };
    // Seen from the side the plate is a line: nothing to show.
    let area = ((b - a).x * (d - a).y - (b - a).y * (d - a).x).abs();
    if area < 900.0 || ![a, b, c, d].iter().all(|p| view.contains(*p)) {
        return None;
    }
    // From the corner at the top of the picture to the one at the bottom.
    let (mut from, mut to) = (a + (c - a) * 0.2, a + (c - a) * 0.8);
    if (d - b).y.abs() > (c - a).y.abs() {
        (from, to) = (b + (d - b) * 0.2, b + (d - b) * 0.8);
    }
    if from.y > to.y {
        std::mem::swap(&mut from, &mut to);
    }
    Some(([a, b, c, d], from, to))
}

/// The card with the step and its sentence, and what it points at.
fn guide_card(app: &mut App, ctx: &egui::Context) {
    let uid = app.tab_uid();
    let Some(g) = app.start.guide.as_ref().filter(|g| g.tab == uid) else { return };
    // A window over everything has the word.
    if app.settings_form.open || app.library.open || app.command.open || app.confirm_discard.is_some() {
        return;
    }
    let stage = stage(app, g);
    let (step, title, sentence) = stage.words(g.typed);
    let (opened, part) = (g.opened, g.part);
    let skin = app.skin.clone();
    let screen = ctx.content_rect();
    let view = app.view_rects[app.active_view];
    let in_main = !app.settings.views_out[app.active_view] && view.width() > 40.0 && view.height() > 40.0 && screen.contains_rect(view);
    let home = if in_main { view } else { screen };
    let wanted = stage.mark().and_then(|name| spot(ctx, name));
    if matches!(stage, Stage::Height | Stage::Hollow | Stage::Thin) && wanted.is_none() && opened != Some(stage) {
        // Properties or the section in it is folded or put away: brought
        // back, once for a step.
        use crate::dock::{Module, Place};
        app.settings.show_right_panel = true;
        if app.settings.dock.slot(Module::Properties).place == Place::Hidden {
            app.settings.dock.send_home(Module::Properties);
        }
        if app.settings.dock.slot(Module::Properties).collapsed {
            app.settings.dock.toggle_fold(Module::Properties);
        }
        if let Some(g) = app.start.guide.as_mut() {
            g.opened = Some(stage);
        }
        for section in ["size", "inside"] {
            if app.settings.panels.sections.get(section) == Some(&false) {
                app.settings.panels.sections.insert(section.to_owned(), true);
            }
        }
        ctx.request_repaint();
    }
    // What the step is about in the view, to stand beside it.
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("start-mark"))).with_clip_rect(home);
    let about = match stage {
        _ if !in_main => None,
        Stage::Drag | Stage::LetGo | Stage::Pull | Stage::Type | Stage::Wall => plate(app, view).map(|(corners, from, to)| {
            let ring = skin.ring();
            if stage == Stage::Drag {
                painter.add(egui::Shape::convex_polygon(corners.to_vec(), skin.tint(), Stroke::new(1.5, ring)));
                let way = (to - from).normalized();
                painter.circle_filled(from, 3.5, ring);
                painter.line_segment([from, to - way * 4.0], Stroke::new(2.0, ring));
                painter.add(egui::Shape::convex_polygon(vec![to, to - way * 10.0 + way.rot90() * 5.0, to - way * 10.0 - way.rot90() * 5.0], ring, Stroke::NONE));
            } else if stage == Stage::LetGo {
                // While the base is dragged only the frame stays.
                painter.add(egui::Shape::closed_line(corners.to_vec(), Stroke::new(1.0, crate::skin::faded(ring, 0.5))));
            }
            note(ctx, "plate-from", Rect::from_center_size(from, Vec2::splat(2.0)));
            note(ctx, "plate-to", Rect::from_center_size(to, Vec2::splat(2.0)));
            Rect::from_points(&corners)
        }),
        Stage::Select | Stage::Done => {
            let cam = app.views[app.active_view];
            let seen = part.and_then(|id| app.scene.bounds(&app.doc, Some(&[id]))).and_then(|(lo, hi)| {
                let corners: Option<Vec<Pos2>> = (0..8).map(|i| cam.project(view, DVec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }))).collect();
                Some((cam.project(view, (lo + hi) / 2.0)?, Rect::from_points(&corners?)))
            });
            seen.filter(|(at, _)| view.contains(*at)).map(|(at, all)| {
                if stage == Stage::Select {
                    painter.circle_stroke(at, 16.0, Stroke::new(2.0, skin.ring()));
                    note(ctx, "guide-box", Rect::from_center_size(at, Vec2::splat(2.0)));
                }
                // Its sizes are written around it.
                all.expand(44.0)
            })
        }
        _ => None,
    };
    let size_id = Id::unique("guide-card-size");
    let size: Vec2 = ctx.data(|d| d.get_temp(size_id)).unwrap_or(Vec2::new(290.0, 96.0));
    // It stays where it is while that place is free, so that it does not
    // jump about under the eyes.
    let at_id = Id::unique("guide-card-at");
    let pos = match wanted {
        Some(spot) => {
            ctx.data_mut(|d| d.remove::<Pos2>(at_id));
            // A thing in a panel beside the views: the card stands in the
            // views at its height, so that nothing of the panel is covered.
            let views = self::spot(ctx, "views").filter(|v| v.width() >= size.x + 24.0);
            let down = (spot.center().y - size.y / 2.0).clamp(screen.top() + 8.0, (screen.bottom() - size.y - 8.0).max(screen.top() + 8.0));
            match views {
                Some(v) if spot.left() >= v.right() - 1.0 => Pos2::new(v.right() - size.x - 12.0, down),
                Some(v) if spot.right() <= v.left() + 1.0 => Pos2::new(v.left() + 12.0, down),
                _ => beside(spot, size, screen, if stage == Stage::Pick { 0.0 } else { skin.sized(84.0) }),
            }
        }
        None => {
            // Not over the sizes at the pointer, and not under the pointer
            // while something is drawn: a click there is for the drawing.
            let drawing = matches!(stage, Stage::Drag | Stage::LetGo | Stage::Pull | Stage::Type | Stage::Wall);
            let pointer = ctx.pointer_latest_pos().filter(|p| drawing && home.contains(*p)).map(|p| Rect::from_center_size(p, Vec2::splat(110.0)));
            let busy: Vec<Rect> = about.map(|r| r.expand(8.0)).into_iter().chain(spot(ctx, "size-card").map(|r| r.expand(8.0))).chain(pointer).collect();
            let pos = clear_place(size, home, screen, about, &busy, ctx.data(|d| d.get_temp(at_id)));
            ctx.data_mut(|d| d.insert_temp(at_id, pos));
            pos
        }
    };
    let mut leave = false;
    let shown = egui::Area::new(Id::unique("guide-card")).order(Order::Foreground).fixed_pos(pos).constrain_to(screen).show(ctx, |ui| {
        egui::Frame::new().fill(skin.elevated).stroke(skin.outline()).corner_radius(skin.panel_radius).inner_margin(egui::Margin { left: 12, right: 6, top: 4, bottom: 10 }).shadow(skin.cast(Depth::Float)).show(ui, |ui| {
            ui.set_width((screen.width() - 40.0).clamp(160.0, 270.0));
            ui.horizontal(|ui| {
                if step > 0 {
                    ui.label(RichText::new(trf("guide-count", &[&step])).color(skin.muted).size(skin.small_size()));
                }
                ui.label(RichText::new(tr(title)).strong().color(skin.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close = ui.add(egui::Button::new(RichText::new(icon::X).color(skin.muted)).frame(false).min_size(Vec2::splat(crate::skin::CONTROL))).on_hover_text(tr("guide-close"));
                    close.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("guide-close")));
                    note(ui.ctx(), "guide-close", close.rect);
                    leave = close.clicked();
                });
            });
            ui.add(egui::Label::new(RichText::new(tr(sentence)).color(skin.text)).wrap());
            if stage != Stage::Done {
                ui.add_space(2.0);
                ui.label(RichText::new(tr("guide-leave")).color(skin.muted).size(skin.small_size()));
            }
        });
    });
    let now = shown.response.rect.size();
    if (now - size).length() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(size_id, now));
        ctx.request_repaint();
    }
    if leave {
        app.start.guide = None;
    }
}

/// What lies over everything else: the card of the guided part and the
/// first hint of a tool.
pub fn overlay(app: &mut App, ctx: &egui::Context) {
    guide_card(app, ctx);
    first_hint(app, ctx);
}

// ---- the start screen -----------------------------------------------------

#[derive(Clone)]
enum Act {
    Box,
    Case,
    Gears,
    Empty,
    Open,
    Recent(PathBuf),
    Guide,
    Licence,
}

/// A picture on a sheet 100 wide and 60 high, whatever its size on screen.
struct Sheet<'a> {
    painter: &'a egui::Painter,
    rect: Rect,
    skin: &'a Skin,
    /// Where the floor of what stands on the sheet is, from its top.
    floor: f32,
}

impl Sheet<'_> {
    fn scale(&self) -> f32 {
        (self.rect.width() / 100.0).min(self.rect.height() / 60.0)
    }
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.rect.center() + Vec2::new(x - 50.0, y - 30.0) * self.scale()
    }
    /// A point in space, seen from above and from the corner.
    fn iso(&self, p: [f32; 3]) -> Pos2 {
        self.at(50.0 + (p[0] - p[1]) * 0.87, self.floor + (p[0] + p[1]) * 0.5 - p[2])
    }
    fn pen(&self) -> Stroke {
        Stroke::new(1.4, self.skin.text)
    }
    fn thin(&self) -> Stroke {
        Stroke::new(1.0, self.skin.muted)
    }
    /// The grey of a face: 0 is the lightest.
    fn grey(&self, depth: f32) -> Color32 {
        mix(self.skin.background, self.skin.muted, 0.14 + depth * 0.14)
    }
    fn face(&self, points: [[f32; 3]; 4], depth: f32) {
        self.painter.add(egui::Shape::convex_polygon(points.iter().map(|p| self.iso(*p)).collect(), self.grey(depth), self.pen()));
    }
    /// A block from the corner `lo` to the corner `hi`: its three faces in sight.
    fn block(&self, lo: [f32; 3], hi: [f32; 3]) {
        let ([x0, y0, z0], [x1, y1, z1]) = (lo, hi);
        self.face([[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]], 1.0);
        self.face([[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]], 2.0);
        self.face([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], 0.0);
    }
    /// The same block open at the top, with walls `wall` thick, looked into
    /// as far as `deep`.
    fn open_block(&self, lo: [f32; 3], hi: [f32; 3], wall: f32, deep: f32) {
        self.block(lo, hi);
        let (x0, y0, x1, y1, z) = (lo[0] + wall, lo[1] + wall, hi[0] - wall, hi[1] - wall, hi[2]);
        let (far, right, left, near) = ([x0, y0, z - deep], [x1 - deep, y0, z - deep], [x0, y1 - deep, z - deep], [x1, y1, z]);
        self.face([[x0, y0, z], [x1, y0, z], right, far], 2.0);
        self.face([[x0, y0, z], [x0, y1, z], left, far], 3.0);
        self.face([far, right, near, left], 1.0);
    }
    fn dashes(&self, a: [f32; 3], b: [f32; 3]) {
        self.painter.extend(egui::Shape::dashed_line(&[self.iso(a), self.iso(b)], self.thin(), 3.0, 3.0));
    }
    /// A gear seen from the front, turned by `turn` of a tooth.
    fn wheel(&self, x: f32, y: f32, root: f32, tip: f32, teeth: usize, turn: f32) {
        let k = self.scale();
        self.painter.circle(self.at(x, y), root * k, self.grey(1.0), Stroke::NONE);
        let points = (0..teeth * 4).map(|i| {
            let a = std::f32::consts::TAU * (i as f32 + 0.5 + turn * 4.0) / (teeth * 4) as f32;
            let r = if i % 4 < 2 { tip } else { root };
            self.at(x + r * a.cos(), y + r * a.sin())
        });
        self.painter.add(egui::Shape::convex_polygon(points.clone().collect(), self.grey(1.0), Stroke::NONE));
        self.painter.add(egui::Shape::closed_line(points.collect(), self.pen()));
        self.painter.circle(self.at(x, y), root * 0.28 * k, self.skin.elevated, self.pen());
    }
    /// A bent arrow round (x, y): the way a wheel turns.
    fn turn(&self, x: f32, y: f32, r: f32, from: f32, to: f32) {
        let at = |a: f32| self.at(x + r * a.to_radians().cos(), y + r * a.to_radians().sin());
        let points: Vec<Pos2> = (0..=12).map(|i| at(from + (to - from) * i as f32 / 12.0)).collect();
        let (end, before) = (points[12], points[11]);
        self.painter.add(egui::Shape::line(points, self.thin()));
        let way = (end - before).normalized() * 3.2 * self.scale();
        self.painter.add(egui::Shape::convex_polygon(vec![end + way, end - way.rot90() * 0.8, end + way.rot90() * 0.8], self.skin.muted, Stroke::NONE));
    }
}

fn picture_box(s: &Sheet) {
    let s = Sheet { floor: 45.0, ..*s };
    s.open_block([-16.0, -11.0, 0.0], [16.0, 11.0, 12.0], 2.0, 6.0);
    s.dashes([16.0, -11.0, 12.5], [16.0, -11.0, 25.0]);
    s.dashes([-16.0, 11.0, 12.5], [-16.0, 11.0, 25.0]);
    s.block([-16.0, -11.0, 25.0], [16.0, 11.0, 27.5]);
}

fn picture_case(s: &Sheet) {
    let s = Sheet { floor: 43.0, ..*s };
    s.open_block([-21.0, -13.0, 0.0], [21.0, 13.0, 8.0], 2.0, 4.5);
    // The opening for a plug in the wall at the front.
    s.painter.add(egui::Shape::convex_polygon([[21.0, -5.0, 2.5], [21.0, 3.0, 2.5], [21.0, 3.0, 6.0], [21.0, -5.0, 6.0]].iter().map(|p| s.iso(*p)).collect(), s.grey(4.0), s.pen()));
    // The board over it, with what is soldered on.
    s.dashes([16.0, -8.0, 8.5], [16.0, -8.0, 18.0]);
    s.dashes([-16.0, 8.0, 8.5], [-16.0, 8.0, 18.0]);
    s.block([-16.0, -8.0, 18.0], [16.0, 8.0, 19.2]);
    s.block([-10.0, -5.0, 19.2], [-2.0, 3.0, 21.0]);
    s.block([5.0, -6.0, 19.2], [13.0, -1.0, 22.5]);
    s.block([6.0, 2.0, 19.2], [12.0, 5.0, 20.4]);
}

fn picture_gears(s: &Sheet) {
    s.wheel(36.0, 33.0, 15.5, 19.5, 14, 0.0);
    s.wheel(70.2, 33.0, 9.5, 13.5, 8, 0.5);
    s.turn(36.0, 33.0, 23.5, 215.0, 290.0);
    s.turn(70.2, 33.0, 17.5, 330.0, 250.0);
}

fn picture_plate(s: &Sheet) {
    let s = Sheet { floor: 30.0, ..*s };
    s.face([[-27.0, -27.0, 0.0], [27.0, -27.0, 0.0], [27.0, 27.0, 0.0], [-27.0, 27.0, 0.0]], 0.0);
    for i in 1..6 {
        let v = -27.0 + 9.0 * i as f32;
        s.painter.line_segment([s.iso([v, -27.0, 0.0]), s.iso([v, 27.0, 0.0])], Stroke::new(1.0, mix(s.skin.background, s.skin.muted, 0.5)));
        s.painter.line_segment([s.iso([-27.0, v, 0.0]), s.iso([27.0, v, 0.0])], Stroke::new(1.0, mix(s.skin.background, s.skin.muted, 0.5)));
    }
}

struct Card {
    /// The locale key of its name, and the name its place is seen under.
    key: &'static str,
    draw: fn(&Sheet),
    act: Act,
}

const CARDS: [Card; 4] = [
    Card { key: "start-box", draw: picture_box, act: Act::Box },
    Card { key: "start-case", draw: picture_case, act: Act::Case },
    Card { key: "start-gears", draw: picture_gears, act: Act::Gears },
    Card { key: "start-empty", draw: picture_plate, act: Act::Empty },
];

/// One card: its picture over its name. True when it is chosen.
fn tile(ui: &mut Ui, skin: &Skin, rect: Rect, card: &Card, words: f32) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(card.key), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let name = tr(card.key);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    note(ui.ctx(), card.key, rect);
    let painter = ui.painter_at(rect.expand(1.0));
    let (fill, edge) = if response.has_focus() {
        (skin.elevated, Stroke::new(2.0, skin.accent))
    } else if response.hovered() {
        (skin.hover, skin.outline_hot())
    } else {
        (skin.elevated, skin.outline())
    };
    painter.rect(rect, skin.panel_radius, fill, edge, StrokeKind::Inside);
    let picture = Rect::from_min_max(rect.min + Vec2::splat(8.0), Pos2::new(rect.right() - 8.0, rect.bottom() - words));
    (card.draw)(&Sheet { painter: &painter, rect: picture, skin, floor: 34.0 });
    let mut job = egui::text::LayoutJob::simple(name, skin.font(13.0), skin.text, rect.width() - 12.0);
    job.halign = egui::Align::Center;
    let galley = painter.layout_job(job);
    painter.galley(Pos2::new(rect.center().x, rect.bottom() - words / 2.0 - galley.size().y / 2.0 - 2.0), galley, skin.text);
    response.clicked()
}

/// A line of text that is clicked, tall enough to be hit.
fn link(ui: &mut Ui, text: String) -> egui::Response {
    let color = ui.visuals().hyperlink_color;
    ui.add(egui::Button::new(RichText::new(text).color(color)).frame(false).min_size(Vec2::new(0.0, crate::skin::CONTROL))).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A row in the middle of the screen. Its width is known from the frame
/// before; where it does not fit it wraps.
fn row(ui: &mut Ui, salt: &str, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with(("start-row", salt));
    let last: Option<f32> = ui.ctx().data(|d| d.get_temp(id));
    let room = ui.available_width();
    if last.is_some_and(|w| w > room) {
        ui.horizontal_wrapped(add);
        return;
    }
    let wide = ui
        .horizontal(|ui| {
            ui.add_space(((room - last.unwrap_or(room)) / 2.0).max(0.0));
            let from = ui.cursor().left();
            if last.is_none() {
                // Measured first, shown in its place a frame later.
                ui.set_invisible();
            }
            add(ui);
            ui.min_rect().right() - from
        })
        .inner;
    if last != Some(wide) {
        ui.ctx().data_mut(|d| d.insert_temp(id, wide));
        ui.ctx().request_repaint();
    }
}

/// The recent projects that can still be opened, at most three.
fn recent(app: &mut App) -> Vec<PathBuf> {
    if app.start.recent.0 != app.settings.recent {
        let there = app.settings.recent.iter().map(PathBuf::from).filter(|p| p.is_file()).take(3).collect();
        app.start.recent = (app.settings.recent.clone(), there);
    }
    app.start.recent.1.clone()
}

fn content(ui: &mut Ui, skin: &Skin, area: Rect, recent: &[PathBuf], licence: &str, act: &mut Option<Act>) {
    let narrow = area.width() < 460.0;
    let edge = if narrow { 12.0 } else { 24.0 };
    let room = area.width() - edge * 2.0;
    let gap = 12.0;
    let columns = if room >= 4.0 * 136.0 + 3.0 * gap {
        4
    } else if room >= 2.0 * 124.0 + gap {
        2
    } else {
        1
    };
    let (across, rows) = (columns as f32, CARDS.len().div_ceil(columns) as f32);
    let low = area.height() < 430.0;
    let title = if narrow || low { skin.sized(20.0) } else { skin.hero_size() };
    // Room for a name of two lines.
    let words = skin.sized(13.0) * 2.5 + 8.0;
    // In a low window the cards are smaller, so that all of it is in sight.
    // What the rest needs is known from the frame before.
    let height_id = ui.scope_id().with("start-height");
    let (last, rest): (f32, f32) = ui.ctx().data(|d| d.get_temp(height_id)).unwrap_or((area.height(), title * 1.4 + 2.0 * crate::skin::CONTROL + 100.0));
    let high = ((area.height() - rest - gap * (rows - 1.0)) / rows - words - 8.0) / 0.56;
    let wide = ((room - gap * (across - 1.0)) / across).min(high).clamp(96.0, 184.0);
    let tall = (wide * 0.56).round() + words + 8.0;

    // In the middle when there is room, by the height of the frame before.
    let top = ((area.height() - last) * 0.42).max(12.0);
    ui.add_space(top);
    let from = ui.cursor().top();

    ui.scope(|ui| {
        ui.set_max_width(room);
        ui.label(RichText::new(tr("start-title")).size(title).strong().color(skin.text));
    });
    ui.add_space(if narrow || low { 12.0 } else { 24.0 });

    let (grid, _) = ui.allocate_exact_size(Vec2::new(across * wide + (across - 1.0) * gap, rows * tall + (rows - 1.0) * gap), Sense::hover());
    for (n, card) in CARDS.iter().enumerate() {
        let (column, line) = ((n % columns) as f32, (n / columns) as f32);
        let rect = Rect::from_min_size(grid.min + Vec2::new(column * (wide + gap), line * (tall + gap)), Vec2::new(wide, tall));
        if tile(ui, skin, rect, card, words) {
            *act = Some(card.act.clone());
        }
    }
    ui.add_space(16.0);

    ui.scope(|ui| {
        ui.set_max_width(room);
        row(ui, "files", |ui| {
            if !recent.is_empty() {
                ui.label(RichText::new(tr("start-recent")).color(skin.muted));
            }
            for path in recent {
                let name: String = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let short = if name.chars().count() > 26 { format!("{}…", name.chars().take(25).collect::<String>()) } else { name };
                if link(ui, short).on_hover_text(path.display().to_string()).clicked() {
                    *act = Some(Act::Recent(path.clone()));
                }
            }
            let open = ui.add(egui::Button::new(tr("file-open")).min_size(Vec2::new(0.0, crate::skin::CONTROL)));
            note(ui.ctx(), "start-open", open.rect);
            if open.clicked() {
                *act = Some(Act::Open);
            }
            ui.label(RichText::new(tr("start-drop")).color(skin.muted));
        });
        ui.add_space(8.0);
        row(ui, "guide", |ui| {
            let guide = link(ui, format!("{}  {}", icon::SIGNPOST, tr("start-guide")));
            note(ui.ctx(), "start-guide", guide.rect);
            if guide.clicked() {
                *act = Some(Act::Guide);
            }
            let licence = link(ui, format!("{}  {licence}", icon::CERTIFICATE));
            if licence.on_hover_text(tr("help-licence-about")).clicked() {
                *act = Some(Act::Licence);
            }
        });
    });
    ui.add_space(12.0);
    let used = ui.cursor().top() - from;
    let around = used - grid.height() + 14.0;
    if (used - last).abs() > 0.5 || (around - rest).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(height_id, (used, around)));
        ui.ctx().request_repaint();
    }
}

/// The start screen, over the place of the views.
fn screen(app: &mut App, ui: &mut Ui) {
    let area = ui.max_rect();
    let skin = app.skin.clone();
    // Nothing under it is pointed at; it takes no place in the Tab order.
    ui.interact(area, ui.scope_id().with("start-back"), Sense::CLICK | Sense::DRAG);
    ui.painter().rect_filled(area, 0.0, skin.background);
    let recent = recent(app);
    let licence = crate::licence::short(&app.licence);
    let mut act = None;
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::top_down(egui::Align::Center)));
    egui::ScrollArea::vertical().id_salt("start-screen").auto_shrink([false, false]).show(&mut inner, |ui| {
        content(ui, &skin, area, &recent, &licence, &mut act);
        // Tab brings the card it stops on into sight.
        crate::access::follow(ui);
    });
    let Some(act) = act else { return };
    let uid = app.tab_uid();
    match act {
        Act::Box => crate::forms::open(app, "add-box-lid"),
        Act::Case => {
            crate::forms::open(app, "add-device");
            crate::forms::set(app, "board", BOARD);
        }
        Act::Gears => {
            crate::forms::open(app, "add-gear");
            app.start.turn = Some(uid);
        }
        Act::Empty => drop(app.start.left.insert(uid)),
        Act::Open => crate::command::run(app, ui.ctx(), "file-open"),
        Act::Recent(path) => app.guarded(Pending::OpenFile(path), ui.ctx()),
        Act::Guide => begin_guide(app),
        Act::Licence => crate::licence::open(app),
    }
}

/// The views, and over them the start screen while it shows. The views are
/// still drawn, for those that have a window of their own.
pub fn views(app: &mut App, ui: &mut Ui) {
    let covered = shows(app);
    note(ui.ctx(), "views", ui.max_rect());
    ui.scope(|ui| {
        if covered {
            ui.disable();
        }
        crate::viewport::show(app, ui);
    });
    if covered {
        screen(app, ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton};
    use gp_kernel::profile::Profile;
    use serde_json::json;

    fn app(name: &str) -> (App, egui::Context) {
        let (mut app, ctx) = crate::command::tests::app(&format!("start-{name}"));
        app.gpu_ok = true;
        (app, ctx)
    }

    /// One frame of the place of the views, with what lies over it.
    fn frame(app: &mut App, ctx: &egui::Context, size: [f32; 2], events: Vec<Event>) {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size.into())), events, ..Default::default() };
        let run = |ui: &mut Ui| {
            tick(app, ui.ctx());
            egui::CentralPanel::default().show(ui, |ui| {
                if shows(app) {
                    screen(app, ui);
                }
            });
            overlay(app, ui.ctx());
        };
        ctx.run_ui(input, run).textures_delta.clear();
    }

    fn click(app: &mut App, ctx: &egui::Context, name: &str) {
        let at = spot(ctx, name).unwrap_or_else(|| panic!("{name} is not on the screen")).center();
        let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        for events in [vec![Event::PointerMoved(at)], vec![button(true)], vec![button(false)], Vec::new()] {
            frame(app, ctx, [1280.0, 800.0], events);
        }
    }

    fn add_box(app: &mut App) {
        app.run_command("add_box", json!({"width": 10, "depth": 10, "height": 10})).unwrap();
    }

    fn stage_now(app: &mut App, ctx: &egui::Context) -> Option<Stage> {
        tick(app, ctx);
        app.start.guide.as_ref().filter(|g| g.tab == app.tab_uid()).map(|g| stage(app, g))
    }

    #[test]
    fn the_start_screen_is_for_an_empty_project_and_leaves_for_good() {
        let (mut app, ctx) = app("screen");
        tick(&mut app, &ctx);
        assert!(shows(&app), "an empty project begins with it");
        // A tool is picked: it has done its work, also when the tool is put down.
        app.set_tool(Tool::Box);
        tick(&mut app, &ctx);
        assert!(!shows(&app));
        app.set_tool(Tool::Select);
        tick(&mut app, &ctx);
        assert!(!shows(&app), "it does not come back in that project");
        // A new project has it again, until something is made there.
        app.new_tab(Document::default(), None);
        tick(&mut app, &ctx);
        assert!(shows(&app));
        add_box(&mut app);
        tick(&mut app, &ctx);
        assert!(!shows(&app));
        app.undo();
        app.doc.parts.clear();
        tick(&mut app, &ctx);
        assert!(!shows(&app), "an emptied project is not a new one");
        // Called back, it comes in a project of its own.
        add_box(&mut app);
        let tabs = app.tabs.len();
        call(&mut app);
        tick(&mut app, &ctx);
        assert!(shows(&app) && app.tabs.len() == tabs + 1 && app.doc.parts.is_empty());
        // A form covers it only while it is open.
        crate::forms::open(&mut app, "add-box-lid");
        tick(&mut app, &ctx);
        assert!(!shows(&app));
        crate::forms::close(&mut app);
        tick(&mut app, &ctx);
        assert!(shows(&app), "a form that was closed made nothing");
        // A file that is opened takes its place.
        app.path = Some("somewhere.gpb".into());
        tick(&mut app, &ctx);
        assert!(!shows(&app));
    }

    #[test]
    fn the_setting_and_scripts_keep_it_away_and_help_brings_it_back() {
        let (mut app, ctx) = app("quiet");
        app.settings.start_screen = false;
        tick(&mut app, &ctx);
        assert!(!shows(&app));
        call(&mut app);
        assert!(shows(&app) && app.tabs.len() == 1, "an empty project is used as it is");
        let (mut app, ctx) = self::app("quiet-2");
        app.start.quiet = true;
        app.set_tool(Tool::Box);
        tick(&mut app, &ctx);
        add_box(&mut app);
        tick(&mut app, &ctx);
        assert!(!shows(&app) && app.settings.tools_learned.is_empty(), "nothing shows or is remembered for a script");
        // Without a view to draw in, the reason for that is what must be read.
        let (mut app, ctx) = self::app("no-gpu");
        app.gpu_ok = false;
        tick(&mut app, &ctx);
        assert!(!shows(&app));
    }

    #[test]
    fn each_card_does_what_it_says() {
        // Three open a real form; what they add is there after the button.
        let (mut app, ctx) = app("cards");
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        click(&mut app, &ctx, "start-box");
        assert_eq!(app.form.as_ref().map(|f| f.key), Some("add-box-lid"));
        crate::forms::apply(&mut app);
        assert!(app.form.is_none() && app.doc.parts.len() == 2 && matches!(app.doc.parts[0].shape, Shape::Box { .. }));
        tick(&mut app, &ctx);
        assert!(!shows(&app));

        call(&mut app);
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        click(&mut app, &ctx, "start-case");
        assert!(gp_kernel::devices::find(BOARD).is_some());
        assert!(matches!(&app.form.as_ref().unwrap().body, crate::forms::Body::Board(d) if d.picked.as_deref() == Some(BOARD)), "a board is chosen, so the case is in sight");
        crate::forms::apply(&mut app);
        assert_eq!(app.doc.parts.len(), 2, "a base and a lid");

        // The gears are joined and linked, and turn at once.
        call(&mut app);
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        click(&mut app, &ctx, "start-gears");
        assert_eq!(app.form.as_ref().map(|f| f.key), Some("add-gear"));
        tick(&mut app, &ctx);
        assert!(!app.playing);
        crate::forms::apply(&mut app);
        tick(&mut app, &ctx);
        assert!(app.doc.joints.len() == 2 && app.doc.links.len() == 1 && app.playing);
        let before = app.doc.joints[1].value;
        app.tick(0.1);
        assert!((app.doc.joints[1].value - before).abs() > 1e-6, "the second gear follows the first");

        // An empty plate is an empty plate from then on.
        call(&mut app);
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        click(&mut app, &ctx, "start-empty");
        assert!(!shows(&app) && app.doc.parts.is_empty() && app.form.is_none());
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        assert!(!shows(&app));

        // A form that is closed with nothing made gives the cards back.
        call(&mut app);
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        click(&mut app, &ctx, "start-gears");
        crate::forms::close(&mut app);
        tick(&mut app, &ctx);
        assert!(shows(&app) && !app.playing);
    }

    #[test]
    fn it_is_drawn_wide_narrow_low_and_in_both_languages() {
        let (mut app, ctx) = app("drawn");
        for language in ["en", "ru"] {
            app.set_language(language);
            for size in [[1280.0, 800.0], [560.0, 420.0], [300.0, 520.0], [900.0, 300.0]] {
                for _ in 0..3 {
                    frame(&mut app, &ctx, size, Vec::new());
                }
                for name in ["start-box", "start-case", "start-gears", "start-empty", "start-open", "start-guide"] {
                    let rect = spot(&ctx, name).unwrap_or_else(|| panic!("{name} is missing at {size:?}"));
                    assert!(rect.width() >= crate::skin::CONTROL && rect.height() >= crate::skin::CONTROL, "{name} is too small to hit at {size:?}");
                }
                let cards: Vec<Rect> = CARDS.iter().filter_map(|c| spot(&ctx, c.key)).collect();
                for (n, a) in cards.iter().enumerate() {
                    assert!(cards[n + 1..].iter().all(|b| !a.shrink(1.0).intersects(*b)), "cards lie over each other at {size:?}");
                }
            }
        }
        // The link under the cards begins the guided part.
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        click(&mut app, &ctx, "start-guide");
        assert!(app.start.guide.is_some() && !shows(&app));
    }

    fn pull(height: f64, wall: f64) -> Draft {
        Draft::Pull { profile: Profile::rect(40.0, 30.0), origin: DVec3::ZERO, height, wall, anchor: Pos2::ZERO, height_locked: false, kind: Tool::Box }
    }

    #[test]
    fn the_guided_part_follows_the_drawing_step_by_step() {
        let (mut app, ctx) = app("guide");
        add_box(&mut app);
        begin_guide(&mut app);
        assert!(app.tabs.len() == 2 && app.doc.parts.is_empty(), "it runs in a project of its own");
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Pick));
        assert_eq!(app.family_last.get("solid"), Some(&Tool::Box), "Shapes gives the box");
        app.set_tool(Tool::Cylinder);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Pick), "another shape: the same sentence");
        app.set_tool(Tool::Box);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Drag));
        app.draft = Draft::Footprint { start: DVec3::ZERO, cur: DVec3::new(40.0, 30.0, 0.0) };
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::LetGo));
        app.draft = pull(20.0, 0.0);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Pull));
        app.draft = pull(21.0, 0.0);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Pull), "a hair is not a pull");
        app.draft = pull(32.0, 0.0);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Type));
        crate::typing::fix(&mut app, Size::Height, 25.0);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Wall));
        // Given up and drawn again: the steps are asked for again.
        app.draft = Draft::None;
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Drag));
        app.typing = Default::default();
        app.draft = pull(20.0, 0.0);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Pull));
        // A typed height without pulling first is taken as both.
        crate::typing::fix(&mut app, Size::Height, 25.0);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Wall));
        if let Draft::Pull { wall, .. } = &mut app.draft {
            *wall = 2.0;
        }
        app.commit_draft();
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Done));
        assert!(matches!(app.doc.parts[0].fill, Fill::Shell { .. }) && matches!(app.doc.parts[0].shape, Shape::Box { size } if size[2] == 25.0));
        // The last line stays until the person goes on.
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Done));
        app.set_tool(Tool::Cylinder);
        assert_eq!(stage_now(&mut app, &ctx), None);
        assert!(app.start.guide.is_none());
        // What was there before is as it was.
        app.switch_tab(0);
        assert_eq!(app.doc.parts.len(), 1);
    }

    #[test]
    fn the_same_part_can_be_finished_in_properties() {
        let (mut app, ctx) = app("panel");
        begin_guide(&mut app);
        assert_eq!(app.tabs.len(), 1, "an empty project is used as it is");
        tick(&mut app, &ctx);
        app.set_tool(Tool::Box);
        tick(&mut app, &ctx);
        // A click places a box of the usual size: nothing was pulled or typed.
        app.place(Tool::Box, DVec3::ZERO);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Height));
        let id = app.doc.parts[0].id;
        app.selection.clear();
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Select));
        app.selection = vec![id];
        if let Shape::Box { size } = &mut app.doc.parts[0].shape {
            size[2] = 25.0;
        }
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Hollow));
        app.doc.parts[0].fill = Fill::Shell { wall: 30.0, open_top: true, infill: 0.0 };
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Thin), "walls that meet are not hollow");
        app.doc.parts[0].fill = Fill::Shell { wall: 1.6, open_top: true, infill: 0.0 };
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Done));
        // Saved: the line about saving has been read.
        app.dirty = true;
        tick(&mut app, &ctx);
        app.dirty = false;
        assert_eq!(stage_now(&mut app, &ctx), None);
    }

    #[test]
    fn a_wrong_turn_does_not_trap_and_esc_leaves_at_any_step() {
        let esc = [Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }];
        let (mut app, ctx) = app("turns");
        begin_guide(&mut app);
        app.set_tool(Tool::Box);
        tick(&mut app, &ctx);
        app.place(Tool::Box, DVec3::ZERO);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Height));
        // The box is deleted: the steps begin again.
        app.delete_selection();
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Pick));
        // Behind another project it waits and shows nothing.
        add_box(&mut app);
        app.new_tab(Document::default(), None);
        assert_eq!(stage_now(&mut app, &ctx), None);
        assert!(app.start.guide.is_some());
        keys(&mut app, &ctx, &esc);
        assert!(app.start.guide.is_some(), "Esc in another project is not for it");
        app.switch_tab(0);
        assert_eq!(stage_now(&mut app, &ctx), Some(Stage::Pick));
        // Its project is closed: it is over.
        app.close_tab(0);
        tick(&mut app, &ctx);
        assert!(app.start.guide.is_none());
        // Esc at every step.
        type Step = fn(&mut App);
        let steps: [Step; 6] = [
            |_| {},
            |a| a.set_tool(Tool::Box),
            |a| a.draft = Draft::Footprint { start: DVec3::ZERO, cur: DVec3::ONE },
            |a| a.draft = pull(20.0, 0.0),
            |a| a.draft = pull(40.0, 0.0),
            |a| a.place(Tool::Box, DVec3::ZERO),
        ];
        for upto in 0..steps.len() {
            let (mut app, ctx) = self::app(&format!("esc-{upto}"));
            begin_guide(&mut app);
            for step in &steps[..=upto] {
                step(&mut app);
                tick(&mut app, &ctx);
            }
            assert!(app.start.guide.is_some());
            frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
            keys(&mut app, &ctx, &esc);
            assert!(app.start.guide.is_none(), "Esc does not leave at step {upto}");
            frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        }
        // While a window over everything has the keys, Esc is for that window.
        let (mut app, ctx) = self::app("esc-search");
        begin_guide(&mut app);
        crate::command::toggle(&mut app);
        keys(&mut app, &ctx, &esc);
        assert!(app.start.guide.is_some());
    }

    #[test]
    fn the_card_closes_and_the_things_to_use_are_framed() {
        let (mut app, ctx) = app("card");
        begin_guide(&mut app);
        let mark = |ctx: &egui::Context| ctx.data(|d| d.get_temp::<Mark>(Id::unique("start-mark"))).map(|m| m.name);
        for language in ["en", "ru"] {
            app.set_language(language);
            for size in [[1280.0, 800.0], [320.0, 400.0]] {
                frame(&mut app, &ctx, size, Vec::new());
                frame(&mut app, &ctx, size, Vec::new());
                assert_eq!(mark(&ctx), Some("solid"));
                let close = spot(&ctx, "guide-close").expect("the card has a way out");
                assert!(Rect::from_min_size(Pos2::ZERO, size.into()).contains_rect(close), "the card is cut off at {size:?}");
            }
        }
        app.set_tool(Tool::Box);
        tick(&mut app, &ctx);
        app.place(Tool::Box, DVec3::ZERO);
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        assert_eq!(mark(&ctx), Some("label-height"));
        click(&mut app, &ctx, "guide-close");
        assert!(app.start.guide.is_none());
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        assert_eq!(mark(&ctx), None);
    }

    /// The toolbar and Properties say where the things are that the guided
    /// part points at. Without that it has words only.
    #[test]
    fn the_toolbar_and_properties_tell_where_things_are() {
        let (mut app, ctx) = app("spots");
        app.place(Tool::Box, DVec3::ZERO);
        app.doc.parts[0].fill = Fill::Shell { wall: 2.0, open_top: true, infill: 0.0 };
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 1600.0))), ..Default::default() };
        let run = |ui: &mut Ui| {
            crate::ui::toolbar(&mut app, ui);
            crate::panels::properties(&mut app, ui);
        };
        ctx.run_ui(input, run).textures_delta.clear();
        for name in ["solid", "label-height", "fill-hollow", "label-wall"] {
            assert!(spot(&ctx, name).is_some(), "{name} is not told");
        }
        assert!(spot(&ctx, "no such thing").is_none());
    }

    #[test]
    fn the_card_keeps_clear_of_what_is_worked_on() {
        let (size, view) = (Vec2::new(290.0, 100.0), Rect::from_min_size(Pos2::new(80.0, 140.0), Vec2::new(1000.0, 700.0)));
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0));
        let about = Rect::from_center_size(view.center(), Vec2::new(160.0, 90.0));
        let card = |p: Pos2| Rect::from_min_size(p, size);
        // To the left of what is drawn, when nothing is in the way.
        let at = clear_place(size, view, screen, Some(about), &[about], None);
        assert!(card(at).right() < about.left() && view.contains_rect(card(at)));
        // It stays there while the place is free, and leaves when it is not.
        assert_eq!(clear_place(size, view, screen, Some(about), &[about], Some(at)), at);
        let pointer = Rect::from_center_size(card(at).center(), Vec2::splat(110.0));
        let moved = clear_place(size, view, screen, Some(about), &[about, pointer], Some(at));
        assert!(!card(moved).intersects(pointer) && !card(moved).intersects(about) && view.contains_rect(card(moved)));
        // A view with no room left: beside it rather than over the drawing.
        let small = Rect::from_min_size(Pos2::new(80.0, 140.0), Vec2::new(330.0, 250.0));
        let about = Rect::from_center_size(small.center(), Vec2::new(200.0, 150.0));
        let out = clear_place(size, small, screen, Some(about), &[about], None);
        assert!(!card(out).intersects(about) && screen.contains_rect(card(out)));
        // Nowhere to go at all: still on the screen.
        let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 200.0));
        assert!(tiny.expand(1.0).contains(clear_place(size, tiny, tiny, Some(tiny), &[tiny], None)));
    }

    #[test]
    fn a_folded_section_is_opened_for_its_step() {
        let (mut app, ctx) = app("folded");
        begin_guide(&mut app);
        app.set_tool(Tool::Box);
        tick(&mut app, &ctx);
        app.place(Tool::Box, DVec3::ZERO);
        app.settings.panels.sections.insert("size".into(), false);
        app.settings.panels.sections.insert("copies".into(), false);
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        assert_eq!(app.settings.panels.sections.get("size"), Some(&true));
        assert_eq!(app.settings.panels.sections.get("copies"), Some(&false), "the others are left as they are");
        // Folded again by the person: it is theirs to fold.
        app.settings.panels.sections.insert("size".into(), false);
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        assert_eq!(app.settings.panels.sections.get("size"), Some(&false));
    }

    #[test]
    fn a_tool_is_explained_until_it_has_been_used_once() {
        let (mut app, ctx) = app("hints");
        app.new_tab(Document::default(), None);
        tick(&mut app, &ctx);
        assert_eq!(app.start.hint, None, "nothing was picked yet");
        app.set_tool(Tool::Box);
        tick(&mut app, &ctx);
        assert_eq!(app.start.hint, Some(Tool::Box));
        // Put down unused and picked again: still explained.
        app.set_tool(Tool::Select);
        tick(&mut app, &ctx);
        app.set_tool(Tool::Box);
        tick(&mut app, &ctx);
        assert_eq!(app.start.hint, Some(Tool::Box));
        // Used: remembered, and going back to selecting is not a pick.
        app.place(Tool::Box, DVec3::ZERO);
        tick(&mut app, &ctx);
        assert_eq!(app.settings.tools_learned, ["tool-box"]);
        assert_eq!(app.start.hint, None);
        app.set_tool(Tool::Box);
        tick(&mut app, &ctx);
        assert_eq!(app.start.hint, None, "not shown again");
        // Each tool has its own first time.
        app.set_tool(Tool::Measure);
        tick(&mut app, &ctx);
        assert_eq!(app.start.hint, Some(Tool::Measure));
        app.measure = vec![DVec3::ZERO, DVec3::X];
        tick(&mut app, &ctx);
        assert!(app.settings.tools_learned.contains(&"tool-measure".to_owned()));
        // It is kept in the settings, and old settings still load.
        let text = serde_json::to_string(&app.settings).unwrap();
        let back: crate::app::Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.tools_learned, app.settings.tools_learned);
        let old: crate::app::Settings = serde_json::from_str(r#"{"language": "en", "tour_seen": true, "zoom": 1.25}"#).unwrap();
        assert!(old.start_screen && old.tools_learned.is_empty() && old.zoom == 1.25);
        // Every tool has a line to show.
        for tool in crate::app::TOOLS {
            let key = format!("{}-hint", tool.key);
            assert_ne!(tr(&key), key);
        }
    }
}
