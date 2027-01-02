//! What a form answers, in sentences and a small table.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::materials;
use serde_json::{Value, json};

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
    /// A second table under a heading of its own.
    pub more: Option<(String, Vec<String>, Vec<Vec<String>>)>,
}

impl Answer {
    pub fn say(&mut self, text: String) {
        self.lines.push((None, text));
    }
    pub fn judge(&mut self, tone: Tone, text: String) {
        self.lines.push((Some(tone), text));
    }
    /// What has to be bought for it, in a table of its own.
    fn shopping(&mut self, v: &Value) {
        let row = |b: &Value| {
            let (name, size) = small_thing(b);
            vec![name, size, n(b, "count").to_string()]
        };
        let rows: Vec<Vec<String>> = v["buy"].as_array().into_iter().flatten().map(row).collect();
        if !rows.is_empty() {
            self.more = Some((tr("answer-to-buy"), vec![tr("answer-part"), tr("label-size"), tr("answer-count")], rows));
        }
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
        "add_four_bar" => {
            let swing = n(v, "rocker_swing_deg");
            a.say(if swing > 359.9 { tr("answer-two-cranks") } else { trf("answer-four-bar", &[&short(swing)]) });
            if let Some(size) = v["path_size_mm"].as_array() {
                let side = |i: usize| short(size.get(i).and_then(Value::as_f64).unwrap_or(0.0));
                a.say(trf("answer-pen-path", &[&side(0), &side(1)]));
            }
            if v["framed"] == true {
                a.note = tr("answer-four-bar-frame");
            }
        }
        "add_crank_slider" => a.say(trf("answer-stroke", &[&short(n(v, "stroke_mm"))])),
        "add_escapement" => a.say(trf("answer-anchor", &[&short(n(v, "anchor_swing_deg"))])),
        "add_curve_cam" => {
            a.say(trf("answer-lift", &[&short(n(v, "lift_mm"))]));
            a.rows = vec![vec![tr("answer-cam-wide"), crate::measure!("{} mm", short(n(v, "cam_diameter_mm")))]];
            if let Some(push) = v["steepest_push_deg"].as_f64() {
                a.rows.push(vec![tr("answer-cam-push"), trf("answer-cam-push-at", &[&short(push), &format!("{:.0}", n(v, "steepest_at"))])]);
            }
            if let Some(wide) = v["face_mm"].as_f64() {
                a.rows.push(vec![tr("answer-cam-face"), crate::measure!("{} mm", short(wide))]);
            }
            if v["note"].is_string() {
                let gentle = v["gentle_base_radius_mm"].as_f64();
                a.judge(Tone::Warn, gentle.map_or_else(|| tr("answer-cam-steep"), |b| trf("answer-cam-steep-base", &[&short(b)])));
            }
        }
        "add_cam_follower" => {
            a.say(trf("answer-lift", &[&short(n(v, "lift_mm"))]));
            if let Some(push) = v["steepest_push_deg"].as_f64() {
                a.rows = vec![vec![tr("answer-cam-push"), format!("{}°", short(push))]];
            }
            if v["note"].is_string() {
                let back = n(v, "steepest_push_backward_deg") <= gp_kernel::cams::STEEP_DEG;
                a.judge(Tone::Warn, tr(if back { "answer-follower-back" } else { "answer-follower-steep" }));
            }
        }
        "lay_cable" => {
            a.say(trf("cable-buy", &[&format!("{:.0}", n(v, "buy_mm")), &short(num(asked, "diameter"))]));
            a.rows = vec![vec![tr("answer-cable-long"), crate::measure!("{} mm", short(n(v, "length_mm")))]];
            if n(v, "tightest_bend_mm") < 1000.0 {
                a.rows.push(vec![tr("answer-cable-bend"), crate::measure!("{} mm", short(n(v, "tightest_bend_mm")))]);
            }
            if v["warning"].is_string() {
                a.judge(Tone::Warn, tr("answer-cable-tight"));
            }
        }
        "add_geneva" => a.say(trf("answer-geneva", &[&short(360.0 / num(asked, "slots").max(1.0))])),
        "add_belt_drive" | "add_chain_drive" => belt_answer(&mut a, tool == "add_chain_drive", asked, v),
        "add_cycloidal_drive" => {
            a.say(trf("answer-reducer", &[&num(asked, "ratio")]));
            a.rows = vec![vec![tr("answer-free-turn"), format!("{}°", short(n(v, "backlash_deg")))], vec![tr("label-height"), crate::measure!("{} mm", short(n(v, "height_mm")))]];
            if num(asked, "discs") < 2.0 {
                a.judge(Tone::Warn, tr("answer-one-disc"));
            }
        }
        "add_strain_wave_drive" => {
            a.say(trf("answer-reducer", &[&num(asked, "ratio")]));
            a.rows = vec![vec![tr("answer-teeth-both"), format!("{} / {}", n(v, "cup_teeth"), n(v, "ring_teeth"))], vec![tr("answer-stretch"), format!("{} %", short(n(v, "strain_percent")))]];
            a.note = tr("answer-strain-note");
        }
        "add_gearbox" => {
            a.head = vec![tr("answer-plan"), tr("answer-stages"), tr("answer-result")];
            for p in v["plans"].as_array().into_iter().flatten() {
                let name = p["plan"].as_str().unwrap_or("");
                let built = v["built"] == p["plan"];
                let stages: Vec<String> = p["stages"].as_array().into_iter().flatten().map(|s| format!("{}:{} m{}", n(s, "pinion_teeth"), n(s, "wheel_teeth"), short(n(s, "module")))).collect();
                let size: Vec<String> = p["size_mm"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(|v| format!("{v:.0}")).collect();
                a.rows.push(vec![
                    format!("{}{}", if built { "● " } else { "" }, tr(&format!("plan-{name}"))),
                    stages.join("\n"),
                    crate::measure!("{}\n{} mm\n{}", trf("answer-rpm", &[&short(n(p, "output_rpm"))]), size.join(" × "), trf("answer-arrives", &[&format!("{:.0}", n(p, "efficiency") * 100.0)])),
                ]);
                if built {
                    a.say(trf("answer-motor-torque", &[&short(n(p, "motor_torque_nm"))]));
                }
            }
            a.note = tr("answer-gearbox-note");
        }
        "split_model" => {
            let many = |name: &str| v[name].as_array().map_or(0, Vec::len);
            a.say(trf("answer-pieces", &[&many("pieces")]));
            a.rows = v["joints"].as_array().into_iter().flatten().map(|j| vec![tr(&format!("join-{}", j["kind"].as_str().unwrap_or("none"))), crate::measure!("{} mm", short(n(j, "size_mm"))), n(j, "count").to_string()]).collect();
            if !a.rows.is_empty() {
                a.head = vec![tr("answer-joint"), tr("label-size"), tr("answer-how-many")];
            }
            if v["small_pins_instead"] == true {
                a.judge(Tone::Warn, tr("answer-small-pins"));
            }
            if many("bare") > 0 {
                let pairs = v["bare"].as_array().into_iter().flatten().map(|b| format!("{}–{}", b[0], b[1])).collect::<Vec<_>>().join(", ");
                a.judge(Tone::Warn, trf("answer-bare", &[&pairs]));
            }
            a.shopping(v);
        }
        "add_drawer_bins" => {
            let many = |name: &str| v[name].as_array().map_or(0, Vec::len);
            a.say(trf("answer-bins", &[&many("bins"), &n(v, "sizes")]));
            if many("too_large") > 0 {
                let which = v["too_large"].as_array().into_iter().flatten().map(Value::to_string).collect::<Vec<_>>().join(", ");
                a.judge(Tone::Warn, trf("answer-bins-large", &[&which]));
            }
        }
        "add_drawer_base" => {
            let strip = |i: usize| short(v["strips_mm"][i].as_f64().unwrap_or(0.0));
            a.say(trf("answer-cells", &[&v["cells"][0], &v["cells"][1], &v["plates_mm"].as_array().map_or(0, Vec::len)]));
            a.rows = vec![vec![tr("answer-strips-side"), crate::measure!("{} / {} mm", strip(0), strip(1))], vec![tr("answer-strips-front"), crate::measure!("{} / {} mm", strip(2), strip(3))]];
        }
        "add_join_test" => a.shopping(v),
        "add_case" => {
            let sizes = |name: &str| v[name].as_array().into_iter().flatten().filter_map(Value::as_f64).map(short).collect::<Vec<_>>().join(" × ");
            a.rows = vec![vec![tr("answer-room"), crate::measure!("{} mm", sizes("inside_mm"))], vec![tr("answer-outside"), crate::measure!("{} mm", sizes("overall_mm"))]];
            if v["latch_stretch_percent"].is_number() {
                a.rows.push(vec![tr("answer-latch"), format!("{} %", short(n(v, "latch_stretch_percent")))]);
            }
            a.shopping(v);
        }
        "add_nozzle" | "add_hose_branch" => {
            let part = n(v, "mouth_percent_of_hose");
            a.rows = vec![
                vec![tr("answer-hose-way"), crate::measure!("{} mm²", short(n(v, "hose_area_mm2")))],
                vec![tr(if tool == "add_nozzle" { "form-nozzle-mouth" } else { "answer-hose-both" }), crate::measure!("{} mm² · {part} %", short(n(v, "mouth_area_mm2")))],
            ];
            if part < 97.0 {
                a.judge(if part < 40.0 { Tone::Warn } else { Tone::Plain }, tr("answer-hose-narrow"));
            } else {
                a.judge(Tone::Good, tr("answer-hose-free"));
            }
            if v["needs_supports"] == true {
                a.judge(Tone::Warn, tr("answer-hose-supports"));
            }
        }
        "add_hose_barb" => {
            a.rows = vec![vec![tr("answer-barb-ridge"), crate::measure!("Ø{} mm", short(n(v, "ridge_mm")))]];
            if v["narrowest_mm"].is_number() {
                a.rows.push(vec![tr("answer-hose-narrowest"), crate::measure!("Ø{} mm · {} %", short(n(v, "narrowest_mm")), n(v, "narrowest_percent_of_hose"))]);
            }
            if v["spanner_mm"].is_number() {
                a.rows.push(vec![tr("answer-spanner"), crate::measure!("{} mm", short(n(v, "spanner_mm")))]);
            }
            if v["needs_supports"] == true {
                a.judge(Tone::Warn, tr("answer-hose-supports"));
            }
            a.note = tr("answer-barb");
        }
        "add_traced_tray" => {
            let all = v["outlines"].as_array().map_or(&[][..], Vec::as_slice);
            let tray = |i: usize| short(v["size_mm"][i].as_f64().unwrap_or(0.0));
            a.say(if v["size_mm"].is_array() { trf("answer-traced", &[&all.len(), &tray(0), &tray(1), &tray(2)]) } else { trf("answer-traced-loose", &[&all.len()]) });
            for o in all.iter().filter(|o| o["cut_off"] == true) {
                a.judge(Tone::Warn, trf("answer-traced-edge", &[&o["number"]]));
            }
            if n(v, "pixels_per_mm") < 3.0 {
                a.judge(Tone::Warn, tr("answer-traced-coarse"));
            }
            a.head = vec![tr("answer-traced-tool"), tr("label-length"), tr("label-width")];
            a.rows = all.iter().map(|o| vec![o["number"].to_string(), crate::measure!("{} mm", short(o["size_mm"][0].as_f64().unwrap_or(0.0))), crate::measure!("{} mm", short(o["size_mm"][1].as_f64().unwrap_or(0.0)))]).collect();
            a.note = tr("answer-traced-check");
        }
        "add_pipe_clamp" => {
            a.rows = vec![vec![tr("answer-clamp-through"), crate::measure!("{} mm", short(n(v, "through_mm")))], vec![tr("answer-clamp-screws"), n(v, "screws").to_string()]];
            if v["buy"].is_null() {
                a.note = tr("answer-clamp-wall");
            }
            a.shopping(v);
        }
        "add_hose_coupling" => {
            a.rows = vec![vec![tr("answer-hose-narrowest"), crate::measure!("{} mm²", short(n(v, "narrowest_area_mm2")))]];
            a.note = tr("answer-hose-poles");
            a.shopping(v);
        }
        "add_hose_test" => {
            a.head = vec![tr("answer-notches"), tr("answer-each-side")];
            a.rows = v["rings"].as_array().into_iter().flatten().map(|r| vec![n(r, "notches").to_string(), crate::measure!("{} mm", short(n(r, "clearance")))]).collect();
            a.note = tr("answer-hose-test");
            a.shopping(v);
        }
        "add_printed_shaft" => a.say(trf("answer-shaft-hole", &[&crate::fit_fields::mm(n(v, "hole_clearance_mm"))])),
        "add_compound_gear" => {
            a.head = vec![tr("answer-train-teeth"), tr("gear-module"), tr("form-outside"), tr("form-tooth-width")];
            for w in v["wheels"].as_array().into_iter().flatten() {
                a.rows.push(vec![n(w, "teeth").to_string(), short(n(w, "module")), crate::measure!("{} mm", short(n(w, "outer_diameter"))), crate::measure!("{} mm", short(n(w, "width_mm")))]);
            }
            if v["needs_support"] == true {
                a.judge(Tone::Warn, tr("answer-wheel-hangs"));
            }
        }
        "add_crank" => a.shopping(v),
        "add_planetary_gearbox" => {
            a.say(trf("answer-planetary-box", &[&short(n(v, "input_turns_per_output_turn"))]));
            a.rows = vec![vec![tr("answer-ring-teeth"), short(n(v, "ring_teeth"))], vec![tr("answer-outside"), crate::measure!("Ø{} × {} mm", short(n(v, "diameter_mm")), short(n(v, "height_mm")))]];
            a.shopping(v);
        }
        "add_ball_joint" => a.say(trf("answer-ball", &[&short(n(v, "tilt_deg")), &short(n(v, "snap_mm"))])),
        // Cutting beside the part takes nothing away.
        "cut_connector" | "cut_fan_mount" if n(v, "removed_mm3") < 0.01 => a.judge(Tone::Warn, tr("answer-misses")),
        "design_spring" | "add_coil_spring" | "add_pull_spring" | "add_torsion_spring" | "add_clock_spring" | "add_leaf_spring" | "add_disc_spring" | "add_wave_spring" | "add_zigzag_spring" => return crate::springs::spring(v),
        "add_snap_hook" | "add_snap_clip" | "add_living_hinge" => return crate::springs::snap(v),
        "parts_list" => {
            a.say(trf("answer-weight", &[&short(n(v, "total_weight_g")), &hours(n(v, "print_time_hours"))]));
            let costs = &v["costs"];
            let sum = |v: &Value| v.as_f64().map_or_else(|| "—".to_owned(), |n| money(costs["currency"].as_str().unwrap_or(""), n));
            let mut of = vec![trf("price-plastic", &[&sum(&costs["plastic"])])];
            for (name, key) in [("electricity", "price-electricity"), ("bought", "price-bought")] {
                if n(costs, name) > 0.0 {
                    of.push(trf(key, &[&sum(&costs[name])]));
                }
            }
            a.say(trf(if costs["typical_prices"] == true { "price-total-typical" } else { "price-total" }, &[&sum(&costs["total"]), &of.join(", ")]));
            let mut open: Vec<String> = costs["without_a_price"].as_array().into_iter().flatten().filter_map(Value::as_str)
                .map(|name| v["to_buy"].as_array().into_iter().flatten().find(|b| b["name"] == name).map_or_else(|| name.to_owned(), |b| to_buy(b).0))
                .collect();
            // Screws of several lengths are one thing to look up.
            let mut seen = std::collections::BTreeSet::new();
            open.retain(|name| seen.insert(name.clone()));
            if !open.is_empty() {
                a.judge(Tone::Warn, trf("price-missing", &[&open.join(", ")]));
            }
            a.head = vec![tr("answer-part"), tr("label-size"), tr("answer-grams"), tr("answer-price")];
            for (p, count) in gp_kernel::prices::alike(v, false) {
                let size: Vec<String> = p["size"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(short).collect();
                let name = p["name"].as_str().unwrap_or("");
                a.rows.push(vec![if count > 1 { format!("{name} × {count}") } else { name.to_owned() }, size.join(" × "), short(n(&p, "weight_g")), sum(&p["cost"])]);
            }
            a.note = tr("answer-weight-note");
            let rows: Vec<Vec<String>> = v["to_buy"].as_array().into_iter().flatten().map(|b| { let (name, size) = to_buy(b); vec![name, size, n(b, "count").to_string(), sum(&b["cost"])] }).collect();
            if !rows.is_empty() {
                a.more = Some((tr("answer-to-buy"), vec![tr("answer-part"), tr("label-size"), tr("answer-count"), tr("answer-price")], rows));
            }
            if a.rows.is_empty() {
                // Nothing here is printed: no weight and no time to speak of.
                a.lines.remove(0);
                a.head.clear();
                a.note.clear();
            }
        }
        "belt_length" => {
            let pitch = n(v, "belt_to_buy") / n(v, "belt_teeth").max(1.0);
            a.judge(Tone::Good, trf("answer-belt", &[&short(n(v, "belt_to_buy")), &n(v, "belt_teeth")]));
            a.rows = vec![
                vec![tr("answer-belt-exact"), crate::measure!("{:.1} mm", n(v, "belt_length"))],
                vec![tr("answer-belt-apart"), crate::measure!("{:.2} mm", n(v, "centre_distance"))],
                vec![tr("answer-belt-mesh"), short(n(v, "teeth_in_mesh"))],
                vec![tr("answer-belt-turns"), short(n(v, "turns_of_second_per_turn_of_first"))],
            ];
            if n(v, "teeth_in_mesh") < 6.0 {
                a.judge(Tone::Warn, tr("answer-belt-few"));
            }
            a.note = trf("answer-belt-note", &[&short(pitch)]);
        }
        "add_component" => {
            if v["accuracy"] != "official-drawing" {
                a.judge(Tone::Warn, tr("answer-component-measure"));
            }
            if let Some(gap) = v["seat"]["gap_per_side"].as_f64() {
                a.say(trf("answer-seat", &[&crate::fit_fields::mm(gap)]));
            }
        }
        "cut_seat" => {
            a.say(trf("answer-seat", &[&crate::fit_fields::mm(n(v, "gap_per_side"))]));
            let sizes = v["sizes_mm"].as_object().into_iter().flatten();
            a.rows = sizes.map(|(name, size)| vec![tr(&format!("seat-{}", name.replace('_', "-"))), crate::measure!("{} mm", short(size.as_f64().unwrap_or(0.0)))]).collect();
        }
        "add_pulley" => a.say(trf("answer-pulley", &[&short(n(v, "pitch_diameter"))])),
        "add_hub" => a.say(trf("answer-hub", &[&short(n(v, "screw_circle"))])),
        "add_corner_bracket" => a.say(trf("answer-bracket", &[&v["screw"].as_str().unwrap_or("")])),
        "cut_pattern" => a.say(trf("answer-pattern", &[&n(v, "openings"), &short(n(v, "lighter_percent"))])),
        "add_beam" => {
            let carries = v["carries_n"].as_f64().unwrap_or(0.0);
            let (tone, key) = match v["verdict"].as_str() {
                Some("ok") => (Tone::Good, "answer-beam-fine"),
                Some("marginal") => (Tone::Warn, "answer-beam-tight"),
                _ => (Tone::Warn, "answer-beam-breaks"),
            };
            a.judge(tone, trf(key, &[&short(n(v, "load_n")), &short(carries), &short(carries / 9.81)]));
            a.rows = vec![
                vec![tr("answer-beam-bends"), crate::measure!("{} mm", short(n(v, "deflection_mm")))],
                vec![tr("answer-beam-stress"), crate::measure!("{} MPa", short(n(v, "stress_mpa")))],
                vec![tr("answer-beam-area"), crate::measure!("{} mm²", short(n(v, "area_mm2")))],
                vec![tr("answer-beam-upright"), format!("{} mm⁴", short(n(v, "ixx_mm4")))],
                vec![tr("answer-beam-sideways"), format!("{} mm⁴", short(n(v, "iyy_mm4")))],
                vec![tr("answer-beam-weight"), crate::measure!("{} g/m", short(1000.0 * n(v, "weight_kg_per_m")))],
            ];
            let way = if asked.get("support").and_then(Value::as_str) == Some("one_end") { "answer-beam-one-end" } else { "answer-beam-both-ends" };
            a.note = format!("{} {}", trf(way, &[&v["material"].as_str().unwrap_or("")]), trf("answer-beam-note", &[&n(v, "target_safety_factor")]));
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
                a.rows.push(vec![m.name.clone(), crate::measure!("{} MPa", short(m.tensile_strength_mpa)), heat, format!("{}/5", m.relative_cost)]);
            }
        }
        "fit_clearance" => {
            // With something bought in the hole, its size is the answer.
            let hole = v["fits"][0].get("hole_diameter_mm").is_some();
            a.head = vec![tr("answer-fit"), tr("answer-each-side"), tr(if hole { "answer-hole" } else { "answer-for" })];
            for f in v["fits"].as_array().into_iter().flatten() {
                let id = f["fit"].as_str().unwrap_or("").replace('_', "-");
                a.rows.push(vec![tr(&format!("fit-{id}")), crate::measure!("{} mm", short(n(f, "clearance_per_side_mm"))), if hole { crate::measure!("{} mm", short(n(f, "hole_diameter_mm"))) } else { tr(&format!("fit-{id}-use")) }]);
            }
            a.note = tr(if hole { "answer-hole-note" } else { "answer-fit-note" });
        }
        "tolerance_stack" => {
            let range = |name: &str| (v[name][0].as_f64().unwrap_or(0.0), v[name][1].as_f64().unwrap_or(0.0));
            let ((low, high), (from, to)) = (range("worst_mm"), range("likely_mm"));
            let least = num(asked, "least");
            let (tone, key) = match v["verdict"].as_str() {
                Some("always") => (Tone::Good, "stack-always"),
                Some("mostly") => (Tone::Good, "stack-mostly"),
                Some("often_not") => (Tone::Warn, "stack-often"),
                _ => (Tone::Warn, "stack-never"),
            };
            a.judge(tone, trf(key, &[&short(low), &short(least), &v["fails_per_1000"].as_f64().unwrap_or(0.0).max(1.0)]));
            let between = |a: f64, b: f64| trf("stack-from-to", &[&short(a), &short(b)]);
            a.rows = vec![vec![tr("stack-drawn"), crate::measure!("{} mm", short(n(v, "gap_mm")))], vec![tr("stack-worst"), between(low, high)], vec![tr("stack-likely"), between(from, to)]];
            let row = v["widest_row"].as_u64().unwrap_or(0) + 1;
            let name = v["widest"].as_str().filter(|n| !n.is_empty()).map_or_else(|| trf("stack-row", &[&row]), str::to_owned);
            // Only when one size stands out: of equals none is to blame.
            let mut spans: Vec<f64> = v["sizes"].as_array().into_iter().flatten().map(|l| n(l, "plus") + n(l, "minus")).collect();
            spans.sort_by(|a, b| b.total_cmp(a));
            if spans.len() < 2 || spans[0] > spans[1] + 1e-6 {
                a.say(trf("stack-widest", &[&name]));
            }
            a.note = tr("stack-note");
        }
        "optimize_gear_train" => {
            let between = v["order"].as_array().map_or(0, Vec::len).saturating_sub(2);
            let way = tr(if v["same_direction"] == true { "answer-train-same" } else { "answer-train-opposite" });
            a.judge(Tone::Good, trf("answer-train", &[&between, &short(n(v, "ratio")), &way]));
            let spare = v["spare"].as_array().map_or(0, Vec::len);
            if spare > 0 {
                a.say(trf("answer-train-spare", &[&spare]));
            }
            a.head = vec![tr("answer-gear"), tr("answer-train-teeth"), tr("answer-train-moved")];
            for g in v["gears"].as_array().into_iter().flatten() {
                let teeth = |t: &Value| t["teeth"].as_u64().map_or_else(String::new, |z| z.to_string());
                let (was, is) = (teeth(&g["was"]), teeth(&g["is"]));
                a.rows.push(vec![g["name"].as_str().unwrap_or("").to_owned(), if was == is { is } else { format!("{was} → {is}") }, crate::measure!("{} mm", short(n(g, "moved_mm")))]);
            }
        }
        "mount_gears" => {
            let touching = v["touching"].as_array().map_or(&[][..], Vec::as_slice);
            for t in touching.iter().take(4) {
                a.judge(Tone::Warn, trf("answer-mount-touches", &[&t["name"].as_str().unwrap_or(""), &t["with_name"].as_str().unwrap_or("")]));
            }
            if touching.is_empty() {
                a.judge(Tone::Good, trf("answer-mounted", &[&v["mounted"]]));
            }
            let far = v["moved"].as_array().into_iter().flatten().filter_map(Value::as_f64).map(|x| x * x).sum::<f64>().sqrt();
            if far > 0.005 {
                a.say(trf("answer-mount-moved", &[&short(far)]));
            }
            a.head = vec![tr("answer-gear"), tr("mount-pin"), tr("mount-hole")];
            for g in v["gears"].as_array().into_iter().flatten() {
                let name = g["name"].as_str().unwrap_or("").to_owned();
                for note in g["codes"].as_array().into_iter().flatten() {
                    let args: Vec<&str> = note[1].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                    let shown: Vec<&dyn std::fmt::Display> = args.iter().map(|x| x as &dyn std::fmt::Display).collect();
                    let code = note[0].as_str().unwrap_or("");
                    // Another hole is in the table already.
                    if code != "hole" {
                        a.judge(if matches!(code, "travel" | "stops") { Tone::Plain } else { Tone::Warn }, format!("{name}: {}", trf(&format!("mount-note-{code}"), &shown)));
                    }
                }
                let posts = g["posts"].as_u64().unwrap_or(0);
                let size = |key: &str| if g["mounted"] == true && posts == 0 { crate::measure!("{} mm", short(n(g, key))) } else { "—".to_owned() };
                let pin = if posts > 0 { trf("mount-posts", &[&posts]) } else { size("pin_diameter") };
                a.rows.push(vec![name, pin, size("hole_diameter")]);
            }
        }
        "gear_train_info" => {
            let safety = v["lowest_safety"].as_f64().unwrap_or(0.0);
            // A double gear is two rows: said which of its gears is meant.
            let called = |g: &Value| {
                let name = g["name"].as_str().unwrap_or("").to_owned();
                if g["one_of_several"] == true { trf("answer-gear-with", &[&name, &g["teeth"]]) } else { name }
            };
            let weakest = v["gears"].as_array().into_iter().flatten().filter(|g| g["safety"].is_number()).min_by(|a, b| n(a, "safety").total_cmp(&n(b, "safety"))).map(called).unwrap_or_default();
            let (tone, key) = if safety < 1.0 { (Tone::Warn, "answer-teeth-break") } else if safety < 2.0 { (Tone::Warn, "answer-teeth-tight") } else if safety < 4.0 { (Tone::Plain, "answer-teeth-short") } else { (Tone::Good, "answer-teeth-fine") };
            let unknown: Vec<&str> = v["not_checked"].as_array().into_iter().flatten().filter_map(|p| p["name"].as_str()).collect();
            // Good news about a part of them is no good news yet.
            a.judge(if unknown.is_empty() { tone } else { Tone::Warn }, trf(key, &[&weakest, &short(safety)]));
            if !unknown.is_empty() {
                a.judge(Tone::Warn, trf("answer-load-unknown", &[&unknown.join(", ")]));
            }
            a.head = vec![tr("answer-gear"), tr("answer-turns"), tr("answer-torque"), tr("answer-tooth-force"), tr("answer-safety")];
            for g in v["gears"].as_array().into_iter().flatten() {
                let with = |name: &str, unit: &str| format!("{} {}", short(n(g, name)), tr(unit));
                let (speed, torque) = if g["speed_mm_s"].is_number() { (with("speed_mm_s", "unit-speed"), with("force_n", "unit-force")) } else { (with("speed_rpm", "unit-turns"), with("torque_nmm", "unit-torque")) };
                let safety = g["safety"].as_f64().map_or_else(|| "—".to_owned(), short);
                a.rows.push(vec![called(g), speed, torque, with("tooth_force_n", "unit-force"), safety]);
            }
            for g in v["gears"].as_array().into_iter().flatten().filter(|g| g["self_locking"] == true) {
                a.say(trf("answer-locks", &[&g["name"].as_str().unwrap_or("")]));
            }
            let open: Vec<&str> = v["gears"].as_array().into_iter().flatten().filter(|g| g["body_not_counted"] == true).filter_map(|g| g["name"].as_str()).collect();
            if !open.is_empty() {
                a.judge(Tone::Warn, trf("answer-load-open", &[&open.join(", ")]));
            }
            a.note = tr("answer-load-note");
        }
        "run_mechanism" => return crate::running::answer(v),
        "add_test_print" => return crate::trials::pieces(v),
        "compare_test_print" => return crate::trials::answer(v),
        "check_heat" => {
            let rows = v["near"].as_array().map_or(&[][..], Vec::as_slice);
            let (gap, hot) = (short(n(v, "gap_mm")), short(n(v, "temperature_c")));
            let trouble = v["trouble"].as_u64().unwrap_or(0);
            let (tone, key) = match (rows.len(), trouble) {
                (0, _) => (Tone::Good, "answer-heat-clear"),
                (_, 0) => (Tone::Good, "answer-heat-holds"),
                _ => (Tone::Warn, "answer-heat-soft"),
            };
            a.judge(tone, trf(key, &[&gap, &hot, &trouble]));
            if !rows.is_empty() {
                a.head = ["answer-part", "answer-heat-away", "form-material", "answer-heat-result"].map(tr).to_vec();
            }
            for r in rows {
                let away = if r["touches"] == true { tr("print-touching") } else { crate::measure!("{} mm", short(n(r, "gap_mm"))) };
                let stands = r["keeps_shape_to_c"].as_f64().map_or_else(|| "—".to_owned(), |t| format!("{} °C", short(t)));
                let state = match r["state"].as_str() {
                    Some("holds") => "heat-holds",
                    Some("near_limit") => "heat-near",
                    Some("softens") => "heat-softens",
                    _ => "heat-unknown",
                };
                let text = |name: &str| r[name].as_str().unwrap_or("").to_owned();
                a.rows.push(vec![text("part_name"), away, format!("{}, {stands}", text("material_name")), tr(state)]);
            }
            let better: Vec<&str> = v["materials_that_hold"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str()).collect();
            if !better.is_empty() {
                a.say(trf("answer-heat-better", &[&better.join(", ")]));
            }
            a.note = tr("answer-heat-note");
        }
        "measure_gap" => {
            let gap = n(v, "gap_mm");
            a.judge(Tone::Plain, if v["beyond_search"] == true { trf("answer-gap-far", &[&short(gap)]) } else if gap <= 0.0 { tr("print-touching") } else { trf("print-gap", &[&short(gap)]) });
        }
        _ => {}
    }
    a
}

/// A magnet, screw, nut, washer or rod, for instance: its name and its size.
fn small_thing(b: &Value) -> (String, String) {
    let (key, wide) = match b["kind"].as_str() {
        Some("magnet") => ("buy-magnet", "Ø"),
        Some("screw") => ("buy-screw", "M"),
        Some("nut") => ("buy-nut", "M"),
        Some("washer") => ("buy-washer", "M"),
        Some("setscrew") => ("buy-set-screw", "M"),
        Some("tapping") => ("buy-tapping", "M"),
        _ => ("buy-rod", "Ø"),
    };
    let wide = format!("{wide}{}", short(n(b, "diameter")));
    (tr(key), if n(b, "length") > 0.0 { crate::measure!("{wide} × {} mm", short(n(b, "length"))) } else { wide })
}

/// One thing that has to be bought: named in the user's language when it
/// is from the library.
pub fn to_buy(row: &Value) -> (String, String) {
    let text = |name: &str| row[name].as_str().unwrap_or("").to_owned();
    let key = text("component");
    let (mut name, mut size) = (text("name"), text("size"));
    if let Some((c, length)) = gp_kernel::components::resolve(&key) {
        name = crate::components::title(c, length);
    } else if let Some(belt) = gp_kernel::drives::Strand::from_id(&key) {
        use gp_kernel::drives::Kind;
        let count = belt.count().unwrap_or(0);
        name = match belt.kind() {
            Ok(Kind::Toothed(b)) => trf("list-belt", &[&b.name, &count]),
            Ok(Kind::Chain(c)) => trf("list-chain", &[&c.name, &count]),
            _ => tr("list-round-belt"),
        };
    } else if let Some(cable) = gp_kernel::cables::Cable::from_id(&key) {
        name = trf("list-cable", &[&short(cable.diameter)]);
    } else if let Ok(spring) = serde_json::from_value::<gp_kernel::springs::SpringSpec>(row["spring"].clone()) {
        name = crate::springs::to_buy(&spring);
        if spring.kind.coiled() {
            size = format!("{size}, {}", trf("list-turns", &[&short(spring.turns)]));
        }
    } else if row["item"].is_object() {
        (name, size) = small_thing(&row["item"]);
    }
    (name, size)
}

/// Which belt or chain to buy, in the user's language.
pub fn belt_to_buy(belt: &gp_kernel::drives::Strand) -> String {
    use gp_kernel::drives::Kind;
    let (count, long) = (belt.count().unwrap_or(0), format!("{:.0}", belt.length));
    match belt.kind() {
        Ok(Kind::Toothed(b)) => trf("buy-belt", &[&b.name, &count, &long, &short(belt.width)]),
        Ok(Kind::Chain(c)) => trf("buy-chain", &[&c.name, &count, &long]),
        _ => trf("buy-round", &[&short(belt.width), &long]),
    }
}

fn belt_answer(a: &mut Answer, chain: bool, asked: &Values, v: &Value) {
    let text = |name: &str| asked.get(name).and_then(Value::as_str);
    let round = text("kind") == Some("round");
    let belt = gp_kernel::drives::Strand {
        belt: text(if chain { "chain" } else { "kind" }).unwrap_or("gt2").to_owned(),
        width: num(asked, if round { "cord" } else { "width" }),
        length: n(v, "length_mm"),
        wheels: Vec::new(), moved: 0.0,
    };
    a.judge(Tone::Plain, belt_to_buy(&belt));
    let holds = n(v, "holds");
    a.rows = vec![
        vec![tr("answer-distance"), crate::measure!("{} mm", short_mm(n(v, "center_distance_mm")))],
        vec![tr("answer-driven-turns"), short(n(v, "driven_turns_per_driver_turn").abs())],
        if chain || round { vec![tr("answer-wrap"), format!("{:.0}°", n(v, "wrap_deg"))] } else { vec![tr("answer-hold"), short(holds)] },
    ];
    if v["few_hold"] == true {
        a.judge(Tone::Warn, tr(if chain { "answer-few-chain" } else { "answer-few-belt" }));
    }
    if n(v, "mismatch_mm") > 0.02 {
        a.judge(Tone::Warn, tr("answer-tighten"));
    }
    if asked.get("idler").and_then(Value::as_bool) == Some(true) {
        a.say(tr("answer-idler"));
    }
    if round {
        a.note = tr("answer-round-note");
    }
}

/// A distance to build to: hundredths say something here.
fn short_mm(v: f64) -> String {
    let text = format!("{v:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn hours(h: f64) -> String {
    let minutes = (h * 60.0).round() as u64;
    if minutes < 60 { trf("print-minutes", &[&minutes.max(1)]) } else { trf("print-hours-minutes", &[&(minutes / 60), &(minutes % 60)]) }
}

/// A sum of money, the way it is written for this currency.
fn money(currency: &str, v: f64) -> String {
    let c = currency.trim();
    if ["$", "£", "¥"].contains(&c) { format!("{c}{v:.2}") } else { format!("{v:.2} {c}").trim_end().to_owned() }
}

/// The parts list as a table for spreadsheets, with its heads translated.
pub fn sheet(v: &Value) -> String {
    let n = gp_kernel::prices::HEADS.len();
    let heads: Vec<String> = (1..=n).map(|i| tr(&format!("table-head-{i}"))).collect();
    let mut v = v.clone();
    for row in v.get_mut("to_buy").and_then(Value::as_array_mut).into_iter().flatten() {
        let (name, size) = to_buy(row);
        row["name"] = json!(name);
        row["size"] = json!(size);
    }
    gp_kernel::prices::csv(&v, &std::array::from_fn(|i| heads[i].clone()), crate::i18n::language() == "ru")
}

/// The first warning in an answer.
pub fn warning(tool: &str, asked: &Values, v: &Value) -> Option<String> {
    answer(tool, asked, v).lines.into_iter().find(|(tone, _)| matches!(tone, Some(Tone::Warn))).map(|(_, text)| text)
}

/// Shows the answer. True when the table is to be saved as a file.
pub fn show(ui: &mut Ui, skin: &Skin, spec: &Spec, asked: &Values, v: &Value) -> bool {
    let a = answer(spec.tool, asked, v);
    if a.lines.is_empty() && a.rows.is_empty() && a.more.is_none() {
        return false;
    }
    draw(ui, skin, spec.key, &a);
    // Everything at once, for a spreadsheet.
    let long = a.rows.len() + a.more.as_ref().map_or(0, |m| m.2.len()) > 1;
    if spec.does == Does::Answers && long && ui.button(format!("{}  {}", icon::COPY, tr("answer-copy"))).on_hover_text(tr("answer-copy-hint")).clicked() {
        let more = a.more.iter().flat_map(|(title, head, rows)| [vec![String::new()], vec![title.clone()], head.clone()].into_iter().chain(rows.iter().cloned()));
        let table = std::iter::once(a.head.clone()).filter(|h| !h.is_empty()).chain(a.rows.iter().cloned()).chain(more).map(|r| r.join("\t")).collect::<Vec<_>>().join("\n");
        ui.ctx().copy_text(table);
    }
    spec.tool == "parts_list" && ui.button(format!("{}  {}", icon::FILE_CSV, tr("answer-save-table"))).on_hover_text(tr("answer-save-table-hint")).clicked()
}

/// The sentences, the table and the note of an answer.
pub fn draw(ui: &mut Ui, skin: &Skin, key: &str, a: &Answer) {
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
    table(ui, skin, key, "form-answer", &a.head, &a.rows);
    if let Some((title, head, rows)) = &a.more {
        ui.add_space(4.0);
        ui.label(RichText::new(title).strong());
        table(ui, skin, key, "form-answer-more", head, rows);
    }
    if !a.note.is_empty() {
        ui.add(egui::Label::new(RichText::new(&a.note).weak().small()).wrap());
    }
}

fn table(ui: &mut Ui, skin: &Skin, key: &str, salt: &str, head: &[String], rows: &[Vec<String>]) {
    if !rows.is_empty() {
        ui.add_space(4.0);
        let grid = |ui: &mut Ui| {
            let columns = rows[0].len();
            // The last column takes what is left and wraps.
            let share = ui.available_width() / columns as f32;
            egui::Grid::new((salt, key)).num_columns(columns).spacing([10.0, 5.0]).max_col_width(share + 10.0).striped(true).show(ui, |ui| {
                if !head.is_empty() {
                    for name in head {
                        ui.label(RichText::new(name).small().color(skin.muted));
                    }
                    ui.end_row();
                }
                for row in rows {
                    for (i, cell) in row.iter().enumerate() {
                        let text = if i == 0 { RichText::new(cell).strong() } else { RichText::new(cell) };
                        ui.add(egui::Label::new(text).wrap());
                    }
                    ui.end_row();
                }
            });
        };
        // A short table is read with the form and needs no bar of its own.
        if rows.len() > 6 {
            egui::ScrollArea::vertical().id_salt(salt).max_height(260.0).min_scrolled_height(260.0).show(ui, grid);
        } else {
            grid(ui);
        }
    }
}
