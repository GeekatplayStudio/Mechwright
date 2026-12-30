//! The part of the command API that scales, tilts, twists and bends parts.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, need, round, schema};
use crate::Result;
use crate::form::{Form, can_be_formed};
use crate::scene::Id;

pub(super) fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "form_part",
        description: "Scale, tilt, twist, bend, taper or squeeze a part, in its own axes. Only the inputs given are changed, each is the whole amount and not added to the last one, and all of it can be changed or taken away later: the shape keeps its own sizes. Twist, bend, taper, squeeze and tilt run from the bottom of the part to its top. Not for gears, screws, springs and bought parts.",
        input_schema: schema(&[
            ("id", "integer", "Part id.", true),
            ("scale", "vec3", "Times larger along X, Y and Z, 0.01 to 100. [1, 1, 1] is the shape's own size.", false),
            ("tilt", "vec2", "Degrees it leans over towards X and towards Y, -75 to 75. The layers stay flat.", false),
            ("twist", "vec3", "Degrees one end is turned against the other about X, Y and Z, -1440 to 1440.", false),
            ("bend", "vec2", "Degrees it curls over towards X and towards Y, -340 to 340.", false),
            ("taper", "vec2", "Size of the top against the bottom, across X and across Y, in percent: 100 is straight.", false),
            ("squeeze", "number", "How much wider the middle is, percent, -90 to 300: below 0 a waist, above 0 a bulge.", false),
            ("reset", "boolean", "First take everything away that was done before. Default false.", false),
        ]),
        read_only: false,
    }]
}

impl Session {
    /// The tool defined in this file; `None` when the name is another one.
    pub(super) fn dispatch_form(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        (tool == "form_part").then(|| {
            let id: Id = need(args, "id")?;
            let mut part = self.part(id)?.clone();
            if !can_be_formed(&part.shape) {
                return Err(bad(format!("a {} has exact sizes or is bought: it is not scaled or bent", part.shape.kind())));
            }
            let mut form = if arg::<bool>(args, "reset")?.unwrap_or(false) { Form::default() } else { part.form };
            form.scale = arg(args, "scale")?.unwrap_or(form.scale);
            form.tilt = arg(args, "tilt")?.unwrap_or(form.tilt);
            form.twist = arg(args, "twist")?.unwrap_or(form.twist);
            form.bend = arg(args, "bend")?.unwrap_or(form.bend);
            form.taper = arg::<[f64; 2]>(args, "taper")?.map_or(form.taper, |t| t.map(|v| v / 100.0));
            form.squeeze = arg::<f64>(args, "squeeze")?.map_or(form.squeeze, |v| v / 100.0);
            part.form = form;
            let solid = self.solid(&part)?;
            let (lo, hi) = solid.bounds();
            if let Some(p) = self.doc.part_mut(id) {
                p.form = form;
            }
            Ok(json!({"id": id, "form": form, "size_mm": (hi - lo).to_array().map(round), "volume_mm3": round(solid.volume())}))
        })
    }
}
