//! Checks by calculation in the command API: stress and bending of a part,
//! the tolerance stack, and what a design costs.

use std::sync::atomic::AtomicBool;

use glam::DVec3;
use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, parse_axis, r3, round, schema};
use crate::fea::{self, Advice, Doubt, Load, Setup, Watch};
use crate::materials::{DEFAULT_SAFETY_FACTOR, Lasting, PrintSettings, Warmth};
use crate::prices::{self, Prices};
use crate::stack::{self, Link, Verdict};
use crate::{Result, export};

pub(super) const PRICES: Field = ("prices", "object", "Prices to reckon with: {\"currency\": \"$\", \"per_kg\": {\"pla\": 22}, \"bought\": {`component` in to_buy: price of one; for a spring \"name, size, N turns\"}, \"watts\": 120, \"per_kwh\": 0.3}. All of it can be left out: materials then cost their typical price in US dollars, and electricity is not counted.", false);

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("stress_analysis", "Where a part bends and where it breaks when some of its faces are held and others are pushed: a finite element calculation on a grid of small bricks. Gives the largest movement, the weakest place, the safety there, and how much of the plastic carries next to nothing. Faces are named by a point on or near them. The limit across the layers is counted apart. An estimate for comparing designs: it knows nothing of sharp inner corners, knocks or thin parts that buckle, and of long or repeated loads and heat only what `lasting` and `temperature` say. Also gives the numbers for every other material of the same kind. Changes nothing. Takes a second or more.", schema(&[
            ("id", "integer", "The part.", true),
            ("held", "points3", "A point on each face that cannot move, [x, y, z] in mm, where the part stands.", true),
            ("pushed", "points3", "A point on each face that is pushed. Not needed for `load` = weight.", false),
            ("load", "string", "What pushes: force (default), pressure, or weight, the part's own.", false),
            ("force", "number", "Force in newtons, shared by all pushed faces by their area. 10 N is about 1 kg. Default 50.", false),
            ("direction", "vec3", "The way the force acts. Default: straight into the pushed faces, the mean of them when there are several.", false),
            ("pressure", "number", "Pressure in MPa (N/mm2; 1 bar is 0.1), square to the faces. Default 0.1.", false),
            ("material", "string", "Material id. Default: the part's own, or the one set for the printer.", false),
            ("walls_mm", "number", "Thickness of the printed outer walls, mm. Default 1.2.", false),
            ("infill_percent", "number", "Percent of the inside filled, 0 to 100. Default 20.", false),
            ("layer_direction", "string", "The part's own axis that points up on the printer. Default z.", false),
            ("lasting", "string", "How long the load acts: short (default), long, for weeks and more, when half the strength is counted because plastic creeps, or often, up to millions of times, when a tenth is counted. Rough rules.", false),
            ("temperature", "number", "How warm the part gets, degrees Celsius. Said in `warmth`: fine, near (less than 15 degrees below the heat at which it bends under load) or soft. The numbers themselves are for room temperature.", false),
            ("detail", "string", "How small the bricks are: coarse, usual (default; worked out again with fine ones when the answer would be in doubt) or fine.", false),
        ]), true),
        t("tolerance_stack", "Add up a chain of sizes with what each can be off by: the gap as drawn, at worst, and for about 997 of 1000 sets of parts (root-sum-square). Sizes that open the gap are above 0, sizes that fill it below 0. Changes nothing.", schema(&[
            ("sizes", "array", "The chain: [{\"name\": \"Housing\", \"size\": 40, \"plus\": 0.2, \"minus\": 0.2}, {\"name\": \"Gear\", \"size\": -20}]. `plus` and `minus` are how much larger and smaller the size itself can come out. Left out, both are what printing usually manages with the nozzle: an estimate.", true),
            ("least", "number", "The smallest gap that is still wanted, mm. Default 0.", false),
            ("nozzle", "number", "Nozzle for the usual limits, mm. Default 0.4, or the printer set in the program.", false),
        ]), true),
        t("export_parts_list", "Write the parts list with its costs as a table for spreadsheets (CSV).", schema(&[
            ("path", "string", "Absolute path ending in .csv.", true),
            ("infill", "number", "Percent of the inside filled. Default 15.", false),
            ("wall", "number", "Total thickness of the outer walls, mm. Default 0.8.", false),
            ("flow", "number", "Plastic laid down per second, mm3. Default 10.", false),
            ("material", "string", "Material of the parts that have none of their own. Default: the one set for the printer.", false),
            ("decimal_comma", "boolean", "Write 4,5 and put semicolons between, as spreadsheets in much of Europe expect. Default false.", false),
            PRICES,
        ]), false),
    ]
}

pub(super) fn choices(tool: &str, field: &str) -> Vec<String> {
    let list = |s: &str| s.split(' ').map(str::to_owned).collect();
    match (tool, field) {
        ("stress_analysis", "load") => list("force pressure weight"),
        ("stress_analysis", "layer_direction") => list("x y z"),
        ("stress_analysis", "lasting") => list("short long often"),
        ("stress_analysis", "detail") => list("coarse usual fine"),
        ("stress_analysis" | "parts_list" | "export_parts_list", "material") => crate::materials::library().iter().map(|m| m.id.clone()).collect(),
        _ => Vec::new(),
    }
}

fn warmth(w: Warmth) -> &'static str {
    match w {
        Warmth::Fine => "fine",
        Warmth::Near => "near",
        Warmth::Soft => "soft",
        Warmth::Unknown => "unknown",
    }
}

impl Session {
    pub(super) fn dispatch_analysis(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "stress_analysis" => self.stress_analysis(args),
            "tolerance_stack" => self.tolerance_stack(args),
            "export_parts_list" => self.export_parts_list(args),
            _ => return None,
        })
    }

    /// Costs beside the weights of a parts list.
    pub(super) fn with_prices(&self, mut list: Value, args: &Value) -> Result<Value> {
        let prices: Prices = arg(args, "prices")?.unwrap_or_default();
        prices.check()?;
        let usual = arg::<String>(args, "material")?.unwrap_or_else(|| self.printer.material.clone());
        prices.add_to(&mut list, &usual);
        Ok(list)
    }

    fn export_parts_list(&mut self, args: &Value) -> Result<Value> {
        let path: std::path::PathBuf = need::<String>(args, "path")?.into();
        if !path.is_absolute() || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
            return Err(bad("`path` must be a full path ending in .csv"));
        }
        let mut rest = args.clone();
        rest.as_object_mut().map(|o| { o.remove("path"); o.remove("decimal_comma") });
        let list = self.dispatch_plain("parts_list", &rest)?;
        export::write_atomic(&path, prices::csv(&list, &prices::HEADS.map(str::to_owned), arg(args, "decimal_comma")?.unwrap_or(false)).as_bytes())?;
        Ok(json!({"path": path, "costs": list["costs"]}))
    }

    fn tolerance_stack(&mut self, args: &Value) -> Result<Value> {
        let nozzle = arg::<f64>(args, "nozzle")?.unwrap_or(self.printer.nozzle);
        let mut rows: Vec<Value> = need(args, "sizes")?;
        for row in &mut rows {
            let usual = stack::printed(nozzle, row["size"].as_f64().ok_or_else(|| bad("every size needs a `size` in mm"))?);
            for side in ["plus", "minus"] {
                if row[side].is_null() {
                    row[side] = json!(usual);
                }
            }
        }
        let links = rows.into_iter().map(|r| serde_json::from_value(r).map_err(|e| bad(e.to_string()))).collect::<Result<Vec<Link>>>()?;
        let s = stack::add_up(&links, arg(args, "least")?.unwrap_or(0.0))?;
        Ok(json!({
            "gap_mm": round(s.gap), "worst_mm": s.worst.map(round), "likely_mm": s.likely.map(round),
            "verdict": match s.verdict { Verdict::Always => "always", Verdict::Mostly => "mostly", Verdict::Often => "often_not", Verdict::Never => "never" },
            "fails_per_1000": s.fails.map(|f| (f * 1000.0).round()),
            "widest": links[s.widest].name, "widest_row": s.widest, "sizes": links,
        }))
    }

    fn stress_analysis(&mut self, args: &Value) -> Result<Value> {
        let part = self.part(need(args, "id")?)?;
        if part.shape.is_line() {
            return Err(bad("this path is only a line: give it a shape first"));
        }
        if part.shape.is_bought() {
            return Err(bad(format!("{} is bought, not printed: its material is not in the library. Ask for a printed part", part.name)));
        }
        let id = arg::<String>(args, "material")?.or_else(|| part.material.clone()).unwrap_or_else(|| self.printer.material.clone());
        let own = crate::materials::require(&id)?;
        let lasting: Lasting = arg(args, "lasting")?.unwrap_or_default();
        let warm = arg::<f64>(args, "temperature")?.unwrap_or(20.0);
        let material = &own.under(lasting);
        let (solid, pose) = (self.solid(part)?, self.doc.pose(part));
        let (mesh, back) = (solid.mesh(), pose.inverse());
        let faces = |name: &str| -> Result<fea::Patch> {
            let points: Vec<[f64; 3]> = arg(args, name)?.unwrap_or_default();
            Ok(fea::patch(&mesh, &points.iter().map(|p| (back.transform_point3(DVec3::from_array(*p)), None)).collect::<Vec<_>>()))
        };
        let (held, pushed) = (faces("held")?, faces("pushed")?);
        let kind = arg::<String>(args, "load")?.unwrap_or_else(|| "force".into());
        if pushed.is_empty() && kind != "weight" {
            return Err(bad("name a point on the face that is pushed, in `pushed`"));
        }
        let load = match kind.as_str() {
            "force" => {
                let way = match arg::<[f64; 3]>(args, "direction")? {
                    Some(d) => back.transform_vector3(DVec3::from_array(d)).try_normalize().ok_or_else(|| bad("`direction` must not be all 0"))?,
                    None => fea::into(&pushed).ok_or_else(|| bad("the pushed faces look every way; give a `direction`"))?,
                };
                Load::Force { on: pushed, newton: way * arg::<f64>(args, "force")?.unwrap_or(50.0) }
            }
            "pressure" => Load::Pressure { on: pushed, mpa: arg(args, "pressure")?.unwrap_or(0.1) },
            "weight" => Load::Weight { down: back.transform_vector3(-DVec3::Z) },
            other => return Err(bad(format!("`{other}` is not a load; use force, pressure or weight"))),
        };
        let usual = PrintSettings::default();
        let settings = PrintSettings {
            walls_mm: arg(args, "walls_mm")?.unwrap_or(usual.walls_mm),
            infill_percent: arg(args, "infill_percent")?.unwrap_or(usual.infill_percent),
            layer_direction: arg::<String>(args, "layer_direction")?.map_or(Ok(usual.layer_direction), |a| parse_axis(&a))?,
        };
        let cells = match arg::<String>(args, "detail")?.as_deref() {
            None | Some("usual") => fea::USUAL_CELLS,
            Some("coarse") => fea::USUAL_CELLS / 8,
            Some("fine") => fea::MOST_CELLS,
            Some(other) => return Err(bad(format!("`{other}` is not a detail; use coarse, usual or fine"))),
        };
        let out = fea::study_surely(&Setup { solid: &solid, material, settings, held, loads: vec![load], cells }, DEFAULT_SAFETY_FACTOR, &Watch { stop: &AtomicBool::new(false), progress: &|_| {} })?;
        let w = &out.weakest;
        let mut warnings = Vec::new();
        if out.at_edges.is_some() {
            warnings.push("The stress right at the edge of a held face is higher. There it depends on how the part is really held, so it is left out of the weakest place.");
        }
        let doubt = out.doubt(DEFAULT_SAFETY_FACTOR);
        match doubt {
            Some(Doubt::Gaps(_)) => warnings.push("Narrow gaps (see gaps_joined_mm) are too small for the bricks, which join both sides: the part is weaker than this says. Use detail = fine, or check one side as a part of its own."),
            Some(Doubt::ThinWall) => warnings.push("A thin wall or arm carries load with too few bricks across it and may be much weaker than this says. Use detail = fine, or beam formulas for a plain arm."),
            Some(Doubt::Coarse) => warnings.push("Smaller bricks would give clearly another answer: do not rely on this one. Use detail = fine."),
            None => {}
        }
        if out.loose > 0 {
            warnings.push("Some pieces of the part (loose_pieces) hang together with nothing that is held. They were left out.");
        }
        if out.across_wall < 2.0 {
            warnings.push("The walls are thinner than two bricks: read the stress as a rough guide, or use detail = fine.");
        }
        if out.grid_error > 0.1 {
            warnings.push("The result still changes with the size of the bricks; use detail = fine.");
        }
        if out.bends_far(&mesh) {
            warnings.push("The part moves so far that the calculation, made for small movements, no longer fits.");
        }
        let advice: Vec<String> = out.advice(&settings, DEFAULT_SAFETY_FACTOR).into_iter().map(|a| match a {
            Advice::TurnLayers => "Turn the part on the printer so that the layers run along the load.".into(),
            Advice::Thicken(by) => format!("Make it about {:.0} % thicker at the weakest place, or round the inner corner there.", (by * 100.0).ceil()),
            Advice::Fill => "Print it with more infill or thicker walls.".into(),
            Advice::Stiffen => "It holds but gives a lot: a rib or a thicker section makes it stiffer.".into(),
            Advice::Lighten(share) => format!("About {:.0} % of the plastic carries next to nothing; that is where the part can be made lighter.", share * 100.0),
        }).collect();
        if own.warmth(warm) == Warmth::Soft {
            warnings.push("At this temperature the material gets soft: it does not hold, whatever the numbers say.");
        }
        let others: Vec<Value> = out.others(own, kind == "weight", lasting, DEFAULT_SAFETY_FACTOR).into_iter().filter(|o| o.material.id != own.id).map(|o| json!({
            "material": o.material.id, "safety_factor": round(o.safety), "largest_movement_mm": round(o.moved), "mass_g": round(o.mass_g), "cost_usd": round(o.cost_usd), "warmth": warmth(o.material.warmth(warm)),
        })).collect();
        Ok(json!({
            "material": material.id, "safety_factor": round(w.safety), "target_safety_factor": DEFAULT_SAFETY_FACTOR,
            "verdict": if w.safety < 1.0 { "fails" } else if w.safety < DEFAULT_SAFETY_FACTOR { "marginal" } else if doubt.is_some() { "unsure" } else { "ok" },
            "gaps_joined_mm": out.bridged.map(round), "gaps_taken_open_mm": out.opened.map(round), "loose_pieces": out.loose,
            "weakest": {"at": r3(pose.transform_point3(w.at).to_array()), "stress_mpa": round(w.stress), "between_layers_mpa": round(w.between_layers), "breaks_between_layers": w.layers},
            "largest_movement_mm": round(out.most_moved), "moves_most_at": r3(pose.transform_point3(out.most_moved_at).to_array()),
            "idle_percent": round(out.idle_share * 100.0), "total_force_n": r3(pose.transform_vector3(out.total_force).to_array()), "mass_g": round(out.mass_g),
            "bricks": out.cells, "brick_mm": r3(out.cell.to_array()), "change_from_coarser_percent": round(out.grid_error * 100.0),
            "lasting": lasting, "strength_counted_percent": round(lasting.share() * 100.0), "warmth": warmth(own.warmth(warm)),
            "other_materials": others, "warnings": warnings, "suggestions": advice,
            "assumed": "Small movements; the same stiffness in every direction; the material's strength across the layers counted apart; held faces do not give at all.",
        }))
    }
}
