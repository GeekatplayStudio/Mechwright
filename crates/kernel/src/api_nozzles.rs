//! The part of the command API for hoses: nozzles and adapters, a branch,
//! a quick coupling with magnets, and rings to find the gap that fits.

use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, round, schema};
use crate::Result;
use crate::bought::{Bought, Kind};
use crate::mechanisms::Piece;
use crate::mesh::Solid;
use crate::nozzles::barbs::{Barb, End, THREADS};
use crate::nozzles::{self, Branch, Coupling, Hold, Made, Mouth, Nozzle, Side};

const AT: [Field; 3] = [
    ("position", "vec3", "Where the middle of its underside goes, [x, y, z] in mm. Default [0, 0, 0].", false),
    ("name", "string", "Name shown in the parts list.", false),
    ("color", "string", "Display colour as #rrggbb.", false),
];
const CUFF: Field = ("cuff", "number", "How far the part and the hose go into each other, mm. Default 30.", false);
const WALL: Field = ("wall", "number", "Thickness of the wall, the same everywhere, mm. Default 2.", false);
const GAP: Field = ("clearance", "number", "Space around the hose, mm per side. Default 0.2. add_hose_test finds the one that fits.", false);
const SIDE: &str = "over (default): the part goes over the hose, so its outside is measured. into: the part goes into the hose, so its inside is measured.";

/// Fixed values of the inputs of these tools, separated by spaces.
pub(super) fn choices(tool: &str, field: &str) -> &'static str {
    match (tool, field) {
        ("add_nozzle" | "add_hose_branch" | "add_hose_coupling" | "add_hose_test", "side") => "over into",
        ("add_hose_branch", "out_side") | ("add_hose_coupling", "side_2") => "over into",
        ("add_nozzle", "mouth") => "round oval slot over into",
        ("add_nozzle", "hold") => "plain taper screw",
        ("add_hose_branch" | "add_hose_coupling", "hold") => "plain taper",
        ("add_hose_barb", "end") => "barb branch thread plug",
        ("add_hose_barb", "thread") => "g1/8 g1/4 g3/8 g1/2 g3/4 g1 ght",
        _ => "",
    }
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, own: &[Field]| {
        let mut all = own.to_vec();
        all.extend_from_slice(&AT);
        ToolSpec { name, description, input_schema: schema(&all), read_only: false }
    };
    vec![
        t("add_nozzle", "Add a nozzle or an adapter for a round hose: a cuff that fits a measured hose, and a smooth way with an even wall to another mouth or to a second hose. It stands on the end that takes the hose. The answer gives the areas the air goes through, and says whether it needs supports.", &[
            ("hose", "number", "Measured diameter of the hose, mm: outside for `side` over, inside for into.", true),
            ("side", "string", SIDE, false),
            ("mouth", "string", "round (default), oval, slot (a flat one with round corners), or a second hose: over goes over it, into goes into it.", false),
            ("width", "number", "Inside width of the mouth, or its diameter; for a second hose its measured diameter, mm. Default 20.", false),
            ("height", "number", "Oval and slot: inside height of the mouth, mm. Default 8.", false),
            ("bend", "number", "How far the mouth leans, degrees, 0 to 90. Default 0. More than about 30 usually needs supports; the answer says so.", false),
            CUFF,
            ("length", "number", "Length of the way from the hose to the mouth, mm. Default: the shortest that prints well.", false),
            ("hold", "string", "How it stays on: plain (default), taper (leans by one degree, so that it jams), or screw (a hole for an M3 screw that cuts its own thread; only for `side` over).", false),
            WALL,
            GAP,
        ]),
        t("add_hose_branch", "Add a branch that joins one hose to two. It stands on the single end and prints without supports.", &[
            ("hose", "number", "Measured diameter of the single hose, mm.", true),
            ("side", "string", SIDE, false),
            ("out", "number", "Measured diameter of the hoses at the two ends, mm. Default: the same as `hose`.", false),
            ("out_2", "number", "Another diameter for the second of them, mm.", false),
            ("out_side", "string", "The same choice for the two ends. Default: as `side`.", false),
            ("angle", "number", "Between the two ends, degrees, 30 to 70. Default 45.", false),
            CUFF,
            ("hold", "string", "plain (default) or taper (leans by one degree, so that it jams).", false),
            WALL,
            GAP,
        ]),
        t("add_hose_coupling", "Add a quick coupling for hoses: two halves that disc magnets pull together, with a ring on one that goes into the other. Each half stands on its cuff and prints without supports. The magnets of the two halves must face each other with opposite poles. What has to be bought is under `buy`.", &[
            ("hose", "number", "Measured diameter of the first hose, mm.", true),
            ("side", "string", SIDE, false),
            ("hose_2", "number", "Diameter of the second hose, mm. Default: the same.", false),
            ("side_2", "string", "The same choice for the second hose. Default: as `side`.", false),
            ("magnet", "number", "Diameter of the disc magnets, mm. Default 6.", false),
            ("magnet_height", "number", "Thickness of the disc magnets, mm. Default 3.", false),
            ("magnets", "integer", "Magnets in each half. Default 6.", false),
            CUFF,
            ("hold", "string", "plain (default) or taper (leans by one degree, so that it jams).", false),
            WALL,
            GAP,
        ]),
        t("add_hose_barb", "Add a barbed fitting for a soft hose (silicone, PVC, garden hose): ridges that the hose is pushed over and that keep it from coming off. The other end is a second barb, two of them, a pipe thread or a closed end. It stands on the end with the barbs. Not tested under pressure.", &[
            ("hose", "number", "Measured inside diameter of the hose, mm.", true),
            ("end", "string", "What is at the other end: barb (default) for a second hose, branch for two more hoses, thread for a pipe thread outside with a hexagon for a spanner, or plug to close the hose.", false),
            ("hose_2", "number", "Barb and branch: inside diameter of the second hose, mm. Default: the same.", false),
            ("hose_3", "number", "Branch: inside diameter of the third hose, mm. Default: as `hose_2`.", false),
            ("bend", "number", "Barb: how far the second end leans, degrees, 0 to 90. Default 0. More than about 30 usually needs supports; the answer says so.", false),
            ("angle", "number", "Branch: between the two ends, degrees, 30 to 70. Default 45.", false),
            ("thread", "string", "Thread: g1/8, g1/4, g3/8, g1/2 (default), g3/4 or g1 for a straight pipe thread (ISO 228), or ght for the American garden hose thread. It seals with a flat washer, not in the thread.", false),
            ("barbs", "integer", "Ridges on each end, 2 to 6. Default 3.", false),
            ("grip", "number", "How far each ridge stands out over the inside of the hose, mm per side, 0.3 to 3. Default: by the hose, 0.5 to 1.5. More holds better and is harder to push on.", false),
            ("wall", "number", "Thickness of the wall inside the hose, mm. Default 1.6.", false),
        ]),
        t("add_hose_test", "Add six short rings to try on a hose before a nozzle is printed. They have 0 to 0.5 mm of space per side, and one notch more for each 0.1 mm. The one that fits best gives the `clearance` for the other tools.", &[
            ("hose", "number", "Measured diameter of the hose, mm.", true),
            ("side", "string", SIDE, false),
            WALL,
        ]),
    ]
}

/// How the hose and the part go together.
pub fn hose_side(args: &Value, name: &str, usual: Side) -> Result<Side> {
    match arg::<String>(args, name)?.as_deref() {
        None => Ok(usual),
        Some("over") => Ok(Side::Over),
        Some("into") => Ok(Side::Into),
        Some(s) => Err(bad(format!("`{name}` cannot be `{s}`; use over or into"))),
    }
}

fn hold(args: &Value) -> Result<Hold> {
    match arg::<String>(args, "hold")?.as_deref() {
        None | Some("plain") => Ok(Hold::Plain),
        Some("taper") => Ok(Hold::Taper),
        Some("screw") => Ok(Hold::Screw),
        Some(s) => Err(bad(format!("`{s}` does not hold a hose here; use plain, taper or screw"))),
    }
}

fn taper(args: &Value) -> Result<bool> {
    match hold(args)? {
        Hold::Screw => Err(bad("only add_nozzle can have a screw; use plain or taper")),
        h => Ok(h == Hold::Taper),
    }
}

/// The nozzle that these inputs ask for.
pub fn nozzle(args: &Value) -> Result<Nozzle> {
    let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
    let (width, height) = (mm("width", 20.0)?, mm("height", 8.0)?);
    let mouth = match arg::<String>(args, "mouth")?.as_deref() {
        None | Some("round") => Mouth::Round(width),
        Some("oval") => Mouth::Oval(width, height),
        Some("slot") => Mouth::Slot(width, height),
        Some("over") => Mouth::Hose(Side::Over, width),
        Some("into") => Mouth::Hose(Side::Into, width),
        Some(s) => return Err(bad(format!("`{s}` is not a mouth; use round, oval, slot, over or into"))),
    };
    Ok(Nozzle {
        hose: need(args, "hose")?,
        side: hose_side(args, "side", Side::Over)?,
        mouth,
        bend: mm("bend", 0.0)?,
        cuff: mm("cuff", 30.0)?,
        length: arg(args, "length")?,
        hold: hold(args)?,
        wall: mm("wall", 2.0)?,
        gap: mm("clearance", 0.2)?,
        barbs: None,
    })
}

/// The branch that these inputs ask for.
pub fn hose_branch(args: &Value) -> Result<Branch> {
    let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
    let hose = need(args, "hose")?;
    let side = hose_side(args, "side", Side::Over)?;
    let out = mm("out", hose)?;
    Ok(Branch {
        hose,
        side,
        out: [out, mm("out_2", out)?],
        out_side: hose_side(args, "out_side", side)?,
        angle: mm("angle", 45.0)?,
        cuff: mm("cuff", 30.0)?,
        taper: taper(args)?,
        wall: mm("wall", 2.0)?,
        gap: mm("clearance", 0.2)?,
        barbs: None,
    })
}

/// The barbed fitting that these inputs ask for.
pub fn hose_barb(args: &Value) -> Result<Barb> {
    let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
    let hose = need(args, "hose")?;
    let second = mm("hose_2", hose)?;
    let end = match arg::<String>(args, "end")?.as_deref() {
        None | Some("barb") => End::Barb { hose: second, bend: mm("bend", 0.0)? },
        Some("branch") => End::Branch { hoses: [second, mm("hose_3", second)?], angle: mm("angle", 45.0)? },
        Some("thread") => {
            let name = arg::<String>(args, "thread")?.unwrap_or_else(|| "g1/2".into());
            End::Thread(THREADS.iter().find(|t| t.name.eq_ignore_ascii_case(name.trim())).ok_or_else(|| bad(format!("`{name}` is not a pipe thread here; use g1/8, g1/4, g3/8, g1/2, g3/4, g1 or ght")))?)
        }
        Some("plug") => End::Plug,
        Some(s) => return Err(bad(format!("`end` cannot be `{s}`; use barb, branch, thread or plug"))),
    };
    Ok(Barb { hose, end, count: arg(args, "barbs")?.unwrap_or(3), grip: arg(args, "grip")?, wall: mm("wall", 1.6)? })
}

/// The coupling that these inputs ask for.
pub fn hose_coupling(args: &Value) -> Result<Coupling> {
    let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
    let hose = need(args, "hose")?;
    let side = hose_side(args, "side", Side::Over)?;
    Ok(Coupling {
        hoses: [hose, mm("hose_2", hose)?],
        sides: [side, hose_side(args, "side_2", side)?],
        cuff: mm("cuff", 30.0)?,
        taper: taper(args)?,
        magnet: [mm("magnet", 6.0)?, mm("magnet_height", 3.0)?],
        count: arg(args, "magnets")?.unwrap_or(6),
        wall: mm("wall", 2.0)?,
        gap: mm("clearance", 0.2)?,
    })
}

fn piece(name: &str, solid: Solid, pos: [f64; 3]) -> Piece {
    Piece { name: name.into(), solid, pos, turn_deg: 0.0, joint: None, ratio: None, curve: Vec::new(), parent: None }
}

/// What the air goes through.
fn flow(out: &mut Value, made: &Made, long: Option<f64>) {
    let whole = made.mouths.iter().sum::<f64>();
    out["bore_mm"] = json!(round(made.way));
    out["hose_area_mm2"] = json!(round(made.way_area));
    out["mouth_area_mm2"] = json!(round(whole));
    out["mouth_percent_of_hose"] = json!((whole / made.way_area * 100.0).round());
    out["narrowest_area_mm2"] = json!(round(whole.min(made.way_area)));
    out["needs_supports"] = json!(made.supports);
    if let Some(long) = long {
        out["length_mm"] = json!(round(long));
    }
}

impl Session {
    /// Add pieces with the given name on the first, and say their sizes.
    fn add_for_hose(&mut self, mut pieces: Vec<Piece>, args: &Value) -> Result<Value> {
        if let Some(name) = arg::<String>(args, "name")?.filter(|n| !n.trim().is_empty()) {
            pieces[0].name = name;
        }
        let (lo, hi) = pieces[0].solid.bounds();
        let mut out = self.add_pieces(pieces, args)?;
        out["id"] = out["parts"][0]["id"].clone();
        out["size_mm"] = json!([round(hi.x - lo.x), round(hi.y - lo.y), round(hi.z - lo.z)]);
        let ids: Vec<crate::scene::Id> = out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect();
        if ids.len() > 1 {
            let name = self.part(ids[0])?.name.clone();
            self.doc.group_parts(&ids, &name);
        }
        Ok(out)
    }

    /// Tools defined in this file; `None` when the name is not one of them.
    pub(super) fn dispatch_hoses(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "add_nozzle" => (|| {
                let n = nozzle(args)?;
                let made = n.build()?;
                let mut out = self.add_for_hose(vec![piece("Nozzle", made.solid.clone(), [0.0; 3])], args)?;
                flow(&mut out, &made, Some(n.long()));
                if let (Some(wall), Some(id)) = (n.screw_wall(), out["id"].as_u64()) {
                    out["buy"] = self.put_in(&[(id, crate::bought::pressing(3.0, wall))]);
                }
                Ok(out)
            })(),
            "add_hose_branch" => (|| {
                let made = hose_branch(args)?.build()?;
                let mut out = self.add_for_hose(vec![piece("Hose branch", made.solid.clone(), [0.0; 3])], args)?;
                flow(&mut out, &made, None);
                Ok(out)
            })(),
            "add_hose_coupling" => (|| {
                let c = hose_coupling(args)?;
                let [a, b] = c.build()?.halves;
                let x = a.solid.bounds().1.x - b.solid.bounds().0.x + 6.0;
                let narrow = a.way_area.min(b.way_area);
                let mut out = self.add_for_hose(vec![piece("Coupling, half with the ring", a.solid, [0.0; 3]), piece("Coupling, other half", b.solid, [x, 0.0, 0.0])], args)?;
                out["narrowest_area_mm2"] = json!(round(narrow));
                let each = Bought::new(Kind::Magnet, c.magnet[0], c.magnet[1], c.count as usize);
                let halves: Vec<_> = out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).map(|id| (id, each)).collect();
                out["buy"] = self.put_in(&halves);
                Ok(out)
            })(),
            "add_hose_barb" => (|| {
                let b = hose_barb(args)?;
                let made = b.build()?;
                let mut out = self.add_for_hose(vec![piece("Barbed fitting", made.solid.clone(), [0.0; 3])], args)?;
                out["needs_supports"] = json!(made.supports);
                out["ridge_mm"] = json!(round(b.ridge()));
                if b.end != End::Plug {
                    let narrow = made.mouths.iter().fold(made.way_area, |m, a| m.min(*a));
                    out["narrowest_mm"] = json!(round((narrow / std::f64::consts::PI).sqrt() * 2.0));
                    out["narrowest_percent_of_hose"] = json!((narrow / (std::f64::consts::PI * b.hose * b.hose / 4.0) * 100.0).round());
                }
                if let End::Thread(t) = b.end {
                    out["thread_mm"] = json!(round(t.diameter));
                    out["spanner_mm"] = json!(round(b.spanner(t)));
                }
                Ok(out)
            })(),
            "add_hose_test" => (|| {
                let rings = nozzles::rings(need(args, "hose")?, hose_side(args, "side", Side::Over)?, arg(args, "wall")?.unwrap_or(2.0))?;
                let (lo, hi) = rings[0].bounds();
                let step = (hi.x - lo.x).max(rings[5].bounds().1.x * 2.0) + 4.0;
                let pieces = rings.into_iter().enumerate().map(|(i, ring)| piece(&format!("Test ring {}", i + 1), ring, [step * (i % 3) as f64, -step * (i / 3) as f64, 0.0])).collect();
                let mut out = self.add_for_hose(pieces, args)?;
                out["rings"] = nozzles::RINGS.iter().enumerate().map(|(i, gap)| json!({"notches": i + 1, "clearance": gap})).collect();
                Ok(out)
            })(),
            _ => return None,
        })
    }
}
