//! The part of the command API for named numbers and what follows them.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, made_of, need, round, schema};
use crate::Result;
use crate::scene::{Document, Id};
use crate::sizes::Field;
use crate::variables::{Formula, Use};

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    let name = ("name", "string", "Name of the variable: a letter first, then letters, digits and _. Small and capital letters are the same.", true);
    vec![
        t("list_variables", "The named numbers of the project, such as `wall` = 2: what was typed, the value, and every size and place that follows one.", schema(&[]), true),
        t("set_variable", "Make a named number, or give one another value. Every size and place that follows it changes at once, in all parts. When one of them cannot, nothing changes and the answer says which. Let sizes follow with `set_formula`.", schema(&[
            name,
            ("value", "string", "A number in mm, or a sum: `2`, `1in`, `wall*2`, `(width - 2*wall) / 3`. Angles and counts are plain numbers. Leave it out to only rename.", false),
            ("new_name", "string", "Another name for it, everywhere it is used.", false),
        ]), false),
        t("delete_variable", "Delete a named number. What followed it keeps the size it has.", schema(&[name]), false),
        t("set_formula", "Let a size or the place of a part follow variables, such as `wall*2`. It changes whenever they do, until it is changed by hand.", schema(&[
            ("id", "integer", "Part id.", true),
            made_of::PIECE,
            ("field", "string", "What follows: width, depth, diameter, height, length, corner_radius, line_width, sides, top_diameter, taper, twist, segments, bore, thickness, text_size, teeth, module, wall (of a hollow part), x, y, z, turn_x, turn_y or turn_z. Diameters, not radii. `length` is also that of a screw. For Scale and bend, in percent: scale_x, scale_y, scale_z, taper_x, taper_y, squeeze; in degrees: tilt_x, tilt_y, twist_x, twist_y, twist_z, bend_x, bend_y. In an outline, with the numbers of `sketch_info`: rule_0 (the number of a rule), hole_0 (diameter of a round hole), round_0 (radius of a rounded corner). Gears that run together are fitted to each other again when teeth or module of one change.", true),
            ("formula", "string", "A sum with names of variables in it. Empty: the size keeps its value and follows nothing.", true),
        ]), false),
    ]
}

/// What follows a formula in one part or piece, by field.
pub(super) fn told(all: &[Formula]) -> Value {
    Value::Object(all.iter().map(|f| (f.field.clone(), json!(f.text))).collect())
}

fn used(doc: &Document, u: &Use) -> Value {
    let mut v = json!({"part": u.part, "field": u.field.name(), "formula": u.text});
    if let Some(p) = doc.part(u.part) {
        v["name"] = json!(p.name);
    }
    if !u.path.is_empty() {
        v["piece"] = json!(u.path);
    }
    v
}

impl Session {
    /// After a tool has changed the project: what follows a variable gets
    /// its value, and what was set by hand no longer follows.
    pub(super) fn settle(&mut self, out: &mut Value) {
        let gone = self.doc.settle();
        if let (false, Some(out)) = (gone.is_empty(), out.as_object_mut()) {
            out.insert("no_longer_follow".into(), json!(gone.iter().map(|u| used(&self.doc, u)).collect::<Vec<_>>()));
        }
    }

    pub(super) fn dispatch_variables(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "list_variables" => Ok(self.list_variables()),
            "set_variable" => self.set_variable(args),
            "delete_variable" => (|| {
                let name: String = need(args, "name")?;
                let stopped = self.doc.remove_variable(&name)?;
                Ok(json!({"deleted": name, "no_longer_follow": stopped}))
            })(),
            "set_formula" => self.set_formula(args),
            _ => return None,
        })
    }

    fn list_variables(&self) -> Value {
        let values = self.doc.values();
        let all = self.doc.followers();
        let made = self.doc.recipe_followers();
        let list: Vec<Value> = self.doc.variables.iter().map(|v| {
            let uses = |text: &str| crate::formula::names(text).iter().any(|n| crate::formula::same(n, &v.name));
            let mut out = json!({
                "name": v.name,
                "typed": v.text,
                "value": values.get(&v.name).map(round),
                "followed_by": all.iter().filter(|u| uses(&u.text)).map(|u| used(&self.doc, u)).chain(made.iter().filter(|(_, f)| uses(&f.text)).map(|(id, f)| {
                    json!({"part": id, "name": self.doc.part(*id).map(|p| p.name.as_str()), "made_with": f.field, "formula": f.text})
                })).collect::<Vec<_>>(),
            });
            let others: Vec<&str> = self.doc.variables.iter().filter(|o| uses(&o.text)).map(|o| o.name.as_str()).collect();
            if !others.is_empty() {
                out["variables_that_need_it"] = json!(others);
            }
            out
        }).collect();
        json!({ "variables": list })
    }

    fn set_variable(&mut self, args: &Value) -> Result<Value> {
        let mut name: String = need(args, "name")?;
        let text = match args.get("value") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Number(n)) => Some(n.to_string()),
            Some(_) => return Err(bad("`value` is a number or a text such as \"wall*2\"")),
        };
        let to = arg::<String>(args, "new_name")?;
        if text.is_none() && to.is_none() {
            return Err(bad("give a `value` or a `new_name`"));
        }
        let mut changed = Vec::new();
        if let Some(text) = text {
            changed = self.doc.set_variable(&name, &text, self.fonts.as_ref())?;
        }
        if let Some(to) = to {
            self.doc.rename_variable(&name, &to)?;
            name = to;
        }
        let v = self.doc.variable(&name).cloned().ok_or_else(|| bad("there is no such variable"))?;
        Ok(json!({"name": v.name, "typed": v.text, "value": self.doc.values().get(&v.name).map(round), "changed_parts": changed}))
    }

    fn set_formula(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "id")?;
        self.part(id)?;
        let path: Vec<usize> = arg(args, "piece")?.unwrap_or_default();
        let name: String = need(args, "field")?;
        let field = Field::from_name(&name).ok_or_else(|| bad(format!("`{name}` cannot follow a formula; use one of: {}, rule_0, hole_0, round_0", Field::all().map(Field::name).collect::<Vec<_>>().join(", "))))?;
        let text: String = need(args, "formula")?;
        if text.trim().is_empty() {
            if !self.doc.stop_following(id, &path, field) {
                return Err(bad(format!("`{name}` follows nothing")));
            }
        } else {
            self.doc.follow_formula(id, &path, field, &text, self.fonts.as_ref())?;
        }
        let part = self.part(id)?;
        let mut out = json!({"id": id, "field": name, "value": field.of(part, &path).map(round)});
        if !path.is_empty() {
            out["piece"] = json!(path);
        }
        if let Some(f) = crate::variables::formula(part, &path, field) {
            out["formula"] = json!(f);
        }
        Ok(out)
    }
}
