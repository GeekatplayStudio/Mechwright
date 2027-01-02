//! The Print panel and its button: will this print, what is wrong, how to
//! put it right, and on to the slicer.
//!
//! Two checks are quick and run at once after every change; the others run
//! on a thread of their own. The button says "Ready to print" only when all
//! of them have looked at the design exactly as it is now.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{self, RichText, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::gear_train;
use gp_kernel::fits::{Conditions, Fit, Kind, State as FitState};
use gp_kernel::glam::DVec3;
use gp_kernel::scene::{Document, Id, Part};
use gp_kernel::shape::Fill;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::{App, Mode};
use crate::dock::{Module, Place};
use crate::fonts::SystemFonts;
use crate::i18n::{tr, trf};

/// How long the design rests before the slow checks start: with the panel
/// open somebody is waiting for them, otherwise they stay out of the way.
const REST_OPEN: f64 = 0.3;
const REST_CLOSED: f64 = 3.0;

/// Build sizes of common printers, mm, and whose they are, from the makers'
/// pages. All of them come with a 0.4 nozzle. Of printers with two nozzles
/// it is the size that one of them reaches: the larger figure in the
/// adverts is what both reach together.
const PRINTERS: [([f64; 3], &str); 18] = [
    ([256.0, 256.0, 256.0], "Bambu Lab X1, P1, P2S, A1 · Elegoo Centauri Carbon"),
    ([256.0, 256.0, 260.0], "Bambu Lab P3C"),
    ([220.0, 220.0, 250.0], "Creality K1, K1C · Ender-3, Ender-3 V3"),
    ([180.0, 180.0, 180.0], "Bambu Lab A1 mini · Prusa MINI+"),
    ([325.0, 320.0, 325.0], "Bambu Lab H2D"),
    ([340.0, 320.0, 340.0], "Bambu Lab H2S"),
    ([250.0, 210.0, 220.0], "Prusa MK4, MK4S"),
    ([250.0, 210.0, 210.0], "Prusa MK3"),
    ([250.0, 220.0, 270.0], "Prusa CORE One"),
    ([300.0, 300.0, 330.0], "Prusa CORE One L · Creality Ender-3 V3 Plus"),
    ([360.0, 360.0, 360.0], "Prusa XL"),
    ([300.0, 300.0, 300.0], "Creality K1 Max"),
    ([350.0, 350.0, 350.0], "Creality K2 Plus"),
    ([300.0, 300.0, 400.0], "Creality CR-10"),
    ([225.0, 225.0, 265.0], "Elegoo Neptune 4"),
    ([320.0, 320.0, 385.0], "Elegoo Neptune 4 Plus"),
    ([420.0, 420.0, 480.0], "Elegoo Neptune 4 Max"),
    ([250.0, 250.0, 260.0], "Anycubic Kobra 3"),
];

const NOZZLES: [f64; 4] = [0.2, 0.4, 0.6, 0.8];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Width, depth and height the printer can build, mm.
    pub size: [f64; 3],
    pub nozzle: f64,
    /// Layer height, mm, and the material of parts that have none of their
    /// own: with the nozzle they decide how much room a fit needs.
    pub layer: f64,
    pub material: String,
    /// Own correction of every fit, mm per side, from the test piece.
    pub correction: f64,
    /// What the test prints said about each material, by its id.
    pub measured: std::collections::BTreeMap<String, gp_kernel::materials::Measured>,
    /// Thinnest wall and smallest gap, mm; 0 takes them from the nozzle.
    pub wall: f64,
    pub gap: f64,
    /// The slicer opened last, by name.
    pub slicer: String,
    /// Parts in several colours are laid out with a corner of the plate
    /// free for the purge tower.
    pub tower: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { size: PRINTERS[0].0, nozzle: 0.4, layer: 0.2, material: "pla".into(), correction: 0.0, measured: Default::default(), wall: 0.0, gap: 0.0, slicer: String::new(), tower: true }
    }
}

impl Settings {
    /// What the kernel turns kinds of fit into gaps with. A settings file
    /// may hold anything; what cannot be is left at the usual.
    pub fn conditions(&self) -> Conditions {
        let c = Conditions { nozzle: self.nozzle, layer: self.layer, material: self.material.clone(), correction: self.correction };
        if c.validate().is_ok() { c } else { Conditions::default() }
    }

    /// Two lines side by side: anything thinner comes out weak or not at all.
    fn thinnest(&self) -> f64 {
        if self.wall > 0.0 {
            return self.wall;
        }
        // Whole hundredths, so that 0.6 does not become 1.2000000000000002.
        (self.nozzle * 200.0).round() / 100.0
    }

    /// Anything closer together than this is printed as one.
    fn smallest_gap(&self) -> f64 {
        if self.gap > 0.0 { self.gap } else { (self.nozzle * 75.0).round() / 100.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Solid,
    Fits,
    Air,
    Walls,
    Room,
    /// The gaps are those this printer and material need.
    Suits,
    /// Nothing runs into anything else on its way.
    Motion,
}

/// What stops a print comes first, then what stops the thing from working.
const CHECKS: [Check; 7] = [Check::Solid, Check::Fits, Check::Motion, Check::Room, Check::Air, Check::Walls, Check::Suits];

impl Check {
    fn passed(self) -> &'static str {
        match self {
            Check::Solid => "print-ok-solid",
            Check::Fits => "print-ok-fits",
            Check::Air => "print-ok-air",
            Check::Walls => "print-ok-walls",
            Check::Room => "print-ok-room",
            Check::Suits => "print-ok-suits",
            Check::Motion => "print-ok-motion",
        }
    }

    fn found(self) -> &'static str {
        match self {
            Check::Solid => "print-bad-solid",
            Check::Fits => "print-bad-fits",
            Check::Air => "print-bad-air",
            Check::Walls => "print-bad-walls",
            Check::Room => "print-bad-room",
            Check::Suits => "print-bad-suits",
            Check::Motion => "print-bad-motion",
        }
    }

    /// What accepting a problem of this kind is called.
    fn accept(self) -> &'static str {
        match self {
            Check::Solid => "print-accept-solid",
            Check::Fits => "print-accept-fits",
            Check::Air => "print-accept-air",
            Check::Walls => "print-accept-walls",
            Check::Room => "print-accept-room",
            Check::Suits => "print-accept-suits",
            Check::Motion => "print-accept-motion",
        }
    }

    /// The print fails, rather than comes out worse.
    fn fatal(self) -> bool {
        matches!(self, Check::Solid | Check::Fits)
    }

    /// Its place among the checks that run on a thread.
    fn slow(self) -> Option<usize> {
        match self {
            Check::Air => Some(0),
            Check::Walls => Some(1),
            Check::Room => Some(2),
            Check::Suits => Some(3),
            Check::Motion => Some(4),
            _ => None,
        }
    }
}

/// What exactly is wrong, where one check can find different things.
#[derive(Clone, Debug, PartialEq)]
enum Cause {
    Plain,
    /// It has no shape at all: nothing can be written for it.
    Unbuilt(String),
    /// One part is larger than the printer.
    TooBig,
    /// It would fit, but stands over the edge.
    OverEdge,
    /// All of it together is larger than the printer.
    TooMuch,
    /// A gap that this printer and material need another way.
    Gap(Box<Gap>),
    /// Two gears that run together: fine when printed apart, one piece when
    /// printed as they stand. Holds the gap printing in place needs.
    Teeth(f64),
    /// Two parts run into each other when this joint stands here.
    Hits { joint: Id, value: f64 },
    /// The check itself did not finish.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Gap {
    /// Its name for `apply_fits`.
    place: String,
    kind: Kind,
    fit: Fit,
    wanted: f64,
    typed: bool,
    adjustable: bool,
    changed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub check: Check,
    pub parts: Vec<Id>,
    cause: Cause,
    /// The measured size: places in mid-air, or mm.
    amount: f64,
    /// Grows as it gets worse. What was accepted counts again once worse.
    worse: f64,
    marks: Vec<DVec3>,
}

impl Problem {
    fn new(check: Check, parts: Vec<Id>, cause: Cause) -> Problem {
        Problem { check, parts, cause, amount: 0.0, worse: 0.0, marks: Vec::new() }
    }

    fn can_accept(&self) -> bool {
        !matches!(self.cause, Cause::Unbuilt(_) | Cause::Failed(_) | Cause::TooBig | Cause::OverEdge)
    }

    /// Which of several places of one part it is about.
    fn place(&self) -> &str {
        if let Cause::Gap(g) = &self.cause { &g.place } else { "" }
    }

    fn covered_by(&self, a: &Accepted) -> bool {
        a.check == self.check && a.parts == self.parts && a.place == self.place() && self.can_accept() && self.worse <= a.worse + 1e-6
    }
}

/// A problem the user has decided to print with.
#[derive(Clone, Debug, PartialEq)]
pub struct Accepted {
    check: Check,
    parts: Vec<Id>,
    place: String,
    worse: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Empty,
    Checking,
    ToFix { count: usize, fatal: bool },
    Ready,
}

/// Weight in grams, hours of printing and mm² of steep overhang.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Estimate {
    grams: f64,
    hours: f64,
}

/// How much of the design the check of the fits could look at.
#[derive(Clone, Debug, Default, PartialEq)]
struct FitsSeen {
    places: usize,
    /// Plain solids: nobody wrote down what gaps they have.
    plain: usize,
    /// Materials that shrink a lot: name, percent, scale in percent.
    shrinks: Vec<(String, f64, f64)>,
}

enum Answer {
    Seen(FitsSeen),
    Found(Check, Vec<Problem>),
    Steep(f64),
    Estimate(Estimate),
}

struct Job {
    answers: Receiver<Answer>,
    stop: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct State {
    /// The design and the printer the answers below are about.
    about: Option<(Document, Settings)>,
    /// The design is being changed right now, so the answers are old.
    stale: bool,
    since: f64,
    printed: usize,
    quick: Vec<Problem>,
    slow: [Option<Vec<Problem>>; 5],
    seen: FitsSeen,
    estimate: Option<Estimate>,
    steep: f64,
    job: Option<Job>,
    pub accepted: Vec<Accepted>,
    /// The rings in the views were put there by Show.
    marked: bool,
    /// The verdict that was last said to a screen reader.
    said: Option<Verdict>,
}

impl State {
    pub fn verdict(&self) -> Verdict {
        if self.about.is_none() || self.stale {
            return Verdict::Checking;
        }
        if self.printed == 0 {
            return Verdict::Empty;
        }
        let open: Vec<&Problem> = self.problems().filter(|p| !self.is_accepted(p)).collect();
        if !open.is_empty() {
            return Verdict::ToFix { count: open.len(), fatal: open.iter().any(|p| p.check.fatal()) };
        }
        if self.slow.iter().any(Option::is_none) { Verdict::Checking } else { Verdict::Ready }
    }

    fn problems(&self) -> impl Iterator<Item = &Problem> {
        self.quick.iter().chain(self.slow.iter().flatten().flatten())
    }

    fn is_accepted(&self, p: &Problem) -> bool {
        self.accepted.iter().any(|a| p.covered_by(a))
    }

    fn done(&self, check: Check) -> bool {
        check.slow().is_none_or(|i| self.slow[i].is_some())
    }

    /// Forget everything, as when another project comes on screen.
    pub fn forget(&mut self) {
        *self = State { accepted: std::mem::take(&mut self.accepted), ..State::default() };
    }
}

/// The parts that go to the printer. Boards are there to design around.
pub fn is_printed(part: &Part) -> bool {
    part.visible && part.shape.is_printed()
}

/// Called once a frame, after the parts are built: keep the answers up to
/// date with the design.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    let same = app.print.about.as_ref().is_some_and(|(doc, printer)| *printer == app.settings.print && *doc == app.doc);
    if !same {
        app.print.job = None;
        app.print.stale = true;
        let busy = ctx.input(|i| i.pointer.any_down()) || app.drag.is_some() || app.handle_drag.is_some() || app.playing;
        if busy {
            return;
        }
        if std::mem::take(&mut app.print.marked) {
            app.marks.clear();
        }
        let quick = quick_checks(app);
        let s = &mut app.print;
        *s = State {
            about: Some((app.doc.clone(), app.settings.print.clone())),
            since: now,
            printed: app.doc.parts.iter().filter(|p| is_printed(p)).count(),
            quick,
            accepted: std::mem::take(&mut s.accepted),
            said: s.said,
            ..State::default()
        };
    }
    app.print.stale = false;
    if app.print.printed == 0 {
        return;
    }
    if app.print.job.is_none() && app.print.slow.iter().any(Option::is_none) {
        let rest = app.print.since + if is_open(app) { REST_OPEN } else { REST_CLOSED } - now;
        if rest <= 0.0 {
            app.print.job = Some(start(app));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(rest));
        }
    }
    let s = &mut app.print;
    let Some(job) = &s.job else { return };
    let mut finished = false;
    loop {
        match job.answers.try_recv() {
            Ok(Answer::Found(check, list)) => s.slow[check.slow().unwrap_or(0)] = Some(list),
            Ok(Answer::Seen(seen)) => s.seen = seen,
            Ok(Answer::Steep(area)) => s.steep = area,
            Ok(Answer::Estimate(e)) => s.estimate = Some(e),
            Err(std::sync::mpsc::TryRecvError::Empty) => break,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                finished = true;
                break;
            }
        }
    }
    if finished {
        s.job = None;
        // A check that ended without an answer must not pass for a good one.
        for check in CHECKS {
            if let Some(slot) = check.slow().map(|i| &mut s.slow[i]) {
                slot.get_or_insert_with(|| vec![Problem::new(check, Vec::new(), Cause::Failed(String::new()))]);
            }
        }
        let open: Vec<Problem> = s.problems().filter(|p| !s.is_accepted(p)).cloned().collect();
        // For each check what it found, then where.
        let said = CHECKS.iter().filter_map(|check| {
            let mine: Vec<&Problem> = open.iter().filter(|p| p.check == *check).collect();
            let places: Vec<String> = mine.iter().map(|p| describe(app, p)).filter(|t| !t.is_empty()).collect();
            (!mine.is_empty()).then(|| std::iter::once(trf(check.found(), &[&mine.len()])).chain(places).collect::<Vec<_>>().join("\n"))
        });
        let said = said.collect();
        crate::terminal::checked(app, said);
    }
}

/// The checks that only look at what is already built.
fn quick_checks(app: &App) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut boxes: Vec<(Id, DVec3, DVec3)> = Vec::new();
    for part in app.doc.parts.iter().filter(|p| is_printed(p)) {
        let Some(built) = app.scene.built(part.id) else { continue };
        match built.error() {
            Some(e) => out.push(Problem::new(Check::Solid, vec![part.id], Cause::Unbuilt(e.clone()))),
            None if !built.report.is_printable() => out.push(Problem::new(Check::Solid, vec![part.id], Cause::Plain)),
            None => {}
        }
        if let Some((lo, hi)) = app.scene.bounds(&app.doc, Some(&[part.id])) {
            boxes.push((part.id, lo, hi));
        }
    }
    match app.doc.laid_on() {
        // Each plate for itself, as if it were the first.
        Some(plates) => {
            for plate in 0..plates.count as usize {
                let back = DVec3::X * plates.middle(plate);
                let own: Vec<(Id, DVec3, DVec3)> = boxes.iter().filter(|b| plates.at((b.1.x + b.2.x) / 2.0) == plate).map(|b| (b.0, b.1 - back, b.2 - back)).collect();
                out.extend(fits(&own, app.settings.print.size));
            }
        }
        None => out.extend(fits(&boxes, app.settings.print.size)),
    }
    out
}

/// Does it stand on the plate? A hundredth of a millimetre is not a problem.
fn fits(boxes: &[(Id, DVec3, DVec3)], printer: [f64; 3]) -> Vec<Problem> {
    const SLACK: f64 = 0.01;
    let size = DVec3::from_array(printer) + DVec3::splat(SLACK);
    let larger = |s: DVec3| {
        // A part may be turned a quarter on the plate.
        let straight = s.x <= size.x && s.y <= size.y;
        let turned = s.y <= size.x && s.x <= size.y;
        s.z > size.z || !(straight || turned)
    };
    let mut out: Vec<Problem> = boxes.iter().filter(|b| larger(b.2 - b.1)).map(|b| Problem::new(Check::Fits, vec![b.0], Cause::TooBig)).collect();
    if !out.is_empty() || boxes.is_empty() {
        return out;
    }
    let (lo, hi) = boxes.iter().fold((DVec3::MAX, DVec3::MIN), |(lo, hi), b| (lo.min(b.1), hi.max(b.2)));
    let whole = hi - lo;
    if whole.cmpgt(size).any() {
        let mut p = Problem::new(Check::Fits, boxes.iter().map(|b| b.0).collect(), Cause::TooMuch);
        p.worse = (whole - size).max_element();
        out.push(p);
        return out;
    }
    let half = size / 2.0;
    let over = |b: &&(Id, DVec3, DVec3)| b.1.x < -half.x || b.1.y < -half.y || b.2.x > half.x || b.2.y > half.y;
    let outside: Vec<Id> = boxes.iter().filter(over).map(|b| b.0).collect();
    if !outside.is_empty() {
        out.push(Problem::new(Check::Fits, outside, Cause::OverEdge));
    }
    out
}

/// Start the slow checks on a copy of the design.
fn start(app: &App) -> Job {
    let (tell, answers) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    // A part without a shape has been reported; the others can still be checked.
    let ids: Vec<Id> = app.doc.parts.iter().filter(|p| is_printed(p) && app.scene.built(p.id).is_some_and(|b| b.is_whole())).map(|p| p.id).collect();
    let (doc, printer, wake, halt) = (app.doc.clone(), app.settings.print.clone(), app.wake.clone(), stop.clone());
    std::thread::spawn(move || {
        let wake_up = || wake.request_repaint();
        slow_checks(doc, &printer, &ids, &halt, &|answer, tell: &Sender<Answer>| {
            let _ = tell.send(answer);
            wake_up();
        }, &tell);
        drop(tell);
        wake_up();
    });
    Job { answers, stop }
}

fn slow_checks(doc: Document, printer: &Settings, ids: &[Id], halt: &AtomicBool, say: &dyn Fn(Answer, &Sender<Answer>), to: &Sender<Answer>) {
    let bodies: Vec<(Id, Id, bool)> = ids.iter().map(|id| (*id, doc.body_of(*id).0, doc.body_of(*id).1)).collect();
    let meshed: Vec<(Id, Id)> = gear_train::pairs(&doc).iter().filter(|p| p.situation != gear_train::Situation::Shaft).map(|p| (p.driver, p.driven)).collect();
    let fonts = SystemFonts::scan();
    let names = fonts.names().map(str::to_owned).collect();
    let mut session = gp_kernel::api::Session::new(Box::new(fonts), names);
    session.doc = doc;
    session.printer = printer.conditions();
    let stopped = || halt.load(Ordering::Relaxed);
    if ids.is_empty() {
        for check in [Check::Air, Check::Walls, Check::Room, Check::Suits, Check::Motion] {
            say(Answer::Found(check, Vec::new()), to);
        }
        return;
    }
    let failed = |check, e: gp_kernel::KernelError| Answer::Found(check, vec![Problem::new(check, Vec::new(), Cause::Failed(e.to_string()))]);

    if let Ok(v) = session.call("parts_list", &json!({ "wall": printer.thinnest() })) {
        say(Answer::Estimate(Estimate { grams: v["total_weight_g"].as_f64().unwrap_or(0.0), hours: v["print_time_hours"].as_f64().unwrap_or(0.0) }), to);
    }
    if stopped() {
        return;
    }
    match session.call("check_overhangs", &json!({ "ids": ids })) {
        Ok(v) => {
            let rows = v["parts"].as_array().cloned().unwrap_or_default();
            say(Answer::Steep(rows.iter().filter_map(|r| r["overhang_area_mm2"].as_f64()).sum()), to);
            say(Answer::Found(Check::Air, rows.iter().filter_map(in_air).collect()), to);
        }
        Err(e) => say(failed(Check::Air, e), to),
    }
    if stopped() {
        return;
    }
    match session.call("check_clearance", &json!({ "ids": ids, "nozzle": printer.nozzle, "min_gap": printer.smallest_gap() })) {
        Ok(v) => say(Answer::Found(Check::Room, v["too_close"].as_array().into_iter().flatten().filter_map(|r| too_close(r, &bodies, &meshed, printer.smallest_gap())).collect()), to),
        Err(e) => say(failed(Check::Room, e), to),
    }
    match session.call("fit_report", &json!({ "ids": ids })) {
        Ok(v) => {
            let shrinks = v["shrinkage"].as_array().into_iter().flatten().filter_map(|m| {
                let name = gp_kernel::materials::find(m["material"].as_str()?)?.name.clone();
                Some((name, m["percent"].as_f64()?, m["scale_for_export"].as_f64()? * 100.0))
            });
            let count = |name: &str| v[name].as_array().map_or(0, Vec::len);
            say(Answer::Seen(FitsSeen { places: count("places"), plain: count("not_known"), shrinks: shrinks.collect() }), to);
            say(Answer::Found(Check::Suits, v["places"].as_array().into_iter().flatten().filter_map(unsuited).collect()), to);
        }
        Err(e) => say(failed(Check::Suits, e), to),
    }
    if stopped() {
        return;
    }
    match session.call("check_motion", &json!({})) {
        Ok(v) => say(Answer::Found(Check::Motion, v["collisions"].as_array().into_iter().flatten().filter_map(|r| runs_into(r, ids)).collect()), to),
        Err(e) => say(failed(Check::Motion, e), to),
    }
    if stopped() {
        return;
    }
    // One part at a time, so that a change does not wait for all of them.
    let mut thin = Vec::new();
    for id in ids {
        if stopped() {
            return;
        }
        match session.call("check_thin_walls", &json!({ "ids": [id], "min_wall": printer.thinnest() })) {
            Ok(v) => thin.extend(v["parts"].as_array().into_iter().flatten().map(|r| too_thin(*id, r, &v["spots"]))),
            Err(e) => {
                say(failed(Check::Walls, e), to);
                return;
            }
        }
    }
    say(Answer::Found(Check::Walls, thin), to);
}

fn point(v: &Value) -> Option<DVec3> {
    serde_json::from_value::<[f64; 3]>(v.clone()).ok().map(DVec3::from_array)
}

/// A row of the overhang check, when something in it has nothing under it.
fn in_air(row: &Value) -> Option<Problem> {
    let count = row["with_nothing_under"].as_u64().filter(|n| *n > 0)?;
    let mut p = Problem::new(Check::Air, vec![row["id"].as_u64()?], Cause::Plain);
    p.amount = count as f64;
    p.worse = p.amount;
    p.marks = row["starts"].as_array().into_iter().flatten().filter(|s| s.get("rests_on").is_none()).filter_map(|s| point(&s["at"])).collect();
    Some(p)
}

/// A row of the gap check that matters: parts that should move against each
/// other, or that nearly touch. Parts that touch and do not move are one
/// piece in several colours. Gears that run together are close on purpose.
fn too_close(row: &Value, bodies: &[(Id, Id, bool)], meshed: &[(Id, Id)], wanted: f64) -> Option<Problem> {
    let (a, b, gap) = (row["a"].as_u64()?, row["b"].as_u64()?, row["gap_mm"].as_f64()?);
    let body = |id: Id| bodies.iter().find(|x| x.0 == id).map_or((id, false), |x| (x.1, x.2));
    let ((body_a, moves_a), (body_b, moves_b)) = (body(a), body(b));
    let moving = body_a != body_b && (moves_a || moves_b);
    if !moving && gap <= 1e-6 || body_a == body_b {
        return None;
    }
    // Teeth that already run into each other are no matter of printing.
    let teeth = gap > 1e-6 && meshed.iter().any(|m| *m == (a, b) || *m == (b, a));
    if teeth && gap >= FREE_TEETH * wanted {
        return None;
    }
    let mut p = Problem::new(Check::Room, vec![a, b], if teeth { Cause::Teeth(wanted) } else { Cause::Plain });
    p.amount = gap;
    p.worse = -gap;
    Some(p)
}

/// A row of the motion check. What a latch or a stop holds until it is
/// drawn is as it should be.
fn runs_into(row: &Value, ids: &[Id]) -> Option<Problem> {
    let (a, b) = (row["a"].as_u64()?, row["b"].as_u64()?);
    if row.get("clears_when").is_some() || !ids.contains(&a) || !ids.contains(&b) {
        return None;
    }
    let mut p = Problem::new(Check::Motion, vec![a, b], Cause::Hits { joint: row["joint"].as_u64()?, value: row["at_value"].as_f64()? });
    p.amount = row["worst_overlap_mm3"].as_f64()?;
    p.worse = p.amount;
    p.marks = point(&row["at"]).into_iter().collect();
    Some(p)
}

/// Play is measured round the gear, but the teeth stand at a slant to that:
/// what is left between them is up to a tenth less.
const FREE_TEETH: f64 = 0.9;

/// Whether these teeth are large enough for the play that printing them
/// already meshed takes.
fn can_free(app: &App, ids: &[Id], wanted: f64) -> bool {
    ids.iter().all(|id| {
        app.doc.part(*id).is_some_and(|p| {
            let gp_kernel::shape::Shape::Gear(g) = &p.shape else { return false };
            let c = app.settings.print.conditions().for_part(p.material.as_deref());
            let gap = gp_kernel::fits::teeth_gap(Fit::PrintedInPlace, g.module, &c);
            gap * g.pressure_angle_deg.to_radians().cos() >= FREE_TEETH * wanted
        })
    })
}

/// A row of the fit report, when the gap does not suit.
fn unsuited(row: &Value) -> Option<Problem> {
    let state = row["state"].as_str()?;
    if state != FitState::Tight.id() && state != FitState::Roomy.id() {
        return None;
    }
    let (gap, wanted) = (row["gap_mm"].as_f64()?, row["wanted_mm"].as_f64()?);
    let what = row["what"].as_str()?;
    let about = Gap {
        place: row["place"].as_str()?.to_owned(),
        kind: Kind::ALL.into_iter().find(|k| k.id() == what)?,
        fit: Fit::parse(row["fit"].as_str()?).ok()?,
        wanted,
        typed: row["from"] == "typed",
        adjustable: row["adjustable"] == true,
        changed: row["why"].as_str().is_some_and(|w| w.contains("changed")),
    };
    let mut p = Problem::new(Check::Suits, serde_json::from_value(row["parts"].clone()).ok()?, Cause::Gap(Box::new(about)));
    p.amount = gap;
    p.worse = (gap - wanted).abs();
    Some(p)
}

fn too_thin(id: Id, row: &Value, spots: &Value) -> Problem {
    let mut p = Problem::new(Check::Walls, vec![id], Cause::Plain);
    p.amount = row["thinnest_mm"].as_f64().unwrap_or(0.0);
    p.worse = -p.amount;
    p.marks = spots.as_array().into_iter().flatten().filter_map(point).collect();
    p
}

// ---- what can be done about a problem ------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Do {
    Show(Problem),
    Accept(Problem),
    CountAgain(Problem),
    Drop(Vec<Id>),
    Thicken(Id),
    /// Move a joint to where its parts meet.
    Move(Problem, Id, f64),
    /// Set these gaps to what the printer needs.
    Adjust(Vec<String>),
    /// Give these gears the play of printing in place.
    FreeTeeth(Vec<Id>),
    LeaveOut(Vec<Id>),
    Centre,
    LayOut,
    Cut(Id),
}

fn act(app: &mut App, what: Do) {
    match what {
        Do::Show(p) => show(app, &p),
        Do::Accept(p) => {
            app.print.accepted.retain(|a| !(a.check == p.check && a.parts == p.parts && a.place == p.place()));
            app.print.accepted.push(Accepted { check: p.check, place: p.place().to_owned(), parts: p.parts, worse: p.worse });
        }
        Do::CountAgain(p) => app.print.accepted.retain(|a| !p.covered_by(a)),
        Do::Drop(ids) => put_down(app, &ids),
        Do::Thicken(id) => {
            let thinnest = app.settings.print.thinnest();
            if let Some(Fill::Shell { wall, .. }) = app.doc.part_mut(id).map(|p| &mut p.fill) {
                *wall = wall.max(thinnest);
            }
        }
        Do::Move(p, joint, value) => {
            app.doc.drive(joint, value);
            show(app, &p);
        }
        Do::Adjust(places) => {
            if let Some(done) = app.run_command("apply_fits", json!({ "places": places })) {
                let count = |name: &str| done[name].as_array().map_or(0, Vec::len);
                app.toast(trf("toast-fits-set", &[&count("changed")]), crate::app::ToastKind::Good);
            }
        }
        Do::LeaveOut(ids) => app.set_flag(crate::app::Flag::Hidden, Some(&ids), true),
        Do::FreeTeeth(ids) => {
            let places: Vec<String> = ids.iter().map(|id| format!("{id}:{}", Kind::Teeth.id())).collect();
            app.run_command("apply_fits", json!({ "places": places, "fit": Fit::PrintedInPlace.id() }));
        }
        Do::Centre => centre(app),
        Do::LayOut => {
            if let Some(done) = app.run_command("arrange_plate", plate(app)) {
                say_plates(app, &done);
                app.zoom_fit();
            }
        }
        Do::Cut(id) => crate::forms::open_with(app, "modify-split", &json!({ "part": id })),
    }
}

/// Go to the parts, select them and ring the places.
fn show(app: &mut App, p: &Problem) {
    if app.mode == Mode::Edit {
        app.toggle_mode();
    }
    app.selection = p.parts.clone();
    app.marks = p.marks.clone();
    app.print.marked = true;
    if let Some((lo, hi)) = app.scene.bounds(&app.doc, Some(&p.parts)) {
        for v in &mut app.views {
            v.fit(lo, hi);
        }
    }
}

/// Stand the parts at the height where the lowest of all stands. One that
/// would stand in another part goes beside them all instead.
fn put_down(app: &mut App, ids: &[Id]) {
    let printed: Vec<Id> = app.doc.parts.iter().filter(|p| is_printed(p)).map(|p| p.id).collect();
    let Some((lowest, _)) = app.scene.bounds(&app.doc, Some(&printed)) else { return };
    for id in ids {
        let Some((lo, hi)) = app.scene.bounds(&app.doc, Some(&[*id])) else { continue };
        let others: Vec<(DVec3, DVec3)> = printed.iter().filter(|o| *o != id).filter_map(|o| app.scene.bounds(&app.doc, Some(&[*o]))).collect();
        let taken = others.iter().any(|(l, h)| l.x < hi.x && h.x > lo.x && l.y < hi.y && h.y > lo.y);
        let edge = others.iter().map(|o| o.1.x).fold(f64::MIN, f64::max);
        let aside = if taken { edge + 5.0 - lo.x } else { 0.0 };
        shift(&mut app.doc, |p| p == *id, DVec3::new(aside, 0.0, lowest.z - lo.z));
    }
}

/// The side of the corner kept free for a purge tower, mm. More filaments,
/// or a very high print, need more.
const TOWER: f64 = 53.0;

/// The printer's plate, for the commands that lay parts out on it. A
/// finger's width stays free at the edges, if there is room for one, and a
/// corner for the purge tower if the print changes its filament.
pub fn plate(app: &App) -> Value {
    let [width, depth, _] = app.settings.print.size;
    let (mut finishes, mut height) = (Vec::new(), 0.0_f64);
    for p in app.doc.parts.iter().filter(|p| is_printed(p)) {
        for finish in gp_kernel::surfaces::finishes(p) {
            if !finishes.contains(&finish) {
                finishes.push(finish);
            }
        }
        height = height.max(app.scene.bounds(&app.doc, Some(&[p.id])).map_or(0.0, |(lo, hi)| hi.z - lo.z));
    }
    let tower = if finishes.len() > 1 && app.settings.print.tower { crate::slicing::tower::USUAL.corner(finishes.len(), height).max(TOWER).ceil().min(width.min(depth) / 2.0) } else { 0.0 };
    json!({ "plate_width": width, "plate_depth": depth, "plate_edge": (width.min(depth) / 10.0).min(5.0), "turn": true, "tower": tower })
}

/// Say on how many plates the parts are, if one was not enough.
pub fn say_plates(app: &mut App, done: &Value) {
    let count = done["plates"].as_u64().unwrap_or(1);
    if count > 1 {
        app.toast(trf("toast-plates", &[&count]), crate::app::ToastKind::Info);
    }
}

/// Pairs of materials that stand on one plate and need different
/// temperatures: their names and how warm each wants the bed.
fn temperatures(app: &App) -> Vec<(String, String, [[f64; 2]; 2])> {
    let plates = app.doc.laid_on();
    let mut on: Vec<(usize, &gp_kernel::materials::Material)> = Vec::new();
    for p in app.doc.parts.iter().filter(|p| is_printed(p)) {
        let Some(m) = gp_kernel::materials::find(p.material.as_deref().unwrap_or(&app.settings.print.material)) else { continue };
        let plate = plates.map_or(0, |plates| app.scene.bounds(&app.doc, Some(&[p.id])).map_or(0, |(lo, hi)| plates.at((lo.x + hi.x) / 2.0)));
        if !on.iter().any(|o| o.0 == plate && o.1.id == m.id) {
            on.push((plate, m));
        }
    }
    let mut out: Vec<(String, String, [[f64; 2]; 2])> = Vec::new();
    for (i, (plate, a)) in on.iter().enumerate() {
        for (_, b) in on[i + 1..].iter().filter(|o| o.0 == *plate) {
            if let Some(beds) = gp_kernel::materials::too_different(a, b)
                && !out.iter().any(|o| [&o.0, &o.1].into_iter().all(|n| *n == a.name || *n == b.name))
            {
                out.push((a.name.clone(), b.name.clone(), beds));
            }
        }
    }
    out
}

/// How many plates have something on them, counted from the first, and how
/// far apart they are.
pub fn plates_used(app: &App) -> (usize, f64) {
    let Some(plates) = app.doc.laid_on() else { return (1, 0.0) };
    let last = app.doc.parts.iter().filter(|p| is_printed(p)).filter_map(|p| app.scene.bounds(&app.doc, Some(&[p.id]))).map(|(lo, hi)| plates.at((lo.x + hi.x) / 2.0)).max();
    (last.unwrap_or(0) + 1, plates.step)
}

/// Lay what is selected, or everything that is printed and not locked,
/// side by side: in the middle of the plate, or beside the parts that stay.
pub fn arrange(app: &mut App) {
    let ids: Vec<Id> = if app.selection.is_empty() { app.doc.parts.iter().filter(|p| !p.locked && is_printed(p)).map(|p| p.id).collect() } else { app.selection.clone() };
    if ids.is_empty() {
        app.toast(tr("why-all-locked"), crate::app::ToastKind::Info);
        return;
    }
    let others: Vec<Id> = app.doc.parts.iter().filter(|p| is_printed(p) && !ids.contains(&p.id)).map(|p| p.id).collect();
    let mut args = plate(app);
    args["ids"] = json!(ids);
    if others.is_empty() {
        // All of them: on as many plates as it takes.
        if let Some(done) = app.run_command("arrange_plate", args) {
            say_plates(app, &done);
            app.zoom_fit();
        }
        return;
    }
    // Beside the others, on no plate of their own: as they are, in rows.
    for only in ["plate_depth", "turn", "tower"] {
        if let Some(a) = args.as_object_mut() {
            a.remove(only);
        }
    }
    if app.run_command("arrange_plate", args).is_none() {
        return;
    }
    let stay = app.scene.bounds(&app.doc, Some(&others));
    if let Some((lo, hi)) = app.scene.bounds(&app.doc, Some(&ids)) {
        let x = match stay {
            Some((_, end)) => end.x + 5.0 - lo.x,
            None => -(lo.x + hi.x) / 2.0,
        };
        shift(&mut app.doc, |id| ids.contains(&id), DVec3::new(x, -(lo.y + hi.y) / 2.0, 0.0));
    }
    app.zoom_fit();
}

/// Move the whole design so that what is printed stands in the middle.
fn centre(app: &mut App) {
    let printed: Vec<Id> = app.doc.parts.iter().filter(|p| is_printed(p)).map(|p| p.id).collect();
    if let Some(plates) = app.doc.laid_on() {
        for plate in 0..plates.count as usize {
            let own: Vec<Id> = printed.iter().copied().filter(|id| app.scene.bounds(&app.doc, Some(&[*id])).is_some_and(|(lo, hi)| plates.at((lo.x + hi.x) / 2.0) == plate)).collect();
            if let Some((lo, hi)) = app.scene.bounds(&app.doc, Some(&own)).filter(|_| !own.is_empty()) {
                let middle = (lo + hi) / 2.0;
                shift(&mut app.doc, |id| own.contains(&id), DVec3::new(plates.middle(plate) - middle.x, -middle.y, 0.0));
            }
        }
        return;
    }
    if let Some((lo, hi)) = app.scene.bounds(&app.doc, Some(&printed)) {
        let middle = (lo + hi) / 2.0;
        shift(&mut app.doc, |_| true, DVec3::new(-middle.x, -middle.y, 0.0));
    }
}

fn shift(doc: &mut Document, which: impl Fn(Id) -> bool, by: DVec3) {
    let moved = |v: [f64; 3]| (DVec3::from_array(v) + by).to_array();
    for p in doc.parts.iter_mut().filter(|p| which(p.id)) {
        p.transform.pos = moved(p.transform.pos);
    }
    for j in doc.joints.iter_mut().filter(|j| which(j.part)) {
        j.origin = moved(j.origin);
    }
}

// ---- the button ------------------------------------------------------------

pub fn is_open(app: &App) -> bool {
    if app.flow.step != crate::flow::Step::Print {
        return false;
    }
    let slot = app.settings.dock.slot(Module::Print);
    slot.place != Place::Hidden && !slot.collapsed && (app.settings.show_right_panel || !slot.place.docked())
}

pub fn open(app: &mut App) {
    crate::flow::go(app, crate::flow::Step::Print);
}

/// What is wrong with one part and not accepted, in words, and whether
/// it stops the print: for the mark in the parts list.
pub fn problem_of(app: &App, id: Id) -> Option<(String, bool)> {
    let p = problem_for(app, id)?;
    Some((describe(app, p), p.check.fatal()))
}

/// Open the Print panel and go to the part's problem.
pub fn show_problem(app: &mut App, id: Id) {
    let Some(p) = problem_for(app, id).cloned() else { return };
    open(app);
    show(app, &p);
}

/// The worst thing the checks found about one part.
fn problem_for(app: &App, id: Id) -> Option<&Problem> {
    let open = |p: &&Problem| p.parts.contains(&id) && !app.print.is_accepted(p);
    app.print.problems().filter(open).find(|p| p.check.fatal()).or_else(|| app.print.problems().find(open))
}

/// The button is a step, so it says print whatever the checks say.
fn step_words(verdict: Verdict, words: String) -> String {
    match verdict {
        Verdict::Checking | Verdict::ToFix { .. } => format!("{} · {}", tr("flow-print"), words.to_lowercase()),
        _ => words,
    }
}

/// How wide the button is: as wide for one verdict as for another.
pub fn button_width(app: &App, ui: &Ui) -> f32 {
    let font = app.skin.font(app.skin.text_size);
    let wide = |words: String| ui.painter().layout_no_wrap(format!("{}  {words}", icon::PRINTER), font.clone(), app.skin.text).size().x;
    let most = [tr("print-empty"), step_words(Verdict::Checking, tr("print-checking")), step_words(Verdict::ToFix { count: 88, fatal: true }, trf("print-to-fix", &[&88])), tr("print-ready")].map(wide).into_iter().fold(0.0, f32::max);
    most + 2.0 * crate::flow::PAD
}

/// The colour, sign and words of a state. No sign while it is checking.
fn looks(app: &App, verdict: Verdict) -> (egui::Color32, &'static str, String) {
    let skin = &app.skin;
    match verdict {
        Verdict::Empty => (skin.muted, icon::PRINTER, tr("print-empty")),
        Verdict::Checking => (skin.muted, "", tr("print-checking")),
        Verdict::ToFix { count, fatal: true } => (skin.danger, icon::X_CIRCLE, trf("print-to-fix", &[&count])),
        Verdict::ToFix { count, fatal: false } => (skin.warning, icon::WARNING, trf("print-to-fix", &[&count])),
        Verdict::Ready => (skin.success, icon::CHECK_CIRCLE, tr("print-ready")),
    }
}

/// The Print button, which is the last of the steps at the top.
pub fn button(app: &mut App, ui: &mut Ui) {
    let verdict = app.print.verdict();
    let (color, glyph, words) = looks(app, verdict);
    let shown = is_open(app);
    let checking = verdict == Verdict::Checking;
    // When the checks come to another verdict, it is also said.
    if !checking && app.print.said != Some(verdict) {
        if app.print.said.is_some() {
            crate::access::say(app, words.clone());
        }
        app.print.said = Some(verdict);
    }
    let words = step_words(verdict, words);
    // Room is kept for the turning sign.
    let sign = if checking { "      " } else { glyph };
    let text = RichText::new(format!("{sign}  {words}")).color(color);
    let mut look = egui::Button::new(text).min_size(Vec2::new(button_width(app, ui), ui.spacing().interact_size.y.max(app.skin.sized(24.0))));
    if shown {
        look = look.fill(app.skin.tint());
    }
    let response = ui.add(look);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, shown, words.clone()));
    let response = response.on_hover_text(crate::flow::hint(app, ui, crate::flow::Step::Print, &tr("flow-print")));
    crate::start::note(ui.ctx(), "flow-print", response.rect);
    if shown {
        crate::flow::underline(ui, response.rect, &app.skin);
    }
    if checking {
        let size = app.skin.sized(12.0);
        // Before the words, wherever the button puts them.
        let width = ui.painter().layout_no_wrap(format!("{sign}  {words}"), app.skin.font(app.skin.text_size), color).size().x;
        let at = egui::pos2(response.rect.center().x - width / 2.0 + size / 2.0, response.rect.center().y);
        egui::Spinner::new().color(color).paint_at(ui, egui::Rect::from_center_size(at, Vec2::splat(size)));
    }
    if response.clicked() {
        open(app);
    }
}

/// What was found about the parts as they move, for the second step.
pub fn found(app: &mut App, ui: &mut Ui) {
    let mut todo = Vec::new();
    for check in [Check::Motion, Check::Room, Check::Suits] {
        check_row(app, ui, check, &mut todo);
    }
    for what in todo {
        act(app, what);
    }
}

// ---- the panel -------------------------------------------------------------

fn size_text(s: [f64; 3]) -> String {
    format!("{} × {} × {}", s[0], s[1], s[2])
}

/// The limits of the checks, for Settings.
pub fn limit_fields(app: &mut App, ui: &mut Ui) {
    let p = &mut app.settings.print;
    let (wall, gap) = (p.thinnest(), p.smallest_gap());
    egui::Grid::new("print-limits").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
        for (name, value, now) in [("print-min-wall", &mut p.wall, wall), ("print-min-gap", &mut p.gap, gap)] {
            ui.label(tr(name)).on_hover_text(tr("print-limit-hint"));
            ui.horizontal(|ui| {
                let mut shown = now;
                if ui.add(crate::number::mm(&mut shown).speed(0.01).range(0.05..=10.0).max_decimals(2).suffix(crate::i18n::units(" mm"))).changed() {
                    *value = shown;
                }
                if *value > 0.0 {
                    if ui.button(tr("print-from-nozzle")).clicked() {
                        *value = 0.0;
                    }
                } else {
                    ui.label(egui::RichText::new(tr("print-is-from-nozzle")).weak());
                }
            });
            ui.end_row();
        }
    });
}

pub fn printer_fields(app: &mut App, ui: &mut Ui) {
    let muted = app.skin.muted;
    let p = &mut app.settings.print;
    egui::Grid::new("print-printer").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label(RichText::new(tr("print-printer")).color(muted)).on_hover_text(tr("print-printer-hint"));
        let list = egui::ComboBox::from_id_salt("print-size").width(ui.available_width().min(210.0)).selected_text(size_text(p.size)).show_ui(ui, |ui| {
            for (size, whose) in PRINTERS {
                let name = if whose.is_empty() { size_text(size) } else { format!("{}   {whose}", size_text(size)) };
                ui.selectable_value(&mut p.size, size, name);
            }
        });
        crate::start::seen(list.response, "printer-size");
        ui.end_row();
        ui.label(RichText::new(tr("print-other-size")).color(muted));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (v, side) in p.size.iter_mut().zip(["label-width", "label-depth", "label-height"]) {
                ui.add(crate::number::mm(v).speed(1.0).range(20.0..=2000.0).max_decimals(1)).accessible_name(tr(side));
            }
        });
        ui.end_row();
        ui.label(RichText::new(tr("print-nozzle")).color(muted)).on_hover_text(tr("print-nozzle-hint"));
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for n in NOZZLES {
                ui.selectable_value(&mut p.nozzle, n, n.to_string());
            }
        });
        crate::start::seen(row.response, "printer-nozzle");
        ui.end_row();
        ui.label(RichText::new(tr("form-material")).color(muted)).on_hover_text(tr("print-material-hint"));
        let name = gp_kernel::materials::find(&p.material).map_or(p.material.as_str(), |m| m.name.as_str()).to_owned();
        egui::ComboBox::from_id_salt("print-material").width(ui.available_width().min(210.0)).truncate().selected_text(name).show_ui(ui, |ui| {
            for m in gp_kernel::materials::library() {
                ui.selectable_value(&mut p.material, m.id.clone(), m.name.as_str());
            }
        });
        ui.end_row();
        ui.label(RichText::new(tr("print-layer")).color(muted)).on_hover_text(tr("print-layer-hint"));
        ui.add(crate::number::mm(&mut p.layer).speed(0.01).range(0.04..=1.0).max_decimals(2).suffix(crate::i18n::units(" mm")));
        ui.end_row();
        ui.label(RichText::new(tr("print-tower")).color(muted)).on_hover_text(tr("print-tower-hint"));
        crate::ui::checkbox(ui, &mut p.tower, tr("print-tower-room")).on_hover_text(tr("print-tower-hint"));
        ui.end_row();
    });
}

/// The own correction of the fits, and the test piece it comes from.
pub fn correction_fields(app: &mut App, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label(crate::fonts::strong(tr("fit-correction-heading"), app.skin.text_size));
        crate::ui::help_button(ui, "the-fit-test-piece", &tr("fit-correction-heading"));
    });
    ui.add(egui::Label::new(RichText::new(tr("fit-correction-how")).weak()).wrap());
    ui.add_space(4.0);
    let p = &mut app.settings.print;
    let plain = Conditions { correction: 0.0, ..p.conditions() };
    egui::Grid::new("print-correction").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
        ui.label(tr("fit-smallest-free")).on_hover_text(tr("fit-smallest-free-hint"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for g in gp_kernel::fits::TEST_GAPS {
                let to = gp_kernel::fits::correction_from(g, &plain);
                let on = (p.correction - to).abs() < 1e-6;
                if ui.selectable_label(on, format!("{:.0}", g * 100.0)).on_hover_text(crate::measure!("{g:.2} mm")).clicked() {
                    p.correction = to;
                }
            }
        });
        ui.end_row();
        ui.label(tr("fit-correction")).on_hover_text(tr("fit-correction-hint"));
        ui.horizontal(|ui| {
            ui.add(crate::number::mm(&mut p.correction).speed(0.005).range(-0.3..=0.5).max_decimals(3).suffix(crate::i18n::units(" mm")));
            if p.correction != 0.0 && ui.button(tr("fit-correction-none")).clicked() {
                p.correction = 0.0;
            }
        });
        ui.end_row();
    });
    if ui.button(tr("fit-test-add")).clicked() {
        app.settings_form.open = false;
        crate::forms::open(app, "add-fit-test");
    }
}

fn names(app: &App, ids: &[Id]) -> String {
    let all: Vec<&str> = ids.iter().filter_map(|id| app.doc.part(*id)).map(|p| p.name.as_str()).collect();
    match all.len() {
        0..=3 => all.join(", "),
        n => trf("print-names-more", &[&all[..2].join(", "), &(n - 2)]),
    }
}

/// A measured size as it is shown: two decimals at most.
fn hundredths(mm: f64) -> f64 {
    (mm * 100.0).round() / 100.0
}

/// One problem in a line: what it is about, and how bad.
fn describe(app: &App, p: &Problem) -> String {
    if let Cause::Teeth(wanted) = p.cause {
        let name = |i: usize| p.parts.get(i).map_or(String::new(), |id| names(app, &[*id]));
        return trf("print-gears-apart-hint", &[&name(0), &name(1), &hundredths(p.amount), &hundredths(wanted)]);
    }
    let who = names(app, &p.parts);
    let what = match (&p.cause, p.check) {
        (Cause::Unbuilt(e) | Cause::Failed(e), _) => crate::messages::said(e),
        (Cause::Gap(g), _) => {
            let place = crate::fit_fields::place_name(g.kind);
            let key = if g.typed { "print-gap-typed" } else { "print-gap-other" };
            trf(key, &[&place, &crate::fit_fields::mm(p.amount), &crate::fit_fields::name(g.fit), &crate::fit_fields::mm(g.wanted)])
        }
        (Cause::Hits { joint, value }, _) => {
            let j = app.doc.joints.iter().find(|j| j.id == *joint);
            let turns = j.is_none_or(|j| j.kind != gp_kernel::scene::JointKind::Slider);
            let whose = j.map_or(String::new(), |j| names(app, &[j.part]));
            trf("print-runs-into", &[&whose, &crate::measure!("{:.0}{}", value, if turns { "°" } else { " mm" })])
        }
        (Cause::TooBig, _) => tr("print-too-big"),
        (Cause::OverEdge, _) => tr("print-over-edge"),
        (Cause::TooMuch, _) => tr("print-too-much"),
        (_, Check::Air) => trf("print-places", &[&p.amount]),
        (_, Check::Walls) => trf("print-thinnest", &[&hundredths(p.amount)]),
        (_, Check::Room) if p.amount <= 1e-6 => tr("print-touching"),
        (_, Check::Room) => trf("print-gap", &[&hundredths(p.amount)]),
        _ => String::new(),
    };
    match (who.is_empty(), what.is_empty()) {
        (true, _) => what,
        (_, true) => who,
        _ => format!("{who}: {what}"),
    }
}

/// The buttons under a problem: go there, put it right, accept it.
fn ways_out(app: &App, p: &Problem) -> Vec<(String, Do, bool)> {
    let mut out: Vec<(String, Do, bool)> = Vec::new();
    // The last says whether it changes parts, which a lock forbids.
    if !p.parts.is_empty() {
        out.push((tr("print-show"), Do::Show(p.clone()), false));
    }
    match (&p.cause, p.check) {
        (Cause::Unbuilt(_), _) | (Cause::Plain, Check::Solid) => out.push((tr("print-leave-out"), Do::LeaveOut(p.parts.clone()), false)),
        (Cause::Gap(g), _) if g.adjustable => out.push((trf("print-adjust", &[&crate::fit_fields::mm(g.wanted)]), Do::Adjust(vec![g.place.clone()]), true)),
        (Cause::Teeth(wanted), _) if can_free(app, &p.parts, *wanted) => out.push((tr("print-gears-room"), Do::FreeTeeth(p.parts.clone()), true)),
        (Cause::Hits { joint, value }, _) => out.push((tr("print-go-there"), Do::Move(p.clone(), *joint, *value), true)),
        (Cause::TooBig, _) => out.push((tr("print-cut"), Do::Cut(p.parts[0]), true)),
        (Cause::OverEdge, _) => out.push((tr("print-centre"), Do::Centre, true)),
        (Cause::TooMuch, _) => out.push((tr("print-lay-out"), Do::LayOut, true)),
        (Cause::Plain, Check::Air) => out.push((tr("print-put-down"), Do::Drop(p.parts.clone()), true)),
        (Cause::Plain, Check::Walls) => {
            let thinnest = app.settings.print.thinnest();
            if app.doc.part(p.parts[0]).is_some_and(|part| matches!(part.fill, Fill::Shell { wall, .. } if wall < thinnest)) {
                out.push((trf("print-thicken", &[&thinnest]), Do::Thicken(p.parts[0]), true));
            }
        }
        _ => {}
    }
    if p.can_accept() {
        let accept = if matches!(p.cause, Cause::Teeth(_)) { "print-gears-accept" } else { p.check.accept() };
        out.push((tr(accept), Do::Accept(p.clone()), false));
    }
    out
}

/// Most problems of one kind that are listed before a "more" button.
const LISTED: usize = 5;

fn check_row(app: &App, ui: &mut Ui, check: Check, todo: &mut Vec<Do>) {
    let skin = &app.skin;
    let sign = |ui: &mut Ui, glyph: &str, color: egui::Color32, words: String, ink: egui::Color32| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(glyph).color(color).size(skin.sized(16.0)));
            ui.add(egui::Label::new(RichText::new(words).color(ink)).wrap());
        });
    };
    let passed = || if check == Check::Walls { trf(check.passed(), &[&app.settings.print.thinnest()]) } else { tr(check.passed()) };
    if app.print.stale || !app.print.done(check) {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(skin.sized(14.0)).color(skin.muted));
            ui.label(RichText::new(passed()).color(skin.muted));
        });
        return;
    }
    let (accepted, open): (Vec<&Problem>, Vec<&Problem>) = app.print.problems().filter(|p| p.check == check).partition(|p| app.print.is_accepted(p));
    // Gaps nobody wrote down cannot be called good.
    let plain = |ui: &mut Ui| {
        if check == Check::Suits && app.print.seen.plain > 0 {
            ui.indent("print-plain", |ui| ui.add(egui::Label::new(RichText::new(trf("print-fits-plain", &[&app.print.seen.plain])).color(skin.muted).small()).wrap()).on_hover_text(tr("print-fits-plain-hint")));
        }
    };
    if open.is_empty() && accepted.is_empty() {
        if check == Check::Suits && app.print.seen.places == 0 {
            sign(ui, icon::MINUS_CIRCLE, skin.muted, tr("print-no-fits"), skin.muted);
        } else if check == Check::Motion && app.doc.joints.is_empty() {
            sign(ui, icon::MINUS_CIRCLE, skin.muted, tr("print-no-motion"), skin.muted);
        } else {
            sign(ui, icon::CHECK_CIRCLE, skin.success, passed(), skin.text);
        }
        plain(ui);
        return;
    }
    let teeth = |list: &[&Problem]| list.iter().filter(|p| matches!(p.cause, Cause::Teeth(_))).count();
    // Gears that are close on purpose are not called joined together.
    let title = |list: &[&Problem]| {
        // Of one design that is too large there is one problem and many parts.
        let count = if check == Check::Fits { list.iter().map(|p| p.parts.len()).sum() } else { list.len() };
        match teeth(list) {
            0 => trf(check.found(), &[&count]),
            n if n == count => trf("print-gears-apart", &[&n]),
            n => format!("{}. {}", trf(check.found(), &[&(count - n)]), trf("print-gears-apart", &[&n])),
        }
    };
    if open.is_empty() {
        sign(ui, icon::CHECK, skin.muted, trf("print-accepted", &[&title(&accepted)]), skin.muted);
    } else if open.iter().any(|p| matches!(p.cause, Cause::Failed(_))) {
        sign(ui, icon::WARNING, skin.warning, trf("print-not-checked", &[&passed()]), skin.text);
    } else {
        let (glyph, color) = if check.fatal() { (icon::X_CIRCLE, skin.danger) } else if teeth(&open) == open.len() { (icon::INFO, skin.accent) } else { (icon::WARNING, skin.warning) };
        sign(ui, glyph, color, title(&open), skin.text);
    }
    let all = egui::Id::unique(("print-all", check as u8));
    let show_all = ui.data(|d| d.get_temp::<bool>(all)).unwrap_or(false);
    let total = open.len() + accepted.len();
    ui.indent(("print-list", check as u8), |ui| {
        if open.len() > 1 && open.iter().all(|p| p.can_accept()) {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("print-show-all")).clicked() {
                    let mut every = Problem::new(check, open.iter().flat_map(|p| p.parts.clone()).collect(), Cause::Plain);
                    every.parts.sort_unstable();
                    every.parts.dedup();
                    every.marks = open.iter().flat_map(|p| p.marks.clone()).take(400).collect();
                    todo.push(Do::Show(every));
                }
                // Typed numbers are left out here: each is asked for by itself.
                let set: Vec<&Problem> = open.iter().copied().filter(|p| matches!(&p.cause, Cause::Gap(g) if g.adjustable && !g.typed)).collect();
                if set.len() > 1 {
                    let locked = app.doc.parts.iter().any(|q| q.locked && set.iter().any(|p| p.parts.contains(&q.id)));
                    if ui.add_enabled(!locked, egui::Button::new(trf("print-adjust-all", &[&set.len()]))).on_disabled_hover_text(tr("why-locked")).clicked() {
                        todo.push(Do::Adjust(set.iter().map(|p| p.place().to_owned()).collect()));
                    }
                }
                if ui.button(trf("print-accept-all", &[&tr(check.accept())])).clicked() {
                    todo.extend(open.iter().map(|p| Do::Accept((*p).clone())));
                }
            });
        }
        let marked = open.iter().map(|p| (*p, false)).chain(accepted.iter().map(|p| (*p, true)));
        for (p, done) in marked.take(if show_all { usize::MAX } else { LISTED }) {
            let ink = if done { skin.muted } else { skin.text };
            let said = describe(app, p);
            ui.add(egui::Label::new(RichText::new(&said).color(ink)).wrap());
            ui.horizontal_wrapped(|ui| {
                if done {
                    if ui.button(tr("print-show")).accessible_name(crate::access::of(&said, &tr("print-show"))).clicked() {
                        todo.push(Do::Show(p.clone()));
                    }
                    if ui.button(tr("print-count-again")).accessible_name(crate::access::of(&said, &tr("print-count-again"))).clicked() {
                        todo.push(Do::CountAgain(p.clone()));
                    }
                    return;
                }
                for (name, what, moves) in ways_out(app, p) {
                    let everything = matches!(what, Do::Centre | Do::LayOut);
                    let locked = moves && app.doc.parts.iter().any(|q| q.locked && (everything || p.parts.contains(&q.id)));
                    let whose = crate::access::of(&said, &name);
                    let button = ui.add_enabled(!locked, egui::Button::new(name)).accessible_name(whose).on_disabled_hover_text(tr("why-locked"));
                    let spot = match what {
                        Do::Accept(_) => "print-accept",
                        Do::Show(_) if check == Check::Air => "fix-show-air",
                        Do::Drop(_) => "fix-put-down",
                        Do::Thicken(_) => "fix-thicken",
                        Do::Centre => "fix-centre",
                        Do::Cut(_) => "fix-split",
                        _ => "fix-other",
                    };
                    let button = crate::start::seen(button, spot);
                    if button.clicked() {
                        todo.push(what);
                    }
                }
            });
            if let (Cause::Gap(g), false) = (&p.cause, done) {
                if !g.adjustable {
                    let why = tr(if g.changed { "fit-changed-since" } else { "fit-plain-solid" });
                    ui.add(egui::Label::new(RichText::new(why).color(skin.muted).small()).wrap());
                }
            }
            ui.add_space(2.0);
        }
        if total > LISTED {
            let name = if show_all { tr("print-fewer") } else { trf("print-more", &[&(total - LISTED)]) };
            if ui.add(egui::Button::new(RichText::new(name).color(skin.accent_2)).frame(false)).clicked() {
                ui.data_mut(|d| d.insert_temp(all, !show_all));
            }
        }
    });
    plain(ui);
}

/// "3 h 20 min", to ten minutes: the estimate is no better than that.
fn duration(hours: f64) -> String {
    let minutes = ((hours * 6.0).round() as u64).max(1) * 10;
    match (minutes / 60, minutes % 60) {
        (0, m) => trf("print-minutes", &[&m]),
        (h, 0) => trf("print-hours", &[&h]),
        (h, m) => trf("print-hours-minutes", &[&h, &m]),
    }
}

/// The slicer the main button opens: the last one used, or the first found.
fn slicer(app: &App) -> Option<usize> {
    let last = app.slicers.iter().position(|s| s.name == app.settings.print.slicer);
    last.or((!app.slicers.is_empty()).then_some(0))
}

pub fn panel(app: &mut App, ui: &mut Ui) {
    printer_fields(app, ui);
    ui.add_space(4.0);
    let skin = app.skin.clone();
    let verdict = app.print.verdict();
    if app.doc.parts.iter().all(|p| !is_printed(p)) {
        ui.label(RichText::new(tr(if app.doc.parts.is_empty() { "why-no-parts" } else { "print-all-hidden" })).color(skin.muted));
        return;
    }
    let (color, glyph, words) = looks(app, verdict);
    ui.horizontal(|ui| {
        if verdict == Verdict::Checking {
            ui.add(egui::Spinner::new().size(skin.sized(16.0)).color(color));
        } else {
            ui.label(RichText::new(glyph).color(color).size(skin.sized(18.0)));
        }
        ui.label(crate::fonts::strong(words, skin.sized(15.0)).color(color));
    });
    ui.add_space(4.0);
    // The way on stands above the checks, where a long list cannot push it out of sight.
    let fresh = !app.print.stale;
    let about = match app.print.estimate.filter(|_| fresh) {
        Some(e) => trf("print-estimate", &[&if e.grams < 10.0 { e.grams } else { e.grams.round() }, &duration(e.hours)]),
        None => tr("print-estimating"),
    };
    ui.label(RichText::new(about).color(skin.muted)).on_hover_text(tr("print-estimate-hint"));
    ui.add_space(4.0);
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        match slicer(app) {
            Some(index) => {
                let button = crate::start::seen(crate::ui::primary_button(ui, &skin, &trf("print-open-in", &[&app.slicers[index].name])), "slicer-open");
                if button.on_hover_text(tr("file-slicer-hint")).clicked() {
                    chosen = Some(index);
                }
                if app.slicers.len() > 1 {
                    ui.menu_button(icon::CARET_DOWN, |ui| {
                        for (i, s) in app.slicers.iter().enumerate() {
                            if ui.selectable_label(i == index, s.name).clicked() {
                                chosen = Some(i);
                                ui.close();
                            }
                        }
                    })
                    .response
                    .on_hover_text(tr("print-other-slicer"))
                    .accessible_name(tr("print-other-slicer"));
                }
            }
            None => {
                crate::start::seen(ui.add_enabled(false, egui::Button::new(tr("file-open-in-slicer"))), "slicer-open").on_disabled_hover_text(tr("file-slicer-none"));
            }
        }
        if ui.button(tr("file-export")).clicked() {
            crate::exporting::open(app);
        }
    });
    ui.add_space(8.0);
    let mut todo = Vec::new();
    for check in CHECKS {
        check_row(app, ui, check, &mut todo);
    }
    if fresh && app.print.steep >= 1.0 {
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::INFO).color(skin.muted).size(skin.sized(16.0)));
            ui.add(egui::Label::new(RichText::new(trf("print-steep", &[&app.print.steep.round()])).color(skin.muted)).wrap());
        });
    }
    for (a, b, beds) in temperatures(app) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::INFO).color(skin.muted).size(skin.sized(16.0)));
            let words = trf("print-temperatures", &[&a, &b, &beds[0][0], &beds[0][1], &beds[1][0], &beds[1][1]]);
            ui.add(egui::Label::new(RichText::new(words).color(skin.muted)).wrap()).on_hover_text(tr("print-temperatures-hint"));
        });
    }
    for (name, percent, scale) in app.print.seen.shrinks.iter().filter(|_| fresh) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::INFO).color(skin.muted).size(skin.sized(16.0)));
            let words = trf("print-shrinks", &[name, percent, &format!("{scale:.1}")]);
            ui.add(egui::Label::new(RichText::new(words).color(skin.muted)).wrap()).on_hover_text(tr("print-shrinks-hint"));
        });
    }
    if let Some(index) = chosen {
        app.open_in_slicer(index);
    }
    for what in todo {
        act(app, what);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> (App, egui::Context) {
        let dir = std::env::temp_dir().join(format!("mechwright-print-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = egui::Context::default();
        let settings = crate::app::Settings { language: "en".into(), autosave: false, ..Default::default() };
        (App::build(&ctx, false, dir, settings), ctx)
    }

    fn cube(app: &mut App, size: [f64; 3], at: [f64; 3]) -> Id {
        let before = app.doc.parts.len();
        app.run_command("add_box", json!({"width": size[0], "depth": size[1], "height": size[2], "position": at})).unwrap();
        app.doc.parts[before].id
    }

    /// One frame at a time given in seconds.
    fn frame(app: &mut App, ctx: &egui::Context, time: f64) {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))), time: Some(time), ..Default::default() };
        ctx.run_ui(input, |ui| {
            app.build_parts();
            tick(app, ui.ctx());
            button(app, ui);
            panel(app, ui);
        })
        .textures_delta
        .clear();
    }

    /// Frames until the checks have answered.
    fn settle(app: &mut App, ctx: &egui::Context, time: &mut f64) -> Verdict {
        for _ in 0..600 {
            *time += 1.0;
            frame(app, ctx, *time);
            if !app.print.stale && app.print.slow.iter().all(Option::is_some) && app.print.job.is_none() {
                return app.print.verdict();
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the checks did not finish");
    }

    fn only(app: &App) -> Problem {
        let all: Vec<&Problem> = app.print.problems().filter(|p| !app.print.is_accepted(p)).collect();
        assert_eq!(all.len(), 1, "{all:?}");
        all[0].clone()
    }

    #[test]
    fn it_is_ready_only_after_every_check_of_this_very_design() {
        let (mut app, ctx) = app("ready");
        frame(&mut app, &ctx, 1.0);
        assert_eq!(app.print.verdict(), Verdict::Empty);
        cube(&mut app, [20.0; 3], [0.0; 3]);
        // The change is not seen until the next frame, and then it is checked first.
        frame(&mut app, &ctx, 2.0);
        assert_eq!(app.print.verdict(), Verdict::Checking);
        assert!(app.print.job.is_none(), "the slow checks wait until the design rests");
        let mut t = 2.0;
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
        assert!(app.print.estimate.is_some_and(|e| e.grams > 0.5));
        // Any change takes the promise back at once.
        app.doc.parts[0].transform.pos[0] += 1.0;
        frame(&mut app, &ctx, t + 0.1);
        assert_eq!(app.print.verdict(), Verdict::Checking);
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
        // So does another nozzle: the walls it can make are different.
        app.settings.print.nozzle = 0.8;
        frame(&mut app, &ctx, t + 0.1);
        assert_eq!(app.print.verdict(), Verdict::Checking);
        // While a mechanism plays nothing is promised.
        settle(&mut app, &ctx, &mut t);
        app.playing = true;
        app.doc.parts[0].transform.pos[0] += 1.0;
        frame(&mut app, &ctx, t + 9.0);
        assert_eq!(app.print.verdict(), Verdict::Checking);
        assert!(app.print.job.is_none());
    }

    #[test]
    fn a_fit_that_does_not_suit_is_adjusted_only_when_asked() {
        let (mut app, ctx) = app("fits");
        app.run_command("add_gear", json!({"module": 2, "teeth": 20, "thickness": 8, "backlash": 0.1})).unwrap();
        app.end_frame(&ctx);
        let mut t = 0.0;
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::ToFix { count: 1, fatal: false });
        let p = only(&app);
        assert_eq!(p.check, Check::Suits);
        assert!(describe(&app, &p).contains("0.05 mm") && describe(&app, &p).contains("0.10 mm"), "{}", describe(&app, &p));
        let play = |app: &App| match &app.doc.parts[0].shape {
            gp_kernel::shape::Shape::Gear(g) => g.backlash,
            _ => panic!("no gear"),
        };
        act(&mut app, Do::Adjust(vec![p.place().into()]));
        assert!((play(&app) - 0.2).abs() < 1e-9);
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
        // One step back.
        app.end_frame(&ctx);
        app.undo();
        assert!((play(&app) - 0.1).abs() < 1e-9);
        settle(&mut app, &ctx, &mut t);
        act(&mut app, Do::Adjust(vec![p.place().into()]));
        // Another printer is checked at once, and changes nothing by itself.
        let before = app.doc.clone();
        app.settings.print.nozzle = 0.8;
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::ToFix { count: 1, fatal: false });
        assert!(app.doc == before);
        app.settings.print.nozzle = 0.4;
        app.settings.print.material = "petg".into();
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::ToFix { count: 1, fatal: false });
        assert!(app.doc == before);
        // A part's own material goes before that of the panel.
        app.doc.parts[0].material = Some("pla".into());
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
        // A typed number is said to be one, and may be kept.
        app.run_command("apply_fits", json!({"places": [p.place()], "gap": 0.03})).unwrap();
        settle(&mut app, &ctx, &mut t);
        let p = only(&app);
        assert!(describe(&app, &p).contains("typed by you"));
        act(&mut app, Do::Accept(p));
        assert_eq!(app.print.verdict(), Verdict::Ready);
    }

    #[test]
    fn plain_parts_are_not_called_good_and_old_settings_load() {
        let (mut app, ctx) = app("plain");
        let id = cube(&mut app, [20.0; 3], [0.0; 3]);
        settle(&mut app, &ctx, &mut 0.0);
        assert_eq!(app.print.seen.places, 0);
        app.doc.part_mut(id).unwrap().material = Some("abs".into());
        settle(&mut app, &ctx, &mut 100.0);
        assert_eq!(app.print.seen.shrinks.len(), 1, "a material that shrinks a lot is mentioned");
        let old: Settings = serde_json::from_str(r#"{"size": [220.0, 220.0, 250.0], "nozzle": 0.6}"#).unwrap();
        assert_eq!((old.layer, old.material.as_str(), old.correction), (0.2, "pla", 0.0));
        assert_eq!(old.conditions().nozzle, 0.6);
        // Nonsense in the file is not passed on.
        let odd = Settings { layer: -1.0, ..Default::default() };
        assert_eq!(odd.conditions(), Conditions::default());
        for lang in ["en", "ru"] {
            for kind in Kind::ALL {
                let key = format!("place-{}", kind.id().replace('_', "-"));
                assert_ne!(crate::i18n::tr_in(lang, &key), key);
            }
        }
    }

    #[test]
    fn parts_that_meet_on_the_way_are_found_and_shown_there() {
        let (mut app, ctx) = app("motion");
        let arm = cube(&mut app, [30.0, 6.0, 5.0], [15.0, 0.0, 0.0]);
        let block = cube(&mut app, [6.0, 6.0, 5.0], [0.0, 24.0, 0.0]);
        app.run_command("add_joint", json!({"part": arm, "kind": "hinge", "pivot": [0, 0, 0], "min": 0, "max": 180})).unwrap();
        let mut t = 0.0;
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::ToFix { count: 1, fatal: false });
        let p = only(&app);
        assert_eq!((p.check, p.parts.clone()), (Check::Motion, vec![arm, block]));
        assert!(describe(&app, &p).contains('°'), "{}", describe(&app, &p));
        let (_, go, moves) = ways_out(&app, &p).into_iter().find(|w| matches!(w.1, Do::Move(..))).unwrap();
        assert!(moves);
        act(&mut app, go);
        assert!((75.0..=105.0).contains(&app.doc.joints[0].value));
        assert!(!app.marks.is_empty());
        act(&mut app, Do::Accept(p));
        settle(&mut app, &ctx, &mut t);
        // A block that can be lifted out of the way is a latch.
        app.doc.joints[0].value = 0.0;
        app.print.accepted.clear();
        app.run_command("add_joint", json!({"part": block, "kind": "slider", "axis": [0, 0, 1], "min": 0, "max": 9})).unwrap();
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
    }

    #[test]
    fn a_part_in_mid_air_is_found_and_put_down() {
        let (mut app, ctx) = app("air");
        cube(&mut app, [20.0; 3], [0.0; 3]);
        let lid = cube(&mut app, [20.0, 20.0, 5.0], [40.0, 0.0, 24.0]);
        let mut t = 0.0;
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::ToFix { count: 1, fatal: false });
        let p = only(&app);
        assert_eq!((p.check, p.parts.clone()), (Check::Air, vec![lid]));
        act(&mut app, Do::Show(p.clone()));
        assert_eq!(app.selection, [lid]);
        assert!(!app.marks.is_empty());
        // Accepting it is remembered, and can be taken back.
        act(&mut app, Do::Accept(p.clone()));
        assert_eq!(app.print.verdict(), Verdict::Ready);
        act(&mut app, Do::CountAgain(p.clone()));
        assert_eq!(app.print.verdict(), Verdict::ToFix { count: 1, fatal: false });
        act(&mut app, Do::Drop(p.parts));
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
        assert!(app.marks.is_empty(), "the rings go with the problem");
        let (lo, _) = app.scene.bounds(&app.doc, Some(&[lid])).unwrap();
        assert!(lo.z.abs() < 1e-6);
        // Over the other one there is no room below, so it goes beside it.
        app.doc.part_mut(lid).unwrap().transform.pos = [0.0, 0.0, 40.0];
        settle(&mut app, &ctx, &mut t);
        act(&mut app, Do::Drop(vec![lid]));
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
        let (lo, _) = app.scene.bounds(&app.doc, Some(&[lid])).unwrap();
        let (_, hi) = app.scene.bounds(&app.doc, Some(&[app.doc.parts[0].id])).unwrap();
        assert!(lo.z.abs() < 1e-6 && lo.x > hi.x, "{lo} {hi}");
    }

    #[test]
    fn a_thin_wall_is_made_thicker_and_an_accepted_one_must_not_get_worse() {
        let (mut app, ctx) = app("walls");
        let id = cube(&mut app, [30.0; 3], [0.0; 3]);
        app.doc.part_mut(id).unwrap().fill = Fill::Shell { wall: 0.6, open_top: true, infill: 0.0 };
        let mut t = 0.0;
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::ToFix { count: 1, fatal: false });
        let p = only(&app);
        assert_eq!(p.check, Check::Walls);
        assert!((p.amount - 0.6).abs() < 0.05, "{}", p.amount);
        act(&mut app, Do::Accept(p));
        assert_eq!(app.print.verdict(), Verdict::Ready);
        app.doc.part_mut(id).unwrap().fill = Fill::Shell { wall: 0.3, open_top: true, infill: 0.0 };
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::ToFix { count: 1, fatal: false });
        assert!(ways_out(&app, &only(&app)).iter().any(|w| w.1 == Do::Thicken(id)));
        act(&mut app, Do::Thicken(id));
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
    }

    #[test]
    fn what_does_not_fit_is_centred_laid_out_or_cut() {
        let (mut app, ctx) = app("fits");
        app.settings.print.size = [100.0; 3];
        cube(&mut app, [20.0; 3], [0.0; 3]);
        cube(&mut app, [20.0; 3], [60.0, 0.0, 0.0]);
        let mut t = 0.0;
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::ToFix { count: 1, fatal: true });
        assert_eq!(only(&app).cause, Cause::OverEdge);
        act(&mut app, Do::Centre);
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
        app.doc.parts[1].transform.pos[0] += 200.0;
        settle(&mut app, &ctx, &mut t);
        assert_eq!(only(&app).cause, Cause::TooMuch);
        act(&mut app, Do::LayOut);
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
        let tall = cube(&mut app, [10.0, 10.0, 160.0], [0.0, 30.0, 0.0]);
        settle(&mut app, &ctx, &mut t);
        let p = only(&app);
        assert_eq!((p.cause.clone(), p.parts.clone(), p.can_accept()), (Cause::TooBig, vec![tall], false));
        act(&mut app, Do::Cut(tall));
        assert!(app.form.as_ref().is_some_and(|f| f.key == "modify-split"));
    }

    #[test]
    fn a_long_part_may_lie_across_the_plate() {
        let one = |x: f64, y: f64, z: f64| fits(&[(1, DVec3::new(-x, -y, 0.0) / 2.0, DVec3::new(x / 2.0, y / 2.0, z))], [250.0, 210.0, 220.0]);
        assert!(one(250.0, 210.0, 220.0).is_empty());
        assert_eq!(one(250.0, 210.0, 221.0)[0].cause, Cause::TooBig);
        // It fits when turned, so it is not too large, only badly placed.
        assert_eq!(one(200.0, 240.0, 10.0)[0].cause, Cause::TooMuch);
        assert_eq!(one(260.0, 10.0, 10.0)[0].cause, Cause::TooBig);
    }

    #[test]
    fn only_parts_that_should_move_need_room() {
        let row = |gap: f64| json!({"a": 1, "b": 2, "gap_mm": gap});
        let (still, moving) = ([(1, 1, false), (2, 2, false)], [(1, 1, false), (2, 2, true)]);
        let too_close = |row: &Value, bodies: &[(Id, Id, bool)]| super::too_close(row, bodies, &[], 0.3);
        assert!(too_close(&row(0.0), &still).is_none(), "one piece in two colours");
        assert!(too_close(&row(0.1), &still).is_some(), "they nearly touch");
        assert!(too_close(&row(0.0), &moving).is_some());
        assert!(too_close(&row(0.1), &[(1, 3, true), (2, 3, true)]).is_none(), "they move together");
    }

    /// Meshed gears are close on purpose: said as it is, with the way to
    /// print them in place where the teeth are large enough for it.
    #[test]
    fn meshed_gears_are_not_called_joined_together() {
        let (mut app, ctx) = app("meshed");
        let mut t = 0.0;
        for (module, can) in [(1.5, false), (3.0, true)] {
            app.doc = Default::default();
            app.print.accepted.clear();
            app.run_command("add_gear_pair", json!({"module": module, "teeth": 16, "mate_teeth": 24, "thickness": 8, "backlash": 0.2})).unwrap();
            app.end_frame(&ctx);
            settle(&mut app, &ctx, &mut t);
            let p = only(&app);
            assert_eq!(p.check, Check::Room);
            assert!(matches!(p.cause, Cause::Teeth(_)), "{p:?}");
            assert!(describe(&app, &p).contains("0.3 mm"), "{}", describe(&app, &p));
            let free = ways_out(&app, &p).into_iter().find(|w| matches!(w.1, Do::FreeTeeth(_)));
            assert_eq!(free.is_some(), can, "module {module}");
            if let Some((_, free, _)) = free {
                act(&mut app, free);
            } else {
                act(&mut app, Do::Accept(p));
            }
            app.end_frame(&ctx);
            assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready, "module {module}");
        }
    }

    #[test]
    fn hidden_parts_and_boards_are_not_printed() {
        let (mut app, ctx) = app("hidden");
        cube(&mut app, [20.0; 3], [0.0; 3]);
        cube(&mut app, [20.0; 3], [300.0, 0.0, 50.0]);
        app.doc.parts[1].visible = false;
        let mut t = 0.0;
        assert_eq!(settle(&mut app, &ctx, &mut t), Verdict::Ready);
        app.doc.parts[0].visible = false;
        frame(&mut app, &ctx, t + 1.0);
        assert_eq!(app.print.verdict(), Verdict::Empty);
    }

    #[test]
    fn the_time_is_said_in_words() {
        assert_eq!(duration(0.0), "10 min");
        assert_eq!(duration(3.3), "3 h 20 min");
        assert_eq!(duration(2.0), "2 h");
    }

    /// Nothing is wrong with parts that stand on several plates, as long as
    /// each is whole on its own; and each plate has its own file.
    #[test]
    fn many_parts_take_several_plates() {
        let (mut app, _ctx) = crate::command::tests::app("plates");
        app.settings.print.size = [180.0, 180.0, 180.0];
        app.settings.print.tower = false;
        for _ in 0..9 {
            app.run_command("add_box", json!({"width": 80, "depth": 80, "height": 10})).unwrap();
        }
        app.build_parts();
        app.selection.clear();
        arrange(&mut app);
        app.build_parts();
        assert_eq!(app.doc.laid_on().map(|p| p.count), Some(3));
        assert_eq!(plates_used(&app), (3, 216.0));
        assert!(quick_checks(&app).iter().all(|p| p.check != Check::Fits), "{:?}", quick_checks(&app).len());
        let id = app.doc.parts[8].id;
        let on = app.doc.plates.unwrap().at(app.scene.bounds(&app.doc, Some(&[id])).map(|(lo, hi)| (lo.x + hi.x) / 2.0).unwrap());
        shift(&mut app.doc, |p| p == id, DVec3::new(0.0, 60.0, 0.0));
        let wrong: Vec<Problem> = quick_checks(&app).into_iter().filter(|p| p.check == Check::Fits).collect();
        assert!(wrong.len() == 1 && wrong[0].parts == [id], "one over the edge of plate {on}");
        // Only what is on that plate is moved to its middle.
        let still = app.doc.parts[0].transform;
        centre(&mut app);
        assert!((app.doc.parts[0].transform.pos[0] - still.pos[0]).abs() < 1e-6);
        arrange(&mut app);
        app.build_parts();
        let (meshes, finishes, _) = app.export_ready(None).unwrap();
        let refs: Vec<(String, &gp_kernel::TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
        let files = gp_kernel::export::plate_files(gp_kernel::export::Format::ThreeMf, &refs, &finishes, &[], &app.doc.laid_on().unwrap()).unwrap();
        assert_eq!(files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["plate_1.3mf", "plate_2.3mf", "plate_3.3mf"]);
        for (name, bytes) in &files {
            let back = gp_kernel::import::read_bytes("3mf", bytes, name.clone()).unwrap();
            assert!(!back.is_empty() && back.len() <= 4);
        }
        // With more room they are on one again.
        app.settings.print.size = [300.0, 300.0, 180.0];
        arrange(&mut app);
        assert!(app.doc.plates.is_none());
    }

    /// PLA and PETG on one plate are mentioned, on two plates they are not.
    #[test]
    fn materials_of_different_temperature_are_mentioned_when_they_share_a_plate() {
        let (mut app, _ctx) = crate::command::tests::app("temperatures");
        for x in [0.0, 60.0, 120.0] {
            app.run_command("add_box", json!({"width": 20, "depth": 20, "height": 10, "position": [x, 0, 0]})).unwrap();
        }
        app.build_parts();
        assert!(temperatures(&app).is_empty());
        app.doc.parts[1].material = Some("petg".into());
        app.doc.parts[2].material = Some("petg".into());
        let found = temperatures(&app);
        assert!(found.len() == 1 && found[0].0 == "PLA" && found[0].1 == "PETG", "{found:?}");
        // Each on its own plate.
        let plates = gp_kernel::scene::Plates::of_width(256.0);
        app.doc.plates = Some(gp_kernel::scene::Plates { count: 2, ..plates });
        for p in &mut app.doc.parts[1..] {
            p.transform.pos[0] += plates.step;
        }
        app.build_parts();
        assert!(temperatures(&app).is_empty());
    }

    /// A print in two colours has a corner free for the purge tower, if that
    /// is wanted, and one in a single colour uses all of the plate.
    #[test]
    fn two_colours_leave_room_for_the_purge_tower() {
        let (mut app, _ctx) = crate::command::tests::app("tower");
        app.settings.print.size = [180.0, 180.0, 180.0];
        for _ in 0..4 {
            app.run_command("add_box", json!({"width": 80, "depth": 80, "height": 10})).unwrap();
        }
        app.selection.clear();
        let plates = |app: &mut App| {
            app.build_parts();
            arrange(app);
            app.build_parts();
            app.doc.laid_on().map_or(1, |p| p.count)
        };
        app.doc.parts.iter_mut().for_each(|p| p.color = [30, 30, 200]);
        assert_eq!(plates(&mut app), 1);
        app.doc.parts[0].color = [200, 30, 30];
        assert_eq!(plates(&mut app), 2);
        let laid = app.doc.plates.unwrap();
        for p in &app.doc.parts {
            let (lo, hi) = app.scene.bounds(&app.doc, Some(&[p.id])).unwrap();
            let middle = laid.middle(laid.at((lo.x + hi.x) / 2.0));
            assert!(lo.x - middle + 90.0 >= TOWER || hi.y <= 90.0 - TOWER, "{lo} {hi} stands where the tower goes");
        }
        let side = |app: &App| plate(app)["tower"].as_f64().unwrap();
        assert_eq!(side(&app), TOWER);
        for (i, p) in app.doc.parts.iter_mut().enumerate() {
            p.color = [30 * i as u8, 30, 200];
        }
        assert!(side(&app) > TOWER, "four filaments make a larger tower");
        app.settings.print.tower = false;
        assert_eq!(plates(&mut app), 1);
    }
}
