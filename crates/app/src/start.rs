//! The first minutes: the start screen of an empty project, and the line at the pointer the first time a tool is picked. All of
//! it watches what the app does; none of it draws a shape of its own.

use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui::{self, Color32, Id, LayerId, Order, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::scene::Document;

use crate::app::{App, Draft, Mode, Pending, ToastKind, Tool, tool_info};
use crate::i18n::tr;
use crate::skin::{Depth, Skin, mix};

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

/// A project nothing has been done in.
fn empty(app: &App) -> bool {
    app.doc.parts.is_empty() && app.path.is_none() && !app.dirty && !app.can_undo() && !app.can_redo()
}

/// Whether the start screen stands in place of the views.
pub fn shows(app: &App) -> bool {
    let s = &app.start;
    let uid = app.tab_uid();
    let wanted = s.called.contains(&uid) || (!s.quiet && app.settings.start_screen);
    wanted && app.gpu_ok && !s.left.contains(&uid) && empty(app) && app.form.is_none() && app.draft == Draft::None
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
    if crate::tutor::runs(app) {
        crate::tutor::leave(app);
    }
}

/// A project for a lesson to run in: a new one when this one has work in
/// it, so that nothing of the user's is touched. It has no start screen.
pub fn own_project(app: &mut App) {
    if !empty(app) {
        app.new_tab(Document::default(), None);
    }
    let uid = app.tab_uid();
    app.start.left.insert(uid);
    app.start.front = Some((uid, app.tool));
}

/// The guided first part: the first of the lessons.
pub fn begin_guide(app: &mut App) {
    if let Some(lesson) = crate::lessons::by_key("first") {
        crate::tutor::begin(app, lesson);
    }
}

/// Once a frame, before anything is drawn: see what has happened.
pub fn tick(app: &mut App) {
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
    if !app.start.quiet {
        learn(app);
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
    let guided = crate::tutor::runs(app);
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

/// The control of this name, in sight or scrolled away: to scroll to it.
/// Its whole place, and what can be seen of it.
pub fn control(ctx: &egui::Context, name: &str) -> Option<(Id, Rect, Rect)> {
    let id: Id = ctx.data(|d| d.get_temp(Id::unique(("start-id", name))))?;
    let r = ctx.read_response(id)?;
    Some((id, r.rect, r.rect.intersect(r.interact_rect)))
}

/// Pass a control that is pointed at through this: its place is remembered.
pub fn seen_in<R>(ui: &mut Ui, name: &'static str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let made = ui.scope(add);
    seen(made.response, name);
    made.inner
}

/// The same for a control that is at hand itself.
pub fn seen(response: egui::Response, name: &'static str) -> egui::Response {
    let id = response.id;
    response.ctx.data_mut(|d| d.insert_temp(Id::unique(("start-id", name)), id));
    // What can be seen of it; nothing when it is scrolled out of sight.
    let visible = response.interact_rect.intersect(response.rect);
    if visible.is_positive() {
        note(&response.ctx, name, visible);
    }
    response
}

/// For the log of a script: what of the first start is on the screen.
pub fn describe(app: &App) -> String {
    let s = &app.start;
    let guide = crate::tutor::describe(app);
    let screen = shows(app).then(|| "start screen".to_owned());
    let hint = s.hint.filter(|t| *t == app.tool && !s.quiet).map(|t| format!("hint {}", tool_info(t).key));
    format!("{}{} | learned {:?}", screen.or(guide).or(hint).unwrap_or_else(|| "nothing".into()), if app.playing { ", turning" } else { "" }, app.settings.tools_learned)
}

/// What lies over everything else: the first hint of a tool.
pub fn overlay(app: &mut App, ctx: &egui::Context) {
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
    Lessons,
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
            let lessons = link(ui, format!("{}  {}", icon::GRADUATION_CAP, tr("start-lessons")));
            note(ui.ctx(), "start-lessons", lessons.rect);
            if lessons.clicked() {
                *act = Some(Act::Lessons);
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
        Act::Lessons => crate::tutor::open_list(app),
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
    use gp_kernel::glam::DVec3;
    use gp_kernel::shape::{Fill, Shape};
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
            tick(app);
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

    #[test]
    fn the_start_screen_is_for_an_empty_project_and_leaves_for_good() {
        let (mut app, _) = app("screen");
        tick(&mut app);
        assert!(shows(&app), "an empty project begins with it");
        // A tool is picked: it has done its work, also when the tool is put down.
        app.set_tool(Tool::Box);
        tick(&mut app);
        assert!(!shows(&app));
        app.set_tool(Tool::Select);
        tick(&mut app);
        assert!(!shows(&app), "it does not come back in that project");
        // A new project has it again, until something is made there.
        app.new_tab(Document::default(), None);
        tick(&mut app);
        assert!(shows(&app));
        add_box(&mut app);
        tick(&mut app);
        assert!(!shows(&app));
        app.undo();
        app.doc.parts.clear();
        tick(&mut app);
        assert!(!shows(&app), "an emptied project is not a new one");
        // Called back, it comes in a project of its own.
        add_box(&mut app);
        let tabs = app.tabs.len();
        call(&mut app);
        tick(&mut app);
        assert!(shows(&app) && app.tabs.len() == tabs + 1 && app.doc.parts.is_empty());
        // A form covers it only while it is open.
        crate::forms::open(&mut app, "add-box-lid");
        tick(&mut app);
        assert!(!shows(&app));
        crate::forms::close(&mut app);
        tick(&mut app);
        assert!(shows(&app), "a form that was closed made nothing");
        // A file that is opened takes its place.
        app.path = Some("somewhere.gpb".into());
        tick(&mut app);
        assert!(!shows(&app));
    }

    #[test]
    fn the_setting_and_scripts_keep_it_away_and_help_brings_it_back() {
        let (mut app, _) = app("quiet");
        app.settings.start_screen = false;
        tick(&mut app);
        assert!(!shows(&app));
        call(&mut app);
        assert!(shows(&app) && app.tabs.len() == 1, "an empty project is used as it is");
        let (mut app, _) = self::app("quiet-2");
        app.start.quiet = true;
        app.set_tool(Tool::Box);
        tick(&mut app);
        add_box(&mut app);
        tick(&mut app);
        assert!(!shows(&app) && app.settings.tools_learned.is_empty(), "nothing shows or is remembered for a script");
        // Without a view to draw in, the reason for that is what must be read.
        let (mut app, _) = self::app("no-gpu");
        app.gpu_ok = false;
        tick(&mut app);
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
        tick(&mut app);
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
        tick(&mut app);
        assert!(!app.playing);
        crate::forms::apply(&mut app);
        tick(&mut app);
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
        tick(&mut app);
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
        // The links under the cards: all the lessons, and the first of them.
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        frame(&mut app, &ctx, [1280.0, 800.0], Vec::new());
        click(&mut app, &ctx, "start-guide");
        assert!(crate::tutor::runs(&app) && !shows(&app));
    }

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
    fn a_tool_is_explained_until_it_has_been_used_once() {
        let (mut app, _) = app("hints");
        app.new_tab(Document::default(), None);
        tick(&mut app);
        assert_eq!(app.start.hint, None, "nothing was picked yet");
        app.set_tool(Tool::Box);
        tick(&mut app);
        assert_eq!(app.start.hint, Some(Tool::Box));
        // Put down unused and picked again: still explained.
        app.set_tool(Tool::Select);
        tick(&mut app);
        app.set_tool(Tool::Box);
        tick(&mut app);
        assert_eq!(app.start.hint, Some(Tool::Box));
        // Used: remembered, and going back to selecting is not a pick.
        app.place(Tool::Box, DVec3::ZERO);
        tick(&mut app);
        assert_eq!(app.settings.tools_learned, ["tool-box"]);
        assert_eq!(app.start.hint, None);
        app.set_tool(Tool::Box);
        tick(&mut app);
        assert_eq!(app.start.hint, None, "not shown again");
        // Each tool has its own first time.
        app.set_tool(Tool::Measure);
        tick(&mut app);
        assert_eq!(app.start.hint, Some(Tool::Measure));
        app.measure = vec![DVec3::ZERO, DVec3::X];
        tick(&mut app);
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
