//! The part of the command API for clamps around pipes.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, need, round, schema};
use crate::Result;
use crate::clamps::{Clamp, Holds};
use crate::mechanisms::Piece;
use crate::scene::{Home, Id, to_transform};

/// Fixed values of the inputs of this tool, separated by spaces.
pub(super) fn choices(tool: &str, field: &str) -> &'static str {
    match (tool, field) {
        ("add_pipe_clamp", "kind") => "wall pair",
        ("add_pipe_clamp", "screw") => "M1.6 M2 M2.5 M3 M4 M5 M6 M8 M10 M12",
        _ => "",
    }
}

pub(super) fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "add_pipe_clamp",
        description: "Add a clamp for pipes, tubes or round bars: equal halves with a gap between them, which screws close around the pipe. It holds pipes on a wall, or joins two pipes side by side or crossed. Every half prints flat, without supports. What has to be bought is under `buy`.",
        input_schema: schema(&[
            ("pipe", "number", "Measured outside diameter of the pipe, mm.", true),
            ("kind", "string", "wall (default): a base and a cap, held by screws that go through both into the wall. pair: two such pairs back to back, on four bolts with nuts, to join two pipes.", false),
            ("count", "integer", "Wall: pipes side by side, 1 to 8. Default 1.", false),
            ("width", "number", "Wall: length of the clamp along the pipe, mm. Default 16.", false),
            ("pipe_2", "number", "Pair: diameter of the second pipe, mm. Default: the same.", false),
            ("crossed", "boolean", "Pair: the second pipe lies across the first. Default false: side by side.", false),
            ("screw", "string", "Size of the screws. Default M4; its hole also takes a wood screw of that size.", false),
            ("lining", "number", "Thickness of a strip of rubber around the pipe, mm. Default 0.", false),
            ("gap", "number", "Space between the halves for the screws to close, mm. Default 1.", false),
            ("wall", "number", "Least material around the pipe, mm. Default 4.", false),
            ("assembled", "boolean", "true: closed, as it is used. false (default): laid out to print. put_together changes between the two.", false),
            ("position", "vec3", "Where the middle of its underside goes, [x, y, z] in mm. Default [0, 0, 0].", false),
            ("name", "string", "Name shown in the parts list.", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]),
        read_only: false,
    }]
}

/// The clamp that these inputs ask for.
pub fn pipe_clamp(args: &Value) -> Result<Clamp> {
    let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
    let pipe = need(args, "pipe")?;
    let holds = match arg::<String>(args, "kind")?.as_deref() {
        None | Some("wall") => Holds::Row { count: arg(args, "count")?.unwrap_or(1), width: mm("width", 16.0)? },
        Some("pair") => Holds::Second { pipe: mm("pipe_2", pipe)?, crossed: arg(args, "crossed")?.unwrap_or(false) },
        Some(s) => return Err(bad(format!("`{s}` is not a kind of clamp; use wall or pair"))),
    };
    Ok(Clamp { pipe, holds, screw: arg(args, "screw")?.unwrap_or_else(|| "M4".into()), lining: mm("lining", 0.0)?, gap: mm("gap", 1.0)?, wall: mm("wall", 4.0)? })
}

/// Between two halves on the plate.
const APART: f64 = 6.0;

impl Session {
    /// Tools defined in this file; `None` when the name is not one of them.
    pub(super) fn dispatch_clamps(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        (tool == "add_pipe_clamp").then(|| self.add_pipe_clamp(args))
    }

    fn add_pipe_clamp(&mut self, args: &Value) -> Result<Value> {
        let clamp = pipe_clamp(args)?;
        let made = clamp.build()?;
        let name = arg::<String>(args, "name")?.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Pipe clamp".into());
        let (lo, hi) = made.halves[0].solid.bounds();
        let size = hi - lo;
        // Two in a line, and the two for the second pipe beside them.
        let columns = made.halves.len() / 2;
        let pieces = made.halves.iter().enumerate().map(|(i, h)| {
            let at = |n: usize, of: usize, step: f64| (n as f64 - (of - 1) as f64 / 2.0) * (step + APART);
            Piece { pos: [at(i / 2, columns, size.x), at(i % 2, 2, size.y), 0.0], ..Piece::still(&name, h.solid.clone()) }
        }).collect();
        let mut out = self.add_pieces(pieces, args)?;
        let ids: Vec<Id> = out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect();
        let at = glam::DMat4::from_translation(glam::DVec3::from_array(arg::<[f64; 3]>(args, "position")?.unwrap_or_default()));
        let closed = arg::<bool>(args, "assembled")?.unwrap_or(false);
        for (id, half) in ids.iter().zip(&made.halves) {
            let Some(part) = self.doc.part_mut(*id) else { continue };
            part.home = Some(Home { place: to_transform(&(at * half.place)), together: false });
            if closed {
                super::pieces::change(part);
            }
        }
        self.doc.group_parts(&ids, &name);
        out["id"] = out["parts"][0]["id"].clone();
        out["size_mm"] = json!([round(size.x), round(size.y), round(size.z)]);
        out["through_mm"] = json!(round(made.through));
        out["screws"] = json!(made.screws);
        if let Holds::Second { .. } = clamp.holds {
            let (i, long) = (crate::printed::metric(&clamp.screw)?, clamp.bolt(made.through)?);
            out["buy"] = json!([
                {"what": format!("{} x {} screw", i.name, long), "kind": "screw", "diameter": i.diameter, "length": long, "count": made.screws},
                {"what": format!("{} nut", i.name), "kind": "nut", "diameter": i.diameter, "count": made.screws},
                {"what": format!("{} washer", i.name), "kind": "washer", "diameter": i.diameter, "count": 2 * made.screws},
            ]);
        }
        Ok(out)
    }
}
