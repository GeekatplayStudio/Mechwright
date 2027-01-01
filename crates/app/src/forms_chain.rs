//! Two controls of the forms: the chain of sizes of a tolerance stack, and
//! the prices a parts list is reckoned with.

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::glam::DVec3;
use gp_kernel::prices::Prices;
use gp_kernel::{materials, stack};
use serde_json::{Value, json};

use crate::app::App;
use crate::forms::{Body, pick_button};
use crate::forms_table::Values;
use crate::i18n::{tr, trf};
use crate::skin::Skin;

/// Kept beside the values while a size is measured: the first click.
pub const FROM: &str = "chain-from";
/// Kept beside the values of a parts list: what has to be bought.
const BOUGHT: &str = "to-buy";

/// The rows of the chain. A size below 0 fills the gap. Limits that are not
/// typed are what the printer usually manages.
pub fn chain(ui: &mut Ui, skin: &Skin, value: &mut Value, nozzle: f64, measuring: bool, name: &'static str, pick: &mut Option<&'static str>) {
    let mut rows: Vec<Value> = value.as_array().cloned().unwrap_or_default();
    let before = rows.clone();
    let mut gone = None;
    let count = rows.len();
    ui.vertical(|ui| {
        for (i, r) in rows.iter_mut().enumerate() {
            let size = r["size"].as_f64().unwrap_or(0.0);
            let mut words = r["name"].as_str().unwrap_or("").to_owned();
            let called = if words.is_empty() { trf("stack-row", &[&(i + 1)]) } else { words.clone() };
            ui.horizontal(|ui| {
                let wide = (ui.available_width() - 34.0).max(60.0);
                if ui.add(egui::TextEdit::singleline(&mut words).desired_width(wide).hint_text(trf("stack-row", &[&(i + 1)]))).accessible_name(format!("{}: {}", tr("stack-name"), i + 1)).changed() {
                    r["name"] = json!(words);
                }
                if count > 2 && crate::access::tip(ui.add(egui::Button::new(icon::X).frame(false)), trf("stack-remove", &[&called])).clicked() {
                    gone = Some(i);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let fills = size.is_sign_negative();
                egui::ComboBox::from_id_salt(("chain", i)).width(64.0).selected_text(tr(if fills { "stack-fills" } else { "stack-opens" })).show_ui(ui, |ui| {
                    for (yes, key) in [(false, "stack-opens"), (true, "stack-fills")] {
                        if ui.selectable_label(fills == yes, tr(key)).on_hover_text(tr(&format!("{key}-hint"))).clicked() {
                            r["size"] = json!(if yes { -size.abs() } else { size.abs() });
                        }
                    }
                }).response.accessible_name(format!("{called}: {}", tr("stack-opens-or-fills")));
                let mut n = size.abs();
                if ui.add(crate::number::mm(&mut n).speed(0.1).range(0.0..=10_000.0).max_decimals(3)).accessible_name(format!("{called}: {}", tr("label-size"))).changed() {
                    r["size"] = json!(if fills { -n } else { n });
                }
                let usual = stack::printed(nozzle, size);
                for (side, sign, key) in [("plus", "+", "stack-plus"), ("minus", "−", "stack-minus")] {
                    let own = r[side].as_f64();
                    let mut n = own.unwrap_or(usual);
                    let field = ui.add(crate::number::mm(&mut n).speed(0.01).range(0.0..=100.0).max_decimals(3).prefix(sign));
                    let hint = if own.is_none() { format!("{}\n{}", tr(key), tr("stack-usual-now")) } else { tr(key) };
                    if field.on_hover_text(hint).accessible_name(format!("{called}: {}", tr(key))).changed() {
                        r[side] = json!(n);
                    }
                }
                let typed = r["plus"].is_number() || r["minus"].is_number();
                if typed && crate::access::tip(ui.add(egui::Button::new(icon::ARROW_COUNTER_CLOCKWISE).frame(false)), tr("stack-usual")).clicked() {
                    (r["plus"], r["minus"]) = (Value::Null, Value::Null);
                }
            });
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("{}  {}", icon::PLUS, tr("stack-add"))).clicked() {
                rows.push(json!({"name": "", "size": -10.0}));
            }
            pick_button(ui, skin, name, pick, &tr("stack-measure"), "stack-measure");
            if measuring && pick.is_some() {
                ui.label(RichText::new(tr("stack-measuring")).weak().small());
            }
        });
    });
    if let Some(i) = gone {
        rows.remove(i);
    }
    if rows != before {
        *value = json!(rows);
    }
}

/// Points of a motion that repeats every turn, with the curve they make
/// drawn above them. The drawing is only to look at: the numbers below say
/// the same.
pub fn motion(ui: &mut Ui, skin: &Skin, value: &mut Value, between: &str) {
    let mut rows: Vec<[f64; 2]> = serde_json::from_value(value.clone()).unwrap_or_default();
    let before = rows.clone();
    ui.vertical(|ui| {
        if let Ok(curve) = gp_kernel::linkage::motion_curve(&rows, between) {
            let wide = (ui.available_width() - 8.0).max(80.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(wide, 72.0), egui::Sense::hover());
            let (low, high) = curve.iter().fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            let inside = rect.shrink(6.0);
            let at = |angle: f64, v: f64| {
                let up = if high - low < 1e-9 { 0.5 } else { (v - low) / (high - low) };
                egui::pos2(inside.left() + inside.width() * (angle / 360.0) as f32, inside.bottom() - inside.height() * up as f32)
            };
            let paint = ui.painter_at(rect);
            paint.rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
            let line: Vec<egui::Pos2> = curve.iter().enumerate().map(|(i, v)| at(i as f64 * 360.0 / curve.len() as f64, *v)).chain([at(360.0, curve[0])]).collect();
            paint.add(egui::Shape::line(line, egui::Stroke::new(2.0, skin.accent_2)));
            for p in &rows {
                paint.circle_filled(at(p[0], p[1]), 3.0, skin.accent);
            }
        }
        let mut gone = None;
        let count = rows.len();
        for (i, r) in rows.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add(crate::number::in_unit(&mut r[0], "°").speed(1.0).range(0.0..=360.0).max_decimals(1).suffix("°")).on_hover_text(tr("curve-angle")).accessible_name(format!("{} {}", tr("curve-angle"), i + 1));
                ui.label(icon::ARROW_RIGHT);
                ui.add(crate::number::plain(&mut r[1]).speed(0.1).max_decimals(3)).on_hover_text(tr("curve-value")).accessible_name(format!("{} {}", tr("curve-value"), i + 1));
                if count > 2 && crate::access::tip(ui.add(egui::Button::new(icon::X).frame(false)), tr("form-point-remove")).accessible_name(format!("{} {}, {}", tr("curve-angle"), i + 1, tr("form-point-remove"))).clicked() {
                    gone = Some(i);
                }
            });
        }
        gone.map(|i| rows.remove(i));
        if ui.button(format!("{}  {}", icon::PLUS, tr("form-point-add"))).clicked() {
            // In the middle of the widest gap, where there is most to say.
            let mut angles: Vec<f64> = rows.iter().map(|r| r[0]).collect();
            angles.sort_by(f64::total_cmp);
            let widest = (0..angles.len()).map(|i| (angles[i], angles.get(i + 1).copied().unwrap_or(angles[0] + 360.0))).max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)));
            let angle = widest.map_or(0.0, |(a, b)| ((a + b) / 2.0).round().rem_euclid(360.0));
            let now = gp_kernel::linkage::motion_curve(&rows, between).map_or(0.0, |c| c[(angle * c.len() as f64 / 360.0) as usize % c.len()]);
            rows.push([angle, (now * 100.0).round() / 100.0]);
            rows.sort_by(|a, b| a[0].total_cmp(&b[0]));
        }
    });
    if rows != before {
        *value = json!(rows);
    }
}

/// A click on a face while a size is measured. True once both are there: the
/// distance, square to the first face, is a new row that fills the gap. Two
/// faces that are not parallel, or are level, have no distance: what to say.
pub fn clicked(v: &mut Values, name: &str, at: DVec3, normal: Option<DVec3>, part: &str) -> Result<bool, &'static str> {
    let first: Option<(DVec3, DVec3)> = v.get(FROM).and_then(|f| serde_json::from_value(f.clone()).ok());
    let Some((from, way)) = first else {
        v.insert(FROM.into(), json!((at, normal.unwrap_or(DVec3::Z))));
        return Ok(false);
    };
    if normal.is_some_and(|n| n.dot(way).abs() < 0.999) {
        return Err("stack-not-parallel");
    }
    let size = ((at - from).dot(way).abs() * 1000.0).round() / 1000.0;
    if size <= 0.0 {
        return Err("stack-level");
    }
    v.remove(FROM);
    if let Some(rows) = v.get_mut(name).and_then(Value::as_array_mut) {
        rows.push(json!({"name": part, "size": -size}));
    }
    Ok(true)
}

/// Prices typed in the form are those of the settings, and what has to be
/// bought is taken from the last answer.
pub fn keep_prices(app: &mut App, body: &mut Body, answer: Option<&Value>) {
    let Body::Fields(spec, v) = body else { return };
    if spec.key != "print-parts" {
        return;
    }
    if let Some(list) = answer.and_then(|a| a.get("to_buy")) {
        v.insert(BOUGHT.into(), list.clone());
    }
    if let Some(prices) = v.get("prices").and_then(|p| serde_json::from_value::<Prices>(p.clone()).ok()) {
        if app.settings.prices != prices {
            app.settings.prices = prices;
        }
    }
}

/// One line for each material in use, for electricity, and for each thing
/// to buy. 0 means there is no price.
pub fn prices(app: &App, ui: &mut Ui, value: &mut Value, v: &Values) {
    let mut p: Prices = serde_json::from_value(value.clone()).unwrap_or_default();
    let before = p.clone();
    let usual = v.get("material").and_then(Value::as_str).unwrap_or("pla");
    let mut used: Vec<&str> = app.doc.parts.iter().filter(|p| crate::print::is_printed(p)).map(|p| p.material.as_deref().unwrap_or(usual)).collect();
    used.sort_unstable();
    used.dedup();
    let currency = p.currency.trim().to_owned();
    let line = |ui: &mut Ui, name: &str, hint: &str, unit: String, now: f64| -> Option<f64> {
        let mut n = now;
        let mut changed = false;
        crate::forms::row(ui, name, Some(hint), |ui| {
            changed = ui.add(crate::number::in_unit(&mut n, &unit).speed(0.1).range(0.0..=1.0e6).max_decimals(2).suffix(crate::i18n::units(unit.as_str()))).changed();
        });
        changed.then_some(n)
    };
    ui.vertical(|ui| {
        crate::forms::row(ui, &tr("price-currency"), Some(&tr("price-currency-hint")), |ui| {
            ui.add(egui::TextEdit::singleline(&mut p.currency).char_limit(6).desired_width(48.0));
        });
        for id in used {
            let Some(m) = materials::find(id) else { continue };
            let now = p.of(id).map_or(0.0, |k| k.0);
            if let Some(n) = line(ui, &m.name, &tr("price-kg-hint"), format!(" {currency}/kg"), now) {
                if n > 0.0 { p.per_kg.insert(id.to_owned(), n) } else { p.per_kg.remove(id) };
            }
        }
        if let Some(n) = line(ui, &tr("price-kwh"), &tr("price-kwh-hint"), format!(" {currency}/kWh"), p.per_kwh) {
            p.per_kwh = n;
        }
        if p.per_kwh > 0.0 {
            if let Some(n) = line(ui, &tr("price-watts"), &tr("price-watts-hint"), " W".into(), p.watts) {
                p.watts = n;
            }
        }
        for b in v.get(BOUGHT).and_then(Value::as_array).into_iter().flatten() {
            let Some(key) = &gp_kernel::prices::key(b) else { continue };
            let name = &crate::forms_answers::to_buy(b).0;
            let now = p.bought.get(key).copied().unwrap_or(0.0);
            if let Some(n) = ui.push_id(key, |ui| line(ui, name, &tr("price-each-hint"), format!(" {currency}"), now)).inner {
                if n > 0.0 { p.bought.insert(key.to_owned(), n) } else { p.bought.remove(key) };
            }
        }
    });
    if p != before {
        *value = json!(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_clicks_measure_a_size_square_to_the_first_face() {
        let mut v = crate::forms_table::usual("print-stack").as_object().cloned().unwrap();
        assert_eq!(clicked(&mut v, "sizes", DVec3::new(0.0, 0.0, 10.0), Some(DVec3::Z), "Gear"), Ok(false));
        // A face at an angle, or level with the first, is no size.
        assert_eq!(clicked(&mut v, "sizes", DVec3::new(5.0, 4.0, 2.5), Some(DVec3::X), "Gear"), Err("stack-not-parallel"));
        assert_eq!(clicked(&mut v, "sizes", DVec3::new(5.0, 4.0, 10.0), Some(DVec3::Z), "Gear"), Err("stack-level"));
        assert_eq!(clicked(&mut v, "sizes", DVec3::new(9.0, 4.0, 2.5), Some(-DVec3::Z), "Gear"), Ok(true));
        let rows = v["sizes"].as_array().unwrap();
        assert_eq!((rows.len(), rows[2]["size"].as_f64(), rows[2]["name"].as_str()), (3, Some(-7.5), Some("Gear")));
        assert!(!v.contains_key(FROM));
    }

    #[test]
    fn prices_typed_in_the_form_are_kept_in_the_settings() {
        let (mut app, _ctx) = crate::command::tests::app("prices");
        app.run_command("add_box", json!({"width": 40, "depth": 40, "height": 40})).unwrap();
        app.build_parts();
        crate::forms::open(&mut app, "print-parts");
        crate::forms::set(&mut app, "prices", r#"{"currency": "€", "per_kg": {"pla": 19}, "per_kwh": 0.4}"#);
        crate::forms::tick(&mut app);
        assert_eq!((app.settings.prices.currency.as_str(), app.settings.prices.per_kg["pla"], app.settings.prices.watts), ("€", 19.0, 120.0));
        crate::forms::close(&mut app);
        crate::forms::open(&mut app, "print-parts");
        let Body::Fields(_, v) = &app.form.as_ref().unwrap().body else { panic!() };
        assert_eq!(v["prices"]["per_kg"]["pla"], 19.0);
        // Settings from before there were prices.
        let old: crate::app::Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.prices, Prices::default());
    }

    /// One list: what is bought stands under what is printed, with its price,
    /// springs too, though they have no id. A design of bought parts only
    /// still says what it costs.
    #[test]
    fn bought_parts_have_their_prices_in_the_one_list() {
        let (mut app, _ctx) = crate::command::tests::app("bought-prices");
        app.run_command("add_component", json!({"component": "608"})).unwrap();
        app.run_command("add_coil_spring", json!({"material": "spring-steel"})).unwrap();
        let first = app.run_command("parts_list", json!({})).unwrap();
        let rows = first["to_buy"].as_array().unwrap();
        let bought: serde_json::Map<String, Value> = rows.iter().map(|b| (gp_kernel::prices::key(b).unwrap(), json!(2.5))).collect();
        assert_eq!(bought.len(), 2);
        let v = app.run_command("parts_list", json!({"prices": {"bought": bought}})).unwrap();
        let a = crate::forms_answers::answer("parts_list", &Values::new(), &v);
        let (_, head, rows) = a.more.unwrap();
        assert!(rows.len() == 2 && rows.iter().all(|r| r.len() == head.len() && r[3] == "$2.50"), "{rows:?}");
        assert!(a.rows.is_empty() && a.lines.len() == 1 && a.lines[0].1.contains("$5.00"), "{:?}", a.lines);
        assert!(crate::forms_answers::sheet(&v).lines().count() == 5, "{}", crate::forms_answers::sheet(&v));
    }
}
