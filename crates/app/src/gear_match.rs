//! Matching gears in the window: the form that lists them in the order they
//! were clicked and says what each will become, their numbers in the views,
//! and what a gear in Properties says about the gears it runs with.

use eframe::egui::{self, Align2, Pos2, Rect, RichText, Stroke, Ui, Vec2};
use egui_phosphor::regular as icon;
use gp_kernel::gear_mount::turns;
use gp_kernel::gear_train::{self, Change, MatchOptions};
use gp_kernel::gears::GearKind;
use gp_kernel::glam::DVec3;
use gp_kernel::scene::{Document, Id};
use gp_kernel::shape::Shape;
use serde_json::{Value, json};

use crate::app::App;
use crate::forms_answers::short;
use crate::gear_form::words;
use crate::i18n::{tr, trf};
use crate::skin::Skin;

/// The command that opens the form.
pub const KEY: &str = "modify-match-gears";
/// The command that works out what a motor does to a train.
pub const LOAD: &str = "modify-gear-load";
/// The command that puts gears and other wheels on pins, on a frame.
pub const MOUNT: &str = "modify-mount-gears";
/// Laying out the gears between two that stay.
pub const TRAIN: &str = "modify-optimize-train";

/// What is chosen in the form. The gears themselves are those selected, in
/// the order they were clicked, so Ctrl and a click add one.
#[derive(Clone, Default)]
pub struct Match {
    /// For two gears: turns of the first for one of the second.
    pub ratio: Option<f64>,
    /// A train that ran before keeps who drives whom.
    pub again: bool,
    /// What becomes of gears whose teeth do not suit the way they stand.
    pub change: Option<Change>,
    /// The question what to do with such gears, while it is on the screen.
    ask: Option<Question>,
    /// It has been put: a no stays a no while the form is open.
    asked: bool,
}

#[derive(Clone)]
struct Question {
    /// The gears that cannot run, and why, as sentences.
    why: Vec<String>,
    ways: Vec<Change>,
}

#[derive(Clone, PartialEq)]
pub struct Order {
    pub ids: Vec<Id>,
    pub ratio: Option<f64>,
    pub again: bool,
    pub change: Option<Change>,
}

fn is_gear(shape: &Shape) -> bool {
    matches!(shape, Shape::Gear(_))
}

/// A gear, or something with a gear in it: that one is named with a reason.
fn holds_gear(shape: &Shape) -> bool {
    match shape {
        Shape::Group { children, .. } => children.iter().any(|c| holds_gear(&c.shape)),
        s => is_gear(s),
    }
}

/// The selected gears, in the order they were selected.
pub fn chosen(app: &App) -> Vec<Id> {
    app.selection.iter().copied().filter(|id| app.doc.part(*id).is_some_and(|p| holds_gear(&p.shape))).collect()
}

pub fn open(app: &mut App) {
    crate::forms::open(app, KEY);
}

/// Fit a train again after one of its gears was changed. A gear keeps its
/// change when the train can follow it.
pub fn open_again(app: &mut App, id: Id) {
    app.selection = order_again(&app.doc, id);
    crate::forms::open(app, KEY);
    if let Some(crate::forms::Body::Match(m)) = app.form.as_mut().map(|f| &mut f.body) {
        m.again = true;
    }
}

fn order_again(doc: &Document, id: Id) -> Vec<Id> {
    let usual = gear_train::train_of(doc, id);
    let spec = |doc: &Document| doc.part(id).map(|p| p.shape.clone());
    let mut copy = doc.clone();
    let kept = copy.match_gears(&usual, &MatchOptions { as_linked: true, ..Default::default() }).is_ok_and(|r| r.gears.iter().all(|g| g.id != id || g.status != "skipped")) && spec(&copy) == spec(doc);
    if kept {
        return usual;
    }
    // The changed gear leads, and the others are matched outwards from it.
    let all = gear_train::pairs(doc);
    let mut out = vec![id];
    let mut at = 0;
    while at < out.len() {
        for p in &all {
            let other = if p.driver == out[at] { p.driven } else if p.driven == out[at] { p.driver } else { continue };
            if !out.contains(&other) {
                out.push(other);
            }
        }
        at += 1;
    }
    out
}

/// What keeps these gears from being matched.
pub fn wrong(app: &App, answer: Option<&Value>) -> Option<(&'static str, String)> {
    let ids = chosen(app);
    let say = |key: &str| Some(("ids", tr(key)));
    if ids.len() < 2 {
        return say("why-select-gears");
    }
    if !ids.first().and_then(|id| app.doc.part(*id)).is_some_and(|p| is_gear(&p.shape)) {
        return say("match-main-combined");
    }
    let none = answer.is_some_and(|a| a["report"]["gears"].as_array().is_some_and(|g| g.iter().all(|g| g["status"] != "matched")));
    if none { say("match-none") } else { None }
}

pub fn order(app: &App, m: &Match) -> Order {
    let ids = chosen(app);
    Order { ratio: m.ratio.filter(|_| ids.len() == 2), again: m.again, change: m.change, ids }
}

/// Do it on a project, and tell what was done.
pub fn perform(o: &Order, doc: &mut Document, fonts: &dyn gp_kernel::text::FontProvider) -> Result<Value, String> {
    let before = doc.clone();
    let report = doc.match_gears(&o.ids, &MatchOptions { ratio: o.ratio, as_linked: o.again, change: o.change, keep_direction: true }).map_err(|e| e.to_string())?;
    let build = |p: &gp_kernel::scene::Part| p.solid(fonts).ok();
    let hits = gp_kernel::api::new_collisions(&before, doc, &report, &build);
    let at: Vec<Value> = o.ids.iter().map(|id| json!(middle(doc, *id).map(|p| p.to_array()))).collect();
    let hits: Vec<Value> = hits.iter().map(|h| json!([h.gear, h.other])).collect();
    let options = MatchOptions { ratio: o.ratio, as_linked: o.again, change: None, keep_direction: true };
    let ways = if o.change.is_none() { before.suggest_changes(&o.ids, &options).unwrap_or_default() } else { Vec::new() };
    Ok(json!({"report": report, "hits": hits, "at": at, "ids": o.ids, "ways": ways.iter().map(|w| w.name()).collect::<Vec<_>>()}))
}

/// The middle of a gear's teeth, on its axis.
fn middle(doc: &Document, id: Id) -> Option<DVec3> {
    let part = doc.part(id)?;
    let up = if let Shape::Gear(g) = &part.shape { g.face() / 2.0 } else { 0.0 };
    Some(doc.pose(part).transform_point3(DVec3::Z * up))
}

/// How fast something turns against something else.
fn speed(ratio: f64) -> String {
    if (ratio - 1.0).abs() < 1e-3 {
        tr("match-equal")
    } else {
        let (times, slower) = if ratio < 1.0 { (short(1.0 / ratio.max(1e-9)), true) } else { (short(ratio), false) };
        // "1.5 times" and "5 times" are not the same word everywhere.
        let whole = times.parse::<u64>().is_ok();
        trf(match (slower, whole) { (true, true) => "match-slower", (true, false) => "match-slower-part", (false, true) => "match-faster", (false, false) => "match-faster-part" }, &[&times])
    }
}

/// What the form says about one gear: plain sentences, and those that need
/// a look.
fn say(g: &Value, main_is_rack: bool, number: &dyn Fn(u64) -> usize) -> (Vec<String>, Vec<String>) {
    let (mut plain, mut mind) = (Vec::new(), Vec::new());
    let of = |t: &Value| words(t["kind"].as_str().unwrap_or(""), t["teeth"].as_u64().unwrap_or(0), t["module"].as_f64().unwrap_or(0.0));
    let (old, new) = (&g["old"], &g["new"]);
    let status = g["status"].as_str().unwrap_or("");
    if status == "main" {
        plain.push(if old == new { format!("{}. {}", of(old), tr("match-stays")) } else { format!("{} → {}", of(old), of(new)) });
    } else if status == "matched" {
        plain.push(if old == new { trf("match-same-teeth", &[&of(old)]) } else { format!("{} → {}", of(old), of(new)) });
        let how = if new["kind"] == "ring" { "around" } else { g["situation"].as_str().unwrap_or("outside") };
        let lead = g["driver"].as_u64().map_or(0, number);
        let moved = g["moved_mm"].as_f64().unwrap_or(0.0);
        let place = trf(&format!("match-{how}"), &[&lead]);
        let turned = g["turned_deg"].as_f64().unwrap_or(0.0);
        if turned >= 0.05 {
            mind.push(trf("match-turned", &[&short(turned)]));
        }
        plain.push(if moved < 0.01 { format!("{place}. {}", tr("match-not-moved")) } else { format!("{place}. {}", trf("match-moved", &[&short(moved)])) });
        let ratio = g["ratio_to_main"].as_f64().unwrap_or(1.0);
        plain.push(if main_is_rack && new["kind"] != "rack" {
            trf("match-turn-for", &[&short(1.0 / ratio.max(1e-9))])
        } else if new["kind"] == "rack" {
            trf("match-slides", &[&short(ratio)])
        } else {
            let way = match g["turns"].as_str() {
                Some("same") => format!(", {}", tr("match-way-same")),
                Some("opposite") => format!(", {}", tr("match-way-other")),
                _ => String::new(),
            };
            format!("{}{way}.", speed(ratio))
        });
    } else if !old.is_null() {
        plain.push(of(old));
    }
    for n in g["notes"].as_array().into_iter().flatten() {
        let code = n["code"].as_str().unwrap_or("");
        let args: Vec<&str> = n["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let shown: Vec<&dyn std::fmt::Display> = args.iter().map(|a| a as &dyn std::fmt::Display).collect();
        mind.push(if code.is_empty() { n["text"].as_str().unwrap_or("").to_owned() } else { trf(&format!("match-note-{code}"), &shown) });
    }
    (plain, mind)
}

/// A gear's number on its disc. The main one is filled.
fn badge(painter: &egui::Painter, skin: &Skin, at: Pos2, number: usize) {
    let r = skin.sized(9.5) + if number > 9 { 2.0 } else { 0.0 };
    let (ground, ink) = if number == 1 { (skin.accent, skin.on_accent) } else { (skin.elevated, skin.text) };
    painter.circle(at, r, ground, Stroke::new(1.5, if number == 1 { skin.on_accent } else { skin.accent }));
    painter.text(at, Align2::CENTER_CENTER, number, skin.font(11.5), ink);
}

/// The views then show the numbers of the gears instead of handles, sizes
/// and what overlaps before the change.
pub fn is_open(app: &App) -> bool {
    app.form.as_ref().is_some_and(|f| f.key == KEY)
}

/// The numbers of the gears in a view, while the form is open.
pub fn marks(app: &App, painter: &egui::Painter, cam: &crate::camera::Camera, rect: Rect) {
    let Some(form) = app.form.as_ref().filter(|f| f.key == KEY) else { return };
    let at = form.answer(app).map(|a| a["at"].clone());
    let mut taken: Vec<Pos2> = Vec::new();
    for (i, id) in chosen(app).into_iter().enumerate() {
        let new = at.as_ref().and_then(|a| serde_json::from_value::<[f64; 3]>(a[i].clone()).ok()).map(DVec3::from_array);
        let Some(mut spot) = new.or_else(|| middle(&app.doc, id)).and_then(|p| cam.project(rect, p)).filter(|p| rect.contains(*p)) else { continue };
        // Gears on one shaft stand over each other: their numbers do not.
        let wide = app.skin.sized(21.0);
        while taken.iter().any(|t| t.distance(spot) < wide * 0.95) {
            spot.x += wide;
        }
        taken.push(spot);
        badge(painter, &app.skin, spot, i + 1);
    }
}

/// The changes an answer says would let the gears run that are left out,
/// and why they cannot as they are.
fn question(answer: &Value, number: &dyn Fn(u64) -> usize) -> Option<Question> {
    let named = answer["ways"].as_array()?.iter().filter_map(Value::as_str);
    let ways: Vec<Change> = named.filter_map(|w| Change::ALL.into_iter().find(|c| c.name() == w)).collect();
    let left = answer["report"]["gears"].as_array()?.iter().filter(|g| g["could_become"].as_array().is_some_and(|w| !w.is_empty()));
    let why: Vec<String> = left.filter_map(|g| Some(trf("match-gear-why", &[&number(g["id"].as_u64()?), &say(g, false, number).1.first()?]))).collect();
    (!ways.is_empty()).then_some(Question { why, ways })
}

/// Asks whether the teeth may be changed to suit how the gears stand. The
/// views show the choice that is ticked. True when it is to be done.
fn ask(app: &App, ctx: &egui::Context, m: &mut Match, answer: Option<&Value>) -> bool {
    let Some(q) = m.ask.clone() else { return false };
    let skin = &app.skin;
    let (mut yes, mut no) = (false, false);
    // At the side: the gears in the middle of the view stay in sight.
    let id = egui::Id::unique("gear-change");
    let area = egui::Modal::default_area(id).anchor(Align2::LEFT_CENTER, Vec2::new(skin.sized(96.0), 0.0));
    let shown = egui::Modal::new(id).area(area).backdrop_color(egui::Color32::TRANSPARENT).frame(skin.window()).show(ctx, |ui| {
        ui.set_width(330.0f32.min(ui.ctx().content_rect().width() - 60.0));
        ui.label(crate::fonts::strong(tr("match-ask"), skin.sized(15.0)));
        ui.add_space(4.0);
        for line in q.why.iter().take(4) {
            ui.add(egui::Label::new(RichText::new(format!("{}  {line}", icon::WARNING)).color(skin.warning)).wrap());
        }
        ui.add_space(8.0);
        ui.label(tr("match-ask-how"));
        ui.add_space(4.0);
        for (i, way) in q.ways.iter().enumerate() {
            let name = tr(&format!("match-to-{}", way.name()));
            let name = if i == 0 && q.ways.len() > 1 { format!("{name}  ({})", tr("match-best")) } else { name };
            ui.radio_value(&mut m.change, Some(*way), RichText::new(name).strong());
            ui.indent(("about", i), |ui| ui.add(egui::Label::new(RichText::new(tr(&format!("match-to-{}-about", way.name()))).small().color(skin.muted)).wrap()));
            ui.add_space(3.0);
        }
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            yes = ui.add_enabled_ui(answer.is_some(), |ui| crate::ui::primary_button(ui, skin, &tr("match-ask-yes"))).inner.clicked();
            no = ui.button(tr("match-ask-no")).clicked();
        });
    });
    if yes {
        m.ask = None;
    } else if no || shown.should_close() {
        (m.ask, m.change) = (None, None);
    }
    yes
}

/// The form: the gears in order, what each will become, and what is wrong.
/// True when the question about other teeth has been answered with yes: then
/// it is to be done at once.
pub fn show(app: &mut App, ui: &mut Ui, m: &mut Match, answer: Option<&Value>) -> bool {
    let skin = app.skin.clone();
    let ids = chosen(app);
    ui.add(egui::Label::new(RichText::new(format!("{}  {}", icon::CURSOR_CLICK, tr("match-how"))).weak().small()).wrap());
    ui.add_space(4.0);
    if ids.len() == 2 {
        ui.horizontal(|ui| {
            ui.label(tr("gear-ratio")).on_hover_text(tr("match-ratio-hint"));
            let mut own = m.ratio.is_some();
            let text = if own { String::new() } else { tr("match-ratio-keep") };
            if crate::ui::checkbox(ui, &mut own, text).on_hover_text(tr("match-ratio-hint")).changed() {
                let now = answer.and_then(|a| a["report"]["gears"][1]["ratio"].as_f64()).filter(|r| *r > 1e-6).map_or(2.0, |r| 1.0 / r);
                m.ratio = own.then_some((now * 100.0).round() / 100.0);
            }
            if let Some(r) = &mut m.ratio {
                ui.add(crate::number::plain(r).speed(0.02).range(0.05..=200.0).max_decimals(3).suffix(" : 1"));
            }
        });
        ui.add_space(4.0);
    }
    let gears = answer.map(|a| &a["report"]["gears"]);
    let main_is_rack = ids.first().and_then(|id| app.doc.part(*id)).is_some_and(|p| matches!(&p.shape, Shape::Gear(g) if g.kind == GearKind::Rack));
    let number = |id: u64| ids.iter().position(|i| *i == id).map_or(0, |i| i + 1);
    // The answer shown may still be that to other gears.
    let fresh = answer.filter(|a| serde_json::from_value::<Vec<Id>>(a["ids"].clone()).is_ok_and(|was| was == ids));
    let could = fresh.filter(|_| m.ask.is_none() && m.change.is_none()).and_then(|a| question(a, &number));
    let mut put = could.is_some() && !m.asked;
    let yes = ask(app, ui.ctx(), m, fresh);
    let mut lead = None;
    let mut out = None;
    for (i, id) in ids.iter().enumerate() {
        let name = app.doc.part(*id).map_or_else(String::new, |p| p.name.clone());
        ui.push_id(id, |ui| {
            ui.horizontal(|ui| {
                let (spot, _) = ui.allocate_exact_size(Vec2::splat(skin.sized(23.0)), egui::Sense::hover());
                badge(ui.painter(), &skin, spot.center(), i + 1);
                let room = (ui.available_width() - 58.0).max(40.0);
                ui.allocate_ui_with_layout(Vec2::new(room, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(room);
                    ui.add(egui::Label::new(RichText::new(&name).strong()).truncate());
                });
                if i == 0 {
                    ui.label(RichText::new(tr("match-main")).color(skin.accent)).on_hover_text(tr("match-main-hint"));
                } else if crate::access::tip(ui.add(egui::Button::new(icon::STAR).frame(false)), format!("{}: {name}", tr("match-make-main"))).clicked() {
                    lead = Some(*id);
                }
                if ids.len() > 2 && i > 0 && crate::access::tip(ui.add(egui::Button::new(icon::X).frame(false)), format!("{}: {name}", tr("form-leave-out"))).clicked() {
                    out = Some(*id);
                }
            });
            if let Some(g) = gears.and_then(|g| g.as_array()).and_then(|g| g.iter().find(|g| g["id"].as_u64() == Some(*id))) {
                let (plain, mind) = say(g, main_is_rack, &number);
                ui.indent("said", |ui| {
                    for line in plain {
                        ui.add(egui::Label::new(RichText::new(line).small()).wrap());
                    }
                    let skipped = g["status"] == "skipped";
                    for (k, line) in mind.into_iter().enumerate() {
                        // Why it is left out comes first, in a stronger colour.
                        let text = if skipped && k == 0 { RichText::new(format!("{}  {} {line}", icon::WARNING, tr("match-left-out"))).color(skin.warning) } else { RichText::new(format!("{}  {line}", icon::INFO)).color(skin.muted) };
                        ui.add(egui::Label::new(text.small()).wrap());
                    }
                });
            }
        });
        ui.add_space(3.0);
    }
    if let Some(a) = answer {
        let mut warn = |text: String| drop(ui.add(egui::Label::new(RichText::new(format!("{}  {text}", icon::WARNING)).color(skin.warning).small()).wrap()));
        for t in a["report"]["trouble"].as_array().into_iter().flatten() {
            let (x, y) = (number(t["a"].as_u64().unwrap_or(0)), number(t["b"].as_u64().unwrap_or(0)));
            warn(trf(if t["kind"] == "locked" { "match-locked" } else { "match-touching" }, &[&x, &y]));
        }
        for h in a["hits"].as_array().into_iter().flatten() {
            let other = h[1].as_u64().unwrap_or(0);
            let name = app.doc.part(other).map_or_else(String::new, |p| p.name.clone());
            let name = if number(other) > 0 { number(other).to_string() } else { name };
            warn(trf("match-hits", &[&number(h[0].as_u64().unwrap_or(0)), &name]));
        }
    }
    if could.is_some() && ui.button(format!("{}  {}", icon::GEAR_FINE, tr("match-change"))).on_hover_text(tr("match-change-hint")).clicked() {
        put = true;
    }
    if let (true, Some(q)) = (put, could) {
        m.change = q.ways.first().copied();
        (m.ask, m.asked) = (Some(q), true);
    }
    if let Some(id) = lead {
        let i = app.selection.iter().position(|s| *s == id).unwrap_or(0);
        app.selection.remove(i);
        app.selection.insert(0, id);
    }
    if let Some(id) = out {
        app.selection.retain(|s| *s != id);
    }
    yes
}

/// What was said about the selected gear, kept until the project changes.
#[derive(Default)]
pub struct Cache {
    about: Option<(Document, Id)>,
    lines: Vec<String>,
    broken: bool,
}

fn look(doc: &Document, id: Id) -> (Vec<String>, bool) {
    let (mut lines, mut broken) = (Vec::new(), false);
    for p in gear_train::pairs(doc).into_iter().filter(|p| p.driver == id || p.driven == id) {
        let first = p.driver == id;
        let other = if first { p.driven } else { p.driver };
        let (Some(part), Some(link)) = (doc.part(other), doc.links.get(p.link)) else { continue };
        let (Shape::Gear(g), Some(Shape::Gear(own))) = (&part.shape, doc.part(id).map(|p| &p.shape)) else { continue };
        let ratio = if first { 1.0 / link.ratio.abs().max(1e-9) } else { link.ratio.abs() };
        let how = if p.situation == gear_train::Situation::Shaft { "gear-shares-shaft" } else { "gear-runs-with" };
        let told = trf(how, &[&part.name, &words(g.kind_name(), u64::from(g.teeth), g.module)]);
        // Links count in degrees and mm; people in turns.
        lines.push(if own.kind == GearKind::Rack {
            format!("{told} {}", trf("gear-slides-for", &[&short(ratio * 360.0)]))
        } else if g.kind == GearKind::Rack {
            format!("{told} {}", trf("gear-moves-it", &[&short(360.0 / ratio.max(1e-9))]))
        } else if p.situation == gear_train::Situation::Shaft {
            told
        } else {
            format!("{told} {}.", speed(ratio))
        });
        broken |= !gear_train::fits(doc, &p);
    }
    (lines, broken)
}

/// What a gear runs with, under its numbers in Properties. When a change
/// has broken the mesh it says so at once, and leads to matching again.
pub fn of_part(app: &mut App, ui: &mut Ui, id: Id) {
    if !app.doc.part(id).is_some_and(|p| is_gear(&p.shape)) {
        // Any other wheel needs something to turn on as well.
        if turns(&app.doc, id) {
            ui.add_space(4.0);
            mount_button(app, ui);
        }
        return;
    }
    if !app.gears.about.as_ref().is_some_and(|(doc, was)| *was == id && *doc == app.doc) {
        let (lines, broken) = look(&app.doc, id);
        app.gears = Cache { about: Some((app.doc.clone(), id)), lines, broken };
    }
    ui.add_space(4.0);
    if app.gears.lines.is_empty() {
        mount_button(app, ui);
        return;
    }
    let skin = app.skin.clone();
    const SHOWN: usize = 6;
    for line in app.gears.lines.iter().take(SHOWN) {
        ui.add(egui::Label::new(RichText::new(format!("{}  {line}", icon::HANDSHAKE)).small()).wrap());
    }
    if app.gears.lines.len() > SHOWN {
        ui.label(RichText::new(trf("gear-more-pairs", &[&(app.gears.lines.len() - SHOWN)])).weak().small());
    }
    if app.gears.broken {
        ui.add(egui::Label::new(RichText::new(format!("{}  {}", icon::WARNING, tr("gear-broken"))).color(skin.warning)).wrap());
        if crate::ui::step_button(ui, &skin, &format!("{}  {}", icon::HANDSHAKE, tr("gear-match-again")), true).on_hover_text(tr("gear-match-again-hint")).clicked() {
            open_again(app, id);
        }
    } else if crate::ui::step_button(ui, &skin, &format!("{}  {}", icon::BARBELL, tr(LOAD)), false).on_hover_text(tr("modify-gear-load-about")).clicked() {
        crate::forms::open(app, LOAD);
    }
    mount_button(app, ui);
}

fn mount_button(app: &mut App, ui: &mut Ui) {
    if !app.form.as_ref().is_some_and(|f| f.key == MOUNT) && crate::ui::step_button(ui, &app.skin.clone(), &format!("{}  {}", icon::TREE_STRUCTURE, tr(MOUNT)), false).on_hover_text(tr("modify-mount-gears-about")).clicked() {
        crate::forms::open(app, MOUNT);
    }
}

/// What of the selection gets a pin, and the part behind it the pins can
/// stand on. Whatever is bought, like a belt, or goes along with a wheel is
/// neither.
pub fn to_mount(doc: &Document, ids: &[Id]) -> (Vec<Id>, Option<Id>) {
    let gear = |id: Id| doc.part(id).is_some_and(|p| is_gear(&p.shape));
    // What takes selected gears round is their board, though it turns too.
    let carries = |id: Id| doc.descendants(id).iter().any(|d| ids.contains(d) && gear(*d));
    let (wheels, rest): (Vec<Id>, Vec<Id>) = ids.iter().partition(|id| turns(doc, **id) && (gear(**id) || !carries(**id)));
    let along: Vec<Id> = wheels.iter().flat_map(|w| doc.descendants(*w)).collect();
    let mut boards = rest.into_iter().filter(|id| !along.contains(id) && doc.part(*id).is_some_and(|p| p.shape.is_printed()));
    let board = boards.next().filter(|_| boards.next().is_none());
    (wheels, board)
}

/// With several parts selected: the way to match them, when they are gears,
/// and to build what holds those that turn.
pub fn button(app: &mut App, ui: &mut Ui, ids: &[Id]) {
    if ids.len() < 2 || app.form.as_ref().is_some_and(|f| f.key == KEY) || to_mount(&app.doc, ids).0.is_empty() {
        return;
    }
    ui.add_space(4.0);
    if ids.iter().all(|id| app.doc.part(*id).is_some_and(|p| is_gear(&p.shape))) {
        if crate::ui::step_button(ui, &app.skin.clone(), &format!("{}  {}", icon::HANDSHAKE, tr(KEY)), true).on_hover_text(tr("modify-match-gears-about")).clicked() {
            open(app);
        }
        if ids.len() > 2 && !app.form.as_ref().is_some_and(|f| f.key == TRAIN) && crate::ui::step_button(ui, &app.skin.clone(), &format!("{}  {}", icon::SHUFFLE, tr(TRAIN)), false).on_hover_text(tr("modify-optimize-train-about")).clicked() {
            crate::forms::open(app, TRAIN);
        }
    }
    mount_button(app, ui);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp_kernel::gears::GearSpec;

    fn gear(app: &mut App, args: Value) -> Id {
        app.run_command("add_gear", args).unwrap()["id"].as_u64().unwrap()
    }

    fn spec(app: &App, id: Id) -> GearSpec {
        let Shape::Gear(g) = &app.doc.part(id).unwrap().shape else { panic!("no gear") };
        g.clone()
    }

    fn settle(app: &mut App) {
        for _ in 0..2000 {
            crate::forms::tick(app);
            if app.form.as_ref().unwrap().answer(app).is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the form never got an answer");
    }

    fn three(name: &str) -> (App, egui::Context, [Id; 3]) {
        let (mut app, ctx) = crate::command::tests::app(name);
        let a = gear(&mut app, json!({"module": 2, "teeth": 20, "thickness": 8}));
        let b = gear(&mut app, json!({"module": 1.5, "teeth": 30, "thickness": 8, "position": [44, 0, 0]}));
        let c = gear(&mut app, json!({"module": 1, "teeth": 40, "thickness": 8, "position": [84, 20, 0]}));
        app.end_frame(&ctx);
        (app, ctx, [a, b, c])
    }

    #[test]
    fn gears_are_matched_in_the_order_they_were_clicked_as_one_step() {
        let (mut app, ctx, [a, b, c]) = three("match");
        let command = |app: &App| crate::command::why_not(app, KEY);
        app.selection = vec![b];
        assert!(command(&app).is_some(), "one gear is not enough");
        app.selection = vec![b, a];
        assert!(command(&app).is_none());
        let before = app.doc.clone();
        open(&mut app);
        settle(&mut app);
        assert_eq!(app.doc, before, "only shown");
        // Ctrl and a click add one while the form is open.
        app.selection.push(c);
        settle(&mut app);
        assert_eq!(app.form.as_ref().unwrap().answer(&app).unwrap()["at"].as_array().unwrap().len(), 3);
        crate::forms::apply(&mut app);
        assert!(app.form.is_none());
        assert_eq!(app.selection, vec![b, a, c]);
        assert_eq!(spec(&app, b).module, 1.5, "the first clicked is the main one");
        assert_eq!((spec(&app, a).module, spec(&app, c).module), (1.5, 1.5));
        app.end_frame(&ctx);
        app.undo();
        assert_eq!(app.doc, before, "one step back");
    }

    #[test]
    fn a_change_that_breaks_a_train_is_said_and_can_be_matched_again() {
        let (mut app, _, [a, b, c]) = three("again");
        app.run_command("match_gears", json!({"ids": [a, b, c]})).unwrap();
        for id in [a, b, c] {
            let (lines, broken) = look(&app.doc, id);
            assert!(!lines.is_empty() && !broken, "{lines:?}");
        }
        for (id, change) in [(a, 1.5), (b, 3.0), (c, 2.5)] {
            let was = app.doc.clone();
            if let Shape::Gear(g) = &mut app.doc.part_mut(id).unwrap().shape {
                g.module = change;
            }
            assert!(look(&app.doc, id).1, "module {change}");
            open_again(&mut app, id);
            settle(&mut app);
            crate::forms::apply(&mut app);
            for other in [a, b, c] {
                assert_eq!(spec(&app, other).module, change, "the change is kept");
                assert!(!look(&app.doc, other).1);
            }
            app.doc = was;
        }
        // Other teeth in the middle of the train are kept as well.
        if let Shape::Gear(g) = &mut app.doc.part_mut(b).unwrap().shape {
            g.teeth = 33;
        }
        open_again(&mut app, b);
        settle(&mut app);
        crate::forms::apply(&mut app);
        assert_eq!((spec(&app, a).teeth, spec(&app, b).teeth), (20, 33));
        assert!(!look(&app.doc, b).1);
    }

    #[test]
    fn a_tilted_gear_is_asked_about_and_changed_on_a_yes() {
        let (mut app, ctx) = crate::command::tests::app("tilted");
        let a = gear(&mut app, json!({"module": 2, "teeth": 30, "thickness": 8, "rotation": [55, 0, 0]}));
        let b = gear(&mut app, json!({"module": 2, "teeth": 20, "thickness": 8, "position": [50.5, 0, 0]}));
        app.end_frame(&ctx);
        let before = app.doc.clone();
        app.selection = vec![a, b];
        open(&mut app);
        settle(&mut app);
        let answer = app.form.as_ref().unwrap().answer(&app).unwrap().clone();
        let q = question(&answer, &|id| if id == a { 1 } else { 2 }).unwrap();
        assert_eq!(q.ways[0], Change::Crossed);
        assert!(q.why[0].contains("55") && q.why[0].contains('2'), "{:?}", q.why);
        assert!(wrong(&app, Some(&answer)).is_some(), "without a change there is nothing to do");
        crate::forms::set(&mut app, "change", "crossed");
        settle(&mut app);
        crate::forms::apply(&mut app);
        assert_eq!((spec(&app, a).kind_name(), spec(&app, b).kind_name()), ("helical", "helical"));
        assert!(!look(&app.doc, b).1);
        app.end_frame(&ctx);
        app.undo();
        assert_eq!(app.doc, before, "one step back");
        // Gears that suit each other raise no question.
        let c = gear(&mut app, json!({"module": 1, "teeth": 40, "thickness": 8, "position": [91, 0, 0]}));
        app.selection = vec![b, c];
        open(&mut app);
        settle(&mut app);
        assert!(question(app.form.as_ref().unwrap().answer(&app).unwrap(), &|_| 1).is_none());
    }

    #[test]
    fn whatever_turns_in_a_selection_is_offered_a_frame() {
        let mut b = crate::access::tests::Bench::new("frame");
        let belt: Vec<Id> = b.app.run_command("add_belt_drive", json!({})).unwrap()["parts"].as_array().unwrap().iter().map(|p| p["id"].as_u64().unwrap()).collect();
        let g = gear(&mut b.app, json!({"module": 2, "teeth": 20, "thickness": 8, "position": [0, 90, 0]}));
        let plate = b.app.run_command("add_box", json!({"width": 200, "depth": 200, "height": 5, "position": [0, 0, -20]})).unwrap()["id"].as_u64().unwrap();
        let doc = b.app.doc.clone();
        // The belt is neither a wheel nor a board.
        assert_eq!(to_mount(&doc, &belt), (belt[..2].to_vec(), None));
        assert_eq!(to_mount(&doc, &[g, plate, belt[0], belt[2]]), (vec![g, belt[0]], Some(plate)));
        assert_eq!(to_mount(&doc, &[plate, belt[2]]).0, Vec::<Id>::new());
        let offered = |nodes: &[(egui::accesskit::NodeId, egui::accesskit::Node)]| nodes.iter().any(|n| n.1.label().is_some_and(|l| l.contains(&tr(MOUNT))));
        for chosen in [belt.clone(), vec![belt[0]], vec![g], vec![g, plate], vec![g, belt[1]]] {
            b.app.selection = chosen.clone();
            let nodes = b.settle();
            assert!(offered(&nodes), "no way to a frame with {chosen:?}");
        }
        b.app.selection = vec![plate, belt[2]];
        let nodes = b.settle();
        assert!(!offered(&nodes));
        // From the button to the frame, and back in one step.
        b.app.selection = belt.clone();
        b.settle();
        let before = b.app.doc.clone();
        crate::forms::open(&mut b.app, MOUNT);
        settle(&mut b.app);
        assert_eq!(b.app.form.as_ref().unwrap().answer(&b.app).unwrap()["mounted"], 2);
        crate::forms::apply(&mut b.app);
        b.settle();
        assert!(b.app.doc.parts.iter().any(|p| p.name == "Support frame"));
        b.app.undo();
        assert_eq!(b.app.doc, before, "one step back");
    }

    #[test]
    fn every_note_and_place_has_words() {
        for lang in ["en", "ru"] {
            for key in gear_train::note_codes().map(|n| format!("match-note-{}", n.0)).chain(["outside", "inside", "around", "shaft", "worm", "bevel", "rack", "crossed", "crown"].map(|k| format!("match-{k}"))).chain(Change::ALL.iter().flat_map(|c| [format!("match-to-{}", c.name()), format!("match-to-{}-about", c.name())])) {
                assert_ne!(crate::i18n::tr_in(lang, &key), key);
            }
        }
        for (code, text) in gear_train::note_codes() {
            assert_eq!(crate::i18n::tr_in("en", &format!("match-note-{code}")), text);
        }
        for (code, text) in gp_kernel::gear_mount::note_codes() {
            let key = format!("mount-note-{code}");
            assert_eq!(crate::i18n::tr_in("en", &key), text);
            assert_ne!(crate::i18n::tr_in("ru", &key), key);
        }
    }
}
