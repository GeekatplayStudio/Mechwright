//! The part of the command API for what stands near something hot.
//!
//! No temperature is worked out here: how warm the air gets between two parts
//! depends on too much that a model does not know. What is compared is the
//! gap that was asked for and the heat each material stands.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, need, round, schema};
use crate::materials::{self, Material, Requirements};
use crate::mesh::Solid;
use crate::scene::Id;
use crate::shape::Shape;
use crate::{Result, devices, plugs};

/// Under steady load plastic gives way slowly some degrees before its limit.
const MARGIN: f64 = 15.0;
/// Closer than this is touching.
const TOUCH: f64 = 0.01;

pub(super) fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "check_heat",
        description: "Find printed parts that stand too close to something hot for their material: a motor, a lamp, a heat sink, or one component of a board. Say how hot its surface gets and how far plastic that does not stand this has to stay away. Each printed part that touches it or is closer than that is compared with the temperature its material keeps its shape at. No temperature of the air or of the parts is calculated. Changes nothing.",
        input_schema: schema(&[
            ("part", "integer", "The part that gets hot.", true),
            ("component", "string", "For a board: only this component of it gets hot, by its name in device_info.", false),
            ("point", "vec3", "Only this place gets hot, and the gap is measured from it, [x, y, z] in mm: for a chip that the library does not know.", false),
            ("temperature", "number", "How hot its surface gets, °C: 30 to 400.", true),
            ("gap", "number", "How far parts that do not stand this temperature stay away, mm. Default 5.", false),
            ("material", "string", "Material of parts that have none of their own. Default: that of the printer settings.", false),
        ]),
        read_only: true,
    }]
}

/// What a material does at a temperature.
fn stands(m: &Material, hot: f64) -> &'static str {
    match m.heat_deflection_c {
        None => "unknown",
        Some(t) if t < hot => "softens",
        Some(t) if t < hot + MARGIN => "near_limit",
        Some(_) => "holds",
    }
}

impl Session {
    pub(super) fn dispatch_heat(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        (tool == "check_heat").then(|| self.check_heat(args))
    }

    /// The hot thing where it stands.
    fn hot_body(&self, id: Id, component: Option<&str>, point: Option<[f64; 3]>) -> Result<Solid> {
        if let Some(p) = point {
            self.part(id)?;
            return plugs::spot(p, TOUCH / 2.0);
        }
        let Some(name) = component else { return self.placed(id) };
        let part = self.part(id)?;
        let dev = match &part.shape {
            Shape::Device(key) => devices::find(key),
            _ => None,
        }
        .ok_or_else(|| bad("`component` is for a board from the library"))?;
        let c = dev.components.iter().find(|c| c.name.eq_ignore_ascii_case(name.trim())).ok_or_else(|| bad(format!("this board has no component \"{}\"; device_info lists them", name.trim())))?;
        Ok(plugs::body(dev, c)?.transformed(&self.doc.pose(part)))
    }

    fn check_heat(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "part")?;
        let hot: f64 = need(args, "temperature")?;
        let gap = arg::<f64>(args, "gap")?.unwrap_or(5.0);
        if !(30.0..=400.0).contains(&hot) {
            return Err(bad("`temperature` is 30 to 400 °C"));
        }
        if !(0.0..=200.0).contains(&gap) {
            return Err(bad("`gap` is 0 to 200 mm"));
        }
        let component = arg::<String>(args, "component")?.filter(|c| !c.trim().is_empty());
        let body = self.hot_body(id, component.as_deref(), arg(args, "point")?)?;
        let usual = materials::require(&arg::<String>(args, "material")?.unwrap_or_else(|| self.printer.material.clone()))?;
        let reach = gap.max(TOUCH);
        let (lo, hi) = body.bounds();
        let (mut rows, mut checked) = (Vec::new(), 0usize);
        for p in self.doc.parts.iter().filter(|p| p.id != id && p.visible && p.shape.is_printed()) {
            checked += 1;
            let solid = self.placed(p.id)?;
            let (a, b) = solid.bounds();
            if (a - reach).cmpgt(hi).any() || (lo - reach).cmpgt(b).any() {
                continue;
            }
            let away = body.min_gap(&solid, reach + 1.0);
            if away > reach {
                continue;
            }
            let m = match &p.material {
                Some(own) => materials::find(own).unwrap_or(usual),
                None => usual,
            };
            rows.push((away, json!({
                "part": p.id, "part_name": p.name, "gap_mm": round(away), "touches": away <= TOUCH,
                "material": m.id, "material_name": m.name, "assumed": p.material.is_none(),
                "keeps_shape_to_c": m.heat_deflection_c, "state": stands(m, hot),
            })));
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let rows: Vec<Value> = rows.into_iter().map(|r| r.1).collect();
        let bad_ones = rows.iter().filter(|r| r["state"] != "holds").count();
        let wanted = Requirements { min_temp_c: Some(hot + MARGIN), process: Some(usual.process), ..Default::default() };
        let better: Vec<Value> = if bad_ones == 0 { Vec::new() } else { materials::recommend_materials(&wanted).iter().take(3).map(|r| &r.material).map(|m| json!({"id": m.id, "name": m.name, "keeps_shape_to_c": m.heat_deflection_c})).collect() };
        let verdict = match (bad_ones, rows.len()) {
            (0, 0) => format!("No printed part is within {} mm of it.", round(gap)),
            (0, _) => format!("What is within {} mm of it is made of materials that stand {} °C.", round(gap), round(hot)),
            (n, _) => format!("{n} part(s) within {} mm of it are not sure to keep their shape at {} °C: move them away, or print them in another material.", round(gap), round(hot)),
        };
        Ok(json!({"temperature_c": hot, "gap_mm": gap, "parts_checked": checked, "near": rows, "trouble": bad_ones, "materials_that_hold": better, "verdict": verdict}))
    }
}
