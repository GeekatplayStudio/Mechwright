//! What a form answers, in sentences and a small table.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::materials;
use serde_json::Value;

use crate::forms_table::{Does, Spec, Values, num};
use crate::i18n::{tr, trf};
use crate::skin::Skin;

/// How the answer looks: good, with a warning, or neither.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Plain,
    Good,
    Warn,
}

#[derive(Default)]
pub struct Answer {
    pub lines: Vec<(Option<Tone>, String)>,
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// Said under the table, small.
    pub note: String,
}

impl Answer {
    fn say(&mut self, text: String) {
        self.lines.push((None, text));
    }
    fn judge(&mut self, tone: Tone, text: String) {
        self.lines.push((Some(tone), text));
    }
}

fn n(v: &Value, name: &str) -> f64 {
    v[name].as_f64().unwrap_or(0.0)
}

/// As many digits as say something: 0.05, 1.2, 340.
pub fn short(v: f64) -> String {
    let digits = if v.abs() >= 100.0 { 0 } else if v.abs() >= 10.0 { 1 } else { 2 };
    let text = format!("{v:.digits$}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text }
}

/// The answer of a command, in the user's language.
pub fn answer(tool: &str, asked: &Values, v: &Value) -> Answer {
    let mut a = Answer::default();
    match tool {
        "add_planetary_gears" => {
            let turns = n(v, "ring_turns_per_sun_turn").abs();
            a.say(trf("answer-planetary", &[&n(v, "ring_teeth"), &short(if turns > 0.0 { 1.0 / turns } else { 0.0 })]));
        }
        "add_boss" => a.say(trf("answer-boss", &[&short(n(v, "outer_diameter")), &short(n(v, "hole_diameter")), &short(n(v, "hole_depth"))])),
        "add_four_bar" => a.say(trf("answer-four-bar", &[&short(n(v, "rocker_swing_deg"))])),
        "add_crank_slider" => a.say(trf("answer-stroke", &[&short(n(v, "stroke_mm"))])),
        "add_escapement" => a.say(trf("answer-anchor", &[&short(n(v, "anchor_swing_deg"))])),
        "add_cam_follower" => a.say(trf("answer-lift", &[&short(n(v, "lift_mm"))])),
        "add_geneva" => a.say(trf("answer-geneva", &[&short(360.0 / num(asked, "slots").max(1.0))])),
        "add_ball_joint" => a.say(trf("answer-ball", &[&short(n(v, "tilt_deg")), &short(n(v, "snap_mm"))])),
        // Cutting beside the part takes nothing away.
        "cut_connector" | "cut_fan_mount" if n(v, "removed_mm3") < 0.01 => a.judge(Tone::Warn, tr("answer-misses")),
        "spring_info" => {
            let safety = v["safety_factor"].as_f64().unwrap_or(f64::INFINITY);
            let spiral = v["kind"] == "spiral";
            let (tone, key) = if safety < 1.0 { (Tone::Warn, "answer-spring-breaks") } else if safety < 2.0 { (Tone::Warn, "answer-spring-tight") } else { (Tone::Good, "answer-spring-fine") };
            a.judge(tone, tr(key));
            let (load, way) = if spiral { ("N·mm", "°") } else { ("N", " mm") };
            a.rows = vec![
                vec![tr("answer-force"), format!("{} {load}", short(n(v, "load")))],
                vec![tr("answer-limit"), format!("{}{way}", short(n(v, "movement_at_limit")))],
                vec![tr("answer-rate"), format!("{} {load}/{}", short(n(v, "rate")), way.trim())],
                vec![tr("answer-stress"), format!("{} MPa", short(n(v, "stress_mpa")))],
            ];
            a.note = tr("answer-spring-note");
        }
        "parts_list" => {
            a.say(trf("answer-weight", &[&short(n(v, "total_weight_g")), &hours(n(v, "print_time_hours"))]));
            a.head = vec![tr("answer-part"), tr("label-size"), tr("answer-grams")];
            for p in v["parts"].as_array().into_iter().flatten() {
                let size: Vec<String> = p["size"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(short).collect();
                a.rows.push(vec![p["name"].as_str().unwrap_or("").to_owned(), size.join(" × "), short(n(p, "weight_g"))]);
            }
            a.note = tr("answer-weight-note");
        }
        "recommend_material" => {
            let ids: Vec<&str> = v["recommendations"].as_array().into_iter().flatten().filter_map(|r| r["id"].as_str()).collect();
            let found: Vec<&materials::Material> = ids.iter().filter_map(|id| materials::find(id)).collect();
            let Some(best) = found.first() else {
                a.judge(Tone::Warn, tr("answer-no-material"));
                return a;
            };
            a.judge(Tone::Good, trf("answer-best", &[&best.name]));
            for (yes, key) in [(best.needs_enclosure, "answer-enclosure"), (best.hygroscopic, "answer-dry"), (best.abrasive, "answer-abrasive")] {
                if yes {
                    a.say(tr(key));
                }
            }
            if asked.get("food_contact").and_then(Value::as_bool) == Some(true) {
                a.judge(Tone::Warn, tr("answer-food"));
            }
            a.head = vec![tr("form-material"), tr("answer-strength"), tr("answer-heat"), tr("answer-cost")];
            for m in found.iter().take(8) {
                let heat = m.heat_deflection_c.map_or_else(|| "—".to_owned(), |t| format!("{} °C", short(t)));
                a.rows.push(vec![m.name.clone(), format!("{} MPa", short(m.tensile_strength_mpa)), heat, format!("{}/5", m.relative_cost)]);
            }
        }
        "fit_clearance" => {
            a.head = vec![tr("answer-fit"), tr("answer-each-side"), tr("answer-for")];
            for f in v["fits"].as_array().into_iter().flatten() {
                let id = f["fit"].as_str().unwrap_or("").replace('_', "-");
                a.rows.push(vec![tr(&format!("fit-{id}")), format!("{} mm", short(n(f, "clearance_per_side_mm"))), tr(&format!("fit-{id}-use"))]);
            }
            a.note = tr("answer-fit-note");
        }
        "measure_gap" => {
            let gap = n(v, "gap_mm");
            a.judge(Tone::Plain, if v["beyond_search"] == true { trf("answer-gap-far", &[&short(gap)]) } else if gap <= 0.0 { tr("print-touching") } else { trf("print-gap", &[&short(gap)]) });
        }
        _ => {}
    }
    a
}

fn hours(h: f64) -> String {
    let minutes = (h * 60.0).round() as u64;
    if minutes < 60 { trf("print-minutes", &[&minutes.max(1)]) } else { trf("print-hours-minutes", &[&(minutes / 60), &(minutes % 60)]) }
}

pub fn show(ui: &mut Ui, skin: &Skin, spec: &Spec, asked: &Values, v: &Value) {
    let a = answer(spec.tool, asked, v);
    if a.lines.is_empty() && a.rows.is_empty() {
        return;
    }
    ui.add_space(4.0);
    for (tone, text) in &a.lines {
        let text = match tone {
            Some(Tone::Good) => RichText::new(format!("{}  {text}", icon::CHECK_CIRCLE)).color(skin.success),
            Some(Tone::Warn) => RichText::new(format!("{}  {text}", icon::WARNING)).color(skin.warning),
            Some(Tone::Plain) => RichText::new(text).strong(),
            None => RichText::new(text),
        };
        ui.add(egui::Label::new(text).wrap());
    }
    if !a.rows.is_empty() {
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("form-answer").max_height(260.0).show(ui, |ui| {
            let columns = a.rows[0].len();
            // The last column takes what is left and wraps.
            let share = ui.available_width() / columns as f32;
            egui::Grid::new(("form-answer", spec.key)).num_columns(columns).spacing([10.0, 5.0]).max_col_width(share + 10.0).striped(true).show(ui, |ui| {
                if !a.head.is_empty() {
                    for name in &a.head {
                        ui.label(RichText::new(name).small().color(skin.muted));
                    }
                    ui.end_row();
                }
                for row in &a.rows {
                    for (i, cell) in row.iter().enumerate() {
                        let text = if i == 0 { RichText::new(cell).strong() } else { RichText::new(cell) };
                        ui.add(egui::Label::new(text).wrap());
                    }
                    ui.end_row();
                }
            });
        });
    }
    if !a.note.is_empty() {
        ui.add(egui::Label::new(RichText::new(&a.note).weak().small()).wrap());
    }
    if spec.does == Does::Answers && a.rows.len() > 1 && ui.button(format!("{}  {}", icon::COPY, tr("answer-copy"))).on_hover_text(tr("answer-copy-hint")).clicked() {
        let table = std::iter::once(&a.head).filter(|h| !h.is_empty()).chain(&a.rows).map(|r| r.join("\t")).collect::<Vec<_>>().join("\n");
        ui.ctx().copy_text(table);
    }
}
