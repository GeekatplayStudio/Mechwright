//! What is said about a spring, a snap fit or a living hinge, in its form
//! and in Properties, and the sizes of a spring that can be changed there.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::scene::Id;
use gp_kernel::shape::Shape;
use gp_kernel::springs::{METALS, SpringKind, SpringSpec};
use serde_json::Value;

use crate::app::App;
use crate::forms_answers::{Answer, Tone, short};
use crate::i18n::{tr, trf};

fn n(v: &Value, name: &str) -> Option<f64> {
    v[name].as_f64()
}

/// The name of a size of a spring, as its form calls it.
fn label(kind: SpringKind, name: &str) -> &'static str {
    match (name, kind) {
        ("wire", _) => "form-wire",
        ("wire_height", _) => "form-wire-height",
        ("diameter", _) => "form-outside",
        ("top_diameter", _) => "label-top-diameter",
        ("shown_length", _) => "form-shown-length",
        ("gap", _) => "form-turn-gap",
        ("leg", _) => "form-leg",
        ("shaft", _) => "form-shaft",
        ("hole", _) => "form-hole",
        ("across", _) => "form-across-it",
        ("ring", _) => "form-ring-width",
        ("rings", _) => "form-rings",
        ("turns", _) => "form-turns",
        ("folds", _) => "form-folds",
        ("waves", _) => "form-waves",
        ("thickness", _) => "form-strip",
        ("width", _) => "form-strip-width",
        ("rise", SpringKind::Disc) => "form-cone-height",
        ("rise", SpringKind::Wave) => "form-wave-height",
        ("rise", _) => "form-bow-height",
        ("length", SpringKind::Leaf | SpringKind::Arch) => "form-strip-length",
        ("length", _) => "form-free-length",
        ("travel", kind) if kind.twists() => "form-twist",
        _ => "form-movement",
    }
}

/// Good, or a warning, and how often it can be used like this.
fn life(a: &mut Answer, v: &Value) {
    let (tone, key) = match v["life"].as_str().unwrap_or("") {
        "never" => (Tone::Warn, "life-never"),
        "once" => (Tone::Warn, "life-once"),
        "sometimes" => (Tone::Good, "life-sometimes"),
        _ => (Tone::Good, "life-many"),
    };
    a.judge(tone, tr(key));
}

/// What `spring_report` found, in words.
pub fn spring(v: &Value) -> Answer {
    let mut a = Answer::default();
    let kind = SpringKind::ALL.into_iter().find(|k| v["spring"] == k.name()).unwrap_or(SpringKind::Coil);
    let (load, way) = if kind.twists() { (tr("unit-torque"), "°") } else { (tr("unit-force"), " mm") };
    let travel = n(v, "travel").unwrap_or(0.0);
    a.judge(Tone::Plain, trf("answer-spring-gives", &[&format!("{} {load}", short(n(v, "load").unwrap_or(0.0))), &format!("{}{way}", short(travel))]));
    life(&mut a, v);
    if v["chosen"] == true {
        // In the order of the form; the movement was not chosen.
        let sizes = kind.sizes().iter().filter(|s| s.0 != "travel").filter_map(|(name, ..)| {
            let unit = if ["turns", "folds"].contains(name) { "" } else { " mm" };
            Some(format!("{} {}{unit}", tr(label(kind, name)).to_lowercase(), short(v["sizes"][*name].as_f64()?)))
        });
        a.say(trf("answer-spring-chosen", &[&sizes.collect::<Vec<_>>().join(", ")]));
    }
    let limit = n(v, "travel_at_limit").unwrap_or(0.0);
    if let Some(closed) = n(v, "closed_at") {
        if closed <= limit {
            a.say(trf("answer-spring-closes", &[&format!("{}{way}", short(closed))]));
        } else {
            a.say(trf("answer-spring-stop", &[&format!("{}{way}", short(limit))]));
        }
    }
    if let Some(bends) = n(v, "bends_out_at") {
        let text = trf("answer-spring-bends", &[&short(bends)]);
        if bends <= travel { a.judge(Tone::Warn, text) } else { a.say(text) }
    }
    if v["rough"] == true {
        a.judge(Tone::Warn, tr("answer-spring-rough"));
    }
    if v["shown_pushed"] == true {
        a.judge(Tone::Warn, tr("answer-spring-pushed"));
    }
    let lies = tr(match v["prints"].as_str().unwrap_or("") {
        "bought" => "lies-bought",
        "stands" => "lies-stands",
        "close" => "lies-close",
        "flat" => "lies-flat",
        _ => "lies-side",
    });
    let mut row = |key: &str, text: String| a.rows.push(vec![tr(key), text]);
    row("answer-rate", format!("{} {load}/{}", short(n(v, "rate").unwrap_or(0.0)), way.trim()));
    row("answer-used", format!("{} %", short(n(v, "used_percent").unwrap_or(0.0))));
    row("answer-limit", format!("{}{way}", short(limit)));
    for (name, key) in [("closed_height", "answer-closed"), ("overall_length", "answer-overall"), ("fits_pin", "answer-pin")] {
        // The free length of a pushed coil is typed in the form already.
        if let Some(mm) = n(v, name).filter(|_| name != "overall_length" || kind != SpringKind::Coil) {
            row(key, format!("{} mm", short(mm)));
        }
    }
    a.note = format!("{lies}\n{}", tr(if v["bought"] == true { "answer-spring-note-metal" } else { "answer-spring-note" }));
    a
}

/// What was found about a snap hook, a clip or a living hinge.
pub fn snap(v: &Value) -> Answer {
    let mut a = Answer::default();
    life(&mut a, v);
    let hinge = v["snap"] == "hinge";
    let percent = |name: &str| format!("{} %", short(n(v, name).unwrap_or(0.0)));
    if !hinge {
        a.rows.push(vec![tr("answer-push-in"), format!("{} {}", short(n(v, "push_n").unwrap_or(0.0)), tr("unit-force"))]);
        match n(v, "pull_n") {
            Some(pull) => a.rows.push(vec![tr("answer-pull-out"), format!("{} {}", short(pull), tr("unit-force"))]),
            None => a.say(tr("answer-snap-stays")),
        }
    }
    a.rows.push(vec![tr("answer-strain"), percent("strain_percent")]);
    a.rows.push(vec![tr("answer-strain-limit"), percent("limit_percent")]);
    let (lies, about) = if hinge { ("lies-hinge", "answer-hinge-note") } else { ("lies-side", "answer-snap-note") };
    a.note = format!("{}\n{}", tr(lies), tr(about));
    a
}

/// A bought spring in the list of what to buy.
pub fn to_buy(spec: &SpringSpec) -> String {
    let kind = match spec.kind {
        SpringKind::Coil => "add-coil-spring",
        SpringKind::Pull => "add-pull-spring",
        SpringKind::Torsion => "add-torsion-spring",
        SpringKind::Clock => "add-clock-spring",
        SpringKind::Leaf | SpringKind::Arch => "add-leaf-spring",
        SpringKind::Disc => "add-disc-spring",
        SpringKind::Wave => "add-wave-spring",
        SpringKind::Zigzag => "add-zigzag-spring",
    };
    let metal = tr(if spec.metal == METALS[1] { "list-stainless" } else { "list-spring-steel" });
    format!("{}, {metal}", tr(kind).trim_end_matches('…'))
}

/// The sizes of a spring in Properties, and what it does with them.
pub fn fields(app: &mut App, ui: &mut Ui, id: Id) {
    let Some((Shape::Spring(old), material)) = app.doc.part(id).map(|p| (p.shape.clone(), p.material.clone())) else { return };
    let mut spec = old.clone();
    egui::Grid::new("props_spring").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(RichText::new(tr("form-material")).weak());
        let name = |metal: &str| if metal.is_empty() { tr("metal-none") } else { tr(&format!("metal-{metal}")) };
        egui::ComboBox::from_id_salt("spring-metal").selected_text(name(&spec.metal)).show_ui(ui, |ui| {
            for metal in ["", METALS[0], METALS[1]] {
                ui.selectable_value(&mut spec.metal, metal.to_owned(), name(metal));
            }
        });
        ui.end_row();
        for (size, from, to) in spec.kind.sizes() {
            // Round wire has only one thickness.
            if *size == "wire_height" && spec.round {
                continue;
            }
            let kind = spec.kind;
            ui.label(RichText::new(tr(label(kind, size))).weak());
            ui.horizontal(|ui| size_field(ui, &mut spec, size, *from, *to));
            ui.end_row();
        }
        if matches!(spec.kind, SpringKind::Coil | SpringKind::Pull | SpringKind::Torsion) {
            ui.label(RichText::new(tr("wire-round")).weak());
            crate::ui::checkbox(ui, &mut spec.round, "");
            ui.end_row();
        }
    });
    let salt = ui.scope_id().with(("spring-says", id));
    if spec != old {
        let say = settle(&mut spec, &old, material.as_deref());
        ui.data_mut(|d| match say {
            Some(text) => drop(d.insert_temp(salt, (spec.clone(), text))),
            None => d.remove::<(SpringSpec, String)>(salt),
        });
        if spec != old {
            if let Some(part) = app.doc.part_mut(id) {
                part.shape = Shape::Spring(spec.clone());
            }
        }
    }
    // It is about this size: after an undo there is nothing to say.
    if let Some((_, say)) = ui.data(|d| d.get_temp::<(SpringSpec, String)>(salt)).filter(|(about, _)| *about == spec) {
        ui.add(egui::Label::new(RichText::new(format!("{}  {say}", icon::WARNING)).color(app.skin.warning).small()).wrap());
    }
    if let Ok(report) = gp_kernel::api::spring_report(&spec, material.as_deref()) {
        crate::forms_answers::draw(ui, &app.skin, "props-spring", &spring(&report));
    }
}

/// Keep what works: a size that goes too far stops at the last that does,
/// and one that asks others to change is not taken. Says what was wrong.
fn settle(spec: &mut SpringSpec, old: &SpringSpec, material: Option<&str>) -> Option<String> {
    let check = |spec: &SpringSpec| spec.stuff(material).ok().and_then(|stuff| spec.check(&stuff, None));
    let problem = check(spec)?;
    let changed = |name: &str| spec.size(name) != old.size(name);
    let say = trf(&format!("err-{}", problem.why), &[&problem.value]);
    let say = format!("{}: {}", tr(label(spec.kind, problem.field)), say);
    let mut near = spec.clone();
    if let (true, Some(size)) = (changed(problem.field), near.size_mut(problem.field)) {
        *size = problem.value;
    }
    // A spring that was wrong already may be put right step by step.
    if check(&near).is_none() {
        *spec = near;
    } else if check(old).is_none() {
        *spec = old.clone();
    }
    Some(say)
}

fn size_field(ui: &mut Ui, spec: &mut SpringSpec, name: &str, from: f64, to: f64) {
    let kind = spec.kind;
    let first = match name {
        "top_diameter" => spec.diameter * 0.7,
        "wire_height" => spec.wire,
        "shown_length" => spec.length - spec.travel,
        "ring" => (spec.diameter * 0.1).max(1.2),
        _ => 0.5,
    };
    let Some(size) = spec.size_mut(name) else { return };
    if SpringKind::automatic(name) {
        let mut own = *size > 0.0;
        let text = if own { String::new() } else { tr("form-auto") };
        if crate::ui::checkbox(ui, &mut own, text).on_hover_text(tr("form-auto-hint")).changed() {
            *size = if own { (first * 10.0).round() / 10.0 } else { 0.0 };
        }
        if !own {
            return;
        }
    }
    let whole = ["folds", "waves", "rings"].contains(&name);
    let unit = if whole || name == "turns" { "" } else if name == "travel" && kind.twists() { "°" } else { " mm" };
    let field = if unit == " mm" { crate::number::mm(size) } else { crate::number::plain(size) };
    ui.add(field.speed(if whole || unit == "°" { 0.5 } else { 0.05 }).range(from..=to).max_decimals(if whole { 0 } else { 2 }).suffix(unit));
    if whole {
        *size = size.round();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_reason_and_every_size_is_said_in_both_languages() {
        for lang in ["en", "ru"] {
            let has = |key: &str| assert_ne!(crate::i18n::tr_in(lang, key), key, "no text for {key} ({lang})");
            for (why, english) in gp_kernel::springs::REASONS.iter().chain(&gp_kernel::snaps::REASONS) {
                has(&format!("err-{why}"));
                assert_eq!(crate::i18n::tr_in(lang, &format!("err-{why}")).contains("{0}"), english.contains("{0}"), "{why} ({lang})");
            }
            METALS.iter().for_each(|m| has(&format!("metal-{m}")));
            for kind in SpringKind::ALL {
                kind.sizes().iter().for_each(|s| has(label(kind, s.0)));
            }
        }
    }

    /// Each kind is said in full, and a spring that cannot work is not kept.
    #[test]
    fn a_spring_in_properties_stops_where_it_breaks() {
        let (mut app, ctx) = crate::command::tests::app("springs");
        for kind in SpringKind::ALL {
            let spec = SpringSpec::usual(kind);
            let report = gp_kernel::api::spring_report(&spec, None).unwrap();
            let a = spring(&report);
            // The force stands in the first sentence, the other numbers below.
            let load = crate::forms_answers::short(report["load"].as_f64().unwrap());
            assert!(a.lines[0].1.contains(&load) && a.lines.len() >= 2 && a.rows.len() >= 3, "{kind:?}");
            let mut far = SpringSpec { travel: 7000.0, ..spec.clone() };
            let say = settle(&mut far, &spec, None).unwrap();
            assert!(!say.is_empty() && far.travel < 7000.0 && far.travel > spec.travel, "{kind:?}: {say} {}", far.travel);
            assert_eq!(far.check(&far.stuff(None).unwrap(), None), None, "{kind:?}");
            let id = app.doc.add(Shape::Spring(spec.clone()), gp_kernel::shape::Fill::Solid, gp_kernel::shape::Transform::at([0.0; 3]));
            let before = app.doc.clone();
            ctx.run_ui(egui::RawInput::default(), |ui| fields(&mut app, ui, id)).textures_delta.clear();
            assert_eq!(app.doc, before, "looking at {kind:?} changed it");
        }
        // Shorter than its turns need: that is not taken.
        let old = SpringSpec::usual(SpringKind::Coil);
        let mut many = SpringSpec { turns: 40.0, ..old.clone() };
        assert!(settle(&mut many, &old, None).is_some());
        assert_eq!(many.check(&many.stuff(None).unwrap(), None), None);
    }

    #[test]
    fn snaps_are_said_in_words() {
        let (mut app, _) = crate::command::tests::app("snaps");
        let hook = app.run_command("add_snap_hook", json!({})).unwrap();
        assert!(snap(&hook).lines.iter().any(|l| l.1 == tr("answer-snap-stays")));
        let slope = app.run_command("add_snap_hook", json!({"hold": 45})).unwrap();
        assert_eq!(snap(&slope).rows.len(), 4);
        let hinge = app.run_command("add_living_hinge", json!({"material": "pp"})).unwrap();
        assert_eq!(snap(&hinge).rows.len(), 2);
    }
}
