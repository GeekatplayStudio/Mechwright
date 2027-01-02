//! Lessons inside the program. A lesson runs in a project of its own, step
//! by step: a card says what is done and why, arrows point at what is used.
//! Each step works in two ways. "Show me" does it with a hand that is drawn
//! on the screen; otherwise the lesson waits until the person has done it.
//!
//! What the lessons teach is in `lessons.rs`, how they look in
//! `tutor_show.rs`. The hand puts its moves into the input of the window, so
//! whatever it does is what a person would do there.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use gp_kernel::glam::DVec3;
use gp_kernel::scene::Document;

use crate::access;
use crate::app::{App, Draft, Mode, Params, Tool};
use crate::camera::Camera;
use crate::flow;
use crate::i18n::tr;
use crate::lessons::{Lesson, Step};

/// Something on the screen that is pointed at or used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    /// By the name it is noted under while it is drawn: see `start::note`.
    Named(&'static str),
    /// A control by the locale key of its text or of the name before it.
    Says(&'static str),
    /// The same by its text itself, which is no word of a language: M6.
    Words(&'static str),
    /// A place on the plate, in millimetres, seen in the view in use.
    Plate(f64, f64),
    /// A place above it.
    Point(f64, f64, f64),
    /// On top of a part, by its place in the list, and how far across and
    /// back on it: 0.5 is its middle.
    Top(usize, f64, f64),
    /// The same with a height: a place on a wall or an edge of it.
    On(usize, [f64; 3]),
    /// A handle of what is selected: move, turn or scale, and its axis.
    Handle(&'static str, usize),
    /// A place on the ring around an axis, of 48.
    Ring(usize, usize),
}

/// What the hand does in a step.
#[derive(Clone, Copy, Debug)]
pub enum Do {
    Click(Spot),
    /// Press at the first, let go at the second.
    Drag(Spot, Spot),
    /// Take a handle and drag it along its axis, by millimetres.
    Slide(&'static str, usize, f64),
    /// The same with Alt held: a copy goes along.
    Pull(&'static str, usize, f64),
    /// Move the pointer by so many points, to the right and down.
    Nudge(f32, f32),
    /// Ctrl and a click: one more is selected.
    Add(Spot),
    /// Click a field, write into it and press Enter.
    Set(Spot, &'static str),
    /// Click a field of words, write over what is there and press Enter.
    Write(Spot, &'static str),
    Type(&'static str),
    Press(Key),
    Rest(f32),
}

/// The same in single moves.
#[derive(Clone, Copy, Debug)]
enum Move {
    Go(Spot),
    By(f32, f32),
    /// Press and let go, always after Go and a rest.
    Click,
    Down,
    Up,
    Letter(char),
    Key(Key, Modifiers),
    Hold(Modifiers),
    /// Along an axis of the world, by millimetres.
    Along(usize, f64),
    Rest(f32),
}

fn moves(acts: &[Do]) -> Vec<Move> {
    let mut all = Vec::new();
    let click = |all: &mut Vec<Move>, spot: Spot| all.extend([Move::Go(spot), Move::Rest(0.25), Move::Click, Move::Rest(0.57)]);
    for act in acts {
        match *act {
            Do::Click(spot) => click(&mut all, spot),
            Do::Nudge(x, y) => all.extend([Move::By(x, y), Move::Rest(0.4)]),
            Do::Add(spot) => {
                all.push(Move::Hold(Modifiers::COMMAND));
                click(&mut all, spot);
                all.push(Move::Hold(Modifiers::NONE));
            }
            Do::Slide(grip, axis, mm) | Do::Pull(grip, axis, mm) => {
                let copy = matches!(act, Do::Pull(..));
                all.extend([Move::Go(Spot::Handle(grip, axis)), Move::Rest(0.3)]);
                if copy {
                    all.push(Move::Hold(Modifiers::ALT));
                }
                all.extend([Move::Down, Move::Rest(0.15), Move::Along(axis, mm), Move::Rest(0.35), Move::Up]);
                if copy {
                    all.push(Move::Hold(Modifiers::NONE));
                }
                all.push(Move::Rest(0.5));
            }
            Do::Drag(from, to) => all.extend([Move::Go(from), Move::Rest(0.3), Move::Down, Move::Rest(0.15), Move::Go(to), Move::Rest(0.25), Move::Up, Move::Rest(0.4)]),
            Do::Set(spot, text) => {
                click(&mut all, spot);
                all.extend(text.chars().map(Move::Letter));
                all.extend([Move::Rest(0.3), Move::Key(Key::Enter, Modifiers::NONE), Move::Rest(0.5)]);
            }
            Do::Write(spot, text) => {
                click(&mut all, spot);
                all.push(Move::Key(Key::A, Modifiers::COMMAND));
                all.extend(text.chars().map(Move::Letter));
                all.extend([Move::Rest(0.3), Move::Key(Key::Enter, Modifiers::NONE), Move::Rest(0.5)]);
            }
            Do::Type(text) => {
                all.extend(text.chars().map(Move::Letter));
                all.push(Move::Rest(0.5));
            }
            Do::Press(key) => all.extend([Move::Key(key, Modifiers::NONE), Move::Rest(0.5)]),
            Do::Rest(time) => all.push(Move::Rest(time)),
        }
    }
    all
}

/// How things stood when a step began: Back returns there, and a step sees
/// by it what has been done since.
pub struct Then {
    pub doc: Document,
    selection: Vec<u64>,
    pub views: [Camera; 4],
    tool: Tool,
    /// A shape that was being drawn.
    draft: Draft,
    pub params: Params,
    form: Option<crate::forms::Kept>,
    library: Option<&'static str>,
    step: flow::Step,
    playing: bool,
    play_joint: Option<u64>,
    /// The part whose shape was being edited.
    focus: Option<u64>,
    pub edit: crate::edit::State,
    path: (Vec<usize>, Option<usize>),
    piece: Option<(u64, Vec<usize>)>,
    pub copies: ([f64; 3], [f64; 3], u32, bool),
    stress: crate::strength::State,
    filaments: crate::filaments::State,
    export: Option<crate::exporting::Choice>,
}

impl Then {
    fn of(app: &App) -> Then {
        Then {
            doc: app.doc.clone(),
            selection: app.selection.clone(),
            views: app.views,
            tool: app.tool,
            draft: app.draft.clone(),
            params: app.settings.params.clone(),
            form: crate::forms::keep(app),
            library: crate::library::open_at(app),
            step: app.flow.step,
            playing: app.playing,
            play_joint: app.play_joint,
            focus: app.focus.filter(|_| app.mode == Mode::Edit),
            edit: app.edit.kept(),
            path: (app.path_edit.points.clone(), app.path_edit.slice),
            piece: crate::pieces::chosen(app),
            copies: (app.copy_offset, app.copy_turn, app.copy_count, app.copy_linked),
            stress: app.stress.kept(),
            filaments: app.filaments.kept(),
            export: app.export_form.clone(),
        }
    }

    fn bring_back(&self, app: &mut App) {
        crate::forms::close(app);
        crate::library::close(app);
        (app.mode, app.focus, app.flyout) = (Mode::Object, None, None);
        app.set_tool(self.tool);
        app.doc = self.doc.clone();
        app.selection.clone_from(&self.selection);
        app.views = self.views;
        app.settings.params = self.params.clone();
        flow::go(app, self.step);
        if let Some(form) = &self.form {
            crate::forms::put_back(app, form);
        }
        if let Some(key) = self.library {
            crate::library::open(app, key);
        }
        if self.tool != app.tool {
            app.set_tool(self.tool);
        }
        app.draft = self.draft.clone();
        app.playing = self.playing;
        app.play_joint = self.play_joint;
        if let Some(id) = self.focus {
            app.enter_edit(id);
        }
        app.edit = self.edit.kept();
        (app.path_edit.points, app.path_edit.slice) = self.path.clone();
        crate::pieces::choose(app, self.piece.clone());
        (app.copy_offset, app.copy_turn, app.copy_count, app.copy_linked) = self.copies;
        (app.stress, app.filaments) = (self.stress.kept(), self.filaments.kept());
        app.export_form.clone_from(&self.export);
    }
}

/// Settings of the person that a lesson sets to what it counts on. They are
/// never written down while it runs, and come back with its end.
#[derive(Clone)]
struct Own {
    params: Params,
    grid_step: f64,
    snap: bool,
    four_views: bool,
}

impl Own {
    fn of(s: &crate::app::Settings) -> Own {
        Own { params: s.params.clone(), grid_step: s.grid_step, snap: s.snap, four_views: s.four_views }
    }

    fn back(&self, s: &mut crate::app::Settings) {
        s.params = self.params.clone();
        (s.grid_step, s.snap, s.four_views) = (self.grid_step, self.snap, self.four_views);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    /// The step is read; without "Show me" it is also the person's turn.
    Read,
    /// The hand is at work.
    Act,
    /// The hand is done: the program may still have to answer.
    Check,
    Done,
}

/// The hand that is drawn while a step is shown.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Hand {
    pub at: Pos2,
    from: Pos2,
    pub down: bool,
    /// When it clicked last, for the ring around it.
    pub clicked: f64,
    held: Modifiers,
    /// Where a drag along an axis ends.
    end: Option<Pos2>,
    /// Since when it waits for something grey.
    waits: Option<f64>,
    /// What it went to last.
    over: Option<Spot>,
}

pub(crate) struct Run {
    pub lesson: &'static Lesson,
    pub at: usize,
    tab: u64,
    before: Vec<Then>,
    own: Own,
    pub showing: bool,
    /// Only the step in hand is shown, without reading it first.
    once: bool,
    pub phase: Phase,
    pub since: f64,
    moves: Vec<Move>,
    next: usize,
    moved: f64,
    pub hand: Hand,
    /// What was typed last, written beside the hand.
    pub typed: (String, f64),
    /// What a step uses was not found on the screen.
    pub lost: bool,
    /// The person has done something in this step.
    touched: bool,
    /// Where the real mouse was when showing began.
    anchor: Option<Pos2>,
    /// What has been scrolled to in this step.
    scrolled: Vec<Spot>,
    /// The panels the step needs have been brought into sight.
    opened: bool,
}

impl Run {
    pub fn step(&self) -> &'static Step {
        &self.lesson.steps[self.at]
    }
}

#[derive(Default)]
pub struct State {
    pub(crate) list: bool,
    pub(crate) run: Option<Run>,
    /// The lessons do not wait to be read: for tests.
    pub(crate) hurry: bool,
}

/// The buttons of the card, by the names they are noted under.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Press {
    Back,
    Show,
    Next,
    Again,
    Leave,
}

pub(crate) const BUTTONS: [(Press, &str); 5] = [(Press::Back, "tutor-back"), (Press::Show, "tutor-show"), (Press::Next, "tutor-next"), (Press::Again, "tutor-again"), (Press::Leave, "tutor-leave")];

/// Whether a lesson runs in the project in front.
pub fn runs(app: &App) -> bool {
    app.tutor.run.as_ref().is_some_and(|r| r.tab == app.tab_uid())
}

/// For the log of a script: where the lesson stands.
pub fn describe(app: &App) -> Option<String> {
    app.tutor.run.as_ref().filter(|_| runs(app)).map(|r| format!("lesson {} step {} {:?}{}", r.lesson.key, r.at + 1, r.phase, if r.lost { ", lost" } else { "" }))
}

/// Show the list of lessons.
pub fn open_list(app: &mut App) {
    app.tutor.list = true;
}

/// Begin a lesson, in a new project when this one has work in it.
pub fn begin(app: &mut App, lesson: &'static Lesson) {
    leave(app);
    app.tutor.list = false;
    crate::start::own_project(app);
    crate::forms::close(app);
    crate::library::close(app);
    app.set_tool(Tool::Select);
    let own = Own::of(&app.settings);
    let s = &mut app.settings;
    (s.grid_step, s.snap, s.four_views) = (1.0, true, false);
    // A little nearer than usual: what is pointed at is easier to hit.
    app.views[0].distance = 210.0;
    s.params = Params { font: s.params.font.clone(), ..Params::default() };
    // The first click on a family takes its usual tool.
    app.family_last.insert("solid", Tool::Box);
    app.family_last.insert("draw", Tool::Pen);
    (app.edit, app.path_edit, app.stress, app.filaments) = Default::default();
    app.export_form = None;
    (app.copy_offset, app.copy_turn, app.copy_count, app.copy_linked) = ([20.0, 0.0, 0.0], [0.0; 3], 1, false);
    flow::go(app, flow::Step::Build);
    (lesson.begin)(app);
    app.dirty = false;
    let run = Run { lesson, at: 0, tab: app.tab_uid(), before: Vec::new(), own, showing: false, once: false, phase: Phase::Read, since: 0.0, moves: Vec::new(), next: 0, moved: 0.0, hand: Hand::default(), typed: Default::default(), lost: false, touched: false, anchor: None, scrolled: Vec::new(), opened: false };
    app.tutor.run = Some(run);
    enter(app, 0);
}

/// Leave the lesson. What was made in it stays in its project.
pub fn leave(app: &mut App) {
    let Some(run) = app.tutor.run.take() else { return };
    run.own.back(&mut app.settings);
}

/// The settings as the person left them, while a lesson has changed some.
pub fn own_settings(app: &App) -> Option<crate::app::Settings> {
    let run = app.tutor.run.as_ref()?;
    let mut settings = app.settings.clone();
    run.own.back(&mut settings);
    Some(settings)
}

fn enter(app: &mut App, at: usize) {
    let then = Then::of(app);
    // What a lesson makes is not work that is lost with it.
    app.dirty = false;
    let Some(run) = app.tutor.run.as_mut() else { return };
    run.before.truncate(at);
    run.before.push(then);
    run.at = at;
    begin_step(run);
}

fn begin_step(run: &mut Run) {
    (run.phase, run.since, run.next, run.moved) = (Phase::Read, 0.0, 0, 0.0);
    run.moves = moves(run.step().acts);
    (run.lost, run.touched) = (false, false);
    run.scrolled.clear();
    run.opened = false;
}

/// Put everything back to how it was when a step began, and begin it again.
fn return_to(app: &mut App, at: usize) {
    let Some(mut run) = app.tutor.run.take() else { return };
    run.before.truncate(at + 1);
    run.at = at;
    if let Some(then) = run.before.last() {
        then.bring_back(app);
    }
    app.dirty = false;
    begin_step(&mut run);
    app.tutor.run = Some(run);
}

fn go_on(app: &mut App) {
    let Some(run) = app.tutor.run.as_mut() else { return };
    if run.once {
        (run.once, run.showing) = (false, false);
    }
    let (next, lesson) = (run.at + 1, run.lesson);
    if next < lesson.steps.len() {
        enter(app, next);
        return;
    }
    if !app.settings.lessons_done.iter().any(|k| k == lesson.key) {
        app.settings.lessons_done.push(lesson.key.to_owned());
    }
    leave(app);
    app.tutor.list = true;
}

/// Begin to show from the step in hand on.
fn show(app: &mut App, once: bool) {
    let Some(run) = app.tutor.run.as_ref() else { return };
    if run.touched || run.lost {
        return_to(app, app.tutor.run.as_ref().map_or(0, |r| r.at));
    }
    let Some(run) = app.tutor.run.as_mut() else { return };
    (run.showing, run.once, run.anchor, run.since) = (true, once, None, 0.0);
    run.lost = false;
}

fn stop_showing(app: &mut App) {
    let Some(run) = app.tutor.run.as_mut() else { return };
    (run.showing, run.once) = (false, false);
    // Half a step is no step: it begins again.
    if run.phase == Phase::Act {
        let at = run.at;
        return_to(app, at);
    }
}

/// A button of the card was pressed.
pub(crate) fn press(app: &mut App, what: Press) {
    let Some(run) = app.tutor.run.as_ref() else { return };
    let (at, showing, phase) = (run.at, run.showing, run.phase);
    let to_do = run.step().until.is_some() && phase != Phase::Done;
    match what {
        Press::Leave => leave(app),
        Press::Again => {
            stop_showing(app);
            return_to(app, 0);
        }
        Press::Back => {
            stop_showing(app);
            return_to(app, at.saturating_sub(1));
        }
        Press::Show if showing => stop_showing(app),
        Press::Show => show(app, false),
        // What is not done yet is done by the hand, quickly.
        Press::Next if to_do => show(app, true),
        Press::Next => go_on(app),
    }
}

/// The step in hand, counted from 1.
pub fn at_step(app: &App) -> Option<usize> {
    app.tutor.run.as_ref().map(|r| r.at + 1)
}

/// The same by its name, for scripts: tutor next.
pub fn press_named(app: &mut App, name: &str) {
    if let Some((what, _)) = BUTTONS.iter().find(|b| b.1.strip_prefix("tutor-") == Some(name)) {
        press(app, *what);
    }
}

// ---- finding things ---------------------------------------------------------

impl Spot {
    /// A control that is there and cannot be used yet.
    fn is_off(self, ctx: &egui::Context) -> bool {
        self.control(ctx).is_some_and(|d| d.off)
    }

    fn control(self, ctx: &egui::Context) -> Option<access::Drawn> {
        match self {
            Spot::Says(key) => access::find(ctx, &tr(key)),
            Spot::Words(text) => access::find(ctx, text),
            _ => None,
        }
    }

    /// Where it is now, if it can be seen.
    pub(crate) fn rect(self, app: &App, ctx: &egui::Context) -> Option<Rect> {
        let view = app.view_rects[app.active_view];
        let near = |p: Pos2| view.contains(p).then(|| Rect::from_center_size(p, Vec2::splat(18.0)));
        let dot = |at: DVec3, size: f32| app.views[app.active_view].project(view, at).filter(|p| view.contains(*p)).map(|p| Rect::from_center_size(p, Vec2::splat(size)));
        match self {
            Spot::Named(name) => crate::start::spot(ctx, name),
            Spot::Says(_) | Spot::Words(_) => self.control(ctx).and_then(|d| access::in_sight(ctx, &d)),
            Spot::Plate(x, y) => dot(DVec3::new(x, y, 0.0), 4.0),
            Spot::Point(x, y, z) => dot(DVec3::new(x, y, z), 12.0),
            Spot::Top(n, across, back) => {
                let id = app.doc.parts.get(n)?.id;
                let (lo, hi) = app.scene.bounds(&app.doc, Some(&[id]))?;
                // Handles keep their size on the screen, whatever the size of
                // the window: where one is in the way, a place beside it.
                let beside = [0.0, -0.12, 0.12, -0.24, 0.24, -0.36, 0.36];
                let places = beside.iter().flat_map(|a| beside.iter().map(move |b| (across + a, back + b)));
                let spots = places.filter(|p| *p == (across, back) || [p.0, p.1].iter().all(|v| (0.08..=0.92).contains(v)));
                let mut spots = spots.filter_map(|(a, b)| dot(DVec3::new(lo.x + (hi.x - lo.x) * a, lo.y + (hi.y - lo.y) * b, hi.z), 26.0));
                let first = spots.next()?;
                let taken = |r: &Rect| crate::viewport::on_handle(app, app.active_view, r.center());
                if taken(&first) { spots.find(|r| !taken(r)).or(Some(first)) } else { Some(first) }
            }
            Spot::On(n, part) => {
                let id = app.doc.parts.get(n)?.id;
                let (lo, hi) = app.scene.bounds(&app.doc, Some(&[id]))?;
                dot(lo + (hi - lo) * DVec3::from_array(part), 18.0)
            }
            Spot::Handle(grip, axis) => near(crate::viewport::handle_in(app, app.active_view, grip, axis, 5)?),
            Spot::Ring(axis, around) => near(crate::viewport::handle_in(app, app.active_view, "turn", axis, around)?),
        }
    }
}

/// Where a drag from a place on the screen ends that goes along an axis.
pub(crate) fn along(app: &App, from: Pos2, axis: usize, mm: f64) -> Option<Pos2> {
    let (cam, view) = (&app.views[app.active_view], app.view_rects[app.active_view]);
    let (lo, hi) = app.scene.bounds(&app.doc, Some(&app.selection))?;
    let middle = (lo + hi) / 2.0;
    let mut way = DVec3::ZERO;
    way[axis] = mm;
    Some(from + (cam.project(view, middle + way)? - cam.project(view, middle)?))
}

/// What of a mark is pointed at now: the last of its spots that is there,
/// so that the arrow goes from a menu to the line in it. And whether that is
/// where the work is done, or only on the way there.
pub(crate) fn aim(app: &App, ctx: &egui::Context, spots: &[Spot]) -> Option<(Rect, bool)> {
    spots.iter().enumerate().rev().find_map(|(n, s)| Some((s.rect(app, ctx)?, n + 1 == spots.len())))
}

/// Scroll to what the step uses, once: first to what is only explained, so
/// that what is used is in sight at the end.
fn scroll_to_spots(run: &mut Run, ctx: &egui::Context, raw: &mut egui::RawInput) {
    let mut marks: Vec<_> = run.step().marks.iter().collect();
    marks.sort_by_key(|m| !matches!(m.say, crate::lessons::Say::Tell(_)));
    for spot in marks.into_iter().flat_map(|m| m.at.iter().copied()) {
        if run.scrolled.contains(&spot) {
            continue;
        }
        let found = match spot {
            Spot::Named(name) => crate::start::control(ctx, name).map(|(id, whole, seen)| (id.accesskit_id(), whole, Some(seen).filter(Rect::is_positive))),
            _ => spot.control(ctx).map(|d| (d.node, d.rect, access::in_sight(ctx, &d))),
        };
        let Some((node, whole, seen)) = found else { continue };
        run.scrolled.push(spot);
        if seen.is_none_or(|r| r.height() < whole.height() - 1.0) {
            let request = egui::accesskit::ActionRequest { action: egui::accesskit::Action::ScrollIntoView, target_tree: egui::accesskit::TreeId::ROOT, target_node: node, data: None };
            raw.events.push(Event::AccessKitActionRequest(request));
            // One at a time: each moves the others.
            return;
        }
    }
}

// ---- once a frame -----------------------------------------------------------

/// Seconds to read a text in.
pub(crate) fn reading(run: &Run) -> f32 {
    let letters: usize = run.lesson.texts(run.at).iter().map(|k| tr(k).chars().count()).sum();
    (1.5 + letters as f32 / 16.0).clamp(2.5, 16.0)
}

/// Before the input is read: while a step is shown, the moves of the hand
/// take the place of the real mouse and keys.
pub fn feed(app: &mut App, ctx: &egui::Context, raw: &mut egui::RawInput) {
    if app.tutor.run.is_none() {
        return;
    }
    access::watch(ctx);
    if !runs(app) {
        return;
    }
    let now = raw.time.unwrap_or_else(|| ctx.input(|i| i.time));
    if app.tutor.run.as_ref().is_some_and(|r| r.showing) {
        real_hand(app, ctx, raw);
    } else if let Some(run) = app.tutor.run.as_mut() {
        run.touched |= raw.events.iter().any(|e| match e {
            Event::PointerButton { pos, .. } => !crate::start::spot(ctx, "tutor-card").is_some_and(|c| c.contains(*pos)),
            Event::Key { .. } | Event::Text(_) | Event::Paste(_) | Event::MouseWheel { .. } => true,
            _ => false,
        });
    }
    let Some(mut run) = app.tutor.run.take() else { return };
    scroll_to_spots(&mut run, ctx, raw);
    if run.showing {
        raw.focused = true;
        ctx.request_repaint();
        if run.phase == Phase::Act {
            act(app, ctx, raw, &mut run, now);
        }
    }
    app.tutor.run = Some(run);
}

/// The real mouse and keys while a step is shown: the buttons of the card
/// work, anything else stops the showing.
fn real_hand(app: &mut App, ctx: &egui::Context, raw: &mut egui::RawInput) {
    let card = crate::start::spot(ctx, "tutor-card");
    let mut stop = false;
    let mut pressed = None;
    let Some(run) = app.tutor.run.as_mut() else { return };
    for event in &raw.events {
        match event {
            Event::PointerMoved(at) => {
                let anchor = *run.anchor.get_or_insert(*at);
                if card.is_some_and(|c| c.expand(30.0).contains(*at)) {
                    run.anchor = Some(*at);
                } else {
                    stop |= anchor.distance(*at) > 60.0;
                }
            }
            Event::PointerButton { pos, pressed: true, .. } => {
                let button = BUTTONS.iter().find(|b| crate::start::spot(ctx, b.1).is_some_and(|r| r.contains(*pos)));
                match button {
                    Some(b) => pressed = Some(b.0),
                    None => stop |= !card.is_some_and(|c| c.contains(*pos)),
                }
            }
            Event::Key { pressed: true, .. } | Event::Text(_) | Event::Paste(_) | Event::MouseWheel { .. } => stop = true,
            _ => {}
        }
    }
    raw.events.retain(|e| matches!(e, Event::AccessKitActionRequest(_) | Event::WindowFocused(_)));
    let held = run.hand.down.then_some(run.hand.at);
    if let (Some(pos), true) = (held, stop || pressed.is_some()) {
        run.hand.down = false;
        run.hand.held = Modifiers::NONE;
        raw.events.push(Event::ModifiersChanged(Modifiers::NONE));
        raw.events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    }
    if let Some(what) = pressed {
        press(app, what);
    } else if stop {
        stop_showing(app);
    }
}

fn act(app: &App, ctx: &egui::Context, raw: &mut egui::RawInput, run: &mut Run, now: f64) {
    if run.moved == 0.0 {
        run.moved = now;
        run.hand.from = run.hand.at;
    }
    let pace = if run.once { 2.5 } else { 1.0 };
    let passed = (now - run.moved) as f32 * pace;
    let Some(step) = run.moves.get(run.next).copied() else {
        (run.phase, run.since) = (Phase::Check, now);
        return;
    };
    let mods = run.hand.held;
    let done = match step {
        // What is grey is waited for: it may still be worked out.
        Move::Go(spot) if spot.is_off(ctx) => {
            // So long the way to it does not begin.
            let waits = run.hand.waits.get_or_insert(now);
            run.lost = now - *waits > 15.0;
            run.moved = now;
            run.hand.from = run.hand.at;
            false
        }
        Move::Go(spot) => match spot.rect(app, ctx) {
            Some(rect) => {
                let to = rect.center();
                let time = (0.35 + run.hand.from.distance(to) / 900.0).min(1.3);
                let part = (passed / time).clamp(0.0, 1.0);
                let way = |part: f32| part * part * (3.0 - 2.0 * part);
                run.hand.at = run.hand.from.lerp(to, way(part));
                // Out of a menu bar it goes down first: on the straight way
                // it would open the next menu.
                if run.hand.from.y < 40.0 && to.y > run.hand.from.y {
                    run.hand.at.y = egui::lerp(run.hand.from.y..=to.y, way((part * 2.5).min(1.0)));
                }
                raw.events.push(Event::PointerMoved(run.hand.at));
                run.hand.over = Some(spot);
                part >= 1.0
            }
            None => {
                // Scrolled away meanwhile: it is scrolled to again.
                run.scrolled.retain(|s| *s != spot);
                if app.flow.step == flow::Step::Print && app.print.verdict() == crate::print::Verdict::Checking {
                    // What the checks find is not listed yet.
                    run.moved = now;
                    run.hand.from = run.hand.at;
                }
                run.lost = passed > 4.0;
                false
            }
        },
        Move::By(x, y) => {
            let part = (passed / 0.9).clamp(0.0, 1.0);
            run.hand.at = run.hand.from + Vec2::new(x, y) * (part * part * (3.0 - 2.0 * part));
            raw.events.push(Event::PointerMoved(run.hand.at));
            part >= 1.0
        }
        Move::Click if run.hand.over.is_some_and(|s| s.rect(app, ctx).is_none()) => {
            // Pushed out of sight by a result that came in: back to the way
            // there, which scrolls to it.
            run.next = run.next.saturating_sub(2);
            run.moved = now;
            run.hand.from = run.hand.at;
            false
        }
        Move::Down | Move::Click if let Some(rect) = run.hand.over.and_then(|s| s.rect(app, ctx)).filter(|r| !r.expand(2.0).contains(run.hand.at)) => {
            // It has moved meanwhile, as below a result that came in.
            run.hand.at = rect.center();
            raw.events.push(Event::PointerMoved(run.hand.at));
            false
        }
        // In one piece: between two frames the thing could move away from
        // under the hand, and half a click is none.
        Move::Click => {
            run.hand.clicked = now;
            raw.events.extend([true, false].map(|pressed| Event::PointerButton { pos: run.hand.at, button: PointerButton::Primary, pressed, modifiers: mods }));
            true
        }
        Move::Down | Move::Up => {
            run.hand.down = matches!(step, Move::Down);
            if run.hand.down {
                run.hand.clicked = now;
            }
            raw.events.push(Event::PointerButton { pos: run.hand.at, button: PointerButton::Primary, pressed: run.hand.down, modifiers: mods });
            true
        }
        Move::Letter(c) => {
            let due = passed >= 0.14;
            if due {
                raw.events.push(Event::Text(c.to_string()));
                if now - run.typed.1 > 1.0 {
                    run.typed.0.clear();
                }
                run.typed.0.push(c);
                run.typed.1 = now;
            }
            due
        }
        Move::Key(key, modifiers) => {
            for pressed in [true, false] {
                raw.events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
            }
            if modifiers.is_none() {
                run.typed = (key.name().to_owned(), now);
            }
            true
        }
        Move::Hold(keys) => {
            run.hand.held = keys;
            raw.events.push(Event::ModifiersChanged(keys));
            true
        }
        Move::Along(axis, mm) => {
            // Where it goes is settled at its start: the handle goes along.
            let from = run.hand.from;
            let to = *run.hand.end.get_or_insert_with(|| along(app, from, axis, mm).unwrap_or(from));
            let part = (passed / 1.1).clamp(0.0, 1.0);
            run.hand.at = from.lerp(to, part * part * (3.0 - 2.0 * part));
            raw.events.push(Event::PointerMoved(run.hand.at));
            if part >= 1.0 {
                run.hand.end = None;
            }
            part >= 1.0
        }
        Move::Rest(time) => passed >= time,
    };
    if run.lost {
        (run.showing, run.once, run.phase) = (false, false, Phase::Read);
        run.touched = true;
    } else if done {
        run.next += 1;
        run.moved = now;
        run.hand.waits = None;
        run.hand.from = run.hand.at;
    }
}

/// What a step points at may be in a panel that is folded or put away.
fn open_panels(app: &mut App) {
    use crate::dock::{Module, Place};
    if let Some(run) = app.tutor.run.as_mut() {
        run.opened = true;
    }
    for module in [Module::Options, Module::Tools, Module::Properties, Module::Motion, Module::Form] {
        if app.settings.dock.slot(module).place == Place::Hidden {
            app.settings.dock.send_home(module);
        }
        if app.settings.dock.slot(module).collapsed {
            app.settings.dock.toggle_fold(module);
        }
    }
    app.settings.show_right_panel = true;
    // Open from the start are these; More of a size is not.
    app.settings.panels.sections.insert("size-more".to_owned(), true);
    for section in ["size", "inside"] {
        if app.settings.panels.sections.get(section) == Some(&false) {
            app.settings.panels.sections.insert(section.to_owned(), true);
        }
    }
}

/// See whether the step is done, and go on.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let Some(run) = app.tutor.run.as_ref() else { return };
    if !app.has_tab(run.tab) {
        leave(app);
        return;
    }
    if run.tab != app.tab_uid() {
        return;
    }
    let (now, held) = ctx.input(|i| (i.time, i.pointer.any_down()));
    // Half a number is no number: what is being typed is waited for.
    let busy = held || ctx.egui_wants_keyboard_input();
    let reached = run.step().until.is_some_and(|f| !busy && run.before.last().is_some_and(|then| f(app, then)));
    let hurry = app.tutor.hurry;
    let working = app.stress.busy();
    let missing = !run.opened && run.since > 0.0 && now - run.since > 0.4 && run.step().marks.iter().any(|m| m.at.last().is_some_and(|s| matches!(s, Spot::Named(_) | Spot::Says(_) | Spot::Words(_)) && s.rect(app, ctx).is_none()));
    if missing {
        open_panels(app);
        ctx.request_repaint();
    }
    let Some(run) = app.tutor.run.as_mut() else { return };
    if run.since == 0.0 {
        run.since = now;
        ctx.request_repaint();
        if run.hand.at == Pos2::ZERO {
            run.hand.at = ctx.pointer_latest_pos().unwrap_or(ctx.content_rect().center());
        }
    }
    let passed = (now - run.since) as f32;
    let wait = if run.once || hurry { 0.2 } else { reading(run) };
    let enter = |run: &mut Run, phase| {
        (run.phase, run.since) = (phase, now);
        ctx.request_repaint();
    };
    match run.phase {
        Phase::Read if run.showing && passed >= wait => {
            if run.step().until.is_none() {
                go_on(app);
            } else {
                run.moved = 0.0;
                enter(run, Phase::Act);
            }
        }
        // A step that is begun in the state it ends in is still shown.
        Phase::Read if !run.showing && reached && passed > 0.3 => enter(run, Phase::Done),
        Phase::Check if reached => enter(run, Phase::Done),
        // A large frame or cut may take a slow computer a while, and what
        // is being worked out is waited for.
        Phase::Check if working => run.since = run.since.max(now - 1.0),
        Phase::Check if passed > 15.0 => {
            (run.showing, run.once, run.lost, run.touched) = (false, false, true, true);
            enter(run, Phase::Read);
        }
        Phase::Done if passed > if hurry { 0.1 } else { 1.0 } => go_on(app),
        Phase::Done | Phase::Check => ctx.request_repaint(),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::tests::Bench;
    use crate::{i18n, lessons};

    fn bench(name: &str, language: &str) -> Bench {
        let mut b = Bench::new(name);
        b.app.set_language(language);
        b.app.start.quiet = true;
        b.app.tutor.hurry = true;
        b
    }

    fn run(b: &Bench) -> &Run {
        b.app.tutor.run.as_ref().expect("the lesson runs")
    }

    /// Frames until something is so; what went wrong if it never is.
    fn until(b: &mut Bench, what: &str, mut is: impl FnMut(&Bench) -> bool) {
        for _ in 0..900 {
            if is(b) {
                return;
            }
            b.frame(Vec::new());
            // What is worked out beside needs real time.
            if b.app.flow.step == flow::Step::Print && b.app.print.verdict() == crate::print::Verdict::Checking {
                std::thread::sleep(std::time::Duration::from_millis(20));
            } else if b.app.tutor.run.as_ref().is_some_and(|r| r.phase == Phase::Check) {
                std::thread::sleep(std::time::Duration::from_millis(if b.app.stress.busy() { 60 } else { 5 }));
            }
        }
        panic!("never {what}: {:?}, in sight: {:#?}", describe(&b.app), access::names(&b.ctx));
    }

    /// The hand goes through every lesson with nothing but the mouse and
    /// the keys, in every language and in windows of several sizes, and each
    /// step comes about.
    #[test]
    fn every_lesson_can_be_shown_from_start_to_end() {
        std::thread::scope(|s| {
            for lesson in lessons::all() {
                for (n, ((code, ..), (wide, high))) in i18n::LANGUAGES.iter().flat_map(|l| [(1440.0, 900.0), (1440.0, 860.0), (1920.0, 1040.0)].map(|size| (l, size))).enumerate() {
                    s.spawn(move || {
                        let mut b = bench(&format!("show-{}-{n}", lesson.key), code);
                        b.size = Vec2::new(wide, high);
                        if n % 3 > 0 {
                            b.app.settings.dock.put(crate::dock::Module::Terminal, crate::dock::Place::Hidden);
                        }
                        begin(&mut b.app, lesson);
                        show(&mut b.app, false);
                        for at in 0..lesson.steps.len() {
                            until(&mut b, &format!("at step {} of {}", at + 1, lesson.key), |b| b.app.tutor.run.as_ref().is_none_or(|r| r.at > at || r.lost));
                            assert!(b.app.tutor.run.as_ref().is_none_or(|r| !r.lost), "{} {code}: step {} is lost at {wide}, {:?}, in sight: {:#?}", lesson.key, at + 1, b.app.terminal.lines().map(|l| l.text.clone()).collect::<Vec<_>>(), access::names(&b.ctx));
                        }
                        assert!(b.app.tutor.run.is_none() && b.app.tutor.list && b.app.settings.lessons_done == [lesson.key]);
                        assert!(!b.app.doc.parts.is_empty() && !b.app.dirty, "what was made stays, and is not asked about");
                    });
                }
            }
        });
    }

    /// Each step points at something, and an arrow is never without words.
    #[test]
    fn every_word_of_the_lessons_is_there() {
        for (code, _, text) in i18n::LANGUAGES {
            let words = i18n::parse(text);
            let mut keys: Vec<String> = lessons::GROUPS.iter().map(|g| (*g).to_owned()).collect();
            for lesson in lessons::all() {
                assert!(lessons::GROUPS.contains(&lesson.group));
                keys.extend([format!("lesson-{}", lesson.key), format!("lesson-{}-about", lesson.key)]);
                keys.extend((0..lesson.steps.len()).flat_map(|n| lesson.texts(n)));
                for spot in lesson.steps.iter().flat_map(|s| s.marks).flat_map(|m| m.at) {
                    if let Spot::Says(key) = spot {
                        keys.push((*key).to_owned());
                    }
                }
            }
            for key in keys {
                assert!(words.contains_key(key.as_str()), "{key} is missing in {code}");
            }
        }
    }

    /// What the lesson about text promises: it stands on what is clicked.
    #[test]
    fn text_stands_on_the_surface_that_is_clicked() {
        let mut b = bench("surface", "en");
        b.boxes(1);
        let count = b.app.doc.parts.len();
        b.app.place_on(Tool::Text, DVec3::new(5.0, 5.0, 10.0), DVec3::Z, false);
        b.app.place_on(Tool::Text, DVec3::new(5.0, 0.0, 5.0), DVec3::NEG_Y, false);
        b.app.place_on(Tool::Text, DVec3::new(10.0, 5.0, 5.0), DVec3::X, false);
        b.settle();
        let bounds = |n: usize| b.app.scene.bounds(&b.app.doc, Some(&[b.app.doc.parts[count + n].id])).unwrap();
        assert!((bounds(0).0.z - 10.0).abs() < 1e-6, "it stands on the top: {:?}", bounds(0));
        let (front, side) = (bounds(1), bounds(2));
        assert!(front.1.y.abs() < 1e-6 && front.1.x - front.0.x > front.1.z - front.0.z, "the line runs along the wall: {front:?}");
        assert!((side.0.x - 10.0).abs() < 1e-6 && side.1.y - side.0.y > side.1.z - side.0.z, "{side:?}");
        // Joined with what it stands on there is no gap under the letters,
        // not even one that only a computer sees.
        b.app.place_on(Tool::Text, DVec3::new(5.0, 5.0, 10.0 + 3e-14), DVec3::Z, false);
        assert_eq!(b.app.doc.parts.last().map(|p| p.transform.pos[2]), Some(10.0));
    }

    #[test]
    fn back_and_again_bring_back_how_it_was() {
        let mut b = bench("back", "en");
        let lesson = lessons::by_key("gears").unwrap();
        begin(&mut b.app, lesson);
        b.settle();
        // Next does for the person what has not been done.
        for at in 0..5 {
            until(&mut b, "ready", |b| run(b).at == at && run(b).phase == Phase::Read);
            press(&mut b.app, Press::Next);
            until(&mut b, "one further", |b| run(b).at > at);
            assert!(!run(&b).showing, "only that step was shown");
        }
        assert_eq!(b.app.doc.parts.len(), 2);
        press(&mut b.app, Press::Back);
        b.settle();
        assert!(run(&b).at == 4 && b.app.doc.parts.is_empty());
        // The form is open again, with what was written into it.
        assert!(matches!(b.app.form.as_ref().map(|f| &f.body), Some(crate::forms::Body::Gear(d)) if d.spec.teeth == 16));
        press(&mut b.app, Press::Again);
        b.settle();
        assert!(run(&b).at == 0 && b.app.form.is_none());
        press(&mut b.app, Press::Leave);
        b.settle();
        assert!(b.app.tutor.run.is_none());
    }

    #[test]
    fn the_person_can_do_it_and_the_mouse_stops_the_hand() {
        let mut b = bench("own", "en");
        b.app.settings.grid_step = 5.0;
        begin(&mut b.app, lessons::by_key("first").unwrap());
        b.settle();
        assert_eq!(own_settings(&b.app).map(|s| s.grid_step), Some(5.0), "what the person had set is what is written down");
        press(&mut b.app, Press::Next);
        b.settle();
        assert_eq!(run(&b).at, 1);
        b.app.set_tool(Tool::Box);
        until(&mut b, "seen that it is done", |b| run(b).at == 2);
        // A touch of the real mouse stops the showing and undoes the half step.
        press(&mut b.app, Press::Show);
        until(&mut b, "drawing", |b| b.app.draft != Draft::None);
        b.frame(vec![Event::PointerMoved(Pos2::new(700.0, 300.0))]);
        b.frame(vec![Event::PointerMoved(Pos2::new(800.0, 400.0))]);
        b.settle();
        assert!(!run(&b).showing && run(&b).at == 2 && b.app.draft == Draft::None && b.app.doc.parts.is_empty(), "{:?}", describe(&b.app));
        // The pause button works with the real mouse while the hand is busy.
        press(&mut b.app, Press::Show);
        b.settle();
        let at = crate::start::spot(&b.ctx, "tutor-show").expect("the button is there").center();
        b.frame(vec![Event::PointerMoved(at)]);
        assert!(run(&b).showing);
        b.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        assert!(!run(&b).showing);
        press(&mut b.app, Press::Leave);
        assert_eq!(b.app.settings.grid_step, 5.0);
        // The work of the person is not touched: a lesson has its own project.
        b.boxes(1);
        b.settle();
        let tabs = b.app.tabs.len();
        begin(&mut b.app, lessons::by_key("text").unwrap());
        assert_eq!(b.app.tabs.len(), tabs + 1);
    }
}
