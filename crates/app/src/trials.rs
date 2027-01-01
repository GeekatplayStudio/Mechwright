//! Test prints compared with what was calculated for them: the answer in
//! words, the button that keeps what was measured, and the list of it in
//! Settings.

use std::collections::BTreeMap;

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::materials::{self, Measured};
use gp_kernel::scene::Id;
use gp_kernel::shape::Shape;
use gp_kernel::trials::{Reading, Test, USUAL_FRICTION, compare};
use serde_json::{Value, json};

use crate::app::App;
use crate::forms_answers::{Answer, Tone, short};
use crate::forms_table::Values;
use crate::i18n::{tr, trf};

pub const KEY: &str = "print-compare";

/// What is to be kept: the material, and what was found.
pub type Keep = (String, Measured);

fn n(v: &Value, name: &str) -> f64 {
    v[name].as_f64().unwrap_or(0.0)
}

/// The material that is printed with, and a selected spring.
pub fn from_selection(app: &App, key: &str, v: &mut Values) {
    if !v.contains_key("test") {
        return;
    }
    v.insert("material".into(), json!(app.settings.print.conditions().material));
    let spring = |id: &Id| app.doc.part(*id).is_some_and(|p| matches!(&p.shape, Shape::Spring(s) if !s.bought()));
    if key == KEY {
        if let Some(id) = app.selection.iter().copied().find(spring) {
            v.insert("test".into(), json!("spring"));
            v.insert("spring".into(), json!(id));
        } else if let Some(id) = app.doc.parts.iter().map(|p| p.id).find(spring) {
            v.insert("spring".into(), json!(id));
        }
    }
}

/// The number a measured value begins with when it is ticked: what is
/// expected, so that only the difference has to be typed.
pub fn first(name: &str, v: &Values) -> Option<f64> {
    let test = Test::parse(v.get("test")?.as_str()?).ok()?;
    let m = materials::find(v.get("material")?.as_str()?)?;
    let given = |name: &str| v.get(name).and_then(Value::as_f64);
    if test == Test::Spring {
        return Some(if name == "weight" { 200.0 } else { 10.0 });
    }
    let f = compare(test, m, &Reading { weight: given("weight"), length: given("length"), thickness: given("thickness"), ..Default::default() }).ok()?;
    match (name, test) {
        ("weight", Test::Bend) => f.weight,
        ("weight", _) | ("moved", Test::Bend) | ("raised", Test::Slide) => Some(f.expected),
        ("thickness", Test::Bend) => Some(3.0),
        ("thickness", _) => Some(4.0),
        ("length", _) => Some(gp_kernel::trials::reach(m)),
        _ => None,
    }
}

/// What to do with a piece, and what to expect of it.
fn expect(a: &mut Answer, test: &str, v: &Value) {
    let twisted = v["unit"] == "degrees";
    let went = crate::measure!("{}{}", short(n(v, "expected")), if twisted { "°" } else { " mm" });
    a.judge(Tone::Plain, match test {
        "bend" => trf("trial-expect-bend", &[&short(n(v, "weight_g")), &went]),
        "slide" => trf("trial-expect-slide", &[&went]),
        "spring" if twisted => trf("trial-expect-twist", &[&short(n(v, "weight_g")), &short(n(v, "arm_mm")), &went]),
        "spring" => trf("trial-expect-spring", &[&short(n(v, "weight_g")), &went]),
        _ => trf(&format!("trial-expect-{test}"), &[&short(n(v, "expected") / 1000.0)]),
    });
}

/// The answer of `add_test_print`.
pub fn pieces(v: &Value) -> Answer {
    let mut a = Answer::default();
    for e in v["expected"].as_array().into_iter().flatten() {
        expect(&mut a, e["test"].as_str().unwrap_or(""), e);
    }
    a.say(tr("trial-print-solid"));
    a
}

/// The answer of `compare_test_print`.
pub fn answer(v: &Value) -> Answer {
    let mut a = Answer::default();
    let test = v["test"].as_str().unwrap_or("");
    if !v["times_usual"].is_number() {
        expect(&mut a, test, v);
        a.say(tr(&format!("trial-how-{test}")));
        a.note = tr("trial-not-measured");
        return a;
    }
    let what = match test {
        "break" => "strength",
        "layers" => "layers",
        "slide" => "friction",
        _ => "stiffness",
    };
    let off = (n(v, "times_usual") - 1.0) * 100.0;
    let doubts: Vec<&str> = v["doubts"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if v["as_expected"] == true {
        a.judge(Tone::Good, tr("trial-as-expected"));
    } else if v["keep"].is_object() {
        a.judge(Tone::Plain, trf(&format!("trial-{}-{what}", if off > 0.0 { "more" } else { "less" }), &[&v["material_name"].as_str().unwrap_or(""), &format!("{:.0}", off.abs())]));
    }
    for d in doubts {
        a.judge(Tone::Warn, tr(&format!("trial-{d}")));
    }
    let (divide, unit) = match (test, v["unit"].as_str()) {
        ("break" | "layers", _) => (1000.0, " kg"),
        (_, Some("degrees")) => (1.0, "°"),
        _ => (1.0, " mm"),
    };
    let shown = |name: &str| crate::measure!("{}{unit}", short(n(v, name) / divide));
    a.head = vec![String::new(), tr("trial-calculated"), tr("trial-measured")];
    // With which weight: it may have been left to the program.
    let row = match v["weight_g"].as_f64() {
        Some(w) => trf("trial-row-moved", &[&short(w)]),
        None => tr(if test == "slide" { "trial-row-raised" } else { "trial-row-broke" }),
    };
    a.rows = vec![vec![row, shown("expected"), shown("measured")]];
    if v["value"].is_object() {
        let unit = if what == "friction" { "" } else { " MPa" };
        a.rows.push(vec![tr(&format!("trial-{what}")), crate::measure!("{}{unit}", short(n(&v["value"], "usual"))), crate::measure!("{}{unit}", short(n(&v["value"], "yours")))]);
    }
    a.note = trf("trial-sure", &[&n(v, "sure_percent")]);
    a
}

/// What the printed mechanism did, beside what was calculated for it.
pub fn real(a: &mut Answer, v: &Value) {
    let r = &v["real"];
    if !r.is_object() {
        return;
    }
    if r["went"].is_number() {
        let unit = if r["went_unit"] == "turns" { tr("trial-turns") } else { "mm".to_owned() };
        a.judge(Tone::Plain, trf("run-real-way", &[&crate::measure!("{} {unit}", short(n(r, "went"))), &crate::measure!("{} {unit}", short(n(r, "went_expected")))]));
    }
    if r["seconds"].is_number() {
        a.judge(Tone::Plain, trf("run-real-time", &[&short(n(r, "seconds")), &short(n(v, "seconds"))]));
    }
    match r["friction"].as_f64() {
        Some(f) => {
            a.say(trf("run-real-friction", &[&short(f)]));
            if r["seconds_with_it"].is_number() {
                let (is, was) = (n(r, "seconds_with_it"), n(r, "seconds"));
                let fits = (is / was.max(1e-9) - 1.0).abs() <= 0.2;
                a.judge(if fits { Tone::Good } else { Tone::Warn }, trf(if fits { "run-real-checks" } else { "run-real-differs" }, &[&short(is)]));
            }
        }
        None => a.judge(Tone::Warn, tr(if r["by"] == "time" { "run-real-no-time" } else { "run-real-no-way" })),
    }
}

/// What an answer has to keep: of a test print, or of a mechanism that was
/// timed.
fn to_keep(v: &Value, asked: &Values) -> Option<Keep> {
    if let Ok(own) = serde_json::from_value::<Measured>(v["keep"].clone()) {
        return Some((v["material"].as_str()?.to_owned(), own));
    }
    let friction = v["real"]["friction"].as_f64()?;
    Some((asked.get("material")?.as_str()?.to_owned(), Measured { friction: Some(friction), ..Default::default() }))
}

/// The new values in place of the old ones, and the old ones that were not
/// measured again.
fn with(old: Measured, new: Measured) -> Measured {
    Measured { stiffness: new.stiffness.or(old.stiffness), strength: new.strength.or(old.strength), layers: new.layers.or(old.layers), friction: new.friction.or(old.friction) }
}

/// The button that keeps what was found. Gives it back when it is pressed.
pub fn button(app: &App, ui: &mut Ui, v: &Value, asked: &Values) -> Option<Keep> {
    let (id, own) = to_keep(v, asked)?;
    let name = materials::find(&id)?.name.as_str();
    let old = app.settings.print.measured.get(&id).copied().unwrap_or_default();
    let pairs = [(old.stiffness, own.stiffness), (old.strength, own.strength), (old.layers, own.layers), (old.friction, own.friction)];
    let new = || pairs.iter().filter_map(|(old, new)| new.map(|new| (*old, new)));
    let kept = new().all(|(old, new)| old.is_some_and(|old| (old - new).abs() < 1e-3));
    ui.add_space(4.0);
    if kept {
        ui.add(egui::Label::new(RichText::new(format!("{}  {}", icon::CHECK, trf("trial-kept", &[&name]))).color(app.skin.success)).wrap());
        return None;
    }
    // Usual values that were confirmed need no value of one's own.
    if v["as_expected"] == true && new().all(|(old, _)| old.is_none()) {
        return None;
    }
    crate::ui::primary_button(ui, &app.skin, &trf("trial-keep", &[&name])).on_hover_text(tr("trial-keep-hint")).clicked().then_some((id, own))
}

/// Use it from now on, here and for assistants and scripts.
pub fn keep(app: &mut App, (id, own): Keep) {
    let old = app.settings.print.measured.entry(id).or_default();
    *old = with(*old, own);
    changed(app);
}

fn changed(app: &mut App) {
    app.settings.print.measured.retain(|_, m| !m.is_empty());
    materials::set_measured(&app.settings.print.measured);
    // What is on the screen was worked out with the old values.
    crate::forms::again(app);
}

type Slot = fn(&mut Measured) -> &mut Option<f64>;
const SLOTS: [(&str, Slot); 4] = [("trial-stiffness", |m| &mut m.stiffness), ("trial-strength", |m| &mut m.strength), ("trial-layers", |m| &mut m.layers), ("trial-friction", |m| &mut m.friction)];

/// What was measured, in Settings, with a bin beside each.
pub fn settings(app: &mut App, ui: &mut Ui) {
    ui.label(crate::fonts::strong(tr("trial-own-heading"), app.skin.text_size));
    ui.add(egui::Label::new(RichText::new(tr("trial-own-how")).weak()).wrap());
    let mut own: BTreeMap<String, Measured> = app.settings.print.measured.clone();
    let mut gone = false;
    if !own.is_empty() {
        egui::Grid::new("trial-own").num_columns(4).spacing([16.0, 6.0]).show(ui, |ui| {
            for (id, m) in &mut own {
                let Some(usual) = materials::shipped().iter().find(|x| x.id == *id) else { continue };
                let yours = m.apply(usual);
                for (i, (key, slot)) in SLOTS.iter().enumerate() {
                    if slot(m).is_none() {
                        continue;
                    }
                    let of = |x: &materials::Material| match i {
                        0 => crate::measure!("{} MPa", short(x.tensile_modulus_mpa)),
                        1 => crate::measure!("{} MPa", short(x.tensile_strength_mpa)),
                        2 => crate::measure!("{} MPa", short(x.tensile_strength_mpa * x.layer_adhesion_factor)),
                        _ => short(x.friction.unwrap_or(USUAL_FRICTION)),
                    };
                    ui.label(&usual.name);
                    ui.label(tr(key));
                    ui.label(trf("trial-instead", &[&of(&yours), &of(usual)]));
                    let hint = format!("{}: {}, {}", tr("trial-forget"), usual.name, tr(key));
                    if ui.push_id((id.as_str(), i), |ui| crate::panels::icon_button(ui, icon::TRASH, ui.visuals().text_color(), &hint)).inner.clicked() {
                        *slot(m) = None;
                        gone = true;
                    }
                    ui.end_row();
                }
            }
        });
    }
    if gone {
        app.settings.print.measured = own;
        changed(app);
    }
    if ui.button(format!("{}  {}", icon::CLIPBOARD_TEXT, tr(KEY))).on_hover_text(tr("print-compare-about")).clicked() {
        // The form is beside the views, not behind this window.
        app.settings_form.open = false;
        crate::forms::open(app, KEY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn asked(app: &App) -> Values {
        let Some(crate::forms::Body::Fields(_, v)) = app.form.as_ref().map(|f| &f.body) else { panic!("no fields") };
        v.clone()
    }

    /// PEEK stands for a material that no other test calculates with: what
    /// is measured holds for the whole program.
    #[test]
    fn what_was_measured_is_kept_used_and_taken_back() {
        let (mut app, _) = crate::command::tests::app("trials-keep");
        app.settings.print.material = "peek".into();
        crate::forms::open(&mut app, KEY);
        let v = settle(&mut app);
        assert!(v["times_usual"].is_null() && to_keep(&v, &asked(&app)).is_none(), "{v}");
        // The field begins with what is expected.
        let down = first("moved", &asked(&app)).unwrap();
        assert!((down - v["expected"].as_f64().unwrap()).abs() < 0.01);
        crate::forms::set(&mut app, "moved", &format!("{:.2}", down * 1.3));
        let v = settle(&mut app);
        assert!(answer(&v).lines.iter().any(|l| l.1.contains("softer")), "{:?}", answer(&v).lines);
        let own = to_keep(&v, &asked(&app)).unwrap();
        assert_eq!(own.0, "peek");
        let usual = materials::shipped().iter().find(|m| m.id == "peek").unwrap().tensile_modulus_mpa;
        keep(&mut app, own.clone());
        assert!(materials::find("peek").unwrap().tensile_modulus_mpa < 0.85 * usual);
        // The same reading says the same again, and a second kind of value
        // leaves the first as it is.
        assert_eq!(to_keep(&settle(&mut app), &asked(&app)), Some(own.clone()));
        keep(&mut app, ("peek".into(), Measured { friction: Some(0.4), ..Default::default() }));
        assert_eq!(app.settings.print.measured["peek"], Measured { friction: Some(0.4), ..own.1 });
        // Saved and read again with the other settings; older files have none.
        let text = serde_json::to_string(&app.settings.print).unwrap();
        assert_eq!(serde_json::from_str::<crate::print::Settings>(&text).unwrap(), app.settings.print);
        assert!(serde_json::from_str::<crate::print::Settings>("{}").unwrap().measured.is_empty());
        app.settings.print.measured.insert("peek".into(), Measured::default());
        changed(&mut app);
        assert!(app.settings.print.measured.is_empty());
        assert_eq!(materials::find("peek").unwrap().tensile_modulus_mpa, usual);
    }

    #[test]
    fn every_test_and_every_doubt_has_words() {
        let (mut app, _) = crate::command::tests::app("trials-words");
        app.run_command("add_coil_spring", json!({"material": "petg"})).unwrap();
        app.selection = vec![app.doc.parts.last().unwrap().id];
        crate::forms::open(&mut app, KEY);
        assert_eq!(asked(&app)["test"], "spring", "a selected spring is what it is about");
        let shown = |a: &Answer| a.lines.iter().map(|l| l.1.as_str()).chain([a.note.as_str()]).chain(a.rows.iter().chain([&a.head]).flatten().map(String::as_str)).collect::<Vec<_>>().join("\n");
        for (test, read, wrong) in [("bend", "moved", 40.0), ("break", "weight", 90.0), ("layers", "weight", 90.0), ("slide", "raised", 140.0), ("spring", "moved", 0.4)] {
            crate::forms::set(&mut app, "test", &format!("\"{test}\""));
            for value in [None, first(read, &asked(&app)), Some(wrong)] {
                crate::forms::set(&mut app, read, &value.map_or("null".into(), |v| format!("{v:.1}")));
                let v = settle(&mut app);
                let text = shown(&answer(&v));
                assert!(!text.contains("trial-") && !text.contains('{'), "{test} {value:?}: {text}");
                assert_eq!(value.is_none(), v["times_usual"].is_null(), "{test} {value:?}: {v}");
            }
            crate::forms::set(&mut app, read, "null");
        }
        for doubt in ["far-off", "bent-far", "hardly-moved"] {
            assert_ne!(tr(&format!("trial-{doubt}")), format!("trial-{doubt}"));
        }
        for test in ["bend", "break", "slide"] {
            let v = app.run_command("add_test_print", json!({"test": test})).unwrap();
            assert!(!shown(&pieces(&v)).contains("trial-"));
        }
    }

    #[test]
    fn a_real_run_is_judged_in_words() {
        let words = |r: Value| {
            let mut a = Answer::default();
            real(&mut a, &json!({"seconds": 13.0, "real": r}));
            a.lines
        };
        assert!(words(Value::Null).is_empty());
        let fits = words(json!({"by": "way", "went": 500.0, "went_unit": "mm", "went_expected": 600.0, "seconds": 12.0, "friction": 0.38, "seconds_with_it": 13.4}));
        assert!(matches!(fits.last(), Some((Some(Tone::Good), _))), "{fits:?}");
        let differs = words(json!({"by": "way", "went": 500.0, "went_unit": "mm", "went_expected": 600.0, "seconds": 6.0, "friction": 0.38, "seconds_with_it": 13.4}));
        assert!(matches!(differs.last(), Some((Some(Tone::Warn), _))));
        let none = words(json!({"by": "time", "seconds": 9.0}));
        assert!(none.last().unwrap().1.contains("how far"), "{none:?}");
        let v = json!({"real": {"friction": 0.38}});
        let asked = json!({"material": "petg"}).as_object().cloned().unwrap();
        assert_eq!(to_keep(&v, &asked), Some(("petg".into(), Measured { friction: Some(0.38), ..Default::default() })));
    }
}
