//! The part of the command API that fills drawers.

use serde_json::{Value, json};

use super::{Field, Id, Session, ToolSpec, arg, bad, need, round, schema};
use crate::Result;
use crate::drawers::{Base, Bins, Layout, Placed, bins};
use crate::mechanisms::Piece;

const PRINTER: Field = ("printer", "vec3", "Room of the printer, [x, y, z] in mm. 3 mm at the edges are kept free. Default [220, 220, 220].", false);
const ASSEMBLED: Field = ("assembled", "boolean", "true (default): they stand as in the drawer. false: laid out to print. put_together changes between the two.", false);
const AT: [Field; 3] = [
    ("position", "vec3", "Where the middle of the drawer's floor goes, [x, y, z] in mm. Default [0, 0, 0].", false),
    ("name", "string", "Name of the group in the parts list.", false),
    ("color", "string", "Display colour as #rrggbb.", false),
];

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, own: &[Field]| {
        let mut all = own.to_vec();
        all.extend_from_slice(&AT);
        ToolSpec { name, description, input_schema: schema(&all), read_only: false }
    };
    vec![
        t("add_drawer_bins", "Fill a drawer with loose bins that touch each other from edge to edge: equal ones in columns and rows, or bins of your own sizes. Each is a part of its own, numbered, in one group. `too_large` names the bins that the printer has no room for.", &[
            ("width", "number", "Inside width of the drawer, mm.", true),
            ("depth", "number", "Inside depth of the drawer, front to back, mm.", true),
            ("height", "number", "Height of the bins, mm. Leave a few millimetres to the top of the drawer. Default 50.", false),
            ("columns", "integer", "Bins side by side. Default 3.", false),
            ("rows", "integer", "Bins one behind the other. Default 2.", false),
            ("bins", "rects", "Your own bins in place of columns and rows, each [x, y, width, depth] in mm from the front left corner of the drawer. They must not overlap; at least 20 mm wide. Places without a bin stay empty.", false),
            ("gap", "number", "Left free around each bin, mm. Default 0.4.", false),
            ("wall", "number", "Thickness of walls and floor, mm. Default 1.6.", false),
            ("radius", "number", "Rounding of the corners, mm. Default 4.", false),
            ("scoop", "boolean", "A slope inside the front of each bin, to sweep small things out. Default false.", false),
            ("label", "boolean", "A tab at the back of each bin for a label. Default false.", false),
            PRINTER, ASSEMBLED,
        ]),
        t("add_drawer_base", "Fill the floor of a drawer with a Gridfinity base from edge to edge: as many cells of 42 mm as there is room for, plain strips for what is left over, cut into plates that the printer has room for. Gridfinity is a design by Zack Freedman, MIT licence.", &[
            ("width", "number", "Inside width of the drawer, mm.", true),
            ("depth", "number", "Inside depth of the drawer, front to back, mm.", true),
            ("strips", "boolean", "Fill what is left over at the edges. Default true.", false),
            ("middle", "boolean", "The cells stand in the middle, with strips all round. false: at the front left, with strips at the right and the back. Default true.", false),
            ("gap", "number", "Left free to each side of the drawer, mm. Default 0.5.", false),
            ("magnets", "boolean", "A floor with holes for magnets of 6 x 2 mm. Default false.", false),
            PRINTER, ASSEMBLED,
        ]),
    ]
}

/// The bins that these inputs ask for.
pub fn layout(args: &Value) -> Result<Layout> {
    let (width, depth) = (need(args, "width")?, need(args, "depth")?);
    let many = |name: &str, usual: u32| -> Result<u32> {
        let n = arg::<u32>(args, name)?.unwrap_or(usual);
        if (1..=20).contains(&n) { Ok(n) } else { Err(bad(format!("`{name}` is 1 to 20"))) }
    };
    let (columns, rows) = (many("columns", 3)?, many("rows", 2)?);
    Ok(match arg::<Vec<[f64; 4]>>(args, "bins")? {
        Some(bins) if !bins.is_empty() => Layout { width, depth, bins },
        _ => {
            for (name, all, n) in [("columns", width, columns), ("rows", depth, rows)] {
                let most = (all / crate::drawers::LEAST).floor();
                if f64::from(n) > most {
                    return Err(bad(format!("`{name}` is at most {most} here: bins are at least {} mm wide", crate::drawers::LEAST)));
                }
            }
            Layout::even(width, depth, columns, rows)
        }
    })
}

fn printer(args: &Value) -> Result<[f64; 3]> {
    let [x, y, z] = arg::<[f64; 3]>(args, "printer")?.unwrap_or([220.0; 3]);
    Ok([x - 6.0, y - 6.0, z - 3.0])
}

impl Session {
    pub(super) fn dispatch_drawer(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "add_drawer_bins" => self.add_drawer_bins(args),
            "add_drawer_base" => self.add_drawer_base(args),
            _ => return None,
        })
    }

    /// Add the pieces of a drawer as one group and lay them out.
    fn add_drawer(&mut self, made: Vec<Placed>, each: &str, group: &str, args: &Value) -> Result<(Vec<Id>, Value)> {
        let pieces = made.into_iter().enumerate().map(|(i, p)| Piece { pos: [p.at[0], p.at[1], 0.0], ..Piece::still(&format!("{each} {}", i + 1), p.solid) }).collect();
        let out = self.add_pieces(pieces, args)?;
        let ids: Vec<Id> = out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect();
        let name = arg::<String>(args, "name")?.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| group.into());
        self.doc.group_parts(&ids, &name);
        let [wide, deep, _] = printer(args)?;
        self.lay_to_print(&ids, &vec![None; ids.len()], [wide, deep], arg::<bool>(args, "assembled")?.unwrap_or(true))?;
        Ok((ids, out))
    }

    fn add_drawer_bins(&mut self, args: &Value) -> Result<Value> {
        let on = |name: &str| arg::<bool>(args, name).map(|v| v.unwrap_or(false));
        let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
        let of = Bins { height: mm("height", 50.0)?, wall: mm("wall", 1.6)?, radius: mm("radius", 4.0)?, gap: mm("gap", 0.4)?, scoop: on("scoop")?, label: on("label")? };
        let room = printer(args)?;
        let made = bins(&layout(args)?, &of)?;
        let about: Vec<_> = made.iter().map(|p| (p.size, p.inside)).collect();
        let (ids, mut out) = self.add_drawer(made, "Bin", "Drawer bins", args)?;
        let fits = |s: [f64; 2]| (s[0] <= room[0] && s[1] <= room[1] || s[1] <= room[0] && s[0] <= room[1]) && of.height <= room[2];
        let mut kinds: Vec<[f64; 2]> = Vec::new();
        for (s, _) in &about {
            if !kinds.iter().any(|k| (k[0] - s[0]).abs() < 0.02 && (k[1] - s[1]).abs() < 0.02) {
                kinds.push(*s);
            }
        }
        out["bins"] = ids.iter().zip(&about).enumerate().map(|(i, (id, (s, inside)))| json!({"id": id, "number": i + 1, "size_mm": [round(s[0]), round(s[1]), round(of.height)], "inside_mm": inside.map(round)})).collect();
        out["sizes"] = json!(kinds.len());
        out["too_large"] = about.iter().enumerate().filter(|(_, (s, _))| !fits(*s)).map(|(i, _)| i + 1).collect();
        Ok(out)
    }

    fn add_drawer_base(&mut self, args: &Value) -> Result<Value> {
        let on = |name: &str, usual: bool| arg::<bool>(args, name).map(|v| v.unwrap_or(usual));
        let room = printer(args)?;
        let base = Base {
            width: need(args, "width")?, depth: need(args, "depth")?, gap: arg(args, "gap")?.unwrap_or(0.5),
            magnets: on("magnets", false)?, strips: on("strips", true)?, middle: on("middle", true)?, room: [room[0], room[1]],
        };
        let floor = base.build()?;
        let sizes: Vec<_> = floor.plates.iter().map(|p| p.size.map(round)).collect();
        let (_, mut out) = self.add_drawer(floor.plates, "Plate", "Drawer base", args)?;
        out["cells"] = json!(floor.cells);
        out["strips_mm"] = json!(floor.strips.map(round));
        out["plates_mm"] = json!(sizes);
        Ok(out)
    }
}
