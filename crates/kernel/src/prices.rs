//! What a design costs: plastic, electricity and what has to be bought.
//! Works on the answer of `parts_list`, so the weights are the same ones.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::materials::{self, Material};

/// The currency the typical prices of the material table are in.
pub const TYPICAL_IN: &str = "$";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prices {
    /// Written beside every sum.
    pub currency: String,
    /// Own price of a kilogram, by material id. Without one the typical
    /// price counts, as long as the currency is the one it is in.
    pub per_kg: BTreeMap<String, f64>,
    /// Price of one bought component, by its key.
    pub bought: BTreeMap<String, f64>,
    /// What the printer draws while it prints, as a mean. An estimate.
    pub watts: f64,
    /// Price of a kilowatt hour; 0 leaves electricity out.
    pub per_kwh: f64,
}

impl Default for Prices {
    fn default() -> Self {
        Self { currency: TYPICAL_IN.into(), per_kg: BTreeMap::new(), bought: BTreeMap::new(), watts: 120.0, per_kwh: 0.0 }
    }
}

/// A material by its id or its name; the list has the names.
fn known(text: &str) -> Option<&'static Material> {
    materials::find(text).or_else(|| materials::library().iter().find(|m| m.name == text))
}

fn cents(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Prices {
    /// The price of a kilogram, and whether it is only the typical one.
    pub fn of(&self, material: &str) -> Option<(f64, bool)> {
        let id = materials::find(material).map_or(material, |m| m.id.as_str());
        match self.per_kg.get(id) {
            Some(own) => Some((*own, false)),
            None if self.currency.trim() == TYPICAL_IN => materials::find(id).map(|m| (m.price_per_kg_usd(), true)),
            None => None,
        }
    }

    pub fn check(&self) -> crate::Result<()> {
        let all = self.per_kg.values().chain(self.bought.values()).chain([&self.watts, &self.per_kwh]);
        if all.into_iter().all(|v| v.is_finite() && *v >= 0.0) { Ok(()) } else { Err(crate::KernelError::InvalidDimension("a price cannot be below 0".into())) }
    }

    /// Add costs to a parts list. `usual` is the material of parts that have
    /// none of their own.
    pub fn add_to(&self, list: &mut Value, usual: &str) {
        let (mut plastic, mut typical, mut open) = (0.0, false, Vec::<String>::new());
        let mut miss = |name: &str| {
            if !open.iter().any(|o| o == name) {
                open.push(name.to_owned());
            }
        };
        for row in list["parts"].as_array_mut().into_iter().flatten() {
            let name = row["material"].as_str().unwrap_or("").to_owned();
            // A part without a material is listed as "not set".
            let id = known(&name).map_or(usual, |m| m.id.as_str());
            match self.of(id) {
                Some((kg, guess)) => {
                    let cost = row["weight_g"].as_f64().unwrap_or(0.0) / 1000.0 * kg;
                    row["cost"] = json!(cents(cost));
                    plastic += cost;
                    typical |= guess;
                }
                None => miss(materials::find(id).map_or(id, |m| m.name.as_str())),
            }
        }
        let mut bought = 0.0;
        for row in list.get_mut("to_buy").and_then(Value::as_array_mut).into_iter().flatten() {
            match key(row).and_then(|key| self.bought.get(&key)) {
                Some(each) => {
                    let cost = each * row["count"].as_f64().unwrap_or(1.0);
                    row["price"] = json!(cents(*each));
                    row["cost"] = json!(cents(cost));
                    bought += cost;
                }
                None => miss(row["name"].as_str().unwrap_or("")),
            }
        }
        let kwh = list["print_time_hours"].as_f64().unwrap_or(0.0) * self.watts / 1000.0;
        let power = kwh * self.per_kwh;
        list["costs"] = json!({
            "currency": self.currency, "plastic": cents(plastic), "bought": cents(bought),
            "electricity_kwh": cents(kwh), "electricity": (self.per_kwh > 0.0).then(|| cents(power)),
            "total": cents(plastic + bought + power), "without_a_price": open, "typical_prices": typical,
        });
    }
}

/// What the price of a thing to buy is kept under: its id, or for a spring,
/// which has none, what it is and its sizes.
pub fn key(row: &Value) -> Option<String> {
    if let Some(id) = row["component"].as_str() {
        return Some(id.to_owned());
    }
    let turns = row["spring"]["turns"].as_f64().unwrap_or(0.0);
    Some(format!("{}, {}, {turns} turns", row["name"].as_str()?, row["size"].as_str()?))
}

/// The printed parts of a list, equal ones as one row: how many, and what
/// they weigh and cost together. With `colours`, each colour has its own.
pub fn alike(list: &Value, colours: bool) -> Vec<(Value, u32)> {
    let mut rows: Vec<(Value, u32)> = Vec::new();
    for p in list["parts"].as_array().into_iter().flatten() {
        let same = |r: &Value| ["name", "size", "material", "weight_g", "cost"].iter().all(|k| r[*k] == p[*k]) && (!colours || r["colour"] == p["colour"]);
        match rows.iter_mut().find(|r| same(&r.0)) {
            Some(r) => r.1 += 1,
            None => rows.push((p.clone(), 1)),
        }
    }
    for (row, count) in &mut rows {
        for k in ["weight_g", "cost"] {
            if let Some(v) = row[k].as_f64() {
                row[k] = json!(cents(v * f64::from(*count)));
            }
        }
    }
    rows
}

/// The names of the columns and rows of the table: item, material, colour,
/// size mm, count, weight g, price each, cost; plastic, electricity, total, and what has no price.
pub const HEADS: [&str; 12] = ["Item", "Material", "Colour", "Size, mm", "Count", "Weight, g", "Price each", "Cost", "Plastic", "Electricity", "Total", "Not counted, no price"];

/// The list as a table for spreadsheets: commas between, quotes where they
/// are needed, and a mark in front that says it is UTF-8. Where numbers are
/// written with a comma, spreadsheets want semicolons between.
pub fn csv(list: &Value, heads: &[String; 12], comma: bool) -> String {
    let between = if comma { ";" } else { "," };
    let cell = |text: &str| {
        // A name must not be taken for a formula.
        let guard = if text.starts_with(['=', '+', '-', '@', '\t']) { "'" } else { "" };
        if text.contains(['"', '\n', '\r']) || text.contains(between) || !guard.is_empty() { format!("\"{guard}{}\"", text.replace('"', "\"\"")) } else { text.to_owned() }
    };
    let number = |v: &Value| v.as_f64().map_or_else(String::new, |n| if comma { n.to_string().replace('.', ",") } else { n.to_string() });
    let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
    let mut rows: Vec<[String; 8]> = vec![std::array::from_fn(|i| heads[i].clone())];
    let costs = &list["costs"];
    rows[0][7] = format!("{} ({})", heads[7], text(&costs["currency"]));
    for (p, count) in alike(list, true) {
        let size: Vec<String> = p["size"].as_array().into_iter().flatten().map(number).collect();
        rows.push([text(&p["name"]), text(&p["material"]), text(&p["colour"]), size.join(" x "), count.to_string(), number(&p["weight_g"]), String::new(), number(&p["cost"])]);
    }
    for b in list["to_buy"].as_array().into_iter().flatten() {
        rows.push([text(&b["name"]), String::new(), String::new(), text(&b["size"]), number(&b["count"]), String::new(), number(&b["price"]), number(&b["cost"])]);
    }
    for (name, weight, cost) in [(8, number(&list["total_weight_g"]), &costs["plastic"]), (9, String::new(), &costs["electricity"]), (10, String::new(), &costs["total"])] {
        if !cost.is_null() {
            rows.push(std::array::from_fn(|i| match i { 0 => heads[name].clone(), 5 => weight.clone(), 7 => number(cost), _ => String::new() }));
        }
    }
    // A sum that leaves something out must say so.
    let open: Vec<&str> = costs["without_a_price"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !open.is_empty() {
        rows.push(std::array::from_fn(|i| match i { 0 => heads[11].clone(), 1 => open.join("; "), _ => String::new() }));
    }
    let lines: Vec<String> = rows.iter().map(|r| r.iter().map(|c| cell(c)).collect::<Vec<_>>().join(between)).collect();
    format!("\u{feff}{}\r\n", lines.join("\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Value {
        json!({
            "parts": [
                {"name": "=Lid, \"top\"", "material": materials::find("petg").unwrap().name, "colour": "#ff0000", "size": [10.0, 20.5, 3.0], "weight_g": 100.0},
                {"name": "Base", "material": "not set", "colour": "#ffffff", "size": [1.0, 1.0, 1.0], "weight_g": 50.0},
            ],
            "to_buy": [{"component": "bearing:608", "name": "Bearing 608", "size": "8 x 22 x 7", "count": 3}],
            "total_weight_g": 150.0, "print_time_hours": 10.0,
        })
    }

    #[test]
    fn everything_with_a_price_is_added_up() {
        let mut p = Prices { per_kwh: 0.3, watts: 100.0, ..Default::default() };
        p.per_kg.insert("petg".into(), 30.0);
        p.per_kg.insert("pla".into(), 20.0);
        let mut v = list();
        p.add_to(&mut v, "pla");
        assert_eq!((v["parts"][0]["cost"].as_f64(), v["parts"][1]["cost"].as_f64()), (Some(3.0), Some(1.0)));
        assert_eq!(v["costs"]["without_a_price"], json!(["Bearing 608"]));
        assert_eq!((v["costs"]["electricity"].as_f64(), v["costs"]["total"].as_f64()), (Some(0.3), Some(4.3)));
        p.bought.insert("bearing:608".into(), 1.5);
        let mut v = list();
        p.add_to(&mut v, "pla");
        assert_eq!((v["to_buy"][0]["cost"].as_f64(), v["costs"]["total"].as_f64()), (Some(4.5), Some(8.8)));
        let table = csv(&v, &HEADS.map(str::to_owned), false);
        assert!(!table.contains("Not counted"));
        let other = csv(&v, &HEADS.map(str::to_owned), true);
        assert!(other.contains(";10 x 20,5 x 3;1;100;;3\r\n"), "{other}");
        let mut open = list();
        Prices::default().add_to(&mut open, "pla");
        assert!(csv(&open, &HEADS.map(str::to_owned), false).contains("\"Not counted, no price\",Bearing 608,"));
        let lid = format!("\"'=Lid, \"\"top\"\"\",{},#ff0000,10 x 20.5 x 3,1,100,,3\r\n", materials::find("petg").unwrap().name);
        assert!(table.contains(&lid), "{table}");
        assert!(table.contains("Bearing 608,,,8 x 22 x 7,3,,1.5,4.5\r\n") && table.ends_with("Total,,,,,,,8.8\r\n"), "{table}");
    }

    #[test]
    fn typical_prices_are_not_taken_for_another_currency() {
        let mut v = list();
        Prices::default().add_to(&mut v, "pla");
        assert_eq!(v["costs"]["typical_prices"], true);
        assert!(v["costs"]["total"].as_f64().unwrap() > 0.0 && v["costs"]["electricity"].is_null());
        let mut v = list();
        Prices { currency: "€".into(), ..Default::default() }.add_to(&mut v, "pla");
        assert_eq!(v["costs"]["total"].as_f64(), Some(0.0));
        assert_eq!(v["costs"]["without_a_price"].as_array().unwrap().len(), 3);
        assert!(Prices { watts: -1.0, ..Default::default() }.check().is_err());
        assert_eq!(serde_json::from_str::<Prices>("{}").unwrap(), Prices::default());
    }

    #[test]
    fn equal_parts_are_one_row() {
        let part = |name: &str, weight: f64, colour: &str| json!({"name": name, "size": [10, 10, 5], "material": "PLA", "colour": colour, "weight_g": weight, "cost": 0.25});
        let list = json!({"parts": [part("Clamp", 10.5, "#ffffff"), part("Pin", 1.0, "#ffffff"), part("Clamp", 10.5, "#000000"), part("Clamp", 9.0, "#ffffff")]});
        assert_eq!(alike(&list, true).len(), 4);
        let rows = alike(&list, false);
        assert_eq!(rows.iter().map(|r| r.1).collect::<Vec<_>>(), [2, 1, 1]);
        assert_eq!((rows[0].0["weight_g"].as_f64(), rows[0].0["cost"].as_f64()), (Some(21.0), Some(0.5)));
    }
}
