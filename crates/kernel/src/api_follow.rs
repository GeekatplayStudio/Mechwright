//! The part of the command API for what goes along with other parts: belts
//! with their wheels, seats with the bought parts that stand in them.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, need, round, schema};
use crate::Result;
use crate::follow::{self, Did, Followed};
use crate::scene::{Document, Id};

pub(super) fn tools() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "change_belt",
            description: "Change a belt or chain that is on its wheels: give one wheel another number of teeth or another diameter, or move one of two wheels, with its shaft, until the belt fits exactly. The belt is led round the wheels again, and the joints turn at the new ratio. Without `size` and `fit` it only tells how the belt fits. A belt also follows by itself when a wheel is moved.",
            input_schema: schema(&[
                ("part", "integer", "The belt or chain, or one of its wheels.", true),
                ("size", "number", "New number of teeth of that wheel, or for a round belt its diameter, mm. Then `part` is the wheel.", false),
                ("fit", "boolean", "Move the wheel (default: the second one) until a whole belt fits exactly. Only with two wheels. Default false.", false),
            ]),
            read_only: false,
        },
        ToolSpec {
            name: "set_following",
            description: "Say whether a belt goes along when its wheels are moved, or the seats of a bought part (bearing, motor, nut) when that part is moved. Both do so unless switched off here.",
            input_schema: schema(&[
                ("part", "integer", "The belt, or the bought part that stands in a seat.", true),
                ("on", "boolean", "true: it goes along. false: it stays as it is.", true),
            ]),
            read_only: false,
        },
    ]
}

/// What went along, for the answer of a call.
fn told(all: &[Followed]) -> Value {
    json!(all.iter().map(|f| match &f.did {
        Did::Belt { strand, off } => json!({"part": f.part, "what": "belt", "to_buy": strand.to_buy(), "mismatch_mm": round(off.abs())}),
        Did::Linked { copies } => json!({"part": f.part, "what": "linked copies", "count": copies}),
        Did::Seat { of } => json!({"part": f.part, "what": "seat", "of": of}),
        Did::Outline { of } => json!({"part": f.part, "what": "outline", "of": of}),
        Did::Not { of, why } => json!({"part": f.part, "what": "nothing", "of": of, "why": why.to_string()}),
    }).collect::<Vec<_>>())
}

impl Session {
    /// After a tool has changed the project: what goes along does so now.
    pub(super) fn go_along(&mut self, tool: &str, args: &Value, before: &Document, out: &mut Value) {
        // These put a whole project in place, or ran their steps one by one.
        if matches!(tool, "new_project" | "open_project" | "batch" | "run_script") || self.doc == *before {
            return;
        }
        self.doc.keep_recipe(before, tool, args, &self.printer);
        self.settle(out);
        // A part that gets a shape and a place in one call is moved alone;
        // its linked copies take only the shape.
        let mut put = None;
        if let Some(now) = args.get("id").and_then(Value::as_u64).and_then(|id| self.doc.part(id)).filter(|p| p.alike.is_some() && (args.get("position").is_some() || args.get("rotation").is_some())) {
            let mut b = before.clone();
            if let Some(p) = b.part_mut(now.id) {
                p.transform = now.transform;
            }
            put = Some(b);
        }
        let all = follow::follow(put.as_ref().unwrap_or(before), &mut self.doc, self.fonts.as_ref());
        if let (false, Some(out)) = (all.is_empty(), out.as_object_mut()) {
            out.insert("followed".into(), told(&all));
        }
    }

    pub(super) fn dispatch_follow(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "change_belt" => self.change_belt(args),
            "set_following" => (|| {
                let (part, on): (Id, bool) = (need(args, "part")?, need(args, "on")?);
                self.part(part)?;
                match follow::set_loose(&mut self.doc, part, !on) {
                    0 => Err(bad("this part is no belt on wheels, and no seat was cut for it")),
                    n => {
                        // A belt catches up with what it missed.
                        if on {
                            follow::refit(&mut self.doc, part);
                        }
                        Ok(json!({"part": part, "following": on, "changed": n}))
                    }
                }
            })(),
            _ => return None,
        })
    }

    fn change_belt(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "part")?;
        self.part(id)?;
        let (belt, wheel) = follow::belt_of(&self.doc, id).ok_or_else(|| bad("this part is no belt or chain on wheels, and no wheel of one"))?;
        if let Some(size) = arg::<f64>(args, "size")? {
            let wheel = wheel.ok_or_else(|| bad("`size` is for a wheel: name the wheel as `part`"))?;
            follow::resize_wheel(&mut self.doc, belt, wheel, size).map_err(|why| bad(why.to_string()))?;
        }
        let moved = if arg(args, "fit")?.unwrap_or(false) { Some(follow::fit_distance(&mut self.doc, belt, wheel.unwrap_or(1)).map_err(|why| bad(why.to_string()))?) } else { None };
        let part = self.part(belt)?;
        let laid = follow::lay(&self.doc, part).ok_or_else(|| bad("this belt does not know its wheels"))?.map_err(|why| bad(why.to_string()))?;
        let wheels = part.belt.iter().flat_map(|b| &b.wheels).map(|w| json!({"id": w.part, "size": w.size, "idler": w.idler})).collect::<Vec<_>>();
        let off = laid.way - laid.strand.length;
        Ok(json!({
            "belt": belt,
            "wheels": wheels,
            "to_buy": laid.strand.to_buy(),
            "length_mm": round(laid.strand.length),
            "count": laid.strand.count(),
            "center_distance_mm": round(laid.distance),
            "right_distance_mm": laid.right.map(round),
            "mismatch_mm": round(off.abs()),
            "fits": off.abs() <= follow::slack(&laid.strand.kind()?),
            "moved_mm": moved.map(round),
        }))
    }
}
