//! The part of the command API for storage: containers, holders, light
//! channels, storage grids, and the list of proven designs.

use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, round, schema};
use crate::cases::{Case, Latch};
use crate::containers::{Container, Lid, Mount, Outline};
use crate::grids::{self, Bin};
use crate::holders::{self, Holder};
use crate::mechanisms::Piece;
use crate::mesh::Solid;
use crate::{Result, examples};

const AT: [Field; 3] = [
    ("position", "vec3", "Where the middle of its underside goes, [x, y, z] in mm. Default [0, 0, 0].", false),
    ("name", "string", "Name shown in the parts list.", false),
    ("color", "string", "Display colour as #rrggbb.", false),
];
const MOUNT: Field = ("mount", "string", "How it is held: none (default), screws (two countersunk holes), keyhole (hangs on screw heads), or opengrid (Multiconnect slots 28 mm apart; they slide onto the snaps of add_grid_snap).", false);

fn placed(own: &[Field]) -> Value {
    let mut all = own.to_vec();
    all.extend_from_slice(&AT);
    schema(&all)
}

/// Fixed values of the inputs of these tools, separated by spaces.
pub(super) fn choices(tool: &str, field: &str) -> &'static str {
    match (tool, field) {
        ("add_container", "shape") => "rectangle round hexagon",
        ("add_container", "lid") => "none cap screw slide",
        ("add_container" | "add_holder", "mount") => "none screws keyhole opengrid",
        ("add_case", "latch") => "none snap toggle magnets",
        ("add_case", "pins") => "printed metal",
        ("add_holder", "kind") => "hook pegs rack pockets ring cradle housing spool",
        ("add_holder", "pocket") => "round hex",
        ("add_holder", "cell") => "aa aaa c d 18650",
        ("add_light_channel", "kind") => "flat corner",
        ("add_grid_board", "system") => "opengrid opengrid_lite gridfinity",
        ("list_examples", "proof") => "others maker",
        _ => "",
    }
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("add_container", "Add a container to print: a tray, bin, jar or box, with compartments, a lid, and a back that hangs on a wall. The lid lies beside it as it prints.", placed(&[
            ("shape", "string", "rectangle (default), round or hexagon.", false),
            ("width", "number", "Outside width; the diameter of a round one, flat to flat of a hexagon, mm. Default 80.", false),
            ("depth", "number", "Rectangle: outside depth without a wall mount, mm. Default 60.", false),
            ("height", "number", "Outside height without the lid, mm. Default 40.", false),
            ("wall", "number", "Thickness of walls and floor, mm. Default 1.6.", false),
            ("radius", "number", "Rectangle: rounding of the corners, mm. Default 3, or what a narrow one has room for.", false),
            ("lid", "string", "none (default), cap (a rim inside the walls), screw (round ones) or slide (rectangular ones).", false),
            ("columns", "integer", "Compartments side by side; slices of a round one. Default 1.", false),
            ("rows", "integer", "Rectangle: compartments one behind the other. Default 1.", false),
            ("stack", "boolean", "A foot that stands in the top of the same container below. Default false.", false),
            ("scoop", "boolean", "Rectangle: a slope inside the front, to sweep small things out. Default false.", false),
            ("label", "boolean", "Rectangle: a tab at the back for a label. Default false.", false),
            ("front", "number", "Rectangle: height of a lowered front, mm; 0 for a full one. Default 0.", false),
            MOUNT,
            ("clearance", "number", "Space around the lid or the foot, mm per side. Default 0.2.", false),
        ]), false),
        t("add_case", "Add a case that closes: a box and a lid with a rim that fits into the box, a hinge, latches or magnets, and if wanted a seal, holes for a padlock, a folding handle and walls that lift out. Every piece is separate and prints without supports. They are laid out as they print; with `assembled` the case stands closed, and the lid, latches and handle move on joints. What has to be bought is under `buy`.", placed(&[
            ("width", "number", "Outside of the walls, mm. The rim, hinge, latches and handle stand out further. Default 160.", false),
            ("depth", "number", "Outside of the walls, mm. Default 110.", false),
            ("height", "number", "Of the closed case with its lid, mm. Default 70.", false),
            ("lid_height", "number", "How much of the height is the lid, mm. Default 20.", false),
            ("wall", "number", "Thickness of walls, floor and top, mm. Default 2.4.", false),
            ("radius", "number", "Rounding of the corners, mm. Default 8, less on a small case.", false),
            ("hinge", "boolean", "Hinged at the back. Without it the lid lifts off. Default true.", false),
            ("latch", "string", "toggle (default; a lever pulls the lid shut and stays past its dead point), snap (one bowed piece that clicks), magnets (in the corners) or none.", false),
            ("latches", "integer", "How many latches in front, 1 or 2; 0 chooses by the width. Default 0.", false),
            ("magnet", "number", "Diameter of the disc magnets, mm. Default 6.", false),
            ("magnet_height", "number", "Thickness of the disc magnets, mm. Default 3.", false),
            ("seal", "number", "Thickness of a seal in the rim, mm: printed in a soft material, or a cord of this size. 0 for none. Default 0.", false),
            ("padlock", "boolean", "Tabs with a hole for a padlock with a shackle up to 6 mm. Default false.", false),
            ("handle", "boolean", "A carrying handle that folds down in front. Default false.", false),
            ("columns", "integer", "Compartments side by side, parted by walls that lift out. Default 1.", false),
            ("rows", "integer", "Compartments one behind the other. Default 1.", false),
            ("pin", "number", "Diameter of the pins of hinge, latches and handle, mm. Default 3.", false),
            ("pins", "string", "printed (default), or metal: rods that are bought and cut to length.", false),
            ("assembled", "boolean", "true: closed, with joints. false (default): laid out as it prints.", false),
            ("clearance", "number", "Space around what moves and in the rim, mm per side. Default 0.2.", false),
        ]), false),
        t("add_holder", "Add something that holds tools, cables, lamps, batteries, gauges or devices, on a wall or on a table. The inputs that count depend on `kind`: hook (size, width, thickness), pegs (count, gap, reach, width, thickness, lip), rack: a shelf with holes (size, count, rows, thickness, slot, spacing), pockets: a block with holes that have a floor (size or cell, pocket, depth, count, rows, spacing), ring (size, height, wall, ledge, mouth), cradle: a pocket open at the top for a device (width, depth, height, wall, border, cable), housing: a box with an opening in its face for a gauge or display (size, or width and height; frame, depth, wall), spool: a bar with a rim for a roll (size, length, lip, bore).", placed(&[
            ("kind", "string", "hook, pegs, rack, pockets, ring, cradle, housing or spool.", true),
            ("size", "number", "Diameter of what is held, or the room inside a hook, mm. Default 20.", false),
            ("width", "number", "Width of a hook, of each peg, of the device, or of the opening, mm.", false),
            ("depth", "number", "Depth of the pockets, of the device, or of the housing, mm.", false),
            ("height", "number", "Height of a ring, of the device, or of the opening, mm.", false),
            ("count", "integer", "How many side by side. Default 1; racks and pockets 5.", false),
            ("rows", "integer", "How many rows. Default 1.", false),
            ("gap", "number", "Pegs: space between them, mm. Default 20.", false),
            ("reach", "number", "Pegs: how far they stand out, mm. Default 40.", false),
            ("lip", "number", "Raised tip of a peg, or the rim of a spool, mm. Default 6.", false),
            ("thickness", "number", "Of a hook, a peg or a shelf, mm. Default 6.", false),
            ("slot", "number", "Rack: width of an opening from each hole to the front, mm; 0 for none. Default 0.", false),
            ("spacing", "number", "Material between two holes, mm. Default 4; pockets 2.", false),
            ("pocket", "string", "Pockets: round (default) or hex, measured from flat to flat.", false),
            ("cell", "string", "Pockets for batteries: aa, aaa, c, d or 18650, instead of `size` and `depth`.", false),
            ("wall", "number", "Walls of a ring, cradle or housing, mm. Default 2.4.", false),
            ("ledge", "number", "Ring: how far a ledge at the bottom reaches in, mm; 0 for an open ring. Default 0.", false),
            ("mouth", "number", "Ring: width of an opening at the front, mm; 0 for none. Default 0.", false),
            ("border", "number", "Cradle: width of the frame around a window in the front, mm; 0 for a closed front. Default 0.", false),
            ("cable", "number", "Cradle: width of an opening in the floor for a plug, mm; 0 for none. Default 0.", false),
            ("frame", "number", "Housing: width of the face around the opening, mm. Default 6.", false),
            ("length", "number", "Spool: length of the bar, mm. Default 70.", false),
            ("bore", "number", "Spool: hole along the bar, mm; 0 for none. Default 8.", false),
            MOUNT,
            ("clearance", "number", "Space around what is held, mm per side. Default 0.2.", false),
        ]), false),
        t("add_light_channel", "Add a channel for a stick-on light strip, with a cover that slides in and spreads the light. Print the cover in white or clear material.", placed(&[
            ("strip", "number", "Width of the strip, mm. Default 10.", false),
            ("length", "number", "Length of the piece, mm. Default 180.", false),
            ("kind", "string", "flat (default), or corner: the light goes out at 45 degrees.", false),
            ("screws", "boolean", "Flat ones: countersunk holes for M3 screws in the floor. Default false.", false),
            ("clearance", "number", "Space around the cover, mm per side. Default 0.2.", false),
        ]), false),
        t("add_grid_board", "Add a board of an open storage grid: an openGrid wall board (28 mm tiles; full 6.8 mm or lite 4 mm thick), or a Gridfinity base plate (42 mm cells). openGrid is a design by David D, CC BY 4.0. Gridfinity is a design by Zack Freedman, MIT licence.", placed(&[
            ("system", "string", "opengrid (default), opengrid_lite or gridfinity.", false),
            ("columns", "integer", "Tiles along X, 1 to 20. Default 6.", false),
            ("rows", "integer", "Tiles along Y, 1 to 20. Default 6.", false),
            ("screws", "boolean", "openGrid: holes for wall screws where tiles meet. Default true.", false),
            ("magnets", "boolean", "Gridfinity: a floor with holes for magnets of 6 x 2 mm. Default false.", false),
            ("joiner", "boolean", "openGrid: also the piece that joins two boards. Default false.", false),
        ]), false),
        t("add_grid_snap", "Add snaps for an openGrid board, full or lite. With a head they carry the Multiconnect rail head that holders and containers with mount = opengrid slide onto.", placed(&[
            ("count", "integer", "How many, 1 to 50. Default 1.", false),
            ("head", "boolean", "With the head. Without it the snap is a plain plug. Default true.", false),
        ]), false),
        t("add_grid_bin", "Add a Gridfinity bin that stands in a 42 mm base plate and on other bins. A design by Zack Freedman, MIT licence.", placed(&[
            ("columns", "integer", "Cells along X. Default 2.", false),
            ("rows", "integer", "Cells along Y. Default 1.", false),
            ("units", "integer", "Height in units of 7 mm, without the lip. Default 6.", false),
            ("wall", "number", "Thickness of the walls, mm. Default 1.2.", false),
            ("across", "integer", "Compartments along X. Default 1.", false),
            ("along", "integer", "Compartments along Y. Default 1.", false),
            ("lip", "boolean", "The edge the next bin stands in. Default true.", false),
            ("label", "boolean", "A tab at the back for a label. Default false.", false),
            ("scoop", "boolean", "A slope inside the front. Default false.", false),
            ("magnets", "boolean", "Holes in the foot for magnets of 6 x 2 mm. Default false.", false),
        ]), false),
        t("list_examples", "Search real designs that have been printed and work: clocks, watches, cars, engines, robots, gearboxes, tools, locks, instruments and storage systems. Each has a link, its mechanisms, and what shows that it was printed. Look here before designing a machine. They are other people's designs: use them for ideas and keep to their licences. Changes nothing.", schema(&[
            ("search", "string", "Words to look for: clock, planetary, vise.", false),
            ("category", "string", "Only this category, as given in the answer.", false),
            ("proof", "string", "others: printed by somebody else than its maker. maker: the maker shows a working print. Default: both.", false),
        ]), true),
    ]
}

/// Largest size of a battery, and how deep it stands. AA, AAA, C and D from
/// IEC 60086-2; an 18650 is 18.6 mm with a protection board.
fn cell(name: &str) -> Result<(f64, f64)> {
    Ok(match name {
        "aa" => (14.5, 30.0),
        "aaa" => (10.5, 27.0),
        "c" => (26.2, 30.0),
        "d" => (34.2, 36.0),
        "18650" => (18.6, 38.0),
        _ => return Err(bad(format!("`{name}` is not a battery size here; use aa, aaa, c, d or 18650"))),
    })
}

/// The container that these inputs ask for.
pub fn container(args: &Value) -> Result<Container> {
    let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
    let on = |name: &str| arg::<bool>(args, name).map(|v| v.unwrap_or(false));
    let word = |name: &str, usual: &str| arg::<String>(args, name).map(|v| v.unwrap_or_else(|| usual.into()));
    let outline = match word("shape", "rectangle")?.as_str() {
        "rectangle" => Outline::Rect,
        "round" => Outline::Round,
        "hexagon" => Outline::Hex,
        s => return Err(bad(format!("`{s}` is not a shape here; use rectangle, round or hexagon"))),
    };
    let rect = outline == Outline::Rect;
    let width = mm("width", 80.0)?;
    let (depth, wall) = (mm("depth", 60.0)?, mm("wall", 1.6)?);
    // The usual rounding, or less on a container too narrow for it.
    let usual_radius = 3.0f64.min(width.min(depth) / 2.0 - wall - 0.5).min(2.0 * wall).max(0.0);
    Ok(Container {
        outline,
        width,
        depth: if rect { depth } else { width },
        height: mm("height", 40.0)?,
        wall,
        radius: if rect { mm("radius", usual_radius)? } else { 0.0 },
        lid: match word("lid", "none")?.as_str() {
            "none" => Lid::None,
            "cap" => Lid::Cap,
            "screw" => Lid::Screw,
            "slide" => Lid::Slide,
            s => return Err(bad(format!("`{s}` is not a lid; use none, cap, screw or slide"))),
        },
        columns: arg(args, "columns")?.unwrap_or(1),
        rows: arg(args, "rows")?.unwrap_or(1),
        stack: on("stack")?,
        scoop: on("scoop")?,
        label: on("label")?,
        front: mm("front", 0.0)?,
        mount: Mount::parse(&word("mount", "none")?)?,
        gap: mm("clearance", 0.2)?,
    })
}

/// The case that these inputs ask for.
pub fn case(args: &Value) -> Result<Case> {
    let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
    let on = |name: &str, usual: bool| arg::<bool>(args, name).map(|v| v.unwrap_or(usual));
    let many = |name: &str, usual: u32| arg::<u32>(args, name).map(|v| v.unwrap_or(usual));
    let (width, depth, wall) = (mm("width", 160.0)?, mm("depth", 110.0)?, mm("wall", 2.4)?);
    let usual_radius = 8.0f64.min(width.min(depth) / 2.0 - wall - 1.0).max(0.0);
    Ok(Case {
        width,
        depth,
        height: mm("height", 70.0)?,
        lid_height: mm("lid_height", 20.0)?,
        wall,
        radius: mm("radius", usual_radius)?,
        hinge: on("hinge", true)?,
        latch: Latch::parse(&arg::<String>(args, "latch")?.unwrap_or_else(|| "toggle".into()))?,
        latches: many("latches", 0)?,
        magnet: [mm("magnet", 6.0)?, mm("magnet_height", 3.0)?],
        seal: mm("seal", 0.0)?,
        padlock: on("padlock", false)?,
        handle: on("handle", false)?,
        columns: many("columns", 1)?,
        rows: many("rows", 1)?,
        pin: mm("pin", 3.0)?,
        gap: mm("clearance", 0.2)?,
    })
}

/// Build the holder that these inputs ask for.
pub fn holder(args: &Value) -> Result<(Solid, &'static str)> {
    let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
    let many = |name: &str, usual: u32| arg::<u32>(args, name).map(|v| v.unwrap_or(usual));
    let kind: String = need(args, "kind")?;
    let mount = Mount::parse(&arg::<String>(args, "mount")?.unwrap_or_else(|| "none".into()))?;
    let gap = mm("clearance", 0.2)?;
    let size = mm("size", 20.0)?;
    let (what, name) = match kind.as_str() {
        "hook" => (Holder::Hook { size, width: mm("width", 12.0)?, thick: mm("thickness", 6.0)? }, "Hook"),
        "pegs" => (Holder::Pegs { count: many("count", 1)?, gap: mm("gap", 20.0)?, reach: mm("reach", 40.0)?, width: mm("width", 8.0)?, thick: mm("thickness", 6.0)?, lip: mm("lip", 6.0)? }, "Pegs"),
        "rack" => (Holder::Rack { hole: size, count: many("count", 5)?, rows: many("rows", 1)?, thick: mm("thickness", 6.0)?, slot: mm("slot", 0.0)?, spacing: mm("spacing", 4.0)? }, "Rack"),
        "pockets" => {
            let (size, depth) = match arg::<String>(args, "cell")? {
                Some(name) => cell(&name)?,
                None => (size, mm("depth", 20.0)?),
            };
            let hex = match arg::<String>(args, "pocket")?.as_deref() {
                None | Some("round") => false,
                Some("hex") => true,
                Some(s) => return Err(bad(format!("`{s}` is not a kind of pocket; use round or hex"))),
            };
            (Holder::Pockets { size, hex, depth, count: many("count", 5)?, rows: many("rows", 1)?, spacing: mm("spacing", 2.0)? }, "Holder")
        }
        "ring" => (Holder::Ring { size, height: mm("height", 20.0)?, wall: mm("wall", 2.4)?, ledge: mm("ledge", 0.0)?, mouth: mm("mouth", 0.0)? }, "Ring holder"),
        "cradle" => (Holder::Cradle { size: [mm("width", 80.0)?, mm("depth", 25.0)?, mm("height", 50.0)?], wall: mm("wall", 2.4)?, border: mm("border", 0.0)?, cable: mm("cable", 0.0)? }, "Cradle"),
        "housing" => {
            let round = if args.get("size").is_some_and(|v| !v.is_null()) { size } else { 0.0 };
            (Holder::Housing { round, opening: [mm("width", 46.0)?, mm("height", 27.0)?], frame: mm("frame", 6.0)?, depth: mm("depth", 20.0)?, wall: mm("wall", 2.4)? }, "Housing")
        }
        "spool" => {
            if mount != Mount::Loose {
                return Err(bad("a spool is held by a screw or a rod through its hole: set `mount` to none"));
            }
            return Ok((holders::spool(size, mm("length", 70.0)?, mm("lip", 6.0)?, mm("bore", 8.0)?)?, "Spool"));
        }
        s => return Err(bad(format!("`{s}` is not a kind of holder; use hook, pegs, rack, pockets, ring, cradle, housing or spool"))),
    };
    Ok((what.build(mount, gap)?, name))
}

/// Whether what these inputs make has nothing that fits into it.
pub(super) fn without_gap(tool: &str, args: &Value) -> bool {
    let word = |name: &str| args.get(name).and_then(Value::as_str).unwrap_or("none");
    match tool {
        "add_container" => word("lid") == "none" && args.get("stack").and_then(Value::as_bool) != Some(true),
        "add_holder" => matches!(word("kind"), "hook" | "pegs" | "spool"),
        _ => false,
    }
}

fn piece(name: &str, solid: Solid, pos: [f64; 3]) -> Piece {
    Piece { name: name.into(), solid, pos, turn_deg: 0.0, joint: None, ratio: None, curve: Vec::new(), parent: None }
}

impl Session {
    /// Add pieces with the given name on the first, and say their sizes.
    fn add_storage(&mut self, mut pieces: Vec<Piece>, args: &Value) -> Result<Value> {
        if let Some(name) = arg::<String>(args, "name")?.filter(|n| !n.trim().is_empty()) {
            pieces[0].name = name;
        }
        let (lo, hi) = pieces[0].solid.bounds();
        let mut out = self.add_pieces(pieces, args)?;
        out["id"] = out["parts"][0]["id"].clone();
        out["size_mm"] = json!([round(hi.x - lo.x), round(hi.y - lo.y), round(hi.z - lo.z)]);
        Ok(out)
    }

    fn add_case(&mut self, args: &Value) -> Result<Value> {
        let made = case(args)?.build()?;
        let closed = arg::<bool>(args, "assembled")?.unwrap_or(false);
        let metal = match arg::<String>(args, "pins")?.as_deref() {
            None | Some("printed") => false,
            Some("metal") => true,
            Some(s) => return Err(bad(format!("`{s}` is not a kind of pin; use printed or metal"))),
        };
        // A bought pin is not a part, so what comes after it moves up.
        let kept: Vec<usize> = (0..made.items.len()).filter(|i| !(metal && made.items[*i].name.ends_with("pin"))).collect();
        let now = |old: usize| kept.iter().position(|k| *k == old);
        let (lo, hi) = made.items[0].solid.bounds();
        let (mut x, mut y, mut row) = (lo.x, lo.y - 8.0, 0.0f64);
        let mut pieces = Vec::new();
        for (place, i) in kept.iter().enumerate() {
            let it = &made.items[*i];
            if closed && it.in_place {
                let mut p = piece(&it.name, it.solid.clone(), [0.0; 3]);
                p.joint = it.turns.map(|(at, _)| ([0.0, at[0], at[1]], [-1.0, 0.0, 0.0], false));
                p.parent = it.on.and_then(now);
                pieces.push(p);
                continue;
            }
            let solid = it.laid();
            let (a, b) = solid.bounds();
            let (w, d) = (b.x - a.x, b.y - a.y);
            let pos = match place {
                0 => [0.0, (lo.y + hi.y) / 2.0, 0.0],
                1 => [hi.x + 8.0 + w / 2.0, (lo.y + hi.y) / 2.0, 0.0],
                _ => {
                    // The small pieces in rows before the box.
                    if x + w > hi.x + 8.0 + (hi.x - lo.x) && x > lo.x {
                        (x, y, row) = (lo.x, y - row - 5.0, 0.0);
                    }
                    let pos = [x + w / 2.0, y - d / 2.0, 0.0];
                    x += w + 5.0;
                    row = row.max(d);
                    pos
                }
            };
            pieces.push(piece(&it.name, solid, pos));
        }
        let mut out = self.add_storage(pieces, args)?;
        let ids: Vec<crate::scene::Id> = out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect();
        if closed {
            for (place, i) in kept.iter().enumerate() {
                let it = &made.items[*i];
                let Some((_, most)) = it.turns else { continue };
                let Some(joint) = self.doc.joints.iter_mut().find(|j| Some(&j.part) == ids.get(place)) else { continue };
                (joint.limited, joint.min, joint.max) = (it.follows.is_empty(), 0.0, most);
                joint.opens = joint.limited && it.name != "Handle";
                let driven = joint.id;
                let lead = it.on.and_then(now).and_then(|p| ids.get(p)).and_then(|id| self.doc.joint_of(*id)).map(|j| j.id);
                if let (Some(lead), false) = (lead, it.follows.is_empty()) {
                    let mut link = crate::scene::Link::plain(lead, driven, 0.0);
                    link.curve = it.follows.iter().map(|v| (v * 1e4).round() / 1e4).collect();
                    self.doc.links.push(link);
                }
            }
        }
        let name = self.part(ids[0])?.name.clone();
        self.doc.group_parts(&ids, &name);
        let mut buy = Vec::new();
        if made.magnets > 0 {
            let c = case(args)?;
            buy.push(json!({"what": format!("disc magnet {} x {} mm", round(c.magnet[0]), round(c.magnet[1])), "kind": "magnet", "diameter": round(c.magnet[0]), "length": round(c.magnet[1]), "count": made.magnets}));
        }
        if metal {
            let mut pins = made.pins.clone();
            pins.sort_by(f64::total_cmp);
            for same in pins.chunk_by(|a, b| (a - b).abs() < 0.05) {
                buy.push(json!({"what": format!("rod {} mm, {} mm long", round(case(args)?.pin), round(same[0])), "kind": "rod", "diameter": round(case(args)?.pin), "length": round(same[0]), "count": same.len()}));
            }
        }
        out["buy"] = json!(buy);
        out["inside_mm"] = json!(made.inside.map(round));
        out["overall_mm"] = json!([round(hi.x - lo.x), round(hi.y - lo.y), round(case(args)?.height)]);
        if let Some(bend) = made.strain {
            out["latch_stretch_percent"] = json!(round(bend));
        }
        Ok(out)
    }

    /// Tools defined in this file; `None` when the name is not one of them.
    pub(super) fn dispatch_storage(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        let many = |name: &str, usual: u32| arg::<u32>(args, name).map(|v| v.unwrap_or(usual));
        let on = |name: &str, usual: bool| arg::<bool>(args, name).map(|v| v.unwrap_or(usual));
        Some(match tool {
            "add_container" => (|| {
                let made = container(args)?.build()?;
                let (lo, hi) = made.body.bounds();
                let mut pieces = vec![piece("Container", made.body, [0.0; 3])];
                let on = made.lid.as_ref().map(|(_, z, over)| (*z, *over));
                if let Some((lid, _, _)) = made.lid {
                    let (from, _) = lid.bounds();
                    pieces.push(piece("Lid", lid, [hi.x + 8.0 - from.x, 0.0, 0.0]));
                }
                let mut out = self.add_storage(pieces, args)?;
                let ids: Vec<crate::scene::Id> = out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect();
                if let ([body, lid], Some((z, over))) = (&ids[..], on) {
                    let mut place = self.part(*body)?.transform;
                    let name = self.part(*body)?.name.clone();
                    self.doc.part_mut(*body).into_iter().for_each(|p| p.set_home(place, false));
                    place.pos[2] += z;
                    place.rot_deg[0] = if over { 180.0 } else { 0.0 };
                    self.doc.part_mut(*lid).into_iter().for_each(|p| p.set_home(place, false));
                    self.doc.group_parts(&ids, &name);
                }
                out["size_mm"] = json!([round(hi.x - lo.x), round(hi.y - lo.y), round(hi.z - lo.z)]);
                out["inside_mm"] = json!(made.inside.map(round));
                Ok(out)
            })(),
            "add_case" => self.add_case(args),
            "add_holder" => (|| {
                let (solid, name) = holder(args)?;
                self.add_storage(vec![piece(name, solid, [0.0; 3])], args)
            })(),
            "add_light_channel" => (|| {
                let corner = match arg::<String>(args, "kind")?.as_deref() {
                    None | Some("flat") => false,
                    Some("corner") => true,
                    Some(s) => return Err(bad(format!("`{s}` is not a kind of channel; use flat or corner"))),
                };
                let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
                let (body, cover) = holders::light_channel(mm("strip", 10.0)?, mm("length", 180.0)?, corner, on("screws", false)?, mm("clearance", 0.2)?)?;
                let y = (body.bounds().1.y + cover.bounds().1.y) + 6.0;
                self.add_storage(vec![piece("Light channel", body, [0.0; 3]), piece("Cover", cover, [0.0, y, 0.0])], args)
            })(),
            "add_grid_board" => (|| {
                let (columns, rows) = (many("columns", 6)?, many("rows", 6)?);
                let system = arg::<String>(args, "system")?.unwrap_or_else(|| "opengrid".into());
                let mut pieces = match system.as_str() {
                    "opengrid" | "opengrid_lite" => vec![piece("openGrid board", grids::opengrid_board(columns, rows, system == "opengrid_lite", on("screws", true)?)?, [0.0; 3])],
                    "gridfinity" => vec![piece("Gridfinity base", grids::gridfinity_plate(columns, rows, on("magnets", false)?)?, [0.0; 3])],
                    s => return Err(bad(format!("`{s}` is not a grid here; use opengrid, opengrid_lite or gridfinity"))),
                };
                if system != "gridfinity" && on("joiner", false)? {
                    let x = pieces[0].solid.bounds().1.x + 12.0;
                    pieces.push(piece("Joiner", grids::opengrid_joiner()?, [x, 0.0, 0.0]));
                }
                self.add_storage(pieces, args)
            })(),
            "add_grid_snap" => (|| {
                let count = many("count", 1)?;
                if !(1..=50).contains(&count) {
                    return Err(bad("`count` is 1 to 50"));
                }
                let snap = grids::opengrid_snap(on("head", true)?)?;
                let line = f64::from(count).sqrt().ceil() as u32;
                let pieces = (0..count).map(|i| piece("openGrid snap", snap.clone(), [f64::from(i % line) * 30.0, f64::from(i / line) * 30.0, 0.0])).collect();
                self.add_storage(pieces, args)
            })(),
            "add_grid_bin" => (|| {
                let bin = Bin {
                    columns: many("columns", 2)?, rows: many("rows", 1)?, units: many("units", 6)?,
                    wall: arg(args, "wall")?.unwrap_or(1.2), across: many("across", 1)?, along: many("along", 1)?,
                    lip: on("lip", true)?, label: on("label", false)?, scoop: on("scoop", false)?, magnets: on("magnets", false)?,
                };
                let (solid, inside) = bin.build()?;
                let mut out = self.add_storage(vec![piece("Gridfinity bin", solid, [0.0; 3])], args)?;
                out["inside_mm"] = json!(inside.map(round));
                Ok(out)
            })(),
            "list_examples" => (|| {
                let words = arg::<String>(args, "search")?.unwrap_or_default();
                let category = arg::<String>(args, "category")?;
                let proof = arg::<String>(args, "proof")?;
                let found: Vec<_> = examples::search(&words).into_iter().filter(|e| category.as_deref().is_none_or(|c| e.category == c) && proof.as_deref().is_none_or(|p| e.proof.id() == p)).collect();
                let mut categories: Vec<&str> = examples::library().iter().map(|e| e.category.as_str()).collect();
                categories.dedup();
                Ok(json!({"count": found.len(), "categories": categories, "examples": found, "note": "Links and evidence were gathered in December 2026. A page can change; check its licence before using a file."}))
            })(),
            _ => return None,
        })
    }
}
