//! The form: one card in the side panel that sets up a gear, a hinge, a cut
//! or a question, and shows what will come of it in the views before it is
//! done. What each form asks for is in `forms_table.rs`.
//!
//! The result is worked out on a copy of the project by a thread of its
//! own, so typing never waits. When the button is pressed that same result
//! becomes the project.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Align, Layout, RichText, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::fasteners::{FastenerKind, FastenerSpec, MetricSize};
use gp_kernel::fits::{By, Conditions, Fit, FitNote, Kind};
use gp_kernel::gears::{GearKind, GearSpec};
use gp_kernel::glam::DVec3;
use gp_kernel::scene::{Document, Id};
use gp_kernel::shape::{Fill, Shape, Transform};
use gp_kernel::text::FontProvider;
use serde_json::{Value, json};

use crate::app::{App, GearDialog, ToastKind};
use crate::dock::Module;
use crate::fonts::SystemFonts;
use crate::forms_table::{Ctl, Does, Field, Spec, Values, explain, find, joints_for, parts_for, usual, wrong};
use crate::i18n::{tr, trf};
use crate::library::{BoardDo, DeviceDialog, Make};
use crate::model::Preview;
use crate::variables::Sums;

/// What is being set up.
pub enum Body {
    Fields(&'static Spec, Values),
    Gear(GearDialog),
    Fastener(FastenerSpec),
    Board(DeviceDialog),
    /// The check of strength: a card of its own, in `strength.rs`.
    Strength,
    Match(crate::gear_match::Match),
}

/// Everything needed to do it, on the project or on a copy.
#[derive(Clone, PartialEq)]
pub enum Job {
    /// A tool, what it is told, the printer its gaps are for, and which of
    /// its numbers follow variables from now on.
    Tool(&'static str, Value, Conditions, Sums),
    Gear { spec: GearSpec, mate: Option<GearSpec>, at: [f64; 3], fit: Option<Fit>, shaft: Option<Fit> },
    Fastener(FastenerSpec, [f64; 3]),
    Board(BoardDo, [f64; 3]),
    Match(crate::gear_match::Order),
}

impl Job {
    /// What the tool of the form is told.
    pub fn asked(&self) -> Option<&Value> {
        match self {
            Job::Tool(crate::remake::TOOL, args, ..) => args.get("args"),
            Job::Tool(_, args, ..) => Some(args),
            _ => None,
        }
    }
}

struct Done {
    result: Result<(Document, Value, Preview), String>,
    /// What was asked and of which project.
    job: Job,
    before: Document,
}

pub struct Form {
    /// The command that opened it.
    pub key: &'static str,
    pub body: Body,
    /// Where new parts go. Chosen beside the others until it is changed.
    pub at: [f64; 3],
    placed: bool,
    /// The place it found by itself. While it is still there, it looks for
    /// another when what it makes grows into its neighbours.
    found: Option<[f64; 3]>,
    /// The field that waits for a click in a view.
    pub pick: Option<&'static str>,
    more: bool,
    running: Option<Receiver<Done>>,
    done: Option<Done>,
    /// The field the pointer is on, for the picture.
    hot: &'static str,
    /// The card has just opened: bring it into sight.
    pub fresh: bool,
    /// Opened by key: the keys go to its first field.
    focus: bool,
    /// The parts a ball joint has been placed between.
    seated: Option<(Id, Id)>,
    /// The views have been moved so that the result can be seen.
    framed: bool,
    /// How much larger it was made than its numbers were at first.
    pub sized: Option<crate::placing::Sized>,
    /// What of it the pointer is on in the views, and which view.
    pub over: Option<(usize, crate::placing::Spot)>,
    /// It is being dragged.
    pub hold: Option<crate::placing::Hold>,
    /// The numbers that follow variables, by their field.
    pub sums: Sums,
    /// It changes parts that are there instead of making new ones.
    pub remake: Option<crate::remake::Remake>,
}

/// The name of the field that says where new parts go.
pub const WHERE: &str = "position";

/// The fonts of this computer, read once for all previews.
pub(crate) struct Fonts;

fn fonts() -> &'static SystemFonts {
    static FONTS: OnceLock<SystemFonts> = OnceLock::new();
    FONTS.get_or_init(SystemFonts::scan)
}

impl FontProvider for Fonts {
    fn font(&self, family: &str) -> Option<Arc<Vec<u8>>> {
        fonts().font(family)
    }
}

/// Do the job on a project. A failure leaves it as it was.
fn perform(job: &Job, doc: &mut Document) -> Result<Value, String> {
    let before = doc.clone();
    let result = match job {
        Job::Tool(tool, args, printer, sums) => {
            let mut session = gp_kernel::api::Session::new(Box::new(Fonts), fonts().names().map(str::to_owned).collect());
            session.doc = std::mem::take(doc);
            session.printer = printer.clone();
            let answer = session.call(tool, args).and_then(|answer| match session.doc.parts.iter().find(|p| before.part(p.id).is_none()) {
                _ if *tool == crate::remake::TOOL => Ok(crate::remake::said(answer)),
                Some(new) if !sums.is_empty() => session.call(crate::remake::TOOL, &json!({"id": new.id, "formulas": sums})).map(|_| answer),
                _ => Ok(answer),
            });
            *doc = session.doc;
            answer.map_err(|e| e.to_string())
        }
        Job::Gear { spec, mate, at, fit, shaft } => {
            let made = match mate {
                Some(mate) => doc.add_gear_pair(spec.clone(), mate.clone(), *at).map(|(_, both)| both.to_vec()).map_err(|e| e.to_string()),
                None => Ok(vec![doc.add(Shape::Gear(spec.clone()), Fill::Solid, Transform::at(*at))]),
            };
            // A number that is no fit's was typed.
            let (fit, by) = fit.map_or((Fit::Snug, By::Typed), |f| (f, By::Named));
            made.map(|ids| {
                for part in doc.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
                    part.fits.push(FitNote { place: Kind::Teeth.id().into(), fit, gap: spec.backlash / 2.0, by, inside: None });
                    if let Some(fit) = shaft {
                        part.fits.push(FitNote { place: Kind::Bore.id().into(), fit: *fit, gap: spec.shaft.clearance, by: By::Named, inside: Some(spec.bore) });
                    }
                }
                Value::Null
            })
        }
        Job::Fastener(spec, at) => {
            let id = doc.add(Shape::Fastener(spec.clone()), Fill::Solid, Transform::at(*at));
            if let (FastenerKind::Nut | FastenerKind::Standoff { .. }, Some(part)) = (&spec.kind, doc.part_mut(id)) {
                part.fits.push(FitNote { place: Kind::Thread.id().into(), fit: Fit::Snug, gap: spec.clearance / 2.0, by: By::Named, inside: None });
            }
            Ok(Value::Null)
        }
        Job::Board(what, at) => crate::library::do_board(what, *at, doc, &Fonts).map(|warnings| json!({ "warnings": warnings })),
        Job::Match(order) => crate::gear_match::perform(order, doc, &Fonts),
    };
    let result = result.and_then(|answer| if locked_changed(&before, doc) { Err(crate::forms_table::LOCKED.into()) } else { Ok(answer) });
    if result.is_err() {
        *doc = before;
    }
    result
}

/// Whether a part with a lock is not what or where it was.
fn locked_changed(before: &Document, after: &Document) -> bool {
    before.parts.iter().filter(|p| p.locked).any(|old| after.part(old.id).is_none_or(|new| new.shape != old.shape || new.transform != old.transform || new.fill != old.fill))
}

/// Open the form of a command, ready to be used as it is.
pub fn open(app: &mut App, key: &'static str) {
    open_with(app, key, &json!({}));
}

/// The same, with some values already chosen.
pub fn open_with(app: &mut App, key: &'static str, given: &Value) {
    let thing = crate::library::THINGS.iter().find(|t| t.key == key);
    let mut at = [0.0; 3];
    let mut placed = false;
    let body = match thing.map(|t| t.make) {
        None if key == crate::gear_match::KEY => Body::Match(Default::default()),
        Some(Make::Gear(kind)) => {
            let mut spec = GearSpec { kind, ..Default::default() };
            spec.backlash = crate::fit_fields::usual_backlash(app, spec.module);
            if matches!(kind, GearKind::Worm { .. }) {
                spec.teeth = 1;
            }
            if let GearKind::Ring { .. } = kind {
                spec.teeth = 48;
            }
            // Teeth that lean, or lie on a face, run with one mate only.
            if key == "add-spiral-bevel" {
                spec.spiral_deg = 35.0;
            }
            if let GearKind::Crown { .. } = kind {
                spec.teeth = 40;
                crate::gear_form::suit_crown(&mut spec);
            }
            let pair = kind == GearKind::Spur || matches!(kind, GearKind::Crown { .. }) || spec.spiral_deg != 0.0;
            Body::Gear(GearDialog { spec, mate_teeth: 40, pair, teeth_fit: Some(Fit::Snug), shaft_fit: None })
        }
        Some(Make::Fastener(kind)) => {
            let mut spec = crate::library::usual_fastener(kind);
            // A thread goes on by hand on this printer.
            spec.clearance = 2.0 * crate::fit_fields::follow(app, Fit::Snug, None, (0.0, 1.0));
            if let FastenerKind::Bolt { length, .. } = spec.kind {
                // Standing on the plate, tip down, or on the part selected.
                at[2] = length;
                if let [one] = app.selection[..] {
                    if let Some((lo, hi)) = app.scene.bounds(&app.doc, Some(&[one])) {
                        at = [(lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, hi.z];
                        placed = true;
                    }
                }
            }
            Body::Fastener(spec)
        }
        Some(Make::Board) => Body::Board(DeviceDialog::default()),
        _ if key == "print-strength" => {
            crate::strength::begin(app);
            Body::Strength
        }
        _ => {
            let Some(spec) = find(key) else { return };
            let mut values = usual(key).as_object().cloned().unwrap_or_default();
            from_selection(app, spec, &mut values);
            values.extend(given.as_object().cloned().unwrap_or_default());
            if let Some(top) = crate::components::into_selected(app, spec, &mut values) {
                at = top;
                placed = true;
            }
            Body::Fields(spec, values)
        }
    };
    app.library.open = false;
    let pick = if let (Body::Fields(spec, _), false) = (&body, placed) { crate::components::first_click(app, spec) } else { None };
    app.form = Some(Form { key, body, at, placed, found: None, pick, more: false, running: None, done: None, hot: "", fresh: true, focus: true, seated: None, framed: false, sized: None, over: None, hold: None, sums: Sums::new(), remake: None });
    app.settings.show_right_panel = true;
    if app.settings.dock.slot(Module::Form).collapsed {
        app.settings.dock.toggle_fold(Module::Form);
    }
}

pub fn close(app: &mut App) {
    app.form = None;
}

/// A form as it is filled in, to open it again like that.
pub struct Kept {
    key: &'static str,
    values: KeptValues,
    at: [f64; 3],
    placed: bool,
}

enum KeptValues {
    Fields(Values),
    Gear(GearDialog),
    /// Opened with its usual values.
    Usual,
}

pub fn keep(app: &App) -> Option<Kept> {
    let form = app.form.as_ref()?;
    let values = match &form.body {
        Body::Fields(_, v) => KeptValues::Fields(v.clone()),
        Body::Gear(d) => KeptValues::Gear(d.clone()),
        _ => KeptValues::Usual,
    };
    Some(Kept { key: form.key, values, at: form.at, placed: form.placed })
}

pub fn put_back(app: &mut App, kept: &Kept) {
    open(app, kept.key);
    let Some(form) = app.form.as_mut() else { return };
    (form.at, form.placed) = (kept.at, kept.placed);
    match (&mut form.body, &kept.values) {
        (Body::Fields(_, v), KeptValues::Fields(was)) => v.clone_from(was),
        (Body::Gear(d), KeptValues::Gear(was)) => d.clone_from(was),
        _ => {}
    }
}

/// Fill in what the selected parts say: which parts, and where.
fn from_selection(app: &App, spec: &Spec, v: &mut Values) {
    let mut left = app.selection.iter().copied();
    for f in spec.fields {
        match f.ctl {
            Ctl::Part if !f.auto => drop(left.next().map(|id| v.insert(f.name.into(), json!(id)))),
            Ctl::Gear => {
                // The motor is most likely on the gear that turns the rest.
                let id = app.selection.iter().copied().find(|id| parts_for(&app.doc, f.ctl).contains(id));
                let id = id.or_else(|| gp_kernel::gear_train::pairs(&app.doc).first().and_then(|p| gp_kernel::gear_train::train_of(&app.doc, p.driver).first().copied()));
                id.map(|id| v.insert(f.name.into(), json!(id)));
            }
            Ctl::TurningPart => {
                let can = parts_for(&app.doc, f.ctl);
                let id = app.selection.iter().find(|id| can.contains(id)).or(can.last());
                id.map(|id| v.insert(f.name.into(), json!(id)));
            }
            // The first is the way, the second what goes along it.
            Ctl::DrawnPart => {
                let can = parts_for(&app.doc, f.ctl);
                if let Some(id) = left.find(|id| can.contains(id)) {
                    v.insert(f.name.into(), json!(id));
                    if f.name == "outline" {
                        v.insert("section".into(), json!("outline"));
                    }
                }
            }
            // Wheels go on what is selected only when those can be shafts.
            Ctl::Parts if f.name == "shafts" => {
                if can_be_shafts(&app.doc, &app.selection) {
                    v.insert(f.name.into(), json!(app.selection));
                    // Something has to give for a whole belt to fit.
                    v.insert(if app.selection.len() == 2 { "move_second" } else { "idler" }.into(), json!(true));
                }
            }
            // Not every part that is selected rolls.
            Ctl::Parts if f.name == "wheels" => {}
            Ctl::Parts => drop(v.insert(f.name.into(), json!(left.by_ref().collect::<Vec<Id>>()))),
            Ctl::Joint | Ctl::LinkedJoint => {
                let can = joints_for(&app.doc, f.ctl);
                let taken = v.values().filter_map(Value::as_u64).collect::<Vec<_>>();
                can.iter().find(|id| !taken.contains(id)).map(|id| v.insert(f.name.into(), json!(id)));
            }
            _ => {}
        }
    }
    // As when cutting, the first part stays what it is: the others follow it.
    if let ("joint-attach", [first, rest @ ..]) = (spec.key, &app.selection[..]) {
        if !rest.is_empty() {
            v.insert("ids".into(), json!(rest));
            v.insert("parent".into(), json!(first));
        }
    }
    crate::running::from_selection(app, spec.key, v);
    crate::trials::from_selection(app, spec.key, v);
    crate::cables::from_selection(app, spec.key, v);
    let bounds = |name: &str| v.get(name).and_then(Value::as_u64).and_then(|id| app.scene.bounds(&app.doc, Some(&[id])));
    let round = |p: DVec3| p.to_array().map(|c| (c * 100.0).round() / 100.0);
    let set = match spec.key {
        // The middle of the front wall.
        "add-connector" | "add-fan" => bounds("body").map(|(lo, hi)| ("position", json!(round(DVec3::new((lo.x + hi.x) / 2.0, lo.y, (lo.z + hi.z) / 2.0))))),
        "modify-cut-seat" => {
            crate::components::seat_parts(app, v);
            None
        }
        "modify-cut-plane" => bounds("part").map(|(lo, hi)| ("offset", json!(round((lo + hi) / 2.0)[2]))),
        "modify-split" | "add-drawer-bins" | "add-drawer-base" => Some(("printer", json!(app.settings.print.size))),
        "print-stack" => Some(("nozzle", json!(app.settings.print.conditions().nozzle))),
        "print-parts" => {
            v.insert("prices".into(), json!(app.settings.prices));
            Some(("material", json!(app.settings.print.conditions().material)))
        }
        "modify-gear-load" => Some(("material", json!(app.settings.print.conditions().material))),
        "modify-optimize-train" => {
            // In the order they were clicked: the first drives, the last is
            // driven, the others stand between.
            let gears: Vec<Id> = app.selection.iter().copied().filter(|id| parts_for(&app.doc, Ctl::Gear).contains(id)).collect();
            let [first, between @ .., last] = &gears[..] else { return };
            v.insert("input".into(), json!(first));
            v.insert("between".into(), json!(between));
            Some(("output", json!(last)))
        }
        "modify-mount-gears" => {
            // What turns gets a pin, and something else that is selected
            // with it is the board. One part, or none, stands for all that
            // run with it.
            let (mut gears, board) = crate::gear_match::to_mount(&app.doc, &app.selection);
            if let Some(board) = board {
                v.insert("board".into(), json!(board));
            }
            if gears.is_empty() {
                let any = || app.doc.parts.iter().map(|p| p.id).find(|id| gp_kernel::gear_mount::turns(&app.doc, *id));
                gears.extend(gp_kernel::gear_train::pairs(&app.doc).first().map(|p| p.driver).or(parts_for(&app.doc, Ctl::Gear).first().copied()).or_else(any));
            }
            if let [one] = gears[..] {
                gears = gp_kernel::gear_mount::runs_with(&app.doc, one);
            }
            Some(("gears", json!(gears)))
        }
        _ if crate::forms_table::wants_nozzle(spec.tool) => Some(("nozzle", json!(app.settings.print.nozzle))),
        "print-fits" => {
            let c = app.settings.print.conditions();
            for (name, value) in [("layer_height", json!(c.layer)), ("material", json!(c.material)), ("correction", json!(c.correction))] {
                v.insert(name.into(), value);
            }
            Some(("nozzle", json!(c.nozzle)))
        }
        _ => None,
    };
    if let Some((name, value)) = set {
        v.insert(name.into(), value);
    }
}

/// Whether these parts are two or more shafts side by side: each turns on a
/// hinge or is a cylinder, and they point the same way. A gear sits on a
/// shaft and is none itself.
fn can_be_shafts(doc: &gp_kernel::scene::Document, ids: &[Id]) -> bool {
    if ids.iter().any(|id| doc.part(*id).is_some_and(|p| matches!(p.shape, Shape::Gear(_)))) {
        return false;
    }
    let lines: Option<Vec<(DVec3, DVec3)>> = ids
        .iter()
        .map(|id| {
            let hinge = doc.joint_of(*id).filter(|j| j.kind == gp_kernel::scene::JointKind::Hinge);
            if let Some(j) = hinge {
                return Some((DVec3::from_array(j.origin), DVec3::from_array(j.axis).normalize_or(DVec3::Z)));
            }
            let part = doc.part(*id)?;
            let m = part.transform.matrix();
            matches!(part.shape, gp_kernel::shape::Shape::Cylinder { .. }).then(|| (m.transform_point3(DVec3::ZERO), m.transform_vector3(DVec3::Z).normalize_or(DVec3::Z)))
        })
        .collect();
    let Some(lines) = lines.filter(|l| l.len() > 1) else { return false };
    let beside = |a: &(DVec3, DVec3), b: &(DVec3, DVec3)| a.1.cross(b.1).length() < 1e-4 && (a.0 - b.0).cross(a.1).length() > 5.0;
    lines.iter().enumerate().all(|(i, a)| lines[i + 1..].iter().all(|b| beside(a, b)))
}

/// Where a ball sits in the side of its socket's part that faces the other
/// part, which way its stem points, and how long the stem has to be.
fn seat(ball: (DVec3, DVec3), socket: (DVec3, DVec3), size: f64) -> (DVec3, DVec3, f64) {
    let gap = |i: usize| (ball.0[i] - socket.1[i]).max(socket.0[i] - ball.1[i]);
    let axis = (0..3).max_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap_or(2);
    // Beside each other: in the middle of what they share, or as near as it gets.
    let mut at = ((ball.0.max(socket.0) + ball.1.min(socket.1)) / 2.0).clamp(socket.0, socket.1);
    let up = ball.0[axis] + ball.1[axis] >= socket.0[axis] + socket.1[axis];
    // More than half of the ball is held.
    let deep = (size * 0.3).min((socket.1[axis] - socket.0[axis]) / 2.0);
    at[axis] = if up { socket.1[axis] - deep } else { socket.0[axis] + deep };
    let mut way = DVec3::ZERO;
    way[axis] = if up { 1.0 } else { -1.0 };
    (at, way, deep + gap(axis).max(0.0) - size / 2.0 + 1.0)
}

/// Put the ball of a ball joint between its two parts, each time other
/// parts are chosen.
fn seat_ball(app: &App, form: &mut Form) {
    let Body::Fields(spec, v) = &mut form.body else { return };
    let id = |name: &str| v.get(name).and_then(Value::as_u64);
    let (true, Some(a), Some(b)) = (spec.key == "joint-ball", id("ball_part"), id("socket_part")) else { return };
    if a == b || form.seated == Some((a, b)) {
        return;
    }
    let bounds = |id: Id| app.scene.bounds(&app.doc, Some(&[id]));
    let Some((ball, socket)) = bounds(a).zip(bounds(b)) else { return };
    form.seated = Some((a, b));
    let size = crate::forms_table::num(v, "diameter");
    let round = |n: f64| (n * 100.0).round() / 100.0;
    let (at, way, stem) = seat(ball, socket, size);
    v.insert("center".into(), json!(at.to_array().map(round)));
    v.insert("direction".into(), json!(way.to_array()));
    // The usual stem is half as long as the ball is wide: longer only when it has to reach.
    if stem > size / 2.0 {
        v.insert("stem_length".into(), json!(round(stem)));
    } else {
        v.remove("stem_length");
    }
}

/// A socket can only be cut where its part is.
fn ball_outside(app: &App, v: &Values) -> Option<(&'static str, String)> {
    let id = v.get("socket_part").and_then(Value::as_u64)?;
    let (lo, hi) = app.scene.bounds(&app.doc, Some(&[id]))?;
    let at = DVec3::from_array(serde_json::from_value(v.get("center")?.clone()).ok()?);
    let inside = at.cmpge(lo - 0.01).all() && at.cmple(hi + 0.01).all();
    (!inside).then(|| ("center", trf("err-ball-outside", &[&part_name(&app.doc, id)])))
}

impl Form {
    /// Whether it was just opened and its first field wants the keys.
    pub fn take_focus(&mut self) -> bool {
        std::mem::take(&mut self.focus)
    }

    /// Whether it makes new parts that need a place.
    pub fn has_place(&self) -> bool {
        if self.remake.is_some() {
            return false;
        }
        match &self.body {
            // A follower goes to its cam, a bar follows its points.
            // Wheels go to their shafts.
            Body::Fields(s, v) => s.does == Does::Adds && !["add-cam-follower", "add-path-bar", "add-gusset", "modify-follow", crate::cables::KEY].contains(&s.key) && v.get("shafts").and_then(Value::as_array).is_none_or(Vec::is_empty),
            Body::Board(d) => d.what != crate::library::What::Fit,
            Body::Strength => false,
            Body::Match(_) => false,
            _ => true,
        }
    }

    fn does(&self) -> Does {
        if self.remake.is_some() {
            return Does::Changes;
        }
        match &self.body {
            Body::Fields(s, _) => s.does,
            Body::Board(d) if d.what == crate::library::What::Fit => Does::Changes,
            Body::Strength => Does::Answers,
            Body::Match(_) => Does::Changes,
            _ => Does::Adds,
        }
    }

    /// What is missing or cannot work: the field and what to do.
    pub fn wrong(&self, app: &App) -> Option<(&'static str, String)> {
        if let Some(wrong) = self.remake.as_ref().and_then(crate::remake::Remake::wrong) {
            return Some(wrong);
        }
        match &self.body {
            Body::Fields(s, v) => wrong(s, &app.doc, v).or_else(|| if s.key == "joint-ball" { ball_outside(app, v) } else { None }),
            Body::Board(d) => match d.picked {
                None => Some(("board", tr("device-pick"))),
                Some(_) if d.what == crate::library::What::Fit && app.selection.len() != 1 => Some(("fit", tr("device-fit-hint"))),
                Some(_) => None,
            },
            Body::Match(_) => crate::gear_match::wrong(app, self.answer(app)),
            Body::Gear(d) => {
                if let Some(wrong) = crate::gear_form::crown_wrong(&d.spec) {
                    return Some(wrong);
                }
                let most = d.spec.widest_hole().min(if d.pairs() { d.mate().widest_hole() } else { f64::INFINITY });
                (d.spec.bore > most + 1e-6).then(|| ("bore", trf("err-bore", &[&((most * 10.0).floor() / 10.0)])))
            }
            _ => None,
        }
    }

    fn job(&self, app: &App) -> Option<Job> {
        Some(match &self.body {
            Body::Fields(s, v) if self.remake.is_some() => crate::remake::job(app, self.remake.as_ref()?, s, v, &self.sums)?,
            Body::Fields(s, v) => {
                let mut args = Values::new();
                for f in s.fields.iter().filter(|f| s.shows(f, v)) {
                    if let Some(value) = v.get(f.name).filter(|x| !x.is_null() && x.as_str() != Some("")) {
                        args.insert(f.name.into(), value.clone());
                    }
                    // The kind of fit goes along with its number.
                    if let (Some(_), Some(fit)) = (f.ctl.gap(), v.get("fit").filter(|x| x.is_string())) {
                        args.insert("fit".into(), fit.clone());
                    }
                }
                if s.tool == "add_component" {
                    crate::components::name_it(&mut args);
                }
                // The printer's nozzle has no field here: its home is Print.
                if let (true, Some(nozzle)) = (crate::forms_table::wants_nozzle(s.tool), v.get("nozzle")) {
                    args.insert("nozzle".into(), nozzle.clone());
                }
                if self.has_place() {
                    args.insert(WHERE.into(), json!(self.at));
                }
                // One that is hidden now has no say.
                let sums = self.sums.iter().filter(|(k, _)| args.contains_key(k.as_str())).map(|(k, t)| (k.clone(), t.clone())).collect();
                Job::Tool(s.tool, Value::Object(args), app.settings.print.conditions(), sums)
            }
            Body::Gear(d) => {
                let mate = d.pairs().then(|| d.mate());
                Job::Gear { spec: d.spec.clone(), mate, at: self.at, fit: d.teeth_fit, shaft: d.shaft_fit.filter(|_| crate::gear_form::has_shaft(&d.spec) && d.spec.bore > 0.0 && !d.spec.shaft.is_plain()) }
            }
            Body::Fastener(s) => Job::Fastener(s.clone(), self.at),
            Body::Board(d) => Job::Board(d.order(app.selection.first().copied())?, self.at),
            Body::Strength => return None,
            Body::Match(m) => Job::Match(crate::gear_match::order(app, m)),
        })
    }

    /// The result that belongs to what is asked now.
    fn current(&self, app: &App) -> Option<&Done> {
        let job = self.job(app)?;
        self.done.as_ref().filter(|d| d.job == job && d.before == app.doc)
    }

    /// Whether something is being worked out.
    #[cfg(test)]
    pub fn works(&self) -> bool {
        self.running.is_some()
    }

    /// The answer to what is asked now, when it is there.
    pub fn answer(&self, app: &App) -> Option<&Value> {
        self.current(app)?.result.as_ref().ok().map(|r| &r.1)
    }

    /// Where what is shown reaches now, moved to the place it has been given
    /// since; and whether it is up to date.
    pub fn reach(&self, app: &App) -> Option<((DVec3, DVec3), bool)> {
        if !self.has_place() || !self.placed || self.pick.is_some() || self.wrong(app).is_some() {
            return None;
        }
        let (lo, hi) = self.shown()?.bounds()?;
        let was = match &self.done.as_ref()?.job {
            Job::Tool(_, args, ..) => serde_json::from_value(args.get(WHERE)?.clone()).ok()?,
            Job::Gear { at, .. } | Job::Fastener(_, at) | Job::Board(_, at) => *at,
            Job::Match(_) => return None,
        };
        let by = DVec3::from_array(self.at) - DVec3::from_array(was);
        Some(((lo + by, hi + by), self.current(app).is_some()))
    }

    /// Why it cannot be made with these numbers.
    #[cfg(test)]
    pub fn failed(&self) -> Option<&String> {
        self.done.as_ref()?.result.as_ref().err()
    }

    /// Whether the views should show what will come of it.
    fn shown(&self) -> Option<&Preview> {
        match &self.done.as_ref()?.result {
            Ok((_, _, preview)) if matches!(self.does(), Does::Adds | Does::Changes) => Some(preview),
            _ => None,
        }
    }
}

/// The shapes to show in the views for the form that is open.
pub fn preview(app: &App) -> Option<Preview> {
    let form = app.form.as_ref()?;
    // Before a free place is found the parts would jump.
    if form.has_place() && !form.placed || form.wrong(app).is_some() {
        return None;
    }
    form.shown().cloned()
}

/// A part or a joint that has been deleted is no longer chosen. Done at
/// once: the next one that is made can get the same number.
fn forget_gone(doc: &Document, form: &mut Form) {
    let Body::Fields(spec, v) = &mut form.body else { return };
    for f in spec.fields {
        let gone = |id: u64| match f.ctl {
            Ctl::Part | Ctl::TurningPart | Ctl::Gear | Ctl::SpringPart | Ctl::DrawnPart | Ctl::Parts => doc.part(id).is_none(),
            Ctl::Joint | Ctl::LinkedJoint => !doc.joints.iter().any(|j| j.id == id),
            _ => false,
        };
        match v.get_mut(f.name) {
            Some(Value::Array(ids)) => ids.retain(|id| !id.as_u64().is_some_and(gone)),
            Some(Value::Number(id)) if id.as_u64().is_some_and(gone) => drop(v.remove(f.name)),
            _ => {}
        }
    }
}

/// Work the open form out again: what it was worked out with has changed.
pub fn again(app: &mut App) {
    if let Some(form) = &mut app.form {
        form.done = None;
    }
}

/// Ask for the result again when something has changed, and take it when it
/// is there. Called before the parts are drawn.
pub fn tick(app: &mut App) {
    if crate::strength::is_open(app) {
        crate::strength::tick(app);
        return;
    }
    let Some(mut form) = app.form.take() else { return };
    forget_gone(&app.doc, &mut form);
    if !crate::remake::tick(app, &mut form) {
        return;
    }
    if let Body::Fields(_, v) = &mut form.body {
        crate::variables::work_out(&app.doc, &mut form.sums, v);
    }
    seat_ball(app, &mut form);
    follow_printer(app, &mut form);
    crate::forms_chain::keep_prices(app, &mut form.body, form.done.as_ref().and_then(|d| d.result.as_ref().ok()).map(|r| &r.1));
    if let Some(running) = &form.running {
        match running.try_recv() {
            Ok(done) => {
                if let Body::Fields(s, v) = &mut form.body
                    && s.key == crate::forms_photo::KEY
                {
                    crate::forms_photo::keep(v, &done.job, done.result.as_ref().ok().map(|r| &r.1));
                }
                form.done = Some(done);
                form.running = None;
                if form.found == Some(form.at) && form.hold.is_none() && form.current(app).is_some() && (in_the_way(app, &form) || off_plate(app, &form)) {
                    form.placed = false;
                }
            }
            Err(TryRecvError::Disconnected) => form.running = None,
            Err(TryRecvError::Empty) => {}
        }
    }
    let blocked = form.wrong(app).is_some() || form.does() == Does::Writes;
    let job = if blocked { None } else { form.job(app) };
    if let (Some(job), None) = (job, &form.running) {
        // A mechanism that is only being looked at while it moves is not
        // worked out again in every place.
        let playing = app.playing && form.does() == Does::Answers && form.done.as_ref().is_some_and(|d| d.job == job);
        if playing {
        } else if form.current(app).is_none() {
            form.running = Some(start(job, app));
        } else if form.has_place() && !form.placed {
            form.at = free_place(app, &form);
            form.placed = true;
            form.found = Some(form.at);
        } else if !form.framed {
            form.framed = true;
            if let Some((lo, hi)) = form.shown().and_then(Preview::bounds) {
                bring_into_view(app, lo, hi);
            }
        }
    }
    app.form = Some(form);
}

fn start(job: Job, app: &App) -> Receiver<Done> {
    let (tell, answer) = channel();
    let (before, wake) = (app.doc.clone(), app.wake.clone());
    std::thread::spawn(move || {
        let mut doc = before.clone();
        // A library that fails must not leave the form waiting.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let answer = perform(&job, &mut doc)?;
            let preview = Preview::between(&before, &doc, &Fonts)?;
            Ok((doc, answer, preview))
        }));
        let result = result.unwrap_or_else(|_| Err(String::new()));
        let _ = tell.send(Done { result, job, before });
        wake.request_repaint();
    });
    answer
}

/// The room that the parts take up.
fn taken(app: &App) -> Vec<(DVec3, DVec3)> {
    app.doc.parts.iter().filter(|p| p.visible).filter_map(|p| app.scene.bounds(&app.doc, Some(&[p.id]))).collect()
}

/// Seen from above, with a millimetre between them.
fn apart(lo: DVec3, hi: DVec3, (a, b): &(DVec3, DVec3)) -> bool {
    lo.x > b.x + 1.0 || hi.x < a.x - 1.0 || lo.y > b.y + 1.0 || hi.y < a.y - 1.0
}

fn in_the_way(app: &App, form: &Form) -> bool {
    form.shown().and_then(Preview::bounds).is_some_and(|(lo, hi)| !taken(app).iter().all(|t| apart(lo, hi, t)))
}

/// Half the plate of the printer, with a little room at its edge.
fn plate(app: &App) -> [f64; 2] {
    [0, 1].map(|i| app.settings.print.size[i] / 2.0 - 5.0)
}

fn inside(lo: DVec3, hi: DVec3, half: [f64; 2]) -> bool {
    lo.x >= -half[0] && hi.x <= half[0] && lo.y >= -half[1] && hi.y <= half[1]
}

/// It has grown over the edge of the plate.
fn off_plate(app: &App, form: &Form) -> bool {
    form.shown().and_then(Preview::bounds).is_some_and(|(lo, hi)| !inside(lo, hi, plate(app)))
}

/// The origin, or beside everything when something stands there already.
fn free_place(app: &App, form: &Form) -> [f64; 3] {
    let Some((lo, hi)) = form.shown().and_then(Preview::bounds) else { return form.at };
    let taken = taken(app);
    let free = |d: DVec3| taken.iter().all(|t| apart(lo + d, hi + d, t));
    let half = plate(app);
    let on_plate = |d: DVec3| inside(lo + d, hi + d, half);
    let step = 10.0;
    // Alone, but too large for the plate: over its middle.
    if taken.is_empty() && (hi.x - lo.x > 2.0 * half[0] || hi.y - lo.y > 2.0 * half[1]) {
        let d = -((lo + hi) / 2.0).round();
        return (DVec3::from_array(form.at) + DVec3::new(d.x, d.y, 0.0)).to_array();
    }
    let mut tries: Vec<DVec3> = (-20..=20).flat_map(|x| (-20..=20).map(move |y| DVec3::new(f64::from(x) * step, f64::from(y) * step, 0.0))).collect();
    tries.sort_by(|a, b| a.length().total_cmp(&b.length()));
    let beside = || DVec3::new((taken.iter().map(|t| t.1.x).fold(0.0, f64::max) + step - lo.x).ceil(), 0.0, 0.0);
    let d = tries.into_iter().find(|d| free(*d) && on_plate(*d)).unwrap_or_else(beside);
    (DVec3::from_array(form.at) + d).to_array()
}

/// Move the views only when the result would be outside them.
fn bring_into_view(app: &mut App, lo: DVec3, hi: DVec3) {
    let all = app.scene.bounds(&app.doc, None).map_or((lo, hi), |(a, b)| (lo.min(a), hi.max(b)));
    for (cam, rect) in app.views.iter_mut().zip(app.view_rects) {
        let corner = |i: usize| DVec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
        let seen = |p: DVec3| cam.project(rect, p).is_some_and(|s| rect.contains(s));
        if !(0..8).all(|i| seen(corner(i))) {
            cam.fit(all.0, all.1);
        }
    }
}

/// Do what the form says. The button and the Enter key both come here.
pub fn apply(app: &mut App) {
    if crate::strength::is_open(app) {
        crate::strength::start(app);
        return;
    }
    let Some(form) = app.form.take() else { return };
    let does = form.does();
    let refused = form.wrong(app);
    let (None, Some(job), false) = (&refused, form.job(app), does == Does::Answers) else {
        if let Some((_, why)) = refused {
            app.toast(why, ToastKind::Info);
        }
        app.form = Some(form);
        return;
    };
    if let Job::Tool(tool, args, ..) = &job {
        app.log(crate::terminal::Level::Detail, "log-command", format!("{tool} {args}"));
    }
    let before = app.doc.clone();
    let ready = form.current(app).and_then(|d| d.result.as_ref().ok()).map(|(doc, answer, _)| (doc.clone(), answer.clone()));
    let answer = match ready {
        Some((doc, answer)) => {
            app.doc = doc;
            Ok(answer)
        }
        None => perform(&job, &mut app.doc),
    };
    let answer = match answer {
        Ok(answer) => answer,
        Err(e) => {
            let spec = if let Body::Fields(s, _) = &form.body { Some(*s) } else { None };
            app.toast(explain(spec, &e).1, ToastKind::Bad);
            app.form = Some(form);
            return;
        }
    };
    let new: Vec<Id> = app.doc.parts.iter().map(|p| p.id).filter(|id| before.part(*id).is_none()).collect();
    let changed: Vec<Id> = app.doc.parts.iter().filter(|p| before.part(p.id).is_some_and(|old| old != *p)).map(|p| p.id).collect();
    let pick = if new.is_empty() { changed } else { new };
    // Matched gears stay selected in their order.
    if form.remake.is_some() {
        app.selection.retain(|id| app.doc.part(*id).is_some());
    } else if !pick.is_empty() && !matches!(form.body, Body::Match(_)) {
        app.selection = pick;
    }
    if let Some(joint) = app.doc.joints.iter().find(|j| !before.joints.iter().any(|b| b.id == j.id)) {
        app.play_joint = Some(joint.id);
    }
    for r in app.doc.recipes.iter_mut().filter(|r| !before.recipes.iter().any(|b| b.id == r.id)) {
        r.form = Some(form.key.to_owned());
    }
    let name = tr(form.key);
    // What comes together is listed together.
    if form.key.starts_with("add-") && form.remake.is_none() {
        crate::panels::group_from_form(app, &before, form.key);
    }
    match (&form.body, does) {
        (Body::Fields(_, v), Does::Writes) => {
            crate::coffee::walk(app);
            app.toast(trf("form-written", &[&v.get("folder").and_then(Value::as_str).unwrap_or("")]), ToastKind::Good);
        }
        (Body::Match(_), _) => {
            // Play turns the train by its main gear.
            let main = answer["report"]["gears"][0]["joint"].as_u64();
            app.play_joint = main.or(app.play_joint);
            let count = |status: &str| answer["report"]["gears"].as_array().map_or(0, |g| g.iter().filter(|g| g["status"] == status).count());
            app.toast(trf("toast-matched", &[&count("matched")]), ToastKind::Good);
            if count("skipped") > 0 {
                app.toast(trf("toast-not-matched", &[&count("skipped")]), ToastKind::Info);
            }
        }
        _ if form.remake.is_some() => app.toast(trf("remake-done", &[&name.trim_end_matches('…')]), ToastKind::Good),
        (Body::Gear(d), _) if d.pairs() => app.toast(tr("toast-gears-added"), ToastKind::Good),
        _ => app.toast(trf("cmd-done", &[&name.trim_end_matches('…')]), ToastKind::Good),
    }
    for warning in answer["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        app.toast(warning, ToastKind::Info);
    }
}

/// The one of the six directions that is closest.
fn main_way(n: DVec3) -> DVec3 {
    let axis = (0..3).max_by(|a, b| n[*a].abs().total_cmp(&n[*b].abs())).unwrap_or(2);
    let mut way = DVec3::ZERO;
    way[axis] = n[axis].signum();
    way
}

/// Whether the click that is waited for means a spot on a wall, where the
/// corners of the part are of no use.
pub fn wants_wall(app: &App) -> bool {
    let Some(Form { body: Body::Fields(spec, _), pick: Some(name), .. }) = &app.form else { return false };
    if *name == WHERE && crate::components::mounted(spec) {
        return true;
    }
    spec.fields.iter().any(|f| f.name == *name && f.ctl == Ctl::Point) && (spec.key == "joint-ball" || spec.fields.iter().any(|f| f.name == "body"))
}

/// Whether the click means a whole face: then it stays where it hit.
pub fn wants_face(app: &App) -> bool {
    app.form.as_ref().is_some_and(|f| match (&f.body, f.pick) {
        (Body::Strength, _) => true,
        (Body::Fields(spec, _), Some(name)) => spec.fields.iter().any(|f| f.name == name && matches!(f.ctl, Ctl::Chain | Ctl::CableEnd)),
        _ => false,
    })
}

/// A click in a view while the form waits for one: a place, a part, or a
/// wall with the way through it.
pub fn picked(app: &mut App, at: DVec3, part: Option<Id>, normal: Option<DVec3>) {
    if crate::strength::is_open(app) {
        crate::strength::picked(app, at, part, normal);
        return;
    }
    let Some(form) = app.form.as_mut() else { return };
    let Some(name) = form.pick else { return };
    let point = at;
    let at = |p: DVec3| json!(p.to_array().map(|c| (c * 1000.0).round() / 1000.0 + 0.0));
    if let Body::Fields(spec, v) = &mut form.body {
        if let Some(field) = spec.fields.iter().find(|f| f.name == name) {
            match (field.ctl, part) {
                (Ctl::Point, _) => {
                    v.insert(name.into(), at(point));
                    if spec.key == "add-gusset" {
                        form.pick = crate::components::gusset_face(v, name, part, normal);
                        return;
                    }
                    // On a wall: the way through it, and the part it is in.
                    if let (Some(id), Some(n), true) = (part, normal, spec.fields.iter().any(|f| f.name == "body")) {
                        v.insert("body".into(), json!(id));
                        v.insert("direction".into(), json!((-main_way(n)).to_array()));
                    }
                    // The ball sinks into the side that was clicked, its stem outwards.
                    if let ("joint-ball", Some(id), Some(n)) = (spec.key, part, normal) {
                        if v.get("socket_part").and_then(Value::as_u64) == Some(id) {
                            let way = main_way(n);
                            v.insert(name.into(), at(point - way * crate::forms_table::num(v, "diameter") * 0.3));
                            v.insert("direction".into(), json!(way.to_array()));
                        }
                    }
                }
                (Ctl::CableEnd, _) => drop(v.insert(name.into(), crate::cables::picked(&app.doc, point, part, normal))),
                (Ctl::Chain, Some(id)) => {
                    // The first click says where from and which way.
                    match crate::forms_chain::clicked(v, name, point, normal, app.doc.part(id).map_or("", |p| p.name.as_str())) {
                        Ok(true) => {}
                        Ok(false) => return,
                        Err(why) => {
                            app.toast(tr(why), ToastKind::Info);
                            return;
                        }
                    }
                }
                (Ctl::Part | Ctl::TurningPart | Ctl::Gear | Ctl::SpringPart | Ctl::DrawnPart, Some(id)) => {
                    if !parts_for(&app.doc, field.ctl).contains(&id) {
                        app.toast(tr(match field.ctl { Ctl::Gear => "form-no-gear", Ctl::SpringPart => "form-no-spring", Ctl::DrawnPart => "form-no-drawn", _ => "form-no-hinge" }), ToastKind::Info);
                        return;
                    }
                    v.insert(name.into(), json!(id));
                }
                // A click beside the parts chooses nothing.
                _ => return,
            }
            form.pick = None;
            return;
        }
    }
    if name == WHERE {
        let was = form.at[2];
        form.at = serde_json::from_value(at(point)).unwrap_or(form.at);
        if let (Body::Fields(spec, v), Some(id), Some(n)) = (&mut form.body, part, normal) {
            if crate::components::mounted(spec) {
                crate::components::hold_in(&app.doc, v, id, main_way(n));
            }
        }
        // Beside the parts there is no wall to go into.
        if let (Body::Fields(spec, v), None) = (&mut form.body, part) {
            if crate::components::mounted(spec) {
                v.insert("mount".into(), json!("plate"));
                v.remove("body");
            }
        }
        // A bolt hangs from its head: its height stays its own on the plate.
        if part.is_none() && matches!(form.body, Body::Fastener(_)) {
            form.at[2] = was;
        }
        form.placed = true;
    }
    form.pick = None;
}

/// What the click that is waited for means.
fn click_words(form: &Form) -> String {
    match &form.body {
        Body::Fields(spec, v) if spec.key == "print-stack" => tr(if v.contains_key(crate::forms_chain::FROM) { "stack-click-second" } else { "stack-click-first" }),
        _ => tr("form-click"),
    }
}

/// The card's heading.
pub fn title(app: &App) -> String {
    app.form.as_ref().map_or_else(|| tr("panel-form"), |f| {
        let name = tr(f.key).trim_end_matches('…').to_owned();
        if f.remake.is_some() { trf("remake-title", &[&name]) } else { name }
    })
}

/// The section of the manual about a form.
fn help(key: &str) -> &'static str {
    match key {
        "print-strength" => return "strength",
        "print-stack" => return "tolerance-stack",
        "print-run" | "joint-spring" => return "does-it-run",
        "add-fit-test" => return "the-fit-test-piece",
        "add-join-test" => return "splitting-a-big-part",
        "add-curve-cam" => return "cam-from-a-curve",
        "print-compare" => return "test-prints",
        "print-heat" => return "near-something-hot",
        crate::cables::KEY => return "cables-between-boards",
        "add-path-bar" => return "bars-along-a-path",
        "modify-follow" => return "a-lid-that-follows-its-box",
        "file-publish" => return "files-for-publishing-or-selling",
        _ => {}
    }
    if key == crate::gear_match::MOUNT {
        return "a-support-frame-for-what-turns";
    }
    if key == crate::gear_match::TRAIN {
        return "laying-a-train-out-again";
    }
    if [crate::gear_match::KEY, crate::gear_match::LOAD].contains(&key) {
        return "gears";
    }
    match crate::library::group_of(key) {
        Some("library-gears") => "gears",
        Some("library-fasteners") => "bolts-nuts-and-threads",
        Some("library-boards") => "boards-displays-and-sensors",
        Some("library-openings") => "electronics-and-enclosures",
        Some("library-drives") => "belts-chains-and-reducers",
        Some("library-components") => "components",
        Some("library-structure") => "structure",
        _ if key == "add-case" => "cases-that-close",
        _ if key == crate::forms_photo::KEY => "pockets-from-a-photo",
        _ if key == "add-drawer-bins" || key == "add-drawer-base" => "drawers",
        Some("library-containers") if key != "add-box-lid" => "containers",
        Some("library-containers") => "box-with-a-lid",
        Some("library-holders") => "hooks-and-holders",
        Some("library-hoses") => "nozzles-and-adapters",
        Some("library-grids") => "storage-grids",
        Some("library-tests") => "test-prints",
        _ if key == "modify-split" => "splitting-a-big-part",
        _ if key == "modify-cut-seat" => "seats-for-components",
        _ if ["add-snap-hook", "add-snap-clip", "add-living-hinge"].contains(&key) => "snap-fits-and-living-hinges",
        Some("library-springs") => "springs",
        _ => "forms",
    }
}

/// The form, in its card.
pub fn panel(app: &mut App, ui: &mut Ui) {
    if crate::strength::is_open(app) {
        crate::strength::panel(app, ui);
        return;
    }
    let Some(mut form) = app.form.take() else { return };
    let skin = app.skin.clone();
    let from_library = form.remake.is_none() && crate::library::group_of(form.key).is_some();
    let key = form.key;
    let (mut back, mut look) = (false, None);
    let mut opening = |ui: &mut Ui| {
        back = from_library && ui.button(format!("{}  {}", icon::BOOKS, tr("tools-library"))).on_hover_text(tr("form-back")).clicked();
        ui.add(egui::Label::new(RichText::new(tr(&format!("{key}-about"))).weak()).wrap());
        look = crate::proven::line(ui, &skin, key);
        ui.add_space(4.0);
    };
    let low = low(ui);
    if !low {
        opening(ui);
    }
    let mut act = false;

    let wrong = form.wrong(app);
    let refused = match (&wrong, form.current(app).map(|d| &d.result)) {
        (None, Some(Err(e))) => Some(explain(if let Body::Fields(s, _) = &form.body { Some(*s) } else { None }, e)),
        _ => None,
    };
    let problem = wrong.or(refused);
    // The gears as they were said last stay on the screen while the next
    // answer is worked out.
    let said = if matches!(form.body, Body::Match(_)) { form.done.as_ref().and_then(|d| d.result.as_ref().ok()).map(|r| r.1.clone()) } else { None };
    let hot = form.hot;
    let mut now_hot = "";
    let mut pick = form.pick;
    let mut more = form.more;
    let mut table = None;
    let mut play = None;
    let mut keep = None;
    let mut unseen = None;
    // The values scroll when the window is low, so that the button is always seen.
    let above = ui.cursor().top() - ui.min_rect().top();
    let room = (ui.clip_rect().height() - above - if low { 20.0 } else { skin.sized(HEADING) } - below(ui)).max(if low { 60.0 } else { 150.0 });
    egui::ScrollArea::vertical().id_salt(form.key).max_height(room).auto_shrink([false, true]).show(ui, |ui| {
        if low {
            opening(ui);
        }
        if let Some(r) = &mut form.remake {
            r.show(ui, &skin);
        }
        // A form asked for by key is filled in by key: start at its first field.
        if ui.is_visible() && std::mem::take(&mut form.focus) && crate::access::by_key(ui.ctx()) {
            crate::access::first(ui);
        }
        match &mut form.body {
            Body::Fields(spec, v) => {
                crate::forms_pictures::show(ui, &skin, spec.key, v, hot);
                let (remake, sums) = (form.remake.as_ref(), &mut form.sums);
                let left_out = |f: &Field| f.ctl == Ctl::Fixed || remake.is_some_and(|r| r.leaves_out(spec, f));
                let mut rows = |ui: &mut Ui, v: &mut Values, more: bool| {
                    for f in spec.fields.iter().filter(|f| f.more == more && !left_out(f)) {
                        if !spec.shows(f, v) {
                            continue;
                        }
                        let say = problem.as_ref().filter(|p| p.0 == f.name).map(|p| p.1.as_str());
                        if field(app, ui, f, spec.key, (v, sums), &mut pick, say) {
                            now_hot = f.name;
                        }
                    }
                };
                rows(ui, v, false);
                // What is wrong must not stay hidden under More.
                if spec.fields.iter().any(|f| f.more && problem.as_ref().is_some_and(|p| p.0 == f.name)) {
                    more = true;
                }
                if spec.fields.iter().any(|f| f.more && !left_out(f) && spec.shows(f, v)) {
                    let inside: Vec<&str> = spec.fields.iter().filter(|f| f.more && !left_out(f) && spec.shows(f, v)).map(|f| f.label).collect();
                    if crate::ui::fold_line(ui, more, &tr("form-more"), &crate::ui::names(&inside)) {
                        more = !more;
                    }
                    if more {
                        rows(ui, v, true);
                    }
                }
            }
            Body::Gear(d) => {
                crate::gear_form::show(app, ui, d);
            }
            Body::Fastener(s) => crate::library::fastener_form(ui, s),
            Body::Board(d) => crate::library::board_form(app, ui, d),
            Body::Strength => {}
            Body::Match(m) => act |= crate::gear_match::show(app, ui, m, said.as_ref()),
        }
        form.more = more;
        form.hot = now_hot;
        if form.has_place() {
            let before = form.at;
            let hint = matches!(form.body, Body::Fastener(_)).then(|| tr("fastener-place-hint"));
            place_row(ui, &tr("form-where"), hint.as_deref(), |ui| point(ui, &skin, &mut form.at, &tr("form-where"), WHERE, &mut pick));
            form.placed |= before != form.at;
            crate::placing::size_row(app, ui, &mut form);
        }
        if let (None, Some(Done { result: Ok((_, answer, _)), .. }), Body::Fields(spec, v)) = (&problem, &form.done, &form.body) {
            if spec.key == crate::running::KEY {
                play = crate::running::show(app, ui, answer);
            }
            // A warning further down than can be seen is said above the button.
            if ui.cursor().top() + ui.text_style_height(&egui::TextStyle::Body) > ui.clip_rect().bottom() {
                unseen = crate::forms_answers::warning(spec.tool, v, answer);
            }
            if crate::forms_answers::show(ui, &skin, spec, v, answer) {
                table = Some(crate::forms_answers::sheet(answer));
            }
            keep = crate::trials::button(app, ui, answer, v);
        }
        crate::access::follow(ui);
    });
    form.pick = pick;
    if let Some(text) = table {
        save_table(app, &text);
    }
    if let Some(run) = play {
        crate::running::toggle(app, run);
    }

    // What is wrong has a place of its own that is always there, so that
    // no field moves while numbers are typed. The field is marked.
    let why = problem.as_ref().map(|p| p.1.as_str());
    crate::terminal::refused(app, ui.ctx(), why);
    if !matches!(form.body, Body::Strength | Body::Match(_)) {
        reason(ui, &skin, why.or(unseen.as_deref()));
    }
    if form.pick.is_some() {
        ui.add(egui::Label::new(RichText::new(format!("{}  {}", icon::CROSSHAIR, click_words(&form))).color(skin.accent_2).small()).wrap());
    }

    let label = match &mut form.body {
        _ if form.remake.is_some() => "do-remake",
        Body::Fields(s, _) => s.button,
        Body::Gear(d) if d.pairs() => "gear-add-pair",
        Body::Gear(_) => "gear-add",
        Body::Fastener(s) => crate::library::fastener_button(s),
        Body::Board(d) => d.what.button(),
        Body::Strength => "",
        Body::Match(_) => "do-match-gears",
    };
    if !label.is_empty() || form.running.is_some() {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if !label.is_empty() {
                let button = ui.add_enabled_ui(problem.is_none(), |ui| crate::start::seen(crate::ui::primary_button(ui, &skin, &tr(label)), "form-do")).inner;
                let button = match &problem {
                    Some((_, why)) => button.on_disabled_hover_text(why),
                    None => button.on_hover_text(tr("form-enter")),
                };
                act |= button.clicked();
            }
            // Working for longer than a moment is worth saying.
            if form.running.is_some() {
                ui.spinner();
            }
        });
    }
    app.form = Some(form);
    if let Some(own) = keep {
        crate::trials::keep(app, own);
    }
    if act {
        apply(app);
    } else if back {
        close_to_library(app);
    } else if let Some(word) = look {
        app.form = None;
        crate::library::open(app, crate::library::PROVEN);
        app.library.proven.about(word);
    }
}

/// The heading of the card with the margins of the card.
const HEADING: f32 = 64.0;

/// Whether the card has so little height that what is above the values must
/// scroll with them: otherwise nothing is left for the values, or the
/// button goes out of sight.
pub(crate) fn low(ui: &Ui) -> bool {
    ui.clip_rect().height() < 460.0
}

/// What stands under the values: the lines for what is wrong, and the
/// button.
fn below(ui: &Ui) -> f32 {
    let small = egui::TextStyle::Small.resolve(ui.style());
    ui.fonts_mut(|f| f.row_height(&small)) * 2.0 + ui.spacing().interact_size.y + 4.0 * ui.spacing().item_spacing.y + 14.0
}

/// Two short lines for what is wrong, empty or not.
fn reason(ui: &mut Ui, skin: &crate::skin::Skin, why: Option<&str>) {
    let font = egui::TextStyle::Small.resolve(ui.style());
    let high = ui.fonts_mut(|f| f.row_height(&font)) * 2.0 + 2.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), high), egui::Sense::hover());
    let Some(why) = why.filter(|w| !w.is_empty()) else { return };
    let mut job = egui::text::LayoutJob::simple(format!("{}  {why}", icon::WARNING), font, skin.warning, rect.width());
    job.wrap.max_rows = 2;
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| ui.label(job).on_hover_text(why));
}

/// Ask where to, and write a table for spreadsheets.
fn save_table(app: &mut App, text: &str) {
    let name = format!("{}.csv", app.stem());
    let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name(name).save_file() else { return };
    match gp_kernel::export::write_atomic(&path, text.as_bytes()) {
        Ok(()) => app.toast(trf("form-written", &[&path.display()]), ToastKind::Good),
        Err(e) => app.fail(trf("toast-save-failed", &[&e])),
    }
}

/// The ✕ in the card's heading.
pub fn close_button(app: &mut App, ui: &mut Ui) {
    let x = ui.add(egui::Button::new(icon::X).frame(false)).on_hover_text(tr("form-close"));
    x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("form-close")));
    if x.clicked() {
        close(app);
    }
}

/// The section of the manual about the open form.
pub fn help_section(app: &App) -> &'static str {
    app.form.as_ref().map_or("forms", |f| if f.remake.is_some() { "changing-what-a-form-made" } else { help(f.key) })
}

fn close_to_library(app: &mut App) {
    if let Some(form) = app.form.take() {
        crate::library::open(app, form.key);
    }
}

/// The name of a value on the left and its control on the right. True while
/// the pointer is on it.
pub(crate) fn row(ui: &mut Ui, name: &str, hint: Option<&str>, control: impl FnOnce(&mut Ui)) -> bool {
    let wide = ui.available_width();
    let left = (wide * 0.4).clamp(64.0, 150.0);
    let inner = ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(left, 22.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(left);
            let label = ui.add(egui::Label::new(name).wrap());
            if let Some(hint) = hint {
                label.on_hover_text(hint);
            }
        });
        ui.vertical(|ui| {
            ui.set_width((wide - left - 12.0).max(80.0));
            ui.horizontal_wrapped(control);
        });
    });
    ui.rect_contains_pointer(inner.response.rect)
}

/// The same for a place: its three numbers need the whole width, under the name.
fn place_row(ui: &mut Ui, name: &str, hint: Option<&str>, control: impl FnOnce(&mut Ui)) -> bool {
    let inner = ui.vertical(|ui| {
        let label = ui.add(egui::Label::new(name).wrap());
        if let Some(hint) = hint {
            label.on_hover_text(hint);
        }
        ui.horizontal_wrapped(control);
    });
    ui.rect_contains_pointer(inner.response.rect)
}

/// Three numbers, and a button that takes them from a click in a view.
/// `about`: what stands there, for who hears it.
fn point(ui: &mut Ui, skin: &crate::skin::Skin, at: &mut [f64; 3], about: &str, name: &'static str, pick: &mut Option<&'static str>) {
    ui.spacing_mut().item_spacing.x = 4.0;
    for (value, axis) in at.iter_mut().zip(["X ", "Y ", "Z "]) {
        ui.add(crate::number::mm(value).speed(0.2).max_decimals(2).prefix(axis));
    }
    pick_button(ui, skin, name, pick, &crate::access::of(about, &tr("form-pick-place")), "form-pick-place");
}

pub(crate) fn pick_button(ui: &mut Ui, skin: &crate::skin::Skin, name: &'static str, pick: &mut Option<&'static str>, said: &str, hint: &str) {
    let on = *pick == Some(name);
    let text = RichText::new(icon::CROSSHAIR).color(if on { skin.accent_2 } else { skin.text });
    let button = ui.add(egui::Button::selectable(on, text).frame_when_inactive(true)).on_hover_text(tr(hint));
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, said));
    if button.clicked() {
        *pick = if on { None } else { Some(name) };
    }
}

const WAYS: [([f64; 3], &str); 6] = [([1.0, 0.0, 0.0], "way-right"), ([-1.0, 0.0, 0.0], "way-left"), ([0.0, 1.0, 0.0], "way-back"), ([0.0, -1.0, 0.0], "way-front"), ([0.0, 0.0, 1.0], "way-up"), ([0.0, 0.0, -1.0], "way-down")];

/// The list of the six directions. Gives the one that was chosen.
pub(crate) fn way_list(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, now: [f64; 3]) -> (egui::Response, Option<[f64; 3]>) {
    let shown = WAYS.iter().find(|w| w.0 == now).map_or_else(|| tr("way-other"), |w| tr(w.1));
    let mut chosen = None;
    let list = egui::ComboBox::from_id_salt(salt).width(ui.available_width() - 8.0).truncate().selected_text(shown).show_ui(ui, |ui| {
        for (way, name) in WAYS {
            if ui.selectable_label(way == now, tr(name)).clicked() {
                chosen = Some(way);
            }
        }
    });
    (list.response, chosen)
}

/// The name of a part, for a list that people choose from.
fn part_name(doc: &Document, id: Id) -> String {
    doc.part(id).map_or_else(String::new, |p| p.name.clone())
}

fn joint_name(doc: &Document, id: Id) -> String {
    doc.joints.iter().find(|j| j.id == id).map_or_else(String::new, |j| format!("{} · {}", part_name(doc, j.part), j.name))
}

/// The unit of what is counted: none.
const COUNT: &str = "";

/// One field: its name, its control, and what is wrong with it under it.
fn field(app: &App, ui: &mut Ui, f: &Field, key: &str, (v, sums): (&mut Values, &mut Sums), pick: &mut Option<&'static str>, wrong: Option<&str>) -> bool {
    let skin = &app.skin;
    let salt = (key, f.name);
    let hint_key = format!("{}-hint", f.label);
    let hint = tr(&hint_key);
    let control = |ui: &mut Ui| {
        let mut value = v.get(f.name).cloned().unwrap_or(Value::Null);
        // Left to the program until a number is wanted.
        if f.auto && matches!(f.ctl, Ctl::Mm(..) | Ctl::Num(..) | Ctl::Room | Ctl::Point) {
            let mut own = !value.is_null();
            // Nothing is worked out for a limit: without a number there is none.
            let limit = f.name == "max_temp_c";
            let name = if own { String::new() } else { tr(if limit { "form-any" } else if f.ctl == Ctl::Room { "form-none" } else if f.name == "most" { "form-unknown" } else if unread(f.name, v) { "form-not-measured" } else { "form-auto" }) };
            let said = crate::access::of(&tr(f.label), &name);
            let name = if f.ctl == Ctl::Point && !own { tr("form-none") } else { name };
            if crate::ui::checkbox(ui, &mut own, name).on_hover_text(tr("form-auto-hint")).accessible_name(said.trim_end_matches(", ")).changed() {
                // A place is clicked, once one is wanted.
                if f.ctl == Ctl::Point {
                    *pick = own.then_some(f.name);
                }
                value = if own && f.ctl == Ctl::Point { json!([0, 0, 0]) } else if own { if let Some(n) = crate::trials::first(f.name, v) { json!((n * 10.0).round() / 10.0) } else if f.ctl == Ctl::Room { json!([40, 0, 10]) } else { json!(first_value(f.name, v)) } } else { Value::Null };
            }
            if !own {
                sums.remove(f.name);
                v.insert(f.name.into(), value);
                return;
            }
        }
        let number = value.as_f64().unwrap_or(0.0);
        match f.ctl {
            // Never drawn: `panel` leaves these out.
            Ctl::Fixed => {}
            Ctl::Mm(from, to) => {
                let mut n = number;
                if crate::variables::in_form(ui, f.name, sums, &mut n, (" mm", 0.1, 2), from..=to) {
                    value = json!(n);
                }
            }
            Ctl::Component(kinds) => crate::components::chooser(ui, skin, salt, kinds, &mut value),
            Ctl::Gap(from, to) | Ctl::GapAround(from, to) => {
                let (mut n, mut fit) = (number, chosen_fit(v));
                let material = cut_material(&app.doc, v);
                if matches!(f.ctl, Ctl::GapAround(..)) {
                    let bought = crate::components::around(&app.doc, v);
                    crate::fit_fields::gap_around(app, ui, key, &tr(f.label), &mut n, &mut fit, (bought, material.as_deref()), (from, to));
                } else {
                    crate::fit_fields::gap(app, ui, key, &tr(f.label), &mut n, &mut fit, material.as_deref(), (from, to));
                }
                v.insert("fit".into(), fit.map_or(Value::Null, |f| json!(f.id())));
                value = json!(n);
            }
            Ctl::Num(from, to, unit) => {
                // Units that are words are said in the user's language.
                let unit = &if unit.starts_with("unit-") { format!(" {}", tr(unit)) } else { unit.to_owned() };
                let mut n = number;
                if crate::variables::in_form(ui, f.name, sums, &mut n, (unit, ((to - from) / 500.0).clamp(0.01, 0.5), 2), from..=to) {
                    value = json!(n);
                }
            }
            Ctl::Count(from, to) => {
                let mut n = number;
                if crate::variables::in_form(ui, f.name, sums, &mut n, (COUNT, 0.1, 0), from as f64..=to as f64) {
                    value = json!(n.round() as i64);
                }
                let n = number as i64;
                if f.name == "seed" && crate::access::tip(ui.button(icon::DICE_FIVE), tr("form-seed-next")).clicked() {
                    value = json!(n % to + 1);
                }
            }
            Ctl::Odd(from, to) => {
                let mut n = number as i64;
                if ui.add(crate::number::plain(&mut n).speed(0.05).range(from..=to)).changed() {
                    value = json!(if n % 2 == 0 { if n > number as i64 { n + 1 } else { n - 1 } } else { n }.clamp(from, to));
                }
            }
            Ctl::Flag => {
                let mut on = value.as_bool().unwrap_or(false);
                if crate::ui::checkbox(ui, &mut on, "").changed() {
                    value = json!(on);
                }
            }
            Ctl::Choice(list) => {
                let now = value.as_str().unwrap_or("").to_owned();
                let shown = list.iter().find(|c| c.0 == now).map_or_else(String::new, |c| tr(c.1));
                egui::ComboBox::from_id_salt(salt).width(ui.available_width() - 8.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                    for (id, name) in list {
                        if ui.selectable_label(now == *id, tr(name)).clicked() {
                            value = json!(id);
                        }
                    }
                });
            }
            Ctl::Sizes(list) => {
                egui::ComboBox::from_id_salt(salt).selected_text(crate::measure!("{number} mm")).show_ui(ui, |ui| {
                    for size in list {
                        if ui.selectable_label(number == *size, crate::measure!("{size} mm")).clicked() {
                            value = json!(size);
                        }
                    }
                });
            }
            Ctl::Thread => {
                let now = value.as_str().unwrap_or("").to_owned();
                egui::ComboBox::from_id_salt(salt).selected_text(&now).show_ui(ui, |ui| {
                    for size in MetricSize::ALL {
                        if ui.selectable_label(now == size.name(), size.name()).clicked() {
                            value = json!(size.name());
                        }
                    }
                });
            }
            Ctl::Either(yes, no) => {
                let choices = [(Value::Null, "form-any"), (json!(true), yes), (json!(false), no)];
                let shown = choices.iter().find(|c| c.0 == value).map_or("form-any", |c| c.1);
                egui::ComboBox::from_id_salt(salt).selected_text(tr(shown)).show_ui(ui, |ui| {
                    for (choice, name) in choices {
                        if ui.selectable_label(choice == value, tr(name)).clicked() {
                            value = choice;
                        }
                    }
                });
            }
            Ctl::Color => {
                let mut own = !value.is_null();
                let name = if own { String::new() } else { tr("form-auto") };
                if crate::ui::checkbox(ui, &mut own, name).changed() {
                    value = if own { json!(hex(app.skin.accent.to_array())) } else { Value::Null };
                }
                if let Some(mut rgb) = value.as_str().and_then(read_hex) {
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        value = json!(hex([rgb[0], rgb[1], rgb[2], 255]));
                    }
                }
            }
            Ctl::Text | Ctl::LongText => {
                let mut text = value.as_str().unwrap_or("").to_owned();
                let edit = if f.ctl == Ctl::Text { egui::TextEdit::singleline(&mut text) } else { egui::TextEdit::multiline(&mut text).desired_rows(3) };
                if ui.add(edit.desired_width(ui.available_width() - 8.0)).changed() {
                    value = json!(text);
                }
            }
            Ctl::Tags => {
                let id = ui.scope_id().with(salt);
                let list = || value.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
                // What is typed is kept as typed, or a comma would vanish.
                let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(list);
                if ui.add(egui::TextEdit::singleline(&mut text).hint_text(tr("form-tags-example")).desired_width(ui.available_width() - 8.0)).changed() {
                    let words: Vec<&str> = text.split(',').map(str::trim).filter(|w| !w.is_empty()).collect();
                    value = json!(words);
                    ui.data_mut(|d| d.insert_temp(id, text));
                }
            }
            Ctl::Point => {
                let mut at: [f64; 3] = serde_json::from_value(value.clone()).unwrap_or_default();
                let before = at;
                point(ui, skin, &mut at, &tr(f.label), f.name, pick);
                if at != before {
                    value = json!(at);
                }
            }
            Ctl::Room => {
                let mut room: [f64; 3] = serde_json::from_value(value.clone()).unwrap_or_default();
                let before = room;
                for (n, key) in room.iter_mut().zip(["room-wide", "room-from", "room-to"]) {
                    ui.add(crate::number::mm(n).speed(0.2).max_decimals(2).prefix(format!("{} ", tr(key))));
                }
                if room != before {
                    value = json!(room);
                }
            }
            Ctl::CableEnd => crate::cables::end(&app.doc, ui, f.name, &tr(f.label), &mut value, |ui| pick_button(ui, skin, f.name, pick, &crate::access::of(&tr(f.label), &tr("cable-pick")), "cable-pick")),
            Ctl::Way => {
                if let Some(way) = way_list(ui, salt, serde_json::from_value(value.clone()).unwrap_or_default()).1 {
                    value = json!(way);
                }
            }
            Ctl::Axis => {
                for (axis, name) in [([1.0, 0.0, 0.0], "X"), ([0.0, 1.0, 0.0], "Y"), ([0.0, 0.0, 1.0], "Z")] {
                    let now: [f64; 3] = serde_json::from_value(value.clone()).unwrap_or_default();
                    if ui.selectable_label(now == axis, name).clicked() {
                        value = json!(axis);
                        if key == "modify-cut-plane" {
                            // Another direction: start again in the middle.
                            if let Some((lo, hi)) = v.get("part").and_then(Value::as_u64).and_then(|id| app.scene.bounds(&app.doc, Some(&[id]))) {
                                let middle = ((lo + hi) / 2.0).dot(DVec3::from_array(axis));
                                v.insert("offset".into(), json!((middle * 100.0).round() / 100.0));
                            }
                        }
                    }
                }
            }
            Ctl::Points(least) => {
                let mut list: Vec<[f64; 3]> = serde_json::from_value(value.clone()).unwrap_or_default();
                let before = list.clone();
                let mut gone = None;
                for (i, at) in list.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        for (value, axis) in at.iter_mut().zip(["X", "Y", "Z"]) {
                            // A row of the list has no name of its own to read.
                            ui.add(crate::number::mm(value).speed(0.2).max_decimals(2)).accessible_name(format!("{} {}, {axis}", tr(f.label), i + 1));
                        }
                        if before.len() > least && crate::access::tip(ui.add(egui::Button::new(icon::X).frame(false)), tr("form-point-remove")).accessible_name(format!("{} {}, {}", tr(f.label), i + 1, tr("form-point-remove"))).clicked() {
                            gone = Some(i);
                        }
                    });
                    ui.end_row();
                }
                gone.map(|i| list.remove(i));
                if ui.button(format!("{}  {}", icon::PLUS, tr("form-point-add"))).clicked() {
                    // On from the last two, so that it is seen at once.
                    // A script may have left the list empty.
                    let n = list.len();
                    let last = list.last().map_or(DVec3::ZERO, |p| DVec3::from_array(*p));
                    let step = if n > 1 { last - DVec3::from_array(list[n - 2]) } else { DVec3::X * 10.0 };
                    list.push((last + step).to_array());
                }
                if list != before {
                    value = json!(list);
                }
            }
            Ctl::Part | Ctl::TurningPart | Ctl::Gear | Ctl::SpringPart | Ctl::DrawnPart => {
                let now = value.as_u64();
                let shown = now.map_or_else(|| tr(if f.auto { "form-none" } else { "form-choose" }), |id| part_name(&app.doc, id));
                let wide = (ui.available_width() - 44.0).max(70.0);
                // Long names are cut, so that the button stays beside the list.
                ui.allocate_ui(Vec2::new(wide, ui.spacing().interact_size.y), |ui| egui::ComboBox::from_id_salt(salt).width(wide).truncate().selected_text(shown).show_ui(ui, |ui| {
                    if f.auto && ui.selectable_label(now.is_none(), tr("form-none")).clicked() {
                        value = Value::Null;
                    }
                    for id in parts_for(&app.doc, f.ctl) {
                        if ui.push_id(id, |ui| ui.selectable_label(now == Some(id), part_name(&app.doc, id))).inner.clicked() {
                            value = json!(id);
                        }
                    }
                }));
                pick_button(ui, skin, f.name, pick, &crate::access::of(&tr(f.label), &tr("form-pick-part")), "form-pick-part");
            }
            Ctl::OnBoard => {
                let board = v.get("part").and_then(Value::as_u64).and_then(|id| app.doc.part(id)).and_then(|p| match &p.shape {
                    gp_kernel::shape::Shape::Device(key) => gp_kernel::devices::find(key),
                    _ => None,
                });
                let names: Vec<&str> = board.iter().flat_map(|d| &d.components).map(|c| c.name.as_str()).collect();
                let now = value.as_str().filter(|n| names.contains(n)).map(str::to_owned);
                value = now.as_ref().map_or(Value::Null, |n| json!(n));
                ui.add_enabled_ui(!names.is_empty(), |ui| {
                    let shown = now.clone().unwrap_or_else(|| tr("form-hot-whole"));
                    egui::ComboBox::from_id_salt(salt).width(ui.available_width() - 8.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                        if ui.selectable_label(now.is_none(), tr("form-hot-whole")).clicked() {
                            value = Value::Null;
                        }
                        for (i, name) in names.iter().enumerate() {
                            if ui.push_id(i, |ui| ui.selectable_label(now.as_deref() == Some(name), *name)).inner.clicked() {
                                value = json!(name);
                            }
                        }
                    });
                }).response.on_disabled_hover_text(tr("form-hot-no-board"));
            }
            Ctl::Parts => {
                let ids: Vec<Id> = serde_json::from_value(value.clone()).unwrap_or_default();
                let mut left: Vec<Id> = ids.iter().copied().filter(|id| app.doc.part(*id).is_some()).collect();
                left.retain(|id| {
                    let name = part_name(&app.doc, *id);
                    let chip = ui.push_id(id, |ui| ui.add(egui::Button::new(format!("{name}  {}", icon::X)).wrap_mode(egui::TextWrapMode::Extend))).inner;
                    !chip.on_hover_text(tr("form-leave-out")).accessible_name(format!("{}: {name}", tr("form-leave-out"))).clicked()
                });
                let others: Vec<Id> = app.selection.iter().copied().filter(|id| Some(*id) != v.get("body").and_then(Value::as_u64)).collect();
                if others != left && !others.is_empty() && ui.button(tr("form-take-selected")).on_hover_text(tr("form-take-selected-hint")).clicked() {
                    left = others;
                }
                if left != ids {
                    value = json!(left);
                }
                if left.is_empty() && f.auto && app.selection.is_empty() {
                    ui.label(RichText::new(tr("form-none-selected")).weak());
                }
            }
            Ctl::Joint | Ctl::LinkedJoint => {
                let now = value.as_u64();
                let shown = now.map_or_else(|| tr("form-choose"), |id| joint_name(&app.doc, id));
                egui::ComboBox::from_id_salt(salt).width(ui.available_width() - 8.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                    for id in joints_for(&app.doc, f.ctl) {
                        if ui.push_id(id, |ui| ui.selectable_label(now == Some(id), joint_name(&app.doc, id))).inner.clicked() {
                            value = json!(id);
                        }
                    }
                });
            }
            Ctl::Material => {
                let now = value.as_str().unwrap_or("").to_owned();
                let shown = gp_kernel::materials::find(&now).map_or(now.as_str(), |m| m.name.as_str());
                egui::ComboBox::from_id_salt(salt).width(ui.available_width() - 8.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                    for m in gp_kernel::materials::library() {
                        if ui.selectable_label(m.id == now, m.name.as_str()).clicked() {
                            value = json!(m.id);
                        }
                    }
                });
            }
            Ctl::Chain => {
                let nozzle = crate::forms_table::num(v, "nozzle");
                crate::forms_chain::chain(ui, skin, &mut value, nozzle, v.contains_key(crate::forms_chain::FROM), f.name, pick);
            }
            // It changes more than this one value.
            Ctl::Drawer => return crate::forms_drawer::show(ui, skin, v),
            Ctl::Sheet => return crate::forms_photo::show(ui, skin, v),
            Ctl::Photo => {
                let path = std::path::PathBuf::from(value.as_str().unwrap_or(""));
                if ui.button(format!("{}  {}", icon::IMAGE, tr("cmd-browse"))).clicked()
                    && let Some(path) = rfd::FileDialog::new().add_filter(tr("form-photo"), &crate::forms_photo::ENDINGS).pick_file()
                {
                    return crate::forms_photo::choose(v, &path);
                }
                if let Some(name) = path.file_name() {
                    ui.add(egui::Label::new(name.to_string_lossy()).truncate()).on_hover_text(path.display().to_string());
                }
            }
            Ctl::Motion => crate::forms_chain::motion(ui, skin, &mut value, v.get("between").and_then(Value::as_str).unwrap_or("stop")),
            Ctl::Prices => crate::forms_chain::prices(app, ui, &mut value, v),
            Ctl::SpringMaterial => {
                let now = value.as_str().unwrap_or("").to_owned();
                let metals = gp_kernel::springs::METALS.map(|m| (m, tr(&format!("metal-{m}"))));
                let printed = gp_kernel::materials::library().iter().map(|m| (m.id.as_str(), m.name.clone()));
                let all: Vec<(&str, String)> = printed.chain(metals).collect();
                let shown = all.iter().find(|m| m.0 == now).map_or(now.clone(), |m| m.1.clone());
                egui::ComboBox::from_id_salt(salt).width(ui.available_width() - 8.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                    for (id, name) in &all {
                        if ui.selectable_label(*id == now, name).clicked() {
                            value = json!(id);
                            // Wire that is bought is round; flat wire prints better.
                            if let Some(section) = v.get_mut("section") {
                                *section = json!(if gp_kernel::springs::is_metal(id) { "round" } else { "flat" });
                            }
                        }
                    }
                });
            }
            Ctl::Folder | Ctl::File(_) => {
                if ui.button(format!("{}  {}", icon::FOLDER_OPEN, tr("cmd-browse"))).clicked() {
                    let dialog = rfd::FileDialog::new();
                    let found = match f.ctl {
                        Ctl::File(ending) => dialog.add_filter(ending, &[ending]).pick_file(),
                        _ => dialog.pick_folder(),
                    };
                    if let Some(path) = found {
                        value = json!(path.display().to_string());
                    }
                }
                let path = std::path::Path::new(value.as_str().unwrap_or(""));
                if let Some(name) = path.file_name() {
                    ui.add(egui::Label::new(name.to_string_lossy()).truncate()).on_hover_text(path.display().to_string());
                }
            }
        }
        if v.get(f.name) != Some(&value) && !(value.is_null() && !v.contains_key(f.name)) {
            if key == "modify-cut-seat" && f.name == "component" {
                // Another component may want another kind of fit.
                v.remove("fit");
            }
            v.insert(f.name.into(), value);
        }
    };
    let hint = (hint != hint_key).then_some(hint.as_str());
    let top = ui.cursor().min;
    let over = if matches!(f.ctl, Ctl::Point | Ctl::CableEnd | Ctl::Chain | Ctl::Motion | Ctl::Drawer | Ctl::Sheet | Ctl::Prices) { place_row(ui, &tr(f.label), hint, control) } else { row(ui, &tr(f.label), hint, control) };
    // A bar beside the field; the words are at the button.
    if wrong.is_some() {
        let bar = egui::Rect::from_min_max(top - egui::vec2(5.0, 0.0), egui::pos2(top.x - 2.0, ui.min_rect().bottom()));
        ui.painter().rect_filled(bar, 1.0, skin.warning);
    }
    over
}

/// The kind of fit chosen in a form.
fn chosen_fit(v: &Values) -> Option<Fit> {
    v.get("fit").and_then(Value::as_str).and_then(|s| Fit::parse(s).ok())
}

/// The material of the part that a form cuts into.
fn cut_material(doc: &Document, v: &Values) -> Option<String> {
    let Some(id) = v.get("body").or_else(|| v.get("socket_part")).or_else(|| v.get("target")) else {
        // What is made new says it itself.
        return v.get("material")?.as_str().map(str::to_owned);
    };
    let id = id.as_u64()?;
    doc.part(id)?.material.clone()
}

/// A chosen fit has the gap of the printer as it is set now.
fn follow_printer(app: &App, form: &mut Form) {
    if let Body::Gear(d) = &mut form.body {
        crate::fit_fields::follow_teeth(app, d);
    }
    let Body::Fields(spec, v) = &mut form.body else { return };
    // The nozzle was taken when the form opened; the printer may change.
    if crate::forms_table::wants_nozzle(spec.tool) && v.contains_key("nozzle") {
        v.insert("nozzle".into(), json!(app.settings.print.nozzle));
    }
    let Some((f, range)) = spec.fields.iter().find_map(|f| Some((f, f.ctl.gap()?))) else { return };
    if spec.key == "modify-cut-seat" && !v.contains_key("fit") {
        crate::components::usual_fit(&app.doc, v);
    }
    if let Some(fit) = chosen_fit(v) {
        let material = cut_material(&app.doc, v);
        let bought = if matches!(f.ctl, Ctl::GapAround(..)) { crate::components::around(&app.doc, v) } else { None };
        v.insert(f.name.into(), json!(crate::fit_fields::follow_around(app, fit, bought, material.as_deref(), range)));
    }
}

/// A number to start from when one is no longer left to the program: what
/// the program would have taken.
/// Whether a number is one that people measure: nothing is worked out for it
/// when it is not given.
fn unread(name: &str, v: &Values) -> bool {
    match name {
        "moved" | "raised" | "took" | "went" | "thickness" if v.contains_key("test") || ["took", "went"].contains(&name) => true,
        "weight" => v.get("test").and_then(Value::as_str).is_some_and(|t| ["break", "layers"].contains(&t)),
        _ => false,
    }
}

fn first_value(name: &str, v: &Values) -> f64 {
    let n = |name: &str| crate::forms_table::num(v, name);
    let first = match name {
        "height" => 10.0,
        "size" => 8.0,
        "most" | "wind" => 90.0,
        "wheel_diameter" => 50.0,
        "friction" => gp_kernel::trials::USUAL_FRICTION,
        "took" => 10.0,
        "went" => 100.0,
        "weight" => 200.0,
        "to" => 0.0,
        "tooth_depth" => std::f64::consts::PI * n("diameter") / n("teeth").max(1.0) * 0.3,
        "pin_diameter" => n("crank_radius") / 5.0,
        "stem_diameter" | "stem_length" => n("diameter") / 2.0,
        "max_temp_c" => 60.0,
        "top_diameter" => n("diameter") * 0.7,
        "wire_height" => n("wire"),
        "shown_length" => n("length") - n("travel"),
        "gap" => 0.5,
        "ring" => (n("diameter") * 0.1).max(1.2),
        _ => 0.0,
    };
    (first * 10.0).round() / 10.0
}

fn hex(c: [u8; 4]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn read_hex(text: &str) -> Option<[u8; 3]> {
    let part = |at: usize| u8::from_str_radix(text.get(at..at + 2)?, 16).ok();
    Some([part(1)?, part(3)?, part(5)?])
}

/// The command with this name, if it has a form.
pub fn known(key: &str) -> Option<&'static str> {
    let own = crate::library::THINGS.iter().map(|t| t.key);
    own.chain(crate::forms_table::SPECS.iter().map(|s| s.key)).chain([crate::gear_match::KEY]).find(|k| *k == key)
}

/// Change a value of the open form by its name, for scripts and tests.
pub fn set(app: &mut App, name: &str, value: &str) {
    if crate::strength::is_open(app) {
        crate::strength::set(app, name, value);
        return;
    }
    let value: Value = serde_json::from_str(value).unwrap_or_else(|_| json!(value));
    if let (WHERE, Some(form), Ok(at)) = (name, app.form.as_mut().filter(|f| f.has_place()), serde_json::from_value(value.clone())) {
        (form.at, form.placed) = (at, true);
        return;
    }
    match app.form.as_mut().map(|f| &mut f.body) {
        Some(Body::Fields(_, v)) => {
            v.insert(name.into(), value);
            crate::forms_drawer::follow(v);
        }
        Some(Body::Gear(d)) if name == "teeth" => d.spec.teeth = value.as_u64().unwrap_or(20) as u32,
        Some(Body::Match(m)) if name == "ratio" => m.ratio = value.as_f64(),
        Some(Body::Match(m)) if name == "change" => m.change = gp_kernel::gear_train::Change::ALL.into_iter().find(|c| value == c.name()),
        Some(Body::Board(d)) => d.picked = value.as_str().map(str::to_owned),
        _ => {}
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::forms_table::SPECS;

    /// Two boxes with hinges that are linked, the first selected.
    pub(crate) fn app(name: &str) -> (App, egui::Context) {
        let (mut app, ctx) = crate::command::tests::app(name);
        for i in 0..2 {
            app.run_command("add_box", json!({"width": 30, "depth": 30, "height": 30, "position": [i * 32, 0, 0]})).unwrap();
        }
        let ids: Vec<Id> = app.doc.parts.iter().map(|p| p.id).collect();
        for id in &ids {
            app.run_command("add_joint", json!({"part": id, "kind": "hinge", "origin": [0, 0, 0], "axis": [0, 0, 1]})).unwrap();
        }
        let joints: Vec<Id> = app.doc.joints.iter().map(|j| j.id).collect();
        app.run_command("link_joints", json!({"driver": joints[0], "driven": joints[1]})).unwrap();
        // Two gears that already run together, out of the way.
        app.run_command("add_gear_pair", json!({"module": 2, "teeth": 16, "mate_teeth": 24, "position": [0, 200, 0]})).unwrap();
        app.selection = ids;
        app.build_parts();
        (app, ctx)
    }

    /// Let the thread finish and take what it found.
    pub(crate) fn settle(app: &mut App) {
        for _ in 0..8000 {
            tick(app);
            let form = app.form.as_ref().unwrap();
            if form.running.is_none() && (form.current(app).is_some() && (form.placed || !form.has_place()) || form.wrong(app).is_some()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the form never got an answer");
    }

    /// Those that need a file or a folder from the disk, or a bought part.
    fn needs_file(key: &str) -> bool {
        ["add-board-outline", "add-traced-tray", "file-publish", "modify-cut-seat"].contains(&key)
    }

    #[test]
    fn every_command_with_a_raw_form_has_a_real_one() {
        for (key, tool) in crate::command::forms() {
            let spec = find(key).unwrap_or_else(|| panic!("{key} has no form"));
            assert_eq!(spec.tool, tool, "{key}");
        }
        for t in &crate::library::THINGS {
            assert!(!matches!(t.make, Make::Form(_)) || find(t.key).is_some(), "{} has no form", t.key);
        }
    }

    #[test]
    fn every_field_exists_has_a_name_and_few_are_shown() {
        let tools = gp_kernel::api::tools();
        for lang in ["en", "ru"] {
            let has = |key: &str| assert_ne!(crate::i18n::tr_in(lang, key), key, "no text for {key} ({lang})");
            for spec in SPECS {
                let schema = &tools.iter().find(|t| t.name == spec.tool).unwrap().input_schema;
                has(&format!("{}-about", spec.key));
                if spec.does != Does::Answers {
                    has(spec.button);
                }
                for f in spec.fields {
                    has(f.label);
                    let prop = &schema["properties"][f.name];
                    assert!(prop.is_object(), "{} has no {}", spec.tool, f.name);
                    if let Ctl::Choice(list) = f.ctl {
                        list.iter().for_each(|c| has(c.1));
                        // Several things of the Library can share a command; each offers what suits it.
                        let shared = SPECS.iter().filter(|s| s.tool == spec.tool).count() > 1;
                        for option in prop["enum"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                            assert!(shared || list.iter().any(|c| c.0 == option), "{}: {} cannot be {option}", spec.key, f.name);
                        }
                    }
                }
                for need in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    assert!(need == WHERE || spec.fields.iter().any(|f| f.name == need), "{} does not ask for {need}", spec.key);
                }
                // The place of new parts is one more line.
                let values = usual(spec.key).as_object().cloned().unwrap();
                let shown = spec.fields.iter().filter(|f| !f.more && spec.shows(f, &values)).count();
                assert!(shown <= 6, "{} shows {shown} fields", spec.key);
            }
        }
        for t in &crate::library::THINGS {
            assert_ne!(tr(&format!("{}-about", t.key)), format!("{}-about", t.key));
        }
    }

    #[test]
    fn every_form_works_as_it_opens_and_is_shown_first() {
        let (mut app, ctx) = app("open");
        let keys = SPECS.iter().map(|s| s.key).chain(["add-gear", "add-ring", "add-rack", "add-worm", "add-worm-wheel", "add-bevel", "add-bolt", "add-nut", "add-washer", "add-standoff"]);
        for key in keys.filter(|k| !needs_file(k)) {
            app.end_frame(&ctx);
            let before = app.doc.clone();
            open(&mut app, key);
            if key == "joint-curve" {
                set(&mut app, "between", "through");
            }
            if key == "modify-split" {
                // It has room for it whole.
                set(&mut app, "pieces_x", "2");
            }
            if key == "joint-link" {
                // They are linked one to one already.
                set(&mut app, "ratio", "2");
            }
            settle(&mut app);
            let form = app.form.as_ref().unwrap();
            assert_eq!(form.wrong(&app), None, "{key}");
            let done = form.current(&app).unwrap_or_else(|| panic!("{key} is not worked out"));
            assert!(done.result.is_ok(), "{key}: {:?}", done.result.as_ref().err());
            assert_eq!(app.doc, before, "{key} changed the project before it was asked to");
            let does = form.does();
            match does {
                Does::Adds => assert!(preview(&app).is_some_and(|p| p.bounds().is_some()), "{key} shows nothing"),
                Does::Changes if !key.starts_with("joint-") || key == "joint-ball" => assert!(preview(&app).is_some_and(|p| p.bounds().is_some()), "{key} shows nothing"),
                _ => {}
            }
            apply(&mut app);
            if does == Does::Answers {
                assert!(app.form.is_some());
                close(&mut app);
                continue;
            }
            assert!(app.form.is_none(), "{key} stays open: {:?}", app.toasts.last().map(|t| &t.text));
            assert_ne!(app.doc, before, "{key} did nothing");
            // One step back takes all of it away.
            app.end_frame(&ctx);
            app.undo();
            assert_eq!(app.doc.parts, before.parts, "{key}");
            app.selection = before.parts.iter().map(|p| p.id).collect();
        }
    }

    #[test]
    fn a_belt_goes_on_the_selected_shafts_but_not_on_gears() {
        let (mut app, _ctx) = app("shafts");
        let all: Vec<Id> = app.doc.parts.iter().map(|p| p.id).collect();
        for (chosen, on_them) in [(&all[..2], true), (&all[..], false)] {
            app.selection = chosen.to_vec();
            open(&mut app, "add-belt-drive");
            settle(&mut app);
            let form = app.form.as_ref().unwrap();
            let Body::Fields(_, v) = &form.body else { panic!("no fields") };
            assert_eq!(v.get("shafts") == Some(&json!(chosen)), on_them, "{chosen:?}");
            let done = form.current(&app).unwrap();
            assert!(done.result.is_ok(), "{:?}", done.result.as_ref().err());
            close(&mut app);
        }
    }

    #[test]
    fn a_chosen_fit_follows_the_printer_and_a_typed_number_does_not() {
        let (mut app, _ctx) = app("fits");
        open(&mut app, "add-box-lid");
        let gap = |app: &App| match &app.form.as_ref().unwrap().body {
            Body::Fields(_, v) => (v["clearance"].as_f64().unwrap(), v["fit"].clone()),
            _ => panic!("no fields"),
        };
        settle(&mut app);
        let (first, fit) = gap(&app);
        assert!(fit.is_string());
        app.settings.print.nozzle = 0.8;
        settle(&mut app);
        assert!(gap(&app).0 > first);
        if let Body::Fields(_, v) = &mut app.form.as_mut().unwrap().body {
            v.insert("clearance".into(), json!(0.33));
            v.insert("fit".into(), Value::Null);
        }
        app.settings.print.nozzle = 0.4;
        settle(&mut app);
        assert_eq!(gap(&app).0, 0.33);
        apply(&mut app);
        let note = app.doc.parts.iter().flat_map(|p| &p.fits).next().unwrap();
        assert_eq!((note.gap, note.by), (0.33, By::Typed));
    }

    #[test]
    fn a_form_does_not_follow_into_another_project() {
        let (mut app, _ctx) = app("tabs");
        app.new_tab(Document::default(), None);
        app.run_command("add_box", json!({"width": 9, "depth": 9, "height": 9})).unwrap();
        app.switch_tab(0);
        for go in [|a: &mut App| a.switch_tab(1), |a: &mut App| a.new_tab(Document::default(), None)] {
            app.switch_tab(0);
            app.selection = vec![app.doc.parts[0].id];
            open(&mut app, "modify-cut-plane");
            assert!(app.form.is_some());
            go(&mut app);
            assert!(app.form.is_none());
        }
    }

    #[test]
    fn a_locked_part_is_not_changed_by_a_form() {
        let (mut app, _ctx) = app("locked");
        let id = app.doc.parts[0].id;
        app.selection = vec![id];
        app.doc.part_mut(id).unwrap().locked = true;
        let before = app.doc.clone();
        open(&mut app, "modify-cut-plane");
        settle(&mut app);
        let form = app.form.as_ref().unwrap();
        assert_eq!(form.current(&app).unwrap().result.as_ref().err().map(String::as_str), Some(crate::forms_table::LOCKED));
        apply(&mut app);
        assert!(app.doc == before && app.form.is_some());
        app.doc.part_mut(id).unwrap().locked = false;
        settle(&mut app);
        apply(&mut app);
        assert!(app.doc != before && app.form.is_none());
    }

    #[test]
    fn a_deleted_part_is_forgotten_before_its_number_is_used_again() {
        let (mut app, _ctx) = app("gone");
        let id = app.doc.parts[0].id;
        app.selection = vec![id];
        open(&mut app, "modify-cut-plane");
        app.doc.parts.retain(|p| p.id != id);
        tick(&mut app);
        let Body::Fields(_, v) = &app.form.as_ref().unwrap().body else { panic!() };
        assert!(v.get("part").is_none());
    }

    #[test]
    fn what_a_form_has_just_made_suits_the_printer_it_was_made_for() {
        use gp_kernel::fits::{State, report};
        for (nozzle, module) in [(0.4, 2.0), (0.8, 1.0), (0.8, 3.0), (0.2, 0.5)] {
            let (mut app, _ctx) = app("suits");
            app.settings.print.nozzle = nozzle;
            for key in ["add-gear", "add-planetary", "add-gearbox", "add-strain-wave"] {
                app.selection.clear();
                app.doc = Document::default();
                open(&mut app, key);
                match &mut app.form.as_mut().unwrap().body {
                    Body::Gear(d) => (d.spec.module, d.spec.bore) = (module, 0.0),
                    Body::Fields(_, v) if key == "add-gearbox" => drop(v.insert("torque".into(), json!(20))),
                    _ => {}
                }
                settle(&mut app);
                apply(&mut app);
                assert!(app.form.is_none(), "{key}: {:?}", app.toasts.last().map(|t| &t.text));
                let places = report(&app.doc, None, &app.settings.print.conditions(), &app.fonts);
                assert!(!places.is_empty(), "{key}");
                for p in places.iter().filter(|p| p.kind != Kind::Bore) {
                    assert!(p.state == State::Suits && p.by == By::Named, "{key} with {nozzle}: {p:?}");
                }
            }
        }
    }

    #[test]
    fn a_bearing_goes_into_the_wall_that_is_clicked_and_gets_its_seat() {
        let (mut app, ctx) = app("bearing");
        let block = app.doc.parts[0].id;
        // With one part selected it goes into the middle of its top.
        app.selection = vec![block];
        open(&mut app, "add-bearing");
        settle(&mut app);
        let (lo, hi) = app.scene.bounds(&app.doc, Some(&[block])).unwrap();
        let form = app.form.as_ref().unwrap();
        assert_eq!(form.at, [(lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, hi.z]);
        assert_eq!(form.wrong(&app), None);
        assert!(form.current(&app).unwrap().result.is_ok());
        close(&mut app);

        // With nothing selected it stands on the plate until a wall is clicked.
        app.selection.clear();
        open(&mut app, "add-bearing");
        settle(&mut app);
        let Body::Fields(_, v) = &app.form.as_ref().unwrap().body else { panic!() };
        assert_eq!(v["mount"], "plate");
        app.form.as_mut().unwrap().pick = Some(WHERE);
        assert!(wants_wall(&app));
        let side = app.doc.parts[1].id;
        picked(&mut app, DVec3::new(47.0, 0.0, 15.0), Some(side), Some(-DVec3::Y));
        settle(&mut app);
        let Body::Fields(_, v) = &app.form.as_ref().unwrap().body else { panic!() };
        assert_eq!((&v["mount"], &v["body"], &v["direction"]), (&json!("face"), &json!(side), &json!([0.0, 1.0, 0.0])));
        let gap = v["clearance"].as_f64().unwrap();
        let before = app.doc.clone();
        apply(&mut app);
        assert!(app.form.is_none(), "{:?}", app.toasts.last().map(|t| &t.text));
        // The seat is cut, and what was agreed on is remembered.
        let part = app.doc.part(side).unwrap();
        assert_ne!(Some(part), before.part(side));
        assert_eq!((part.fits.last().unwrap().gap, part.fits.last().unwrap().fit), (gap, Fit::Press));
        let bearing = app.doc.parts.last().unwrap().id;
        assert_eq!(app.selection, [bearing]);
        app.build_parts();
        app.end_frame(&ctx);

        // A second seat, for the same bearing in the part beside it.
        assert_eq!(crate::command::why_not(&app, "modify-cut-seat"), None);
        open(&mut app, "modify-cut-seat");
        settle(&mut app);
        let Body::Fields(_, v) = &app.form.as_ref().unwrap().body else { panic!() };
        assert_eq!((&v["component"], &v["target"], &v["fit"]), (&json!(bearing), &json!(side), &json!("press")));
        // Nothing is left to cut there, and it is said so.
        let form = app.form.as_ref().unwrap();
        let error = form.current(&app).unwrap().result.as_ref().err().unwrap();
        assert_eq!(explain(find("modify-cut-seat"), error).0, "target");
    }

    #[test]
    fn a_gusset_goes_into_the_corner_of_two_clicked_faces() {
        let (mut app, _) = app("gusset");
        app.run_command("add_box", json!({"width": 60, "depth": 30, "height": 5, "position": [0, 100, 0]})).unwrap();
        app.run_command("add_box", json!({"width": 5, "depth": 30, "height": 40, "position": [-27.5, 100, 0]})).unwrap();
        let ids: Vec<Id> = app.doc.parts.iter().rev().take(2).map(|p| p.id).collect();
        app.run_command("combine", json!({"operation": "join", "ids": ids})).unwrap();
        app.build_parts();
        let corner = app.doc.parts.last().unwrap().id;
        open(&mut app, "add-gusset");
        app.form.as_mut().unwrap().pick = Some("first");
        picked(&mut app, DVec3::new(0.0, 100.0, 5.0), Some(corner), Some(DVec3::Z));
        assert_eq!(app.form.as_ref().unwrap().pick, Some("second"));
        picked(&mut app, DVec3::new(-25.0, 100.0, 20.0), Some(corner), Some(DVec3::X));
        settle(&mut app);
        let form = app.form.as_ref().unwrap();
        assert_eq!((form.pick, form.wrong(&app)), (None, None));
        let count = app.doc.parts.len();
        apply(&mut app);
        assert!(app.form.is_none(), "{:?}", app.toasts.last().map(|t| &t.text));
        assert_eq!(app.doc.parts.len(), count, "it is joined to the part");
        assert_eq!(app.selection, [corner]);
    }

    #[test]
    fn new_parts_stand_beside_the_others() {
        let (mut app, _) = app("free");
        open(&mut app, "add-ratchet");
        settle(&mut app);
        let (lo, hi) = preview(&app).unwrap().bounds().unwrap();
        for part in &app.doc.parts {
            let (a, b) = app.scene.bounds(&app.doc, Some(&[part.id])).unwrap();
            assert!(lo.x > b.x || hi.x < a.x || lo.y > b.y || hi.y < a.y, "it stands in {}", part.name);
        }
        // Where it was put by hand is kept.
        let form = app.form.as_mut().unwrap();
        form.at = [0.0, 80.0, 0.0];
        settle(&mut app);
        assert_eq!(app.form.as_ref().unwrap().at, [0.0, 80.0, 0.0]);
    }

    #[test]
    fn what_grows_over_the_edge_of_the_plate_moves_back_onto_it() {
        let (mut app, _) = app("edge");
        app.doc.parts.clear();
        app.doc.joints.clear();
        app.doc.links.clear();
        app.settings.print.size = [220.0, 220.0, 250.0];
        open(&mut app, "add-box-lid");
        settle(&mut app);
        assert_eq!(app.form.as_ref().unwrap().at, [0.0; 3]);
        set(&mut app, "width", "90");
        settle(&mut app);
        let (lo, hi) = preview(&app).unwrap().bounds().unwrap();
        assert!(lo.x >= -110.0 && hi.x <= 110.0, "{lo} {hi}");
        // Where it was put by hand is kept.
        app.form.as_mut().unwrap().at = [60.0, 0.0, 0.0];
        set(&mut app, "width", "100");
        settle(&mut app);
        assert_eq!(app.form.as_ref().unwrap().at, [60.0, 0.0, 0.0]);
    }

    #[test]
    fn what_is_too_large_for_the_plate_stands_over_its_middle() {
        let (mut app, _) = app("large");
        app.doc.parts.clear();
        app.doc.joints.clear();
        app.doc.links.clear();
        open(&mut app, "add-case");
        set(&mut app, "width", "300");
        settle(&mut app);
        let (lo, hi) = preview(&app).unwrap().bounds().unwrap();
        assert!((lo.x + hi.x).abs() < 2.0 && (lo.y + hi.y).abs() < 2.0, "{lo} {hi}");
    }

    #[test]
    fn a_long_part_is_split_for_the_printer() {
        let (mut app, _) = app("split");
        app.doc.parts.clear();
        app.doc.joints.clear();
        app.doc.links.clear();
        app.settings.print.size = [200.0, 200.0, 200.0];
        let id = app.run_command("add_box", json!({"width": 400, "depth": 50, "height": 40})).unwrap()["id"].as_u64().unwrap();
        app.selection = vec![id];
        open(&mut app, "modify-split");
        let printer = |app: &App| match &app.form.as_ref().unwrap().body {
            Body::Fields(_, v) => v["printer"].clone(),
            _ => panic!(),
        };
        assert_eq!(printer(&app), json!([200.0, 200.0, 200.0]));
        for (name, value, field) in [("join", "clips", ""), ("size", "4", "size"), ("size", "9", ""), ("join", "none", ""), ("join", "magnets", ""), ("size", "30", "size"), ("size", "6", "")] {
            set(&mut app, name, value);
            let wrong = app.form.as_ref().unwrap().wrong(&app);
            assert_eq!(wrong.as_ref().map_or("", |w| w.0), field, "{name} = {value}: {wrong:?}");
        }
        settle(&mut app);
        let Body::Fields(spec, v) = &app.form.as_ref().unwrap().body else { panic!() };
        let said = crate::forms_answers::answer(spec.tool, v, app.form.as_ref().unwrap().answer(&app).unwrap());
        assert_eq!(said.lines[0].1, "Pieces: 3");
        assert_eq!(said.more.unwrap().2[0][..2], ["Disc magnet", "Ø6 × 3 mm"]);
        apply(&mut app);
        assert_eq!(app.doc.parts.len(), 3);
        app.put_together();
        assert!(app.doc.parts.iter().all(|p| p.home.is_some_and(|h| h.together)), "{:?}", app.doc.parts.iter().map(|p| p.home).collect::<Vec<_>>());
    }

    #[test]
    fn a_case_says_what_it_needs() {
        let (mut app, _) = app("case");
        open(&mut app, "add-case");
        for (name, value, field) in [("width", "45", ""), ("latches", "2", "width"), ("latches", "0", ""), ("handle", "true", "width"), ("width", "220", "height"), ("height", "90", ""), ("latches", "1", "latches"), ("latches", "0", ""), ("columns", "30", "columns"), ("columns", "3", ""), ("hinge", "false", "latch"), ("latch", "magnets", ""), ("lid_height", "5", "lid_height")] {
            set(&mut app, name, value);
            let wrong = app.form.as_ref().unwrap().wrong(&app);
            assert_eq!(wrong.as_ref().map_or("", |w| w.0), field, "{name} = {value}: {wrong:?}");
        }
        set(&mut app, "lid_height", "20");
        settle(&mut app);
        let Body::Fields(spec, v) = &app.form.as_ref().unwrap().body else { panic!() };
        let said = crate::forms_answers::answer(spec.tool, v, app.form.as_ref().unwrap().answer(&app).unwrap());
        assert_eq!(said.more.unwrap().2, [["Disc magnet", "Ø6 × 3 mm", "8"]]);
    }

    #[test]
    fn what_goes_on_a_hose_says_what_it_needs() {
        let (mut app, _) = app("hose");
        let mut try_all = |key: &'static str, steps: &[(&'static str, &str, &str)]| {
            open(&mut app, key);
            for (name, value, field) in steps {
                set(&mut app, name, value);
                let wrong = app.form.as_ref().unwrap().wrong(&app);
                assert_eq!(wrong.as_ref().map_or("", |w| w.0), *field, "{key}, {name} = {value}: {wrong:?}");
            }
            settle(&mut app);
            let form = app.form.as_ref().unwrap();
            let Body::Fields(spec, v) = &form.body else { panic!() };
            crate::forms_answers::answer(spec.tool, v, form.answer(&app).unwrap())
        };
        let said = try_all("add-nozzle", &[("hold", "screw", ""), ("cuff", "10", "cuff"), ("cuff", "20", ""), ("side", "into", "hold"), ("hold", "taper", ""), ("hose", "6", "hose"), ("hose", "32", ""), ("length", "9", "length"), ("length", "80", ""), ("mouth", "into", ""), ("width", "5", "width"), ("width", "32", ""), ("bend", "90", "")]);
        assert_eq!(said.lines.iter().map(|l| l.0).collect::<Vec<_>>(), [Some(crate::forms_answers::Tone::Good), Some(crate::forms_answers::Tone::Warn)], "as wide, and with supports");
        let said = try_all("add-hose-branch", &[("out_side", "into", ""), ("out_2", "6", "out_2"), ("out_2", "20", "")]);
        assert_eq!((said.rows.len(), said.lines.len()), (2, 1));
        let said = try_all("add-hose-coupling", &[("magnets", "24", "magnets"), ("magnets", "8", "")]);
        assert_eq!(said.more.unwrap().2, [["Disc magnet", "Ø6 × 3 mm", "16"]]);
        let said = try_all("add-hose-barb", &[("hose", "4", "hose"), ("hose", "12", ""), ("bend", "90", ""), ("end", "branch", ""), ("hose_3", "4", "hose_3"), ("hose_3", "8", ""), ("wall", "4", "hose_3"), ("end", "thread", ""), ("thread", "g1/8", "wall"), ("wall", "1.6", "")]);
        assert_eq!((said.rows.len(), said.lines.len()), (3, 0));
        let said = try_all("add-hose-test", &[("side", "into", ""), ("hose", "6", "hose"), ("hose", "35", "")]);
        assert_eq!((said.rows.len(), &said.rows[2]), (6, &vec!["3".to_owned(), "0.2 mm".to_owned()]));
    }

    #[test]
    fn a_pipe_clamp_lists_its_bolts() {
        let (mut app, _) = app("clamp");
        open(&mut app, "add-pipe-clamp");
        for (name, value, field) in [("width", "5", "width"), ("width", "20", ""), ("count", "3", ""), ("gap", "9", "gap"), ("gap", "1", ""), ("kind", "pair", ""), ("pipe_2", "40", "")] {
            set(&mut app, name, value);
            let wrong = app.form.as_ref().unwrap().wrong(&app);
            assert_eq!(wrong.as_ref().map_or("", |w| w.0), field, "{name} = {value}: {wrong:?}");
        }
        settle(&mut app);
        let Body::Fields(spec, v) = &app.form.as_ref().unwrap().body else { panic!() };
        let said = crate::forms_answers::answer(spec.tool, v, app.form.as_ref().unwrap().answer(&app).unwrap());
        assert_eq!(said.more.unwrap().2, [["Socket head screw", "M4 × 90 mm", "4"], ["Nut", "M4", "4"], ["Washer", "M4", "8"]]);
    }

    #[test]
    fn what_grows_looks_for_another_place_until_it_is_moved() {
        let (mut app, _) = app("grows");
        let spot = |app: &App| app.form.as_ref().unwrap().at;
        open(&mut app, "add-hose-barb");
        settle(&mut app);
        let small = spot(&app);
        set(&mut app, "hose", "80");
        set(&mut app, "hose_2", "80");
        settle(&mut app);
        assert_ne!(spot(&app), small);
        assert!(!in_the_way(&app, app.form.as_ref().unwrap()));
        // Put somewhere by hand, it stays, whatever is there.
        set(&mut app, WHERE, "[0, 0, 0]");
        set(&mut app, "hose", "70");
        settle(&mut app);
        assert_eq!(spot(&app), [0.0; 3]);
    }

    #[test]
    fn a_ball_sits_in_its_socket_and_reaches_the_other_part() {
        let part = |x: f64| (DVec3::new(x, 0.0, 0.0), DVec3::new(x + 30.0, 30.0, 30.0));
        let (at, way, stem) = seat(part(50.0), part(0.0), 8.0);
        assert_eq!((at, way), (DVec3::new(27.6, 15.0, 15.0), DVec3::X));
        // From the ball's surface into the part.
        assert!(at.x + 4.0 + stem > 50.0, "{stem}");
        assert_eq!(seat(part(0.0), part(50.0), 8.0).1, -DVec3::X);

        let (mut app, _) = app("seat");
        open(&mut app, "joint-ball");
        settle(&mut app);
        assert_eq!(app.form.as_ref().unwrap().wrong(&app), None);
        set(&mut app, "center", "[0, 0, 90]");
        assert_eq!(app.form.as_ref().unwrap().wrong(&app).unwrap().0, "center");
        // A click on the top of the socket's part puts it right.
        app.form.as_mut().unwrap().pick = Some("center");
        assert!(wants_wall(&app));
        let on = app.snap_on_wall(DVec3::new(40.3, 2.2, 30.0), DVec3::Z, false);
        let socket = app.doc.parts[1].id;
        picked(&mut app, on, Some(socket), Some(DVec3::Z));
        let form = app.form.as_ref().unwrap();
        let Body::Fields(_, v) = &form.body else { panic!() };
        assert_eq!((&v["center"], &v["direction"]), (&json!([40.0, 2.0, 27.6]), &json!([0.0, 0.0, 1.0])));
        assert_eq!(form.wrong(&app), None);
    }

    #[test]
    fn a_click_on_a_wall_sets_the_part_the_place_and_the_way_through() {
        let (mut app, _) = app("wall");
        open(&mut app, "add-connector");
        app.form.as_mut().unwrap().pick = Some("position");
        let second = app.doc.parts[1].id;
        picked(&mut app, DVec3::new(47.0, 3.0, 12.0), Some(second), Some(DVec3::X));
        let form = app.form.as_ref().unwrap();
        let Body::Fields(_, v) = &form.body else { panic!() };
        assert_eq!((form.pick, &v["body"], &v["direction"]), (None, &json!(second), &json!([-1.0, 0.0, 0.0])));
        assert_eq!(v["position"], json!([47.0, 3.0, 12.0]));
        settle(&mut app);
        assert!(app.form.as_ref().unwrap().current(&app).unwrap().result.is_ok());
    }

    /// Gears for shafts that meet come as two, on two linked hinges; and what
    /// a crown gear is short of is said with a number that then works.
    #[test]
    fn gears_across_come_in_pairs() {
        for key in ["add-crown-gear", "add-spiral-bevel", "add-bevel"] {
            let (mut app, _) = crate::command::tests::app(key);
            open(&mut app, key);
            let Body::Gear(d) = &mut app.form.as_mut().unwrap().body else { panic!() };
            assert_eq!(d.pairs(), key != "add-bevel");
            d.pair = true;
            settle(&mut app);
            assert_eq!(app.form.as_ref().unwrap().wrong(&app), None, "{key}");
            assert_eq!(app.form.as_ref().unwrap().failed(), None, "{key}");
            apply(&mut app);
            assert_eq!((app.doc.parts.len(), app.doc.joints.len(), app.doc.links.len()), (2, 2, 1), "{key}");
        }
        let (mut app, _) = crate::command::tests::app("crown-short");
        open(&mut app, "add-crown-gear");
        let mut fixed = Vec::new();
        for (teeth, mate, module) in [(12, 12, 2.0), (40, 12, 4.0), (14, 60, 1.0), (30, 30, 0.8)] {
            let Body::Gear(d) = &mut app.form.as_mut().unwrap().body else { panic!() };
            (d.spec.teeth, d.spec.kind, d.spec.module) = (teeth, GearKind::Crown { mate_teeth: mate }, module);
            for _ in 0..3 {
                let Some((field, why)) = app.form.as_ref().unwrap().wrong(&app) else { break };
                let number: f64 = why.split(' ').find_map(|w| w.parse().ok()).unwrap_or_else(|| panic!("no number in {why}"));
                let Body::Gear(d) = &mut app.form.as_mut().unwrap().body else { panic!() };
                if field == "teeth" { d.spec.teeth = number as u32 } else { d.spec.thickness = number }
                fixed.push(field);
            }
            assert_eq!(app.form.as_ref().unwrap().wrong(&app), None);
        }
        assert!(fixed.contains(&"teeth") && fixed.contains(&"thickness"), "{fixed:?}");
    }

    /// A number from 0 to 1 that is the same in every run.
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as f64 / (1u64 << 31) as f64
        }
    }

    /// Numbers that a form accepts give a part, and the number it names
    /// when it refuses does work.
    #[test]
    fn what_a_form_accepts_can_be_made() {
        let (app, _) = app("dice");
        let specs: Vec<&'static Spec> = SPECS.iter().filter(|s| s.does == Does::Adds && !needs_file(s.key)).collect();
        // Each on a thread of its own: they do not depend on each other.
        std::thread::scope(|scope| {
            for (n, spec) in specs.into_iter().enumerate() {
                let (doc, app) = (app.doc.clone(), &app);
                let mut start = usual(spec.key).as_object().cloned().unwrap();
                from_selection(app, spec, &mut start);
                scope.spawn(move || {
                    let mut dice = Dice(n as u64 + 11);
                    let (mut made, mut refused) = (0, 0);
                    for _ in 0..60 {
                        let mut v = start.clone();
                        for f in spec.fields {
                            // Mostly near the usual sizes, sometimes at the ends.
                            let mut near = |from: f64, to: f64| {
                                let usual = start.get(f.name).and_then(Value::as_f64).unwrap_or(from + 1.0);
                                let n = if dice.roll() < 0.1 { if dice.roll() < 0.5 { from } else { usual * 3.0 } } else { usual * (0.3 + 2.0 * dice.roll()) };
                                (n.clamp(from, to) * 10.0).round() / 10.0
                            };
                            let value = match f.ctl {
                                Ctl::Mm(from, to) | Ctl::Num(from, to, _) => json!(near(from, to)),
                                Ctl::Count(from, to) => json!(near(from as f64, to as f64) as i64),
                                Ctl::Odd(from, to) => json!((near(from as f64, to as f64) as i64 | 1).min(to)),
                                Ctl::Choice(list) => json!(list[(dice.roll() * list.len() as f64) as usize].0),
                                Ctl::Thread => json!(MetricSize::ALL[(dice.roll() * 10.0) as usize].name()),
                                _ => continue,
                            };
                            if f.auto && dice.roll() < 0.5 { v.remove(f.name) } else { v.insert(f.name.into(), value) };
                        }
                        // Follow the advice until nothing is wrong.
                        for _ in 0..8 {
                            let Some((name, say)) = wrong(spec, &doc, &v) else { break };
                            refused += 1;
                            let field = spec.fields.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("{}: no field {name}", spec.key));
                            let numbers: Vec<f64> = say.split(|c: char| !c.is_ascii_digit() && c != '.').filter_map(|w| w.trim_end_matches('.').parse().ok()).collect();
                            if name == "body" && v.contains_key("mount") {
                                v.insert("mount".into(), json!("plate"));
                                continue;
                            }
                            let Some(number) = numbers.first() else { break };
                            if field.ctl == Ctl::Thread {
                                v.insert("size".into(), json!("M3"));
                                continue;
                            }
                            if matches!(field.ctl, Ctl::Count(..) | Ctl::Odd(..)) { v.insert(name.into(), json!(*number as i64)) } else { v.insert(name.into(), json!(number)) };
                            let again = wrong(spec, &doc, &v);
                            assert!(again.as_ref().is_none_or(|a| a.0 != name), "{}: {name} was told {say:?}, and then {again:?} with {v:?}", spec.key);
                        }
                        if wrong(spec, &doc, &v).is_some() {
                            continue;
                        }
                        let args: Values = spec.fields.iter().filter(|f| spec.shows(f, &v)).filter_map(|f| Some((f.name.to_owned(), v.get(f.name)?.clone()))).collect();
                        let mut doc = doc.clone();
                        match perform(&Job::Tool(spec.tool, Value::Object(args), Conditions::default(), Sums::new()), &mut doc) {
                            Ok(_) => made += 1,
                            Err(e) => assert!(!explain(Some(spec), &e).0.is_empty(), "{}: {e} with {v:?}", spec.key),
                        }
                    }
                    assert!(made > 20, "{}: only {made} of 60 could be made, {refused} refusals", spec.key);
                });
            }
        });
    }

    /// What a form has made is opened in it again: the same form, with the
    /// same numbers, and another number changes the parts where they are.
    #[test]
    fn what_every_form_made_can_be_changed_in_it() {
        let specs: Vec<&'static Spec> = SPECS.iter().filter(|s| s.does == Does::Adds && !needs_file(s.key)).collect();
        // Made from other parts, or from a file, or with sizes of its own.
        const WITHOUT: [&str; 5] = ["modify-follow", "add-cam-follower", "add-hull", "add-fit-test", "add-cable"];
        // Another material or another bought part is all there is to choose.
        const WITHOUT_NUMBERS: [&str; 11] = ["add-bend-test", "add-join-test", "add-break-test", "add-slide-test", "add-bearing", "add-linear-bearing", "add-servo", "add-gear-motor", "add-stepper", "add-magnet", "add-fit-test"];
        let problems = std::sync::Mutex::new(Vec::new());
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for worker in 0..8 {
                let (specs, problems, next) = (&specs, &problems, &next);
                scope.spawn(move || {
                    while let Some(spec) = specs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let say = |what: String| problems.lock().unwrap().push(format!("{}: {what}", spec.key));
                        let (mut app, _) = crate::command::tests::app(&format!("again-{worker}"));
                        app.doc = Document::default();
                        open(&mut app, spec.key);
                        settle(&mut app);
                        if app.form.as_ref().unwrap().wrong(&app).is_some() {
                            assert!(WITHOUT.contains(&spec.key), "{}", spec.key);
                            continue;
                        }
                        apply(&mut app);
                        let names = app.doc.parts.iter().map(|p| &p.name).chain(app.doc.groups.iter().map(|g| &g.name));
                        for name in names.filter(|n| !crate::messages::knows_name(n)) {
                            say(format!("“{name}” has no name in names.ru.txt"));
                        }
                        let made: Vec<Id> = app.doc.parts.iter().map(|p| p.id).collect();
                        // As it comes back from a file it is what it was.
                        app.doc = Document::from_json(&serde_json::to_string(&app.doc).unwrap()).unwrap();
                        if app.doc.recipes.iter().any(|r| !app.doc.changed_since(r).is_empty()) {
                            say("from a file it seems changed by hand".into());
                        }
                        // All of it stands somewhere else now.
                        let by = DVec3::new(7.0, -3.0, 11.0);
                        for p in &mut app.doc.parts {
                            p.transform.pos = (DVec3::from_array(p.transform.pos) + by).to_array();
                        }
                        for j in &mut app.doc.joints {
                            j.origin = (DVec3::from_array(j.origin) + by).to_array();
                        }
                        app.selection = made.clone();
                        crate::remake::open(&mut app);
                        let Some(form) = app.form.as_ref().filter(|f| f.remake.is_some()) else {
                            if !WITHOUT.contains(&spec.key) {
                                say("cannot be opened again".into());
                            }
                            continue;
                        };
                        if form.key != spec.key {
                            say(format!("opens {}", form.key));
                        }
                        settle(&mut app);
                        let form = app.form.as_ref().unwrap();
                        if let Some(why) = form.wrong(&app).map(|w| w.1).or(form.failed().cloned()) {
                            say(format!("as it was it is refused: {why}"));
                            continue;
                        }
                        let told = form.job(&app).unwrap();
                        if told.asked().is_none_or(|a| a != &json!({})) {
                            say(format!("without a change it tells {:?}", told.asked()));
                        }
                        let (before, after) = (&app.doc, &form.current(&app).unwrap().result.as_ref().unwrap().0);
                        let near = |a: [f64; 3], b: [f64; 3]| DVec3::from_array(a).distance(DVec3::from_array(b)) < 1e-6;
                        if before.parts.len() != after.parts.len() || before.parts.iter().zip(&after.parts).any(|(a, b)| a.id != b.id || a.name != b.name || a.color != b.color || a.parent != b.parent || a.group != b.group || a.material != b.material || !near(a.transform.pos, b.transform.pos) || !near(a.transform.rot_deg, b.transform.rot_deg)) {
                            say("made again with the same numbers it is not the same".into());
                        }
                        if before.joints != after.joints || before.links != after.links {
                            say("made again with the same numbers its joints are not the same".into());
                        }
                        let Body::Fields(_, v) = &form.body else { panic!() };
                        let v = v.clone();
                        let mut changed = false;
                        let shown: Vec<&Field> = spec.fields.iter().filter(|f| spec.shows(f, &v) && !form.remake.as_ref().unwrap().leaves_out(spec, f)).collect();
                        for f in shown {
                            let Some(now) = v.get(f.name).and_then(Value::as_f64) else { continue };
                            let other = match f.ctl {
                                Ctl::Mm(..) | Ctl::Num(..) => json!(now * 1.1),
                                Ctl::Count(..) => json!(now as i64 + 1),
                                _ => continue,
                            };
                            set(&mut app, f.name, &other.to_string());
                            settle(&mut app);
                            let form = app.form.as_ref().unwrap();
                            if form.wrong(&app).is_none() && form.failed().is_none() {
                                changed = true;
                                break;
                            }
                            set(&mut app, f.name, &v[f.name].to_string());
                        }
                        if !changed {
                            if WITHOUT_NUMBERS.contains(&spec.key) {
                                continue;
                            }
                            say("no number could be changed".into());
                            continue;
                        }
                        let was = app.doc.clone();
                        apply(&mut app);
                        if app.doc.parts.len() == was.parts.len() && app.doc.parts.iter().zip(&was.parts).all(|(a, b)| a.shape == b.shape) {
                            say("nothing came of another number".into());
                        }
                        if !made.iter().any(|id| app.doc.part(*id).is_some()) || app.doc.recipes.len() != 1 {
                            say("the parts are others".into());
                        }
                    }
                });
            }
        });
        let problems = problems.into_inner().unwrap();
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn a_refusal_stands_at_its_field_and_stops_the_button() {
        let (mut app, _) = app("refuse");
        open(&mut app, "add-four-bar");
        set(&mut app, "crank", "64");
        let (field, say) = app.form.as_ref().unwrap().wrong(&app).unwrap();
        assert_eq!(field, "crank");
        assert!(say.contains("mm"), "{say}");
        assert!(preview(&app).is_none());
        let before = app.doc.clone();
        apply(&mut app);
        assert!(app.form.is_some() && app.doc == before);
        // A short base lets both cranks go round: two stretches are right.
        for (name, value) in [("coupler", "45"), ("rocker", "55"), ("ground", "20")] {
            set(&mut app, name, value);
        }
        for (crank, right) in [("9", true), ("20", false), ("31", true), ("50", true), ("79", true), ("81", false)] {
            set(&mut app, "crank", crank);
            assert_eq!(app.form.as_ref().unwrap().wrong(&app).is_none(), right, "crank {crank}");
        }
        // Only the work itself finds that a cut misses.
        open(&mut app, "modify-cut-plane");
        set(&mut app, "offset", "500");
        settle(&mut app);
        let form = app.form.as_ref().unwrap();
        let error = form.current(&app).unwrap().result.as_ref().err().unwrap();
        assert_eq!(explain(find("modify-cut-plane"), error), ("offset", tr("err-plane")));
    }

    #[test]
    fn answers_are_words_and_not_data() {
        let (mut app, _) = app("answers");
        for spec in SPECS.iter().filter(|s| s.does == Does::Answers) {
            open(&mut app, spec.key);
            settle(&mut app);
            let form = app.form.as_ref().unwrap();
            let Body::Fields(_, v) = &form.body else { panic!() };
            let (_, answer, _) = form.current(&app).unwrap().result.as_ref().ok().unwrap();
            let a = crate::forms_answers::answer(spec.tool, v, answer);
            assert!(!a.lines.is_empty() || !a.rows.is_empty(), "{} says nothing", spec.key);
            let all: Vec<&String> = a.lines.iter().map(|l| &l.1).chain(a.rows.iter().flatten()).chain(&a.head).collect();
            assert!(all.iter().all(|t| !t.contains(['{', '_', '"'])), "{}: {all:?}", spec.key);
            assert!(a.rows.iter().all(|r| r.len() == a.rows[0].len()));
        }
    }

    #[test]
    fn every_form_is_drawn_in_both_languages_and_narrow() {
        let (mut app, ctx) = app("drawn");
        let keys: Vec<&'static str> = SPECS.iter().map(|s| s.key).chain(["add-gear", "add-bolt", "add-device"]).collect();
        for key in keys {
            open(&mut app, key);
            for width in [160.0, 340.0] {
                app.form.as_mut().unwrap().more = width > 200.0;
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 900.0))), ..Default::default() };
                ctx.run_ui(input, |ui| panel(&mut app, ui)).textures_delta.clear();
                assert!(app.form.is_some(), "{key}");
            }
        }
    }
}
