//! Does it run? What was worked out about a mechanism in words, the line of
//! its speed, and the run shown in the views as fast as it will be. Also the
//! springs that push a joint, as Properties shows them.

use eframe::egui::{self, Align2, Rect, RichText, Stroke, TextStyle, Ui, pos2, vec2};
use egui_phosphor::regular as icon;
use gp_kernel::scene::{Document, Id};
use gp_kernel::shape::Shape;
use gp_kernel::spring_work::Known;
use serde_json::{Value, json};

use crate::app::App;
use crate::forms_answers::{Answer, Tone, short};
use crate::forms_table::Values;
use crate::i18n::{tr, trf};

pub const KEY: &str = "print-run";
pub const SPRING: &str = "joint-spring";
/// A run is not shown shorter than this, s: it would only be a flash.
const SHORTEST: f64 = 1.5;
/// How long the end stands still before everything goes back, s.
const PAUSE: f64 = 0.8;

/// The joint that this one follows in the end.
pub fn leader(doc: &Document, mut joint: Id) -> Id {
    for _ in 0..doc.links.len() {
        match doc.links.iter().find(|l| l.driven == joint) {
            Some(l) => joint = l.driver,
            None => break,
        }
    }
    joint
}

/// What the selected parts say about the two forms of this file.
pub fn from_selection(app: &App, key: &str, v: &mut Values) {
    let doc = &app.doc;
    let spring = |id: &Id| doc.part(*id).is_some_and(|p| matches!(p.shape, Shape::Spring(_)));
    let own = app.selection.iter().filter(|id| !spring(id)).find_map(|id| doc.joint_of(*id)).map(|j| j.id);
    let leads = |j: &&gp_kernel::scene::Joint| leader(doc, j.id) == j.id;
    let first = || doc.joints.iter().find(leads).map(|j| j.id);
    match key {
        SPRING => {
            let free = |id: &Id| spring(id) && !doc.springs.iter().any(|s| s.part == Some(*id));
            let part = app.selection.iter().copied().find(spring).or_else(|| doc.parts.iter().map(|p| p.id).find(free));
            v.insert("part".into(), json!(part));
            // The one it works on already, when it does.
            let works = part.and_then(|id| doc.springs.iter().find(|s| s.part == Some(id)));
            if let Some(w) = works {
                v.insert("loaded".into(), json!(w.loaded));
            }
            own.or(works.map(|w| w.joint)).or_else(first).map(|id| v.insert("joint".into(), json!(id)));
        }
        KEY => {
            let sprung = doc.springs.first().map(|s| s.joint);
            own.or(sprung).map(|id| leader(doc, id)).or_else(first).map(|id| v.insert("joint".into(), json!(id)));
            v.insert("material".into(), json!(app.settings.print.conditions().material));
        }
        _ => {}
    }
}

fn n(v: &Value, name: &str) -> f64 {
    v[name].as_f64().unwrap_or(0.0)
}

/// Whether hardly any push is left over.
fn little(v: &Value) -> bool {
    v["push_to_need"].is_object() && n(&v["push_to_need"], "times") < 1.5
}

/// Two digits: more of them would claim more than is known.
fn about(v: f64) -> String {
    if v.abs() < 1e-9 {
        return "0".into();
    }
    let unit = 10f64.powf(v.abs().log10().floor() - 1.0);
    short((v / unit).round() * unit)
}

/// Seconds, as people say them.
fn seconds(s: f64) -> String {
    trf("run-seconds", &[&about(s)])
}

/// What matters most: whether it runs, and for how long.
fn head(v: &Value) -> Answer {
    let mut a = Answer::default();
    let ends = |v: &Value| v["ends"].as_str().unwrap_or("").to_owned();
    let runs = v["runs"] == true;
    let time = n(v, "seconds");
    let little = little(v);
    if runs {
        let key = match ends(v).as_str() {
            "arrived" => "run-arrives",
            "closed" => "run-closes",
            "running" => "run-goes-on",
            _ => "run-rests",
        };
        a.judge(if little { Tone::Plain } else { Tone::Good }, trf(key, &[&seconds(time)]));
    } else {
        a.judge(Tone::Warn, tr(match ends(v).as_str() {
            "arrived" => "run-at-stop",
            "closed" => "run-is-closed",
            _ => "run-stuck",
        }));
    }
    let state = |v: &Value| if ends(v) == "stuck" || n(v, "seconds") <= 0.0 { tr("run-not") } else { seconds(n(v, "seconds")) };
    a.say(trf("run-range", &[&state(&v["with_less_friction"]), &state(&v["with_more_friction"])]));
    if n(v, "rolls_mm") > 0.0 {
        a.say(trf("run-rolls", &[&about(n(v, "rolls_mm") / 10.0), &about(n(v, "rolls_mm_per_s") / 10.0)]));
    }
    crate::trials::real(&mut a, v);
    a
}

/// The rest of what `run_mechanism` found, in words.
pub fn answer(v: &Value) -> Answer {
    let mut a = Answer::default();
    let (runs, little) = (v["runs"] == true, little(v));
    if runs {
        let name = v["part_name"].as_str().unwrap_or("");
        if v["turns"].is_number() {
            a.say(trf("run-turns", &[&name, &about(n(v, "turns").abs()), &about(n(v, "mean_rpm").abs())]));
        } else {
            a.say(trf("run-slides", &[&name, &about(n(v, "way")), &about(n(v, "mean_speed").abs())]));
        }
    }
    let start = &v["spring_at_start"];
    if start.is_object() {
        let (way, load) = if start["unit"].as_str().is_some_and(|u| u.starts_with("deg")) { ("°", tr("unit-torque")) } else { (" mm", tr("unit-force")) };
        a.say(trf("run-spring", &[&crate::measure!("{}{way}", short(n(start, "moved"))), &crate::measure!("{} {load}", short(n(start, "load")))]));
    }
    if runs && !little && v["push_to_need"].is_object() {
        a.say(trf("run-spare", &[&about(n(&v["push_to_need"], "times"))]));
    }
    if let (true, Some(part)) = (n(&v["weakest_teeth"], "safety") >= 2.0, v["weakest_teeth"]["part_name"].as_str()) {
        a.say(trf("run-teeth", &[&part, &short(n(&v["weakest_teeth"], "safety"))]));
    }
    for note in v["notes"].as_array().into_iter().flatten() {
        let values: Vec<String> = note["values"].as_array().into_iter().flatten().map(|x| x.as_str().map_or_else(|| short(x.as_f64().unwrap_or(0.0)), str::to_owned)).collect();
        let shown: Vec<&dyn std::fmt::Display> = values.iter().map(|x| x as &dyn std::fmt::Display).collect();
        a.judge(Tone::Warn, trf(&format!("run-note-{}", note["note"].as_str().unwrap_or("")), &shown));
    }
    if runs {
        // Where the push goes, the most first.
        let mut shares: Vec<(String, f64)> = v["energy_percent"].as_object().into_iter().flatten().map(|(k, x)| (k.replace('_', "-"), x.as_f64().unwrap_or(0.0))).filter(|s| s.1 >= 0.1).collect();
        shares.sort_by(|a, b| b.1.total_cmp(&a.1));
        a.head = vec![tr("run-goes-into"), tr("run-share")];
        a.rows = shares.into_iter().map(|(k, x)| vec![tr(&format!("run-into-{k}")), format!("{} %", short(x))]).collect();
        let rows: Vec<Vec<String>> = v["joints"].as_array().into_iter().flatten().map(|j| {
            let speed = if j["fastest_rpm"].is_number() { format!("{} {}", short(n(j, "fastest_rpm")), tr("unit-turns")) } else { format!("{} {}", short(n(j, "fastest_mm_per_s")), tr("unit-speed")) };
            let swings = if n(j, "swings_per_s") > 0.0 { format!("\n{}", trf("run-swings", &[&short(n(j, "swings_per_s"))])) } else { String::new() };
            let lost = j["bearing_percent"].as_f64().map_or_else(|| "—".to_owned(), |x| format!("{} %", short(x)));
            vec![j["part_name"].as_str().unwrap_or("").to_owned(), format!("{speed}{swings}"), lost]
        }).collect();
        a.more = Some((tr("run-parts"), vec![tr("answer-part"), tr("run-fastest"), tr("run-bearing")], rows));
    }
    a.note = tr("run-note");
    a
}

/// A run on its way through the views.
#[derive(Clone, Debug)]
pub struct Show {
    joint: Id,
    /// Time in seconds, and where the joint is then.
    line: Vec<[f64; 2]>,
    at: f64,
    /// Seconds of the run in a second of the show.
    speed: f64,
    /// Where the joint stood before.
    back: f64,
}

/// Where the joint is at a time of the run.
fn place(line: &[[f64; 2]], at: f64) -> f64 {
    let next = line.partition_point(|p| p[0] <= at);
    match (next.checked_sub(1).map(|i| line[i]), line.get(next)) {
        (Some(a), Some(b)) => a[1] + (b[1] - a[1]) * (at - a[0]) / (b[0] - a[0]).max(1e-12),
        (Some(a), None) => a[1],
        (None, Some(b)) => b[1],
        (None, None) => 0.0,
    }
}

/// Begin to show a run, or stop the one that is shown.
pub fn toggle(app: &mut App, run: Show) {
    if app.showing.is_some() {
        stop(app);
        return;
    }
    let Some(back) = app.doc.joints.iter().find(|j| j.id == run.joint).map(|j| j.value) else { return };
    app.showing = Some(Show { back, ..run });
    app.playing = true;
}

/// Nothing is shown any more, and the joint stands where it stood.
pub fn stop(app: &mut App) {
    if let Some(run) = app.showing.take() {
        app.playing = false;
        app.doc.drive_past(run.joint, run.back);
    }
}

pub fn tick(app: &mut App, dt: f64) {
    let going = app.playing;
    let Some(run) = app.showing.as_mut() else { return };
    let end = run.line.last().map_or(0.0, |p| p[0]);
    run.at += dt * run.speed;
    let (joint, value) = (run.joint, place(&run.line, run.at));
    // Pause in the Motion panel stops it too.
    if !going || run.at > end + PAUSE * run.speed {
        stop(app);
    } else {
        app.doc.drive_past(joint, value);
    }
}

/// Whether it runs, the line of its speed, and the button that shows it.
/// Gives the run back when that is pressed.
pub fn show(app: &App, ui: &mut Ui, v: &Value) -> Option<Show> {
    crate::forms_answers::draw(ui, &app.skin, KEY, &head(v));
    let line: Vec<[f64; 2]> = serde_json::from_value(v["line"].clone()).unwrap_or_default();
    let end = line.last().map_or(0.0, |p| p[0]);
    if v["runs"] != true || line.len() < 2 || end <= 0.0 {
        return None;
    }
    let hinge = v["unit"] == "degrees";
    let speed = (end / SHORTEST).min(1.0);
    ui.add_space(6.0);
    ui.label(RichText::new(trf("run-speed-of", &[&v["part_name"].as_str().unwrap_or("")])).strong());
    chart(app, ui, &line, hinge);
    ui.add_space(4.0);
    let on = app.showing.is_some();
    let (glyph, key) = if on { (icon::STOP, "run-stop") } else { (icon::PLAY, "run-show") };
    let pressed = crate::ui::primary_button(ui, &app.skin, &format!("{glyph}  {}", tr(key))).on_hover_text(tr("run-show-hint")).clicked();
    if speed < 0.99 {
        ui.add(egui::Label::new(RichText::new(trf("run-slower", &[&short(1.0 / speed)])).weak().small()).wrap());
    }
    let joint = v["joint"].as_u64()?;
    pressed.then(|| Show { joint, line, at: 0.0, speed, back: 0.0 })
}

/// How fast it goes between the points of the line: time and speed, turns a
/// minute or mm a second. Forwards counts up.
fn speeds(line: &[[f64; 2]], hinge: bool) -> Vec<[f64; 2]> {
    let forwards = if line.last().zip(line.first()).is_some_and(|(b, a)| b[1] < a[1]) { -1.0 } else { 1.0 };
    let unit = if hinge { 1.0 / 6.0 } else { 1.0 };
    line.windows(2).filter(|w| w[1][0] - w[0][0] > 1e-9).map(|w| [(w[0][0] + w[1][0]) / 2.0, forwards * unit * (w[1][1] - w[0][1]) / (w[1][0] - w[0][0])]).collect()
}

fn chart(app: &App, ui: &mut Ui, line: &[[f64; 2]], hinge: bool) {
    let skin = &app.skin;
    let fast = speeds(line, hinge);
    let unit = tr(if hinge { "unit-turns" } else { "unit-speed" });
    let end = line.last().map_or(0.0, |p| p[0]);
    let (low, high) = fast.iter().fold((0.0f64, 0.0f64), |(l, h), p| (l.min(p[1]), h.max(p[1])));
    if fast.is_empty() || high - low <= 0.0 {
        return;
    }
    let small = TextStyle::Small.resolve(ui.style());
    let words = ui.text_style_height(&TextStyle::Small);
    let (rect, response) = ui.allocate_exact_size(vec2((ui.available_width() - 4.0).max(80.0), 72.0 + 2.0 * words), egui::Sense::hover());
    let top = crate::measure!("{} {unit}", short(high));
    let said = format!("{}: {top}, {}", tr("run-chart"), seconds(end));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &said));
    let plot = Rect::from_min_max(rect.min + vec2(6.0, words + 4.0), rect.max - vec2(6.0, words + 4.0));
    let at = |t: f64, v: f64| pos2(plot.left() + plot.width() * (t / end) as f32, plot.bottom() - plot.height() * ((v - low) / (high - low)) as f32);
    let paint = ui.painter_at(rect);
    let back = ui.visuals().extreme_bg_color;
    paint.rect_filled(rect, 4.0, back);
    paint.line_segment([at(0.0, 0.0), at(end, 0.0)], Stroke::new(1.0, skin.border));
    paint.add(egui::Shape::line(fast.iter().map(|p| at(p[0], p[1])).collect(), Stroke::new(2.0, skin.accent)));
    paint.text(rect.min + vec2(6.0, 2.0), Align2::LEFT_TOP, &top, small.clone(), skin.muted);
    paint.text(rect.left_bottom() + vec2(6.0, -2.0), Align2::LEFT_BOTTOM, "0", small.clone(), skin.muted);
    paint.text(rect.right_bottom() + vec2(-6.0, -2.0), Align2::RIGHT_BOTTOM, seconds(end), small, skin.muted);
    let near = |t: f64| fast.iter().min_by(|a, b| (a[0] - t).abs().total_cmp(&(b[0] - t).abs())).copied().unwrap_or_default();
    let dot = |p: [f64; 2]| {
        paint.circle_filled(at(p[0], p[1]), 6.0, back);
        paint.circle_filled(at(p[0], p[1]), 4.0, skin.accent);
    };
    if let Some(run) = &app.showing {
        dot(near(run.at.min(end)));
    }
    if let Some(p) = response.hover_pos() {
        let t = (f64::from((p.x - plot.left()) / plot.width()) * end).clamp(0.0, end);
        let here = near(t);
        paint.line_segment([pos2(at(here[0], 0.0).x, plot.top()), pos2(at(here[0], 0.0).x, plot.bottom())], Stroke::new(1.0, skin.muted));
        dot(here);
        let gone = (place(line, here[0]) - line[0][1]).abs();
        let gone = if hinge { trf("run-turned", &[&short(gone / 360.0)]) } else { crate::measure!("{} mm", short(gone)) };
        response.on_hover_text_at_pointer(crate::measure!("{}\n{} {unit}\n{gone}", seconds(here[0]), short(here[1])));
    }
}

/// The springs that push a joint, in Properties, and the ways to add one and
/// to see whether it runs.
pub fn springs(app: &mut App, ui: &mut Ui, joint: Id) {
    let Some(j) = app.doc.joints.iter().find(|j| j.id == joint).cloned() else { return };
    let works: Vec<_> = app.doc.springs.iter().filter(|s| s.joint == joint).cloned().collect();
    let mut gone = None;
    let mut change = None;
    for w in &works {
        let name = w.part.and_then(|id| app.doc.part(id)).map_or_else(|| tr("spring-by-numbers"), |p| p.name.clone());
        let mut warn = None;
        let state = Known::of(&app.doc, w).map(|k| {
            let now = w.moved(j.value);
            let (way, load) = if k.twists() { ("°", tr("unit-torque")) } else { (" mm", tr("unit-force")) };
            let most = k.closed.min(k.limit);
            if now > most + 1e-6 {
                warn = Some(trf("spring-past", &[&crate::measure!("{}{way}", short(most))]));
            }
            crate::measure!("{}{way} · {} {load}", short(now), short(k.load(now)))
        });
        ui.push_id(w.id, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{}  {name}", icon::ARROW_FAT_LINE_RIGHT));
                if crate::panels::icon_button(ui, icon::PENCIL_SIMPLE, ui.visuals().text_color(), &tr("spring-change")).clicked() {
                    change = Some(w.clone());
                }
                if crate::panels::icon_button(ui, icon::TRASH, ui.visuals().text_color(), &tr("spring-take-off")).clicked() {
                    gone = Some(w.id);
                }
            });
            if let Some(text) = state {
                ui.add(egui::Label::new(RichText::new(trf("spring-now", &[&text])).weak().small()).wrap());
            }
            if let Some(text) = warn {
                ui.add(egui::Label::new(RichText::new(format!("{}  {text}", icon::WARNING)).color(app.skin.warning).small()).wrap());
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(format!("{}  {}", icon::ARROW_FAT_LINE_RIGHT, tr(SPRING))).on_hover_text(tr("joint-spring-about")).clicked() {
            crate::forms::open_with(app, SPRING, &json!({"joint": joint}));
        }
        if !works.is_empty() && ui.button(format!("{}  {}", icon::TIMER, tr(KEY))).on_hover_text(tr("print-run-about")).clicked() {
            crate::forms::open_with(app, KEY, &json!({"joint": leader(&app.doc, joint)}));
        }
    });
    if let Some(w) = change {
        let mut given = json!({"joint": w.joint, "part": w.part, "loaded": w.loaded, "spring": w.id});
        if w.part.is_none() {
            given["rate"] = json!(w.rate);
            given["released"] = json!(w.gain < 0.0);
            given["most"] = if w.most > 0.0 { json!(w.most) } else { Value::Null };
            given["room"] = json!(w.room);
        }
        crate::forms::open_with(app, SPRING, &given);
    }
    if let Some(id) = gone {
        app.doc.springs.retain(|s| s.id != id);
        app.doc.tidy_springs();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small gear that a wound spring turns through a large one.
    fn app(name: &str) -> (App, egui::Context) {
        let (mut app, ctx) = crate::command::tests::app(name);
        app.run_command("add_gear_pair", json!({"module": 1.5, "teeth": 48, "mate_teeth": 16, "thickness": 6, "bore": 6})).unwrap();
        app.run_command("add_clock_spring", json!({"position": [0, 0, 10]})).unwrap();
        app.selection = vec![app.doc.parts.last().unwrap().id];
        app.build_parts();
        app.end_frame(&ctx);
        (app, ctx)
    }

    fn settle(app: &mut App) -> Value {
        for _ in 0..4000 {
            crate::forms::tick(app);
            if let Some(v) = app.form.as_ref().and_then(|f| f.answer(app)) {
                return v.clone();
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("no answer");
    }

    fn wound(app: &App) -> f64 {
        let Some(Shape::Spring(s)) = app.doc.parts.last().map(|p| &p.shape) else { panic!("no spring") };
        s.moved
    }

    #[test]
    fn a_spring_is_attached_the_run_is_shown_and_nothing_stays_moved() {
        let (mut app, ctx) = app("run-show");
        let lead = app.doc.links[0].driver;
        crate::forms::open(&mut app, SPRING);
        settle(&mut app);
        crate::forms::apply(&mut app);
        assert_eq!((app.doc.springs.len(), app.doc.springs[0].joint), (1, lead));
        app.end_frame(&ctx);
        // One step back takes it off, one forward puts it on again.
        app.undo();
        assert!(app.doc.springs.is_empty());
        app.redo();
        crate::forms::open(&mut app, KEY);
        crate::forms::set(&mut app, "down", "[0,0,1]");
        let v = settle(&mut app);
        assert_eq!(v["runs"], true, "{v}");
        let before = app.doc.clone();
        let line: Vec<[f64; 2]> = serde_json::from_value(v["line"].clone()).unwrap();
        let end = line.last().unwrap()[0];
        let run = Show { joint: lead, line: line.clone(), at: 0.0, speed: 1.0, back: 0.0 };
        toggle(&mut app, run.clone());
        app.tick(0.0);
        assert!(app.playing && (wound(&app) - v["spring_at_start"]["moved"].as_f64().unwrap()).abs() < 1.0);
        app.tick(end / 2.0);
        let steps = app.undo_steps();
        app.end_frame(&ctx);
        assert_eq!(app.undo_steps(), steps, "looking at it is not a change");
        // While it is shown the answer stays and is not asked for again.
        crate::forms::tick(&mut app);
        assert!(!app.form.as_ref().unwrap().works());
        app.tick(end);
        assert!(!app.playing && app.showing.is_none());
        assert_eq!(app.doc, before);
        // Stopped half way it goes back too.
        toggle(&mut app, run.clone());
        app.tick(end / 3.0);
        toggle(&mut app, run);
        assert_eq!(app.doc, before);
    }

    #[test]
    fn what_cannot_be_is_said_beside_its_field() {
        let (mut app, _ctx) = app("run-wrong");
        crate::forms::open(&mut app, KEY);
        crate::forms::set(&mut app, "wind", "90");
        assert_eq!(app.form.as_ref().unwrap().wrong(&app).unwrap().0, "wind");
        let v = { crate::forms::set(&mut app, "wind", "null"); settle(&mut app) };
        assert!(v["notes"].as_array().unwrap().iter().any(|n| n["note"] == "no-push"), "{v}");
    }

    #[test]
    fn the_cards_are_drawn_wide_and_narrow() {
        let (mut app, ctx) = app("run-drawn");
        let lead = app.doc.links[0].driver;
        let part = app.doc.parts.last().unwrap().id;
        app.run_command("attach_spring", json!({"joint": lead, "part": part})).unwrap();
        app.run_command("attach_spring", json!({"joint": lead, "rate": 0.2, "room": [30, 0, 5]})).unwrap();
        for key in [KEY, SPRING] {
            crate::forms::open(&mut app, key);
            settle(&mut app);
            for lang in ["en", "ru"] {
                app.set_language(lang);
                for width in [160.0, 340.0] {
                    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 1400.0))), ..Default::default() };
                    ctx.run_ui(input, |ui| {
                        crate::forms::panel(&mut app, ui);
                        springs(&mut app, ui, lead);
                    })
                    .textures_delta
                    .clear();
                }
            }
            app.set_language("en");
        }
    }

    #[test]
    fn the_line_of_speed_is_what_the_places_say() {
        let line = [[0.0, 0.0], [1.0, -360.0], [3.0, -360.0 * 5.0]];
        assert_eq!(speeds(&line, true), vec![[0.5, 60.0], [2.0, 120.0]]);
        assert_eq!(place(&line, 2.0), -360.0 * 3.0);
        assert_eq!((place(&line, -1.0), place(&line, 9.0)), (0.0, -1800.0));
    }

    #[test]
    fn everything_it_says_is_in_both_languages() {
        let codes = ["past-limit", "teeth", "little-push", "stops-early", "bearing", "no-bearing", "no-push"].map(|c| format!("run-note-{c}"));
        let into = ["teeth", "bearings", "cams", "knocks", "rolling", "load", "lifting", "moving-at-end"].map(|c| format!("run-into-{c}"));
        let text = include_str!("running.rs").split("mod tests").next().unwrap();
        let own = text.split('"').filter(|w| (w.starts_with("run-") || w.starts_with("spring-")) && !w.ends_with('-') && !w.contains(['{', ' '])).map(str::to_owned);
        for key in own.chain(codes).chain(into) {
            for lang in ["en", "ru"] {
                assert_ne!(crate::i18n::tr_in(lang, &key), key, "no text for {key} ({lang})");
            }
        }
    }
}
