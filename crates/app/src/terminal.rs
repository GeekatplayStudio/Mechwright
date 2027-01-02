//! The terminal: everything the program has to say, in one place at the
//! bottom of the window. Panels and bars stay as they are while messages
//! come and go here.
//!
//! The text can be selected and copied. It follows the last line until it
//! is scrolled up, and follows again when it is back at the end.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::time::Instant;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::scene::Id;
use serde::{Deserialize, Serialize};

use crate::app::{App, ToastKind};
use crate::changes::{number, stands};
use crate::dock::{Module, Place};
use crate::i18n::{tr, trf};
use crate::skin::Skin;

/// Lines that are kept. The oldest go first, a few hundred at a time.
const KEPT: usize = 3000;
const CLEARED: usize = 500;
/// A list in a panel at the side, or in a menu-sized window, is this high.
const LOW: f32 = 240.0;
/// So many overlaps are named at once.
const NAMED: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// How something was done, for whoever looks for a fault.
    Detail,
    Info,
    Good,
    Warning,
    Error,
}

impl Level {
    fn key(self) -> &'static str {
        match self {
            Level::Detail => "log-detail",
            Level::Info => "log-info",
            Level::Good => "log-good",
            Level::Warning => "log-warning",
            Level::Error => "log-error",
        }
    }
}

impl From<ToastKind> for Level {
    fn from(kind: ToastKind) -> Level {
        match kind {
            ToastKind::Info => Level::Info,
            ToastKind::Good => Level::Good,
            ToastKind::Bad => Level::Error,
        }
    }
}

/// Which lines are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Show {
    #[default]
    Everything,
    Messages,
    Problems,
}

impl Show {
    const ALL: [(Show, &'static str); 3] = [(Show::Everything, "terminal-everything"), (Show::Messages, "terminal-messages"), (Show::Problems, "terminal-problems")];

    fn takes(self, level: Level) -> bool {
        match self {
            Show::Everything => true,
            Show::Messages => level > Level::Detail,
            Show::Problems => level >= Level::Warning,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Line {
    time: String,
    pub level: Level,
    source: &'static str,
    pub text: String,
    /// The same thing said again right after is counted, not repeated.
    times: u32,
}

impl Line {
    /// As it stands in a text file.
    fn plain(&self) -> String {
        let again = if self.times > 1 { format!("  (×{})", self.times) } else { String::new() };
        format!("{}  {}  {}: {}{again}", self.time, tr(self.level.key()), tr(self.source), self.text)
    }
}

/// Which of the buttons stand in the heading of the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Heading {
    #[default]
    Nothing,
    Actions,
    All,
}

/// Two parts that run into each other while something moves.
struct Touch {
    first: f64,
    times: u32,
    now: bool,
    worst: f64,
    worst_at: f64,
}

/// A motion that is being played.
struct Run {
    joint: Id,
    from: f64,
    began: Instant,
    frames: u32,
    touches: BTreeMap<(Id, Id), Touch>,
}

pub struct State {
    lines: VecDeque<Line>,
    /// Goes up with every change of the lines.
    version: u64,
    /// The last line is kept in sight.
    pub follow: bool,
    /// Where the text was scrolled to, to tell which way it went.
    offset: f32,
    /// Go there in the next frame.
    jump: Option<f32>,
    /// Lines that came while it did not follow.
    missed: usize,
    /// Problems that came while the terminal was not in sight.
    pub unread: usize,
    find: String,
    /// The text on screen and what it was made from.
    shown: LayoutJob,
    made_from: Option<(u64, Show, String, String)>,
    /// The frame it was drawn in last.
    seen: Option<u64>,
    /// The buttons stand in the heading, beside the name.
    heading: Heading,
    /// Parts that overlap, by project, and parts that are not whole.
    overlaps: HashSet<(u64, Id, Id)>,
    broken: HashMap<(u64, Id), String>,
    built: Vec<(Id, f64)>,
    run: Option<Run>,
    /// What the checks before printing said last.
    checks: Vec<String>,
    /// Why a size was not taken as it was set, said when it is let go.
    pub settled: Option<String>,
    /// What is wrong in the open form, since when, and whether it was said.
    refused: Option<(String, f64, bool)>,
}

impl Default for State {
    fn default() -> Self {
        State {
            lines: VecDeque::new(),
            version: 1,
            follow: true,
            offset: 0.0,
            jump: None,
            missed: 0,
            unread: 0,
            find: String::new(),
            shown: LayoutJob::default(),
            made_from: None,
            seen: None,
            heading: Heading::Nothing,
            overlaps: HashSet::new(),
            broken: HashMap::new(),
            built: Vec::new(),
            run: None,
            checks: Vec::new(),
            settled: None,
            refused: None,
        }
    }
}

// ---- what is said -------------------------------------------------------

/// Said by other threads and by the libraries, until the next frame.
static POSTED: Mutex<Vec<(Level, &'static str, String)>> = Mutex::new(Vec::new());

/// Say something from anywhere. It appears with the next frame.
pub fn post(level: Level, source: &'static str, text: impl Into<String>) {
    let mut posted = POSTED.lock().unwrap_or_else(|e| e.into_inner());
    // Nobody may be there to take it.
    if posted.len() < KEPT {
        posted.push((level, source, text.into()));
    }
}

/// Takes what the libraries report: the graphics driver, the window.
struct Reporter;

impl log::Log for Reporter {
    fn enabled(&self, about: &log::Metadata<'_>) -> bool {
        about.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let level = if record.level() == log::Level::Error { Level::Error } else { Level::Detail };
            post(level, "log-from-system", format!("{}: {}", record.target(), record.args()));
        }
    }

    fn flush(&self) {}
}

pub fn listen() {
    if log::set_logger(&Reporter).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
}

/// Minutes the local clock is ahead of UTC.
fn ahead() -> i64 {
    static AHEAD: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *AHEAD.get_or_init(|| {
        #[cfg(windows)]
        {
            #[repr(C)]
            #[derive(Default)]
            struct SystemTime {
                year: u16,
                month: u16,
                weekday: u16,
                day: u16,
                hour: u16,
                minute: u16,
                second: u16,
                milli: u16,
            }
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetLocalTime(time: *mut SystemTime);
                fn GetSystemTime(time: *mut SystemTime);
            }
            let (mut local, mut world) = (SystemTime::default(), SystemTime::default());
            // SAFETY: both fill in the structure they are given and nothing else.
            unsafe {
                GetSystemTime(&mut world);
                GetLocalTime(&mut local);
            }
            let minutes = |t: &SystemTime| i64::from(t.hour) * 60 + i64::from(t.minute);
            // A day apart at the most, and always whole quarters of an hour.
            let apart = (minutes(&local) - minutes(&world) + 720).rem_euclid(1440) - 720;
            (apart as f64 / 15.0).round() as i64 * 15
        }
        #[cfg(not(windows))]
        {
            let said = std::process::Command::new("date").arg("+%z").output().ok().and_then(|o| String::from_utf8(o.stdout).ok()).unwrap_or_default();
            let number = said.trim().parse::<i64>().unwrap_or(0);
            number / 100 * 60 + number % 100
        }
    })
}

fn clock() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let s = (now + ahead() * 60).rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

impl State {
    fn add(&mut self, level: Level, source: &'static str, text: String) {
        let text = text.trim_end().to_owned();
        if text.is_empty() {
            return;
        }
        self.version += 1;
        if level >= Level::Warning {
            self.unread += 1;
        }
        if let Some(last) = self.lines.back_mut().filter(|l| l.level == level && l.source == source && l.text == text) {
            last.times += 1;
            last.time = clock();
            return;
        }
        if !self.follow {
            self.missed += 1;
        }
        self.lines.push_back(Line { time: clock(), level, source, text, times: 1 });
        if self.lines.len() > KEPT {
            self.lines.drain(..CLEARED);
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.version += 1;
        (self.follow, self.missed, self.unread) = (true, 0, 0);
    }

    pub fn lines(&self) -> impl DoubleEndedIterator<Item = &Line> {
        self.lines.iter()
    }

    /// Build the text again when a line, the choice, the theme or the
    /// language has changed.
    fn lay_out(&mut self, show: Show, skin: &Skin, theme: &str) {
        let from = (self.version, show, self.find.clone(), format!("{theme} {} {}", crate::i18n::tr("terminal-everything"), skin.sized(12.0)));
        if self.made_from.as_ref() == Some(&from) {
            return;
        }
        let find = self.find.trim().to_lowercase();
        let levels = [Level::Detail, Level::Info, Level::Good, Level::Warning, Level::Error].map(|l| tr(l.key()));
        let wide = levels.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let font = skin.mono(12.0);
        let mut job = LayoutJob::default();
        for line in self.lines.iter().filter(|l| show.takes(l.level)) {
            let level = &levels[line.level as usize];
            let again = if line.times > 1 { format!("  (×{})", line.times) } else { String::new() };
            let source = tr(line.source);
            if !find.is_empty() && !format!("{level} {source} {}", line.text).to_lowercase().contains(&find) {
                continue;
            }
            let (mark, words) = match line.level {
                Level::Detail => (skin.muted, skin.muted),
                Level::Info => (skin.accent_2, skin.text),
                Level::Good => (skin.success, skin.text),
                Level::Warning => (skin.warning, skin.warning),
                Level::Error => (skin.danger, skin.danger),
            };
            let start = if job.text.is_empty() { "" } else { "\n" };
            job.append(&format!("{start}{}  ", line.time), 0.0, TextFormat::simple(font.clone(), skin.muted));
            job.append(&format!("{level:<wide$}  "), 0.0, TextFormat::simple(font.clone(), mark));
            // Further lines of one message stand under its first.
            let text = line.text.replace('\n', &format!("\n{}", " ".repeat(12 + wide)));
            job.append(&format!("{source}: {text}{again}"), 0.0, TextFormat::simple(font.clone(), words));
        }
        self.shown = job;
        self.made_from = Some(from);
    }
}

impl App {
    /// Write a line into the terminal.
    pub fn log(&mut self, level: Level, source: &'static str, text: impl Into<String>) {
        self.terminal.add(level, source, text.into());
    }
}

/// Whether the terminal was on screen a moment ago.
pub fn in_sight(app: &App, ctx: &egui::Context) -> bool {
    app.terminal.seen.is_some_and(|at| at + 1 >= ctx.cumulative_pass_nr())
}

/// Show it, open and where it was, or put it away.
pub fn toggle(app: &mut App) {
    let slot = app.settings.dock.slot(Module::Terminal);
    if slot.place == Place::Hidden {
        app.settings.dock.send_home(Module::Terminal);
    } else if !slot.collapsed {
        app.settings.dock.put(Module::Terminal, Place::Hidden);
        return;
    }
    if app.settings.dock.slot(Module::Terminal).collapsed {
        app.settings.dock.toggle_fold(Module::Terminal);
    }
    app.terminal.follow = true;
}

pub fn is_open(app: &App) -> bool {
    let slot = app.settings.dock.slot(Module::Terminal);
    slot.place != Place::Hidden && !slot.collapsed
}

/// All that is shown now, for the clipboard.
pub fn text(app: &mut App) -> String {
    let (show, skin, theme) = (app.settings.terminal, app.skin.clone(), app.settings.theme.clone());
    app.terminal.lay_out(show, &skin, &theme);
    app.terminal.shown.text.clone()
}

// ---- what is watched ----------------------------------------------------

/// The first lines: which program this is and what it runs on.
pub fn hello(app: &mut App, graphics: Option<String>) {
    app.log(Level::Info, "log-program", format!("Mechwright Studio {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH));
    match graphics {
        Some(card) => app.log(Level::Detail, "log-program", trf("log-graphics", &[&card])),
        None => app.log(Level::Error, "log-program", tr("no-gpu")),
    }
    let folder = app.data_dir.display().to_string();
    app.log(Level::Detail, "log-program", trf("log-folder", &[&folder]));
    let printer = app.settings.print.size;
    app.log(Level::Detail, "log-program", trf("log-plate", &[&printer.map(number).join(" × ")]));
    if !app.slicers.is_empty() {
        let list = app.slicers.iter().map(|s| s.name.to_string()).collect::<Vec<_>>().join(", ");
        app.log(Level::Detail, "log-program", trf("log-slicers", &[&list]));
    }
    for i in 0..app.plugins.len() {
        let (name, problem) = (app.plugins[i].name.clone(), app.plugins[i].problem.clone());
        match problem {
            Some(why) => app.log(Level::Warning, "log-plugin", format!("{name}: {why}")),
            None => app.log(Level::Detail, "log-plugin", trf("log-plugin-found", &[&name, &app.plugins[i].commands.len()])),
        }
    }
    let open = crate::changes::names((0..app.tabs.len()).map(|i| app.tab_title(i)).collect::<Vec<_>>().iter().map(String::as_str));
    app.log(Level::Detail, "log-files", trf("log-open", &[&open]));
}

/// What is wrong in the open form now. While a number is being typed it is
/// wrong for a moment; only what stays wrong is said.
pub fn refused(app: &mut App, ctx: &egui::Context, why: Option<&str>) {
    const STANDS: f64 = 1.0;
    let now = ctx.input(|i| i.time);
    let Some(why) = why.filter(|w| !w.is_empty()) else {
        app.terminal.refused = None;
        return;
    };
    match &mut app.terminal.refused {
        Some((text, since, said)) if text == why => {
            if !*said && now - *since >= STANDS {
                *said = true;
                app.log(Level::Warning, "log-form", why);
            }
        }
        other => {
            *other = Some((why.to_owned(), now, false));
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(STANDS + 0.05));
        }
    }
}

fn name(app: &App, id: Id) -> String {
    app.doc.part(id).map_or_else(String::new, |p| p.name.clone())
}

/// Called once a frame, after the parts are built: say what is new.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let posted = std::mem::take(&mut *POSTED.lock().unwrap_or_else(|e| e.into_inner()));
    for (level, source, text) in posted {
        app.log(level, source, text);
    }
    if in_sight(app, ctx) {
        app.terminal.unread = 0;
    }
    let news = std::mem::take(&mut app.scene.news);
    app.terminal.built.extend(news);
    moving(app);
    // While something is dragged it changes in every frame; what it comes
    // to is said when it is let go.
    let held = ctx.input(|i| i.pointer.any_down()) || app.drag.is_some() || app.handle_drag.is_some();
    if !held {
        if let Some(text) = app.terminal.settled.take() {
            app.log(Level::Warning, "log-design", text);
        }
        shapes(app);
        if app.terminal.run.is_none() {
            overlaps(app);
        }
    }
}

/// What was built since the last time, and whether it is whole.
fn shapes(app: &mut App) {
    let built = std::mem::take(&mut app.terminal.built);
    if built.is_empty() {
        return;
    }
    let uid = app.tab_uid();
    // One part may have been built many times while it was dragged.
    let mut parts: BTreeMap<Id, f64> = BTreeMap::new();
    for (id, ms) in &built {
        parts.insert(*id, *ms);
    }
    parts.retain(|id, _| app.doc.part(*id).is_some());
    let total: f64 = parts.values().sum();
    let triangles: usize = parts.keys().filter_map(|id| app.scene.built(*id)).map(|b| b.report.triangles).sum();
    let slowest = parts.iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|(id, ms)| (*id, *ms));
    // Shapes that were there already took no time, and are not worth a line.
    if let Some((id, ms)) = slowest.filter(|s| s.1 > 0.0) {
        let text = if parts.len() == 1 {
            trf("log-built-one", &[&name(app, id), &number(ms.round()), &triangles])
        } else {
            trf("log-built", &[&parts.len(), &number(total.round()), &triangles, &name(app, id), &number(ms.round())])
        };
        app.log(Level::Detail, "log-shapes", text);
    }
    for id in parts.into_keys() {
        let Some(b) = app.scene.built(id) else { continue };
        let wrong = match b.solid() {
            Err(e) => Some((Level::Error, trf("log-unbuilt", &[&name(app, id), &crate::panels::form_refusal(e)]))),
            Ok(_) if !b.report.is_printable() => Some((Level::Warning, format!("{}: {}", name(app, id), trf("info-not-printable", &[&b.report.open_edges, &b.report.non_manifold_edges])))),
            Ok(_) => None,
        };
        match wrong {
            Some((level, text)) => {
                if app.terminal.broken.insert((uid, id), text.clone()).as_ref() != Some(&text) {
                    app.log(level, "log-shapes", text);
                }
            }
            None => {
                if app.terminal.broken.remove(&(uid, id)).is_some() {
                    app.log(Level::Good, "log-shapes", trf("log-whole", &[&name(app, id)]));
                }
            }
        }
    }
}

/// Parts that overlap where they stand: new ones, and those that no longer do.
fn overlaps(app: &mut App) {
    // The check is off, or there is another project's list still: nothing is known.
    if !app.check_clashes {
        app.terminal.overlaps.clear();
        return;
    }
    let uid = app.tab_uid();
    let new: Vec<(Id, Id, f64)> = app.scene.clashes.iter().filter(|c| !app.terminal.overlaps.contains(&(uid, c.a, c.b))).map(|c| (c.a, c.b, c.volume)).collect();
    let mut over: Vec<(u64, Id, Id)> = app.terminal.overlaps.iter().filter(|(u, a, b)| *u == uid && !app.scene.clashes.iter().any(|c| (c.a, c.b) == (*a, *b))).copied().collect();
    if new.is_empty() && over.is_empty() {
        return;
    }
    over.sort_unstable();
    for (at, (a, b, volume)) in new.iter().enumerate() {
        app.terminal.overlaps.insert((uid, *a, *b));
        if at < NAMED {
            app.log(Level::Warning, "log-motion", trf("log-overlap", &[&name(app, *a), &name(app, *b), &format!("{volume:.2}")]));
        }
    }
    if new.len() > NAMED {
        app.log(Level::Warning, "log-motion", trf("log-overlap-more", &[&(new.len() - NAMED)]));
    }
    for (_, a, b) in over {
        app.terminal.overlaps.remove(&(uid, a, b));
        // A part that is gone overlaps nothing; that needs no words.
        if app.doc.part(a).is_some() && app.doc.part(b).is_some() {
            app.log(Level::Good, "log-motion", trf("log-overlap-over", &[&name(app, a), &name(app, b)]));
        }
    }
}

/// A motion that starts, runs and ends: where parts run into each other is
/// said the first time, and how often at the end.
fn moving(app: &mut App) {
    let on = app.playing || app.showing.is_some();
    let joint = app.play_joint.and_then(|id| app.doc.joints.iter().find(|j| j.id == id)).cloned();
    if app.terminal.run.as_ref().is_some_and(|r| !on || joint.as_ref().is_none_or(|j| j.id != r.joint)) {
        ended(app);
    }
    let (true, Some(joint)) = (on, joint) else { return };
    if app.terminal.run.is_none() {
        let speed = if app.showing.is_some() { String::new() } else { trf("log-speed", &[&number(app.play_speed.abs()), &crate::changes::unit(&joint)]) };
        app.log(Level::Info, "log-motion", format!("{}{speed}", trf("log-play", &[&name(app, joint.part), &stands(&joint, joint.value)])));
        app.terminal.run = Some(Run { joint: joint.id, from: joint.value, began: Instant::now(), frames: 0, touches: BTreeMap::new() });
    }
    let now: Vec<(Id, Id, f64)> = app.scene.clashes.iter().map(|c| (c.a, c.b, c.volume)).collect();
    let mut fresh = Vec::new();
    let Some(run) = &mut app.terminal.run else { return };
    run.frames += 1;
    for (pair, touch) in &mut run.touches {
        touch.now = now.iter().any(|c| (c.0, c.1) == *pair) && touch.now;
    }
    for (a, b, volume) in now {
        let known = run.touches.contains_key(&(a, b));
        let touch = run.touches.entry((a, b)).or_insert(Touch { first: joint.value, times: 0, now: false, worst: volume, worst_at: joint.value });
        if !touch.now {
            touch.times += 1;
            touch.now = true;
        }
        if volume > touch.worst {
            (touch.worst, touch.worst_at) = (volume, joint.value);
        }
        if !known && run.touches.len() <= NAMED {
            fresh.push((a, b, volume));
        }
    }
    for (a, b, volume) in fresh {
        let at = format!("{} {}", name(app, joint.part), stands(&joint, joint.value));
        app.log(Level::Warning, "log-motion", trf("log-collide", &[&name(app, a), &name(app, b), &at, &format!("{volume:.2}")]));
    }
}

fn ended(app: &mut App) {
    let Some(run) = app.terminal.run.take() else { return };
    let seconds = run.began.elapsed().as_secs_f64();
    let joint = app.doc.joints.iter().find(|j| j.id == run.joint).cloned();
    if let Some(j) = &joint {
        let rate = (f64::from(run.frames) / seconds.max(0.001)).round();
        app.log(Level::Info, "log-motion", trf("log-stopped", &[&name(app, j.part), &stands(j, j.value), &format!("{seconds:.1}"), &rate]));
        for ((a, b), t) in run.touches.iter().take(NAMED) {
            app.log(Level::Info, "log-motion", trf("log-touched", &[&name(app, *a), &name(app, *b), &t.times, &stands(j, t.first), &format!("{:.2}", t.worst), &stands(j, t.worst_at)]));
        }
        if run.touches.is_empty() && app.check_clashes {
            app.log(Level::Good, "log-motion", trf("log-clear", &[&stands(j, run.from), &stands(j, j.value)]));
        }
    }
    // What overlaps where it stopped has been said.
    let uid = app.tab_uid();
    app.terminal.overlaps.retain(|o| o.0 != uid);
    let now: Vec<_> = app.scene.clashes.iter().map(|c| (uid, c.a, c.b)).collect();
    app.terminal.overlaps.extend(now);
}

/// What the checks before printing found, when it is not what they said last.
pub fn checked(app: &mut App, open: Vec<String>) {
    if app.terminal.checks == open && !open.is_empty() {
        return;
    }
    let fixed = !app.terminal.checks.is_empty();
    for text in open.iter().filter(|t| !app.terminal.checks.contains(t)).take(NAMED * 2).cloned().collect::<Vec<_>>() {
        app.log(Level::Warning, "log-print", text);
    }
    if open.is_empty() {
        app.log(if fixed { Level::Good } else { Level::Detail }, "log-print", tr("print-ready"));
    }
    app.terminal.checks = open;
}

// ---- the panel ----------------------------------------------------------

/// The buttons, beside the name of the panel when there is room.
pub fn in_heading(app: &mut App, ui: &mut Ui) {
    // With little room only what has a picture goes here.
    app.terminal.heading = if ui.available_width() > all_wide(ui) { Heading::All } else { Heading::Actions };
    if app.terminal.heading == Heading::All {
        choices(app, ui);
        ui.separator();
    }
    actions(app, ui);
}

/// How wide all of it is with its words in this language, and the help mark
/// and the handle after it.
fn all_wide(ui: &Ui) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let gap = ui.spacing().item_spacing.x;
    let wide = |key: &str| ui.painter().layout_no_wrap(tr(key), font.clone(), ui.visuals().text_color()).size().x + 2.0 * ui.spacing().button_padding.x + gap;
    let words: f32 = Show::ALL.iter().map(|s| s.1).chain(["terminal-copy", "terminal-save", "terminal-clear"]).map(wide).sum();
    let last = wide("terminal-pause").max(wide("terminal-resume") + 24.0);
    words + last + FIND + 2.0 * ui.spacing().button_padding.x + 3.0 * (6.0 + gap) + 2.0 * (crate::dock::GRIP + gap) + gap
}

/// The width of the search field.
const FIND: f32 = 110.0;

/// What is shown, and the search.
fn choices(app: &mut App, ui: &mut Ui) {
    for (show, key) in Show::ALL {
        if ui.selectable_label(app.settings.terminal == show, tr(key)).on_hover_text(tr(&format!("{key}-hint"))).clicked() {
            app.settings.terminal = show;
        }
    }
    ui.separator();
    let hint = tr("terminal-find");
    ui.add(egui::TextEdit::singleline(&mut app.terminal.find).id_salt("terminal-find").hint_text(hint.as_str()).desired_width(FIND)).accessible_name(hint);
}

fn actions(app: &mut App, ui: &mut Ui) {
    let short = app.terminal.heading == Heading::Actions;
    let button = |ui: &mut Ui, glyph: &str, key: &str, hint: &str| {
        let response = ui.button(if short { glyph.to_owned() } else { tr(key) }).accessible_name(tr(key));
        response.on_hover_text(if short { format!("{}\n{}", tr(key), tr(hint)) } else { tr(hint) }).clicked()
    };
    if button(ui, icon::NOTEPAD, "terminal-copy", "terminal-copy-hint") {
        copy_all(app, ui.ctx());
    }
    if button(ui, icon::FILE_TXT, "terminal-save", "terminal-save-hint") {
        save(app);
    }
    if button(ui, icon::BACKSPACE, "terminal-clear", "terminal-clear-hint") {
        app.terminal.clear();
    }
    // Last, because its words change.
    let label = match (app.terminal.follow, app.terminal.missed) {
        (true, _) => tr("terminal-pause"),
        (false, 0) => tr("terminal-resume"),
        (false, n) => trf("terminal-resume-new", &[&n]),
    };
    let accent = app.skin.accent_2;
    let text = match (app.terminal.follow, short) {
        (true, true) => RichText::new(icon::PAUSE),
        (true, false) => RichText::new(&label),
        (false, true) => RichText::new(icon::CARET_DOUBLE_DOWN).color(accent),
        (false, false) => RichText::new(format!("{}  {label}", icon::CARET_DOUBLE_DOWN)).color(accent),
    };
    let hint = if short { format!("{label}\n{}", tr("terminal-pause-hint")) } else { tr("terminal-pause-hint") };
    if ui.button(text).accessible_name(label).on_hover_text(hint).clicked() {
        app.terminal.follow ^= true;
        app.terminal.missed = 0;
        ui.ctx().request_repaint();
    }
}

pub fn copy_all(app: &mut App, ctx: &egui::Context) {
    let all = text(app);
    ctx.copy_text(all);
}

/// Everything the terminal knows, whatever is shown of it now.
pub fn whole(app: &App) -> String {
    app.terminal.lines().fold(String::new(), |all, l| all + &l.plain() + "\n")
}

/// Ask for a file and write all of it there.
pub fn save(app: &mut App) {
    let Some(path) = rfd::FileDialog::new().add_filter("TXT", &["txt"]).set_file_name("mechwright.txt").save_file() else { return };
    match gp_kernel::export::write_atomic(&path, whole(app).as_bytes()) {
        Ok(()) => app.toast(trf("terminal-saved", &[&path.display()]), ToastKind::Good),
        Err(e) => app.fail(e.to_string()),
    }
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    if app.terminal.heading != Heading::All {
        ui.horizontal_wrapped(|ui| {
            choices(app, ui);
            if app.terminal.heading == Heading::Nothing {
                ui.separator();
                actions(app, ui);
            }
        });
    }
    // In a window of its own nothing has a heading.
    app.terminal.heading = Heading::Nothing;
    let (show, skin, theme) = (app.settings.terminal, app.skin.clone(), app.settings.theme.clone());
    let state = &mut app.terminal;
    state.seen = Some(ui.ctx().cumulative_pass_nr());
    state.lay_out(show, &skin, &theme);
    let room = ui.available_height();
    let high = if room.is_finite() { room.max(40.0) } else { LOW };
    let jump = state.jump.take();
    let job = &state.shown;
    let mut words = job.text.as_str();
    let name = tr("panel-terminal");
    let mut copy = false;
    let id = ui.scope_id().with("terminal-text");
    let area = egui::ScrollArea::vertical().id_salt("terminal").max_height(high).min_scrolled_height(high).auto_shrink(false).stick_to_bottom(state.follow);
    let area = if let Some(to) = jump { area.vertical_scroll_offset(to) } else { area };
    let shown = area.show(ui, |ui| {
        if words.is_empty() {
            ui.label(RichText::new(tr("terminal-empty")).weak());
            return None;
        }
        let mut layouter = |ui: &Ui, _: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = job.clone();
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let out = egui::TextEdit::multiline(&mut words).id(id).frame(egui::Frame::NONE).desired_width(f32::INFINITY).layouter(&mut layouter).show(ui);
        let response = out.response.response.accessible_name(name);
        let picked = out.cursor_range.filter(|r| !r.is_empty()).map(|r| r.slice_str(job.text.as_str()).to_owned());
        response.context_menu(|ui| {
            if ui.add_enabled(picked.is_some(), egui::Button::new(tr("terminal-copy-selected"))).on_disabled_hover_text(tr("terminal-copy-select-first")).clicked() {
                ui.ctx().copy_text(picked.clone().unwrap_or_default());
                ui.close();
            }
            if ui.button(tr("terminal-copy")).clicked() {
                copy = true;
                ui.close();
            }
        });
        picked
    });
    // It follows until it is scrolled up, and again from the last line on.
    let most = (shown.content_size.y - shown.inner_rect.height()).max(0.0);
    let offset = shown.state.clamped_offset().y;
    let state = &mut app.terminal;
    let at_end = offset >= most - 1.0;
    let selecting = shown.inner.is_some() && ui.input(|i| i.pointer.primary_down());
    if state.follow && (offset < state.offset - 1.0 && !at_end || selecting) {
        state.follow = false;
    } else if !state.follow && at_end && offset > state.offset + 0.5 && !selecting {
        (state.follow, state.missed) = (true, 0);
    }
    if state.follow && !at_end {
        // Asked for by the button: the next frame goes there.
        state.jump = Some(most);
        ui.ctx().request_repaint();
    }
    state.offset = if state.follow { most } else { offset };
    if copy {
        copy_all(app, ui.ctx());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, MouseWheelUnit, Pos2, RawInput, Rect, Vec2};
    use serde_json::json;

    fn said(app: &App) -> Vec<(Level, String)> {
        app.terminal.lines().map(|l| (l.level, l.text.clone())).collect()
    }

    /// One frame as the window runs it: build, watch, draw, settle.
    fn frame(app: &mut App, ctx: &egui::Context, time: f64, events: Vec<Event>) {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))), time: Some(time), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            app.build_and_check();
            tick(app, ui.ctx());
            crate::dock::cards(app, ui, Place::Bottom);
            crate::ui::toasts(app, ui);
            let ctx = ui.ctx().clone();
            app.end_frame(&ctx);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn what_happens_to_the_design_is_written_down() {
        let (mut app, ctx) = crate::command::tests::app("terminal-design");
        frame(&mut app, &ctx, 0.0, vec![]);
        app.run_command("add_box", json!({"width": 40, "depth": 30, "height": 20, "name": "tray"})).unwrap();
        frame(&mut app, &ctx, 0.1, vec![]);
        app.undo();
        let all = said(&app);
        let has = |level: Level, text: &str| all.iter().any(|(l, t)| *l == level && t.contains(text));
        assert!(has(Level::Detail, "add_box {"), "{all:?}");
        assert!(has(Level::Info, "Added tray, 40 × 30 × 20 mm"), "{all:?}");
        assert!(has(Level::Detail, "Built tray in "), "{all:?}");
        assert!(has(Level::Info, "Undo: Removed tray"), "{all:?}");
        // All of it goes into a file, whatever is shown.
        app.settings.terminal = Show::ALL[Show::ALL.len() - 1].0;
        let file = whole(&app);
        assert_eq!(file.lines().count(), all.iter().map(|l| l.1.lines().count()).sum::<usize>());
        assert!(file.contains("Undo: Removed tray"), "{file}");
        // What fails is an error, and does not cover the views: the terminal is there.
        app.fail("It broke.");
        frame(&mut app, &ctx, 0.2, vec![]);
        frame(&mut app, &ctx, 0.3, vec![]);
        assert_eq!(said(&app).last(), Some(&(Level::Error, "It broke.".to_owned())));
        assert!(app.toasts.is_empty());
        assert_eq!(app.terminal.unread, 0);
        // Put away, the messages come over the views again, and are counted.
        toggle(&mut app);
        for i in 0..3 {
            frame(&mut app, &ctx, 0.4 + 0.1 * f64::from(i), vec![]);
        }
        app.fail("Again.");
        frame(&mut app, &ctx, 0.8, vec![]);
        assert_eq!((app.toasts.len(), app.terminal.unread), (1, 1));
        toggle(&mut app);
        assert!(is_open(&app));
    }

    #[test]
    fn overlaps_are_said_once_and_when_they_are_over() {
        let (mut app, ctx) = crate::command::tests::app("terminal-overlap");
        for (name, x) in [("a", 0), ("b", 5)] {
            app.run_command("add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [x, 0, 0], "name": name})).unwrap();
        }
        for i in 0..5 {
            frame(&mut app, &ctx, f64::from(i), vec![]);
        }
        let count = |app: &App, text: &str| said(app).iter().filter(|(_, t)| t.contains(text)).count();
        assert_eq!(count(&app, "a and b overlap by 500.00 mm³"), 1, "{:?}", said(&app));
        app.doc.parts[1].transform.pos[0] = 50.0;
        frame(&mut app, &ctx, 6.0, vec![]);
        frame(&mut app, &ctx, 7.0, vec![]);
        assert_eq!(count(&app, "no longer overlap"), 1);
    }

    #[test]
    fn a_motion_says_where_parts_first_meet_and_sums_up_at_the_end() {
        let (mut app, ctx) = crate::command::tests::app("terminal-motion");
        // An arm that sweeps over a post, twice in two turns.
        app.run_command("add_box", json!({"width": 60, "depth": 4, "height": 4, "position": [30, 0, 0], "name": "arm"})).unwrap();
        app.run_command("add_box", json!({"width": 6, "depth": 6, "height": 6, "position": [0, 45, 0], "name": "post"})).unwrap();
        let arm = app.doc.parts[0].id;
        app.play_joint = Some(app.doc.add_joint(arm, gp_kernel::scene::JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]));
        app.play_speed = 100.0;
        frame(&mut app, &ctx, 0.0, vec![]);
        app.playing = true;
        for i in 1..=72 {
            app.tick(0.1);
            frame(&mut app, &ctx, f64::from(i) * 0.1, vec![]);
        }
        app.playing = false;
        frame(&mut app, &ctx, 8.0, vec![]);
        frame(&mut app, &ctx, 8.1, vec![]);
        let all = said(&app);
        let hits: Vec<&String> = all.iter().filter(|(l, _)| *l == Level::Warning).map(|l| &l.1).collect();
        assert_eq!(hits.len(), 1, "{all:?}");
        assert!(hits[0].starts_with("arm runs into post at arm ") || hits[0].starts_with("post runs into arm at arm "), "{hits:?}");
        assert!(all.iter().any(|(_, t)| t.contains(": 2 times, first at ")), "{all:?}");
    }

    #[test]
    fn nothing_in_the_motion_panel_moves_when_parts_run_into_each_other() {
        let (mut app, ctx) = crate::command::tests::app("terminal-steady");
        for i in 0..4 {
            app.run_command("add_box", json!({"width": 10, "depth": 10, "height": 10, "position": [i * 30, 0, 0]})).unwrap();
        }
        let id = app.doc.parts[0].id;
        app.doc.add_joint(id, gp_kernel::scene::JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]);
        let height = |app: &mut App| {
            let mut height = 0.0;
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                app.build_and_check();
                height = ui.scope(|ui| crate::panels::motion(app, ui)).response.rect.height();
            });
            out.textures_delta.clear();
            (height, app.scene.clashes.len())
        };
        let (free, none) = height(&mut app);
        for p in &mut app.doc.parts {
            p.transform.pos = [0.0; 3];
        }
        let (hit, many) = height(&mut app);
        assert_eq!((none, many), (0, 6));
        assert_eq!(free, hit);
    }

    #[test]
    fn scrolling_up_stops_it_and_the_last_line_starts_it_again() {
        let (mut app, ctx) = crate::command::tests::app("terminal-scroll");
        let mut time = 0.0;
        let mut step = |app: &mut App, events: Vec<Event>| {
            time += 0.05;
            frame(app, &ctx, time, events);
        };
        for i in 0..200 {
            app.log(Level::Info, "log-window", format!("line {i}"));
        }
        for _ in 0..4 {
            step(&mut app, vec![]);
        }
        assert!(app.terminal.follow && app.terminal.offset > 100.0);
        let at_end = app.terminal.offset;
        let over = Event::PointerMoved(Pos2::new(400.0, 740.0));
        let wheel = |lines: f32| Event::MouseWheel { unit: MouseWheelUnit::Line, delta: Vec2::new(0.0, lines), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE };
        step(&mut app, vec![over.clone()]);
        step(&mut app, vec![over.clone(), wheel(2.0)]);
        for _ in 0..12 {
            step(&mut app, vec![]);
        }
        assert!(!app.terminal.follow, "a small step up is enough");
        let rest = app.terminal.offset;
        assert!(rest < at_end);
        // New lines do not move what is being read.
        for i in 0..30 {
            app.log(Level::Info, "log-window", format!("more {i}"));
        }
        for _ in 0..4 {
            step(&mut app, vec![]);
        }
        assert_eq!((app.terminal.offset, app.terminal.missed), (rest, 30));
        // Down to the last line: it follows again, new lines included.
        step(&mut app, vec![wheel(-200.0)]);
        for _ in 0..20 {
            step(&mut app, vec![]);
        }
        assert!(app.terminal.follow, "{} of {at_end}", app.terminal.offset);
        app.log(Level::Info, "log-window", "last");
        for _ in 0..4 {
            step(&mut app, vec![]);
        }
        assert!(app.terminal.follow && app.terminal.offset > at_end);
        // The button does the same without moving.
        app.terminal.follow = false;
        app.log(Level::Info, "log-window", "while it stands");
        for _ in 0..4 {
            step(&mut app, vec![]);
        }
        assert!(!app.terminal.follow);
        app.terminal.follow = true;
        for _ in 0..4 {
            step(&mut app, vec![]);
        }
        assert!(app.terminal.follow && app.terminal.offset > rest);
    }

    #[test]
    fn all_that_is_shown_can_be_copied() {
        let (mut app, _) = crate::command::tests::app("terminal-copy");
        app.log(Level::Detail, "log-command", "add_box {}");
        app.log(Level::Warning, "log-motion", "a and b\nmeet");
        app.log(Level::Warning, "log-motion", "a and b\nmeet");
        let all = text(&mut app);
        assert_eq!(all.lines().count(), 3, "{all}");
        assert!(all.contains("Command: add_box {}") && all.contains("Motion: a and b\n") && all.ends_with("meet  (×2)"), "{all}");
        app.settings.terminal = Show::Problems;
        assert!(!text(&mut app).contains("add_box"));
        app.settings.terminal = Show::Everything;
        app.terminal.find = "ADD".into();
        assert_eq!(text(&mut app).lines().count(), 1);
        app.terminal.clear();
        assert!(text(&mut app).is_empty());
    }

    #[test]
    fn old_lines_go_first() {
        let mut state = State::default();
        for i in 0..KEPT + 10 {
            state.add(Level::Info, "log-window", i.to_string());
        }
        assert!(state.lines.len() <= KEPT);
        assert_eq!(state.lines.back().map(|l| l.text.clone()), Some((KEPT + 9).to_string()));
    }

    #[test]
    fn the_clock_is_a_time_of_day() {
        let now = clock();
        assert!(now.len() == 8 && now[..2].parse::<u32>().unwrap() < 24, "{now}");
        assert_eq!(ahead() % 15, 0);
    }
}
