//! The part of the command API that makes trays from photos.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use manifold_rust::cross_section::CrossSection;
use manifold_rust::linalg::Vec2;
use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, need, round, schema};
use crate::Result;
use crate::drives::pull;
use crate::mechanisms::Piece;
use crate::mesh::Solid;
use crate::scene::Id;
use crate::trace::{Ask, Photo, SHEETS, Traced, trace};
use crate::traced_tray::{Tray, around};

/// Fixed values of the inputs of this tool, separated by spaces.
pub(super) fn choices(tool: &str, field: &str) -> &'static str {
    match (tool, field) {
        ("add_traced_tray", "sheet") => "a4 letter a3 tabloid",
        ("add_traced_tray", "make") => "tray outlines",
        _ => "",
    }
}

pub(super) fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "add_traced_tray",
        description: "Make a tray whose pockets have the outlines of tools, traced from a photo of them on a sheet of white paper. The sheet gives the scale, so all four of its corners must be in the photo, on a darker table, and the tools must lie inside it without touching its edges. Take the photo from straight above and from as far away as possible: a thick tool seen from near looks larger than it is. Gives the outlines found, with their sizes, and the corners of the sheet, to check them; `corners`, `sensitivity` and `leave_out` put right what was found wrongly.",
        input_schema: schema(&[
            ("photo", "string", "Path of the photo: JPEG, PNG or WebP.", true),
            ("sheet", "string", "The sheet of paper the tools lie on: a4 (default), letter, a3 or tabloid.", false),
            ("corners", "points", "The four corners of the sheet in the photo, each [x, y] in parts of its width and height from the top left, 0 to 1. Default: they are found.", false),
            ("sensitivity", "number", "0 to 100: higher finds tools that differ less from the paper, and more shadow with them. Default 50.", false),
            ("leave_out", "points", "Places in the photo, as in `corners`: the thing that lies there gets no pocket.", false),
            ("clearance", "number", "Room around each tool, mm. Default 0.8.", false),
            ("make", "string", "tray (default), or outlines: a loose piece in the shape of each pocket, to cut out of any other part.", false),
            ("pocket_depth", "number", "Depth of the pockets, mm. Default 12.", false),
            ("floor", "number", "Thickness under the pockets, mm. Default 1.6.", false),
            ("border", "number", "From the pockets to the outside of the tray, at least, mm. Default 6.", false),
            ("finger", "number", "Width of the places for fingers on both sides of each pocket, mm; 0 for none. Default 18.", false),
            ("radius", "number", "Rounding of the corners of the tray, mm. Default 4.", false),
            ("width", "number", "Outside width of the tray, mm. Default: what the pockets need.", false),
            ("depth", "number", "Outside depth of the tray, mm. Default: what the pockets need.", false),
            ("position", "vec3", "Where the middle of its underside goes, [x, y, z] in mm. Default [0, 0, 0].", false),
            ("name", "string", "Name shown in the parts list.", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]),
        read_only: false,
    }]
}

/// The last photo that was traced, how, and what was found: the tray is made
/// again with every other number that is changed.
static LAST: Mutex<Option<(Arc<Photo>, Ask, Traced)>> = Mutex::new(None);

/// What these inputs find in the photo.
fn found(args: &Value) -> Result<Traced> {
    let path: String = need(args, "photo")?;
    let photo = Photo::open(&PathBuf::from(path))?;
    let sheet = arg::<String>(args, "sheet")?.unwrap_or_else(|| "a4".into());
    let sheet = SHEETS.iter().find(|s| s.0 == sheet).map(|s| s.1).ok_or_else(|| bad(format!("`{sheet}` is not a known sheet; use a4, letter, a3 or tabloid")))?;
    let corners = match arg::<Vec<[f64; 2]>>(args, "corners")? {
        None => None,
        Some(c) => Some(<[[f64; 2]; 4]>::try_from(c).map_err(|_| bad("`corners` needs four places"))?),
    };
    let ask = Ask { sheet, corners, sensitivity: arg(args, "sensitivity")?.unwrap_or(50.0), room: arg(args, "clearance")?.unwrap_or(0.8), leave_out: arg(args, "leave_out")?.unwrap_or_default() };
    let last = LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some((_, _, traced)) = last.filter(|l| Arc::ptr_eq(&l.0, &photo) && l.1 == ask) {
        return Ok(traced);
    }
    let traced = trace(&photo, &ask)?;
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((photo, ask, traced.clone()));
    Ok(traced)
}

impl Session {
    /// Tools defined in this file; `None` when the name is not one of them.
    pub(super) fn dispatch_traced(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        (tool == "add_traced_tray").then(|| self.add_traced_tray(args))
    }

    fn add_traced_tray(&mut self, args: &Value) -> Result<Value> {
        let traced = found(args)?;
        if traced.outlines.is_empty() {
            return Err(bad("nothing was found on the sheet: raise `sensitivity`, or take the photo in even light"));
        }
        let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
        let tray = Tray { width: arg(args, "width")?, depth: arg(args, "depth")?, pocket: mm("pocket_depth", 12.0)?, floor: mm("floor", 1.6)?, border: mm("border", 6.0)?, radius: mm("radius", 4.0)?, finger: mm("finger", 18.0)? };
        let name = arg::<String>(args, "name")?.filter(|n| !n.trim().is_empty());
        let outlines: Vec<Vec<[f64; 2]>> = traced.outlines.iter().map(|o| o.points.clone()).collect();
        let loose = match arg::<String>(args, "make")?.as_deref() {
            None | Some("tray") => false,
            Some("outlines") => true,
            Some(s) => return Err(bad(format!("`{s}` cannot be made; use tray or outlines"))),
        };
        let mut out = if loose {
            if !(1.0..=100.0).contains(&tray.pocket) {
                return Err(bad("`pocket_depth` is 1 to 100 mm"));
            }
            let (lo, hi) = around(&outlines);
            let middle = (lo + hi) / 2.0;
            let name = name.unwrap_or_else(|| "Outline".into());
            let mut pieces = Vec::new();
            for (i, o) in outlines.iter().enumerate() {
                let (lo, hi) = around(std::slice::from_ref(o));
                let own = (lo + hi) / 2.0;
                let line = o.iter().map(|p| Vec2::new(p[0] - own.x, p[1] - own.y)).collect();
                let solid = Solid::checked(pull(&CrossSection::new(vec![line]), 0.0, tray.pocket))?;
                pieces.push(Piece { pos: [own.x - middle.x, own.y - middle.y, 0.0], ..Piece::still(&format!("{name} {}", i + 1), solid) });
            }
            let out = self.add_pieces(pieces, args)?;
            let ids: Vec<Id> = out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect();
            self.doc.group_parts(&ids, &name);
            out
        } else {
            let made = tray.build(&outlines)?;
            let mut out = self.add_pieces(vec![Piece::still(&name.unwrap_or_else(|| "Tool tray".into()), made.solid)], args)?;
            out["size_mm"] = json!(made.size.map(round));
            out
        };
        out["id"] = out["parts"][0]["id"].clone();
        let fine = |p: &[f64; 2]| p.map(|v| (v * 1e4).round() / 1e4);
        out["sheet_mm"] = json!(traced.sheet);
        out["corners"] = json!(traced.corners.iter().map(fine).collect::<Vec<_>>());
        out["pixels_per_mm"] = json!(round(traced.pixels_per_mm));
        out["outlines"] = traced.outlines.iter().enumerate().map(|(i, o)| json!({
            "number": i + 1, "size_mm": o.size.map(|v| (v * 10.0).round() / 10.0), "cut_off": o.cut_off,
            "on_photo": o.on_photo.iter().map(fine).collect::<Vec<_>>(),
        })).collect();
        Ok(out)
    }
}
