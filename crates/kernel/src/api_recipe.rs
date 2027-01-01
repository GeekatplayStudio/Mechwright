//! The part of the command API that makes parts again with other numbers.

use serde_json::{Map, Value, json};

use super::{Session, ToolSpec, arg, bad, need, schema, tools as all_tools};
use crate::Result;
use crate::fits::Conditions;
use crate::recipe::Recipe;
use crate::scene::{Document, Id};

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("change_made", "Change the numbers of parts that one call made, such as a container, a case, a pulley, a spring or a whole drive, and make them again in their place. They keep their ids, names, colours, joints and links; parts that are needed as well are added, those no longer needed are removed. `get_part` shows under `made_by` the tool and its arguments. Pockets and openings that were cut with a tool of their own are cut again. Refused when a part was changed by hand since, unless `anyway`.", schema(&[
            ("id", "integer", "One of the parts.", true),
            ("args", "object", "The arguments that change, by the names of the tool that made the parts, such as {\"width\": 80, \"columns\": 3}. null leaves one to the tool. Not `position` and `color`: those are changed on the parts.", false),
            ("formulas", "object", "Numbers that follow variables from now on, such as {\"width\": \"box*2\"}: when a variable changes, the parts are made again. An empty text lets go of one.", false),
            ("anyway", "boolean", "Also when a part was changed by hand since it was made: that is lost. Default false. With this and nothing else, the parts become again what they were made as.", false),
        ]), false),
    ]
}

/// A tool run on an empty project, for its parts alone.
pub(crate) fn make_fresh(tool: &str, args: &Value, printer: &Conditions) -> Result<(Document, Value)> {
    // The name may come from a file of somebody else's.
    if !crate::recipe::TOOLS.contains(&tool) {
        return Err(bad(format!("`{tool}` cannot make parts again")));
    }
    let mut s = Session::new(Box::new(crate::text::NoFonts), Vec::new());
    s.printer = printer.clone();
    let answer = crate::guarded(|| s.dispatch(tool, args))?;
    Ok((s.doc, answer))
}

/// What a tool said, without the ids it gave in its own project.
fn without_ids(v: Value) -> Value {
    const IDS: [&str; 13] = ["id", "ids", "parts", "joint", "joints", "driver", "driven", "links", "group", "belt", "part", "wheels", "printed_belt"];
    match v {
        Value::Object(o) => Value::Object(o.into_iter().filter(|(k, _)| !IDS.contains(&k.as_str())).map(|(k, v)| (k, without_ids(v))).collect()),
        Value::Array(a) => Value::Array(a.into_iter().map(without_ids).collect()),
        v => v,
    }
}

impl Session {
    /// How parts were made, for who asks about one of them.
    pub(super) fn told_recipe(&self, r: &Recipe) -> Value {
        let mut v = json!({"tool": r.tool, "args": r.args, "parts": self.doc.made_by(r)});
        if !r.formulas.is_empty() {
            v["formulas"] = super::named::told(&r.formulas);
        }
        let hand = self.doc.changed_since(r);
        if !hand.is_empty() {
            v["changed_by_hand"] = json!(hand);
        }
        v
    }

    pub(super) fn dispatch_recipe(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        (tool == "change_made").then(|| self.change_made(args))
    }

    fn change_made(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "id")?;
        self.part(id)?;
        let Some(recipe) = self.doc.recipe_of(id) else {
            return Err(bad("it is not known how this part was made, or it has sizes of its own: change those with `update_part`"));
        };
        let (key, tool) = (recipe.id, recipe.tool.clone());
        let new = arg::<Map<String, Value>>(args, "args")?.unwrap_or_default();
        let texts = arg::<Map<String, Value>>(args, "formulas")?.unwrap_or_default();
        let spec = all_tools().into_iter().find(|t| t.name == tool).ok_or_else(|| bad(format!("`{tool}` cannot make parts again")))?;
        let known = &spec.input_schema["properties"];
        if let Some(name) = new.keys().chain(texts.keys()).find(|k| known.get(k.as_str()).is_none()) {
            let all: Vec<&String> = known.as_object().into_iter().flat_map(Map::keys).filter(|k| !["position", "color"].contains(&k.as_str())).collect();
            return Err(bad(format!("`{tool}` has no argument `{name}`; it has: {}", all.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "))));
        }
        let mut formulas = Vec::new();
        for (k, v) in texts {
            if !["number", "integer"].iter().any(|t| known[k.as_str()]["type"] == *t) {
                return Err(bad(format!("`{k}` is no number, so it cannot follow a variable")));
            }
            let text = match v {
                Value::Null => None,
                Value::String(s) => Some(s),
                Value::Number(n) => Some(n.to_string()),
                _ => return Err(bad(format!("the formula of `{k}` is a text such as \"wall*2\""))),
            };
            formulas.push((k, text));
        }
        let printer = self.printer.clone();
        let done = self.doc.change_recipe(key, &new, &formulas, Some(&printer), arg(args, "anyway")?.unwrap_or(false), self.fonts.as_ref())?;
        let named = |ids: &[Id]| ids.iter().filter_map(|id| self.doc.part(*id)).map(|p| json!({"id": p.id, "name": p.name})).collect::<Vec<_>>();
        let mut out = json!({"tool": tool, "parts": named(&done.parts), "answer": without_ids(done.answer)});
        if !done.added.is_empty() {
            out["added"] = json!(named(&done.added));
        }
        if !done.removed.is_empty() {
            out["removed"] = json!(done.removed);
        }
        Ok(out)
    }
}
