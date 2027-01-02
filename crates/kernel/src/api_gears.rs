//! Gears in the command API: the inputs of every kind of gear, matching a
//! train, and what a motor does to it.

use serde_json::{Value, json};

use super::{Field, GearArgs, Session, ToolSpec, arg, bad, need, round, schema};
use crate::gear_loads::{self, Drive};
use crate::gear_mount::{MountOptions, Pins};
use crate::gear_train::{Change, MatchOptions, MatchReport, Teeth};
use crate::gears::{GearKind, GearSpec};
use crate::mesh::Solid;
use crate::scene::{Document, Id, find_clashes};
use crate::shaft_bore::{BoreShape, Hub, Shaft, Web};
use crate::shape::Shape;
use crate::{KernelError, Result};

pub(super) const KINDS: &str = "spur helical herringbone rack worm bevel ring worm_wheel crown";

pub(super) const GEAR: [Field; 27] = [
    ("teeth", "integer", "Number of teeth (number of starts for a worm).", true),
    ("module", "number", "Tooth size in mm: pitch diameter / teeth. Gears only mesh with the same module. Default 2.", false),
    ("kind", "string", "spur (default), helical, herringbone, rack, worm, bevel, ring (teeth on the inside), worm_wheel (hollowed teeth for a worm) or crown (teeth on the face of a disc, for a spur gear lying across it).", false),
    ("thickness", "number", "Face width along the axis, mm. Default 8.", false),
    ("bore", "number", "Shaft hole: its diameter, or the distance between two sides of a hex or square one, mm. Default 5; 0 for none.", false),
    ("pressure_angle", "number", "Degrees. Default 20.", false),
    ("backlash", "number", "Play between meshing teeth, mm. Default 0.1. With `fit` instead (snug is usual) it comes from the printer and material.", false),
    ("helix_angle", "number", "For helical and herringbone gears, degrees. Default 20. Positive is left-handed.", false),
    ("length", "number", "For a worm: length along the axis, mm. Default 30.", false),
    ("diameter_factor", "number", "For a worm or worm wheel: pitch diameter of the worm / module. Default 10.", false),
    ("bevel_mate_teeth", "integer", "For a bevel gear: teeth of the gear it meshes with. Default: same as `teeth`.", false),
    ("shaft_angle", "number", "For a bevel gear: degrees between its shaft and that of the gear it meshes with, 2 to 170. Default 90.", false),
    ("spiral_angle", "number", "For a bevel gear: how far its teeth lean along the cone, degrees up to 45; 35 is usual. They run more quietly. Positive is left-handed; the gear it meshes with has the other hand. Default 0, straight teeth.", false),
    ("crown_mate_teeth", "integer", "For a crown gear: teeth of the spur gear that lies across it. The crown gear needs at least as many, and more for a small or a very large one; from twice as many on they are wide enough for real loads. Default 12.", false),
    ("flank_points", "integer", "Points per tooth flank. Default 4; more is smoother and heavier.", false),
    ("shaft", "string", "Outline of the shaft hole. Default round.", false),
    ("shaft_flat", "number", "For a D shaft: from the flat to the far side; for a double D: between the flats, mm. Default 0.9 and 0.6 of the diameter.", false),
    ("shaft_clearance", "number", "Room left round the shaft, mm per side. Default 0. Set it to what fit_clearance gives for a bought shaft.", false),
    ("hub_diameter", "number", "Collar round the shaft: its diameter, mm. Default: no collar.", false),
    ("hub_height", "number", "How far the collar stands out, mm. Default 8.", false),
    ("hub_screw", "number", "Set screw through the collar: 3 for M3. Default 0, none.", false),
    ("web", "string", "What is between the shaft and the teeth. Default solid.", false),
    ("web_count", "integer", "Number of holes or spokes. Default 6.", false),
    ("rim", "number", "For a ring: material outside its teeth, mm. Default 4.", false),
    ("smallest_mate", "integer", "For a ring: the smallest gear that must turn freely in it, teeth. Default 12, less in small rings.", false),
    ("starts", "integer", "For a worm wheel: threads of its worm. Default 1.", false),
    ("left_hand", "boolean", "For a worm or worm wheel: the thread runs the other way. Default false.", false),
];

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("match_gears", "Make gears work together. The first one is the main gear and stays as it is; each next one is fitted to the gear it nearly touches: teeth, tooth size, kind, exact place and turn, a joint on its axis and a link with the right ratio. What two gears become is read from how they stand: side by side, one inside a ring, on one shaft, a worm across a gear, bevel gears whose axes meet, crossed helical gears, a rack. Gears that cannot be matched are left alone, the reason is given and `could_become` names the changes that would make them run, best first: set `change` to one of them.", schema(&[
            ("ids", "ids", "The gears in order, the main one first. Two or more.", true),
            ("ratio", "number", "For two gears: turns of the first for one turn of the second. Its size follows. Default: the teeth that keep its size.", false),
            ("keep_pairs", "boolean", "Keep who drives whom from the links there are, to fit a train again after a gear was changed. Default false.", false),
            ("change", "string", "What to do with gears whose teeth do not suit the way they stand: change the kind of teeth of both, the main gear's too, or turn the second gear. `bevel`: for axes that meet, at any angle. `crossed`: slanted teeth for axes that pass each other, at any angle; for light loads. `worm`: a worm and its wheel, at a right angle. `parallel`: turn the gear level with the one before. `best`: what suits best. Default: leave such gears alone.", false),
            ("keep_direction", "boolean", "A gear that leans by less than 15 degrees keeps its lean when other teeth would let it run so: it is then left alone with the changes it could take in `could_become`, or takes the one in `change`. Default false: such a gear is turned level.", false),
            ("dry_run", "boolean", "Only report what would be done. Default false.", false),
        ]), false),
        t("optimize_gear_train", "Lay out the gears between two gears again. The gear that drives and the gear that is driven stay exactly as they are: place, direction, teeth, and how fast and which way the driven gear turns. Only the gears between get other teeth and other places: as few as do the work, on the straightest line that fits, without touching each other. Idlers set the direction; a rate other than that of the two end gears needs two gears on one shaft, which is possible when the two ends stand on different levels. For parallel shafts with spur, helical or herringbone gears. Fails, changing nothing, with the reason, when no layout keeps the two as they are.", schema(&[
            ("input", "integer", "The gear that drives. It is not changed.", true),
            ("output", "integer", "The gear that is driven. It is not changed.", true),
            ("between", "ids", "The gears that may be given other teeth and places. Default: none, which only works when the two already touch.", false),
            ("ratio", "number", "Turns of the driven gear for one turn of the driver. Default: as the links say now, or else as the teeth of the two say.", false),
            ("same_direction", "boolean", "Whether the driven gear turns the same way as the driver. Default: as now, or else whichever needs fewer gears.", false),
            ("keep_all", "boolean", "Use every gear given where the direction allows. Default false: gears that are not needed are left where they are, without links, and named in `spare`.", false),
            ("dry_run", "boolean", "Only report what would be done. Default false.", false),
        ]), false),
        t("mount_gears", "Build what holds turning parts together where they stand: a pin through every gear, belt pulley, chain wheel, double gear or other printed part on a hinge, and a support frame that joins the pins, or a board they stand on. Lying gears get bars underneath with pins standing up, shafts that lie across get posts. Pins and holes are sized together: printed pins, or steel rods from the component library that are pressed in and appear in the parts list. Shoulders, spacers and caps keep each gear at its height. A ring has no shaft: it turns between three posts round its rim. A rack slides along two posts behind its back, for as far as the note says, is stopped by a post at each end, and must be matched with its gear first. Planets that a carrier takes round get their pins on it when the carrier is the board. A gear with a flat in its hole or a set screw belongs on a motor and is left out. `touching` names what is in the way in a full turn.", schema(&[
            ("gears", "ids", "The gears and other parts that turn. With one of them, all that run with it are mounted: its train, and the wheels that belts and chains turn with it.", true),
            ("pins", "string", "printed (default), or metal: steel rods.", false),
            ("board", "integer", "The part the pins stand on: a plate or a wall behind the gears. It becomes a plain mesh. Default: a frame is made.", false),
            ("pin_diameter", "number", "Diameter of all pins, mm; for metal the nearest rod. Default: what suits each hole, and at least 4 mm where a printed pin has room.", false),
            ("caps", "boolean", "A cap or a head at the end of each pin, so that no gear comes off. Default true.", false),
            ("stops", "boolean", "A post at each end of the way of a rack, and the same limits for its joint and for the gear that drives it, unless they have limits already. Default true.", false),
            ("thickness", "number", "Thickness of the bars of the frame, mm. Default 5 to 8, by the pins.", false),
            ("clearance", "number", "Room round each pin, mm per side. Default: what this printer and material need for a part that turns.", false),
            ("other_side", "boolean", "The frame goes on the other side of the gears. Default false.", false),
        ]), false),
        t("gear_train_info", "What a motor does to a train of gears: for each gear its speed, torque, the force on its teeth, the bending stress at their feet and the safety against breaking, with the material of each part. An estimate that leans to the safe side; its assumptions are listed. Changes nothing.", schema(&[
            ("gear", "integer", "The gear on the motor's shaft. For a rack that drives, the rack.", true),
            ("speed", "number", "Turns per minute of the motor. For a rack, mm per second.", true),
            ("torque", "number", "Torque of the motor, N·mm (a NEMA 17 stepper has about 400). For a rack, its push in N.", true),
            ("material", "string", "Material of the gears that have none of their own. Default: the material set in the program.", false),
        ]), true),
    ]
}

pub(super) fn choices(tool: &str, field: &str) -> Vec<String> {
    let gear = matches!(tool, "add_gear" | "add_gear_pair" | "gear_info");
    match field {
        "pins" if tool == "mount_gears" => ["printed", "metal"].map(str::to_owned).to_vec(),
        "change" if tool == "match_gears" => std::iter::once("best").chain(Change::ALL.map(Change::name)).map(str::to_owned).collect(),
        "kind" if gear => KINDS.split(' ').map(str::to_owned).collect(),
        "shaft" if gear => BoreShape::ALL.map(|b| b.name().to_owned()).to_vec(),
        "web" if gear => ["solid", "holes", "spokes"].map(str::to_owned).to_vec(),
        "material" if tool == "gear_train_info" => crate::materials::library().iter().map(|m| m.id.clone()).collect(),
        _ => Vec::new(),
    }
}

pub(super) fn gear_spec(g: &GearArgs) -> Result<GearSpec> {
    let d = GearSpec::default();
    let helix = g.helix_angle.unwrap_or(20.0);
    let factor = g.diameter_factor.unwrap_or(10.0);
    let kind = match g.kind.as_deref().unwrap_or("spur") {
        "spur" => GearKind::Spur,
        "helical" => GearKind::Helical { helix_deg: helix },
        "herringbone" => GearKind::Herringbone { helix_deg: helix },
        "rack" => GearKind::Rack,
        "worm" => GearKind::Worm { diameter_factor: factor, length: g.length.unwrap_or(30.0) },
        "bevel" => GearKind::Bevel { mate_teeth: g.bevel_mate_teeth.unwrap_or(g.teeth) },
        "ring" => GearKind::Ring { rim: g.rim.unwrap_or(4.0), smallest_mate: g.smallest_mate.unwrap_or_else(|| 12.min(g.teeth.saturating_sub(12)).max(6)) },
        "worm_wheel" => GearKind::WormWheel { starts: g.starts.unwrap_or(1), diameter_factor: factor },
        "crown" => GearKind::Crown { mate_teeth: g.crown_mate_teeth.unwrap_or(12) },
        other => return Err(bad(format!("unknown gear kind `{other}`; use {}", KINDS.replace(' ', ", ")))),
    };
    let shape = match g.shaft.as_deref() {
        None => BoreShape::Round,
        Some(s) => BoreShape::parse(s).ok_or_else(|| bad(format!("`{s}` is not a shaft; use {}", BoreShape::ALL.map(|b| b.name()).join(", "))))?,
    };
    let count = g.web_count.unwrap_or(6);
    let web = match g.web.as_deref() {
        None | Some("solid") => Web::Solid,
        Some("holes") => Web::Holes(count),
        Some("spokes") => Web::Spokes(count),
        Some(other) => return Err(bad(format!("`{other}` is not a web; use solid, holes or spokes"))),
    };
    if g.hub_diameter.is_none() && (g.hub_height.is_some() || g.hub_screw.is_some_and(|s| s > 0.0)) {
        return Err(bad("`hub_diameter` is needed for a collar"));
    }
    let mut spec = GearSpec {
        kind,
        module: g.module.unwrap_or(d.module),
        teeth: g.teeth,
        pressure_angle_deg: g.pressure_angle.unwrap_or(d.pressure_angle_deg),
        thickness: g.thickness.unwrap_or(d.thickness),
        bore: g.bore.unwrap_or(d.bore),
        backlash: g.backlash.unwrap_or(d.backlash),
        flank_points: g.flank_points.unwrap_or(d.flank_points),
        shaft: Shaft { shape, flat: g.shaft_flat, clearance: g.shaft_clearance.unwrap_or(0.0) },
        hub: g.hub_diameter.map(|diameter| Hub { diameter, height: g.hub_height.unwrap_or(8.0), screw: g.hub_screw.unwrap_or(0.0) }),
        web,
        left_hand: g.left_hand.unwrap_or(false),
        axes_deg: g.shaft_angle.unwrap_or(d.axes_deg),
        spiral_deg: g.spiral_angle.unwrap_or(0.0),
        ..d
    };
    // A hole nobody asked for is as wide as there is room.
    if g.bore.is_none() {
        spec.bore = spec.bore.min((spec.widest_hole() * 10.0).floor() / 10.0);
    }
    spec.check_hole()?;
    Ok(spec)
}

fn teeth(t: &Teeth) -> Value {
    let mut v = json!({"kind": t.kind, "teeth": t.teeth, "module": round(t.module), "pitch_diameter": round(t.pitch_diameter)});
    if let Some(h) = t.hand {
        v["hand"] = json!(h);
    }
    v
}

/// A gear that would now be inside another part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collision {
    pub gear: Id,
    pub other: Id,
    pub volume: f64,
}

/// Where matched gears now reach into other parts and did not before.
/// `solid` builds a part in its own axes.
/// A distance from its origin that a gear does not reach beyond, without
/// building it. None for anything else: that is built and measured.
fn reach(part: &crate::scene::Part) -> Option<f64> {
    let crate::shape::Shape::Gear(g) = &part.shape else { return None };
    if !part.form.is_plain() {
        return None;
    }
    let along = g.thickness + g.hub.map_or(0.0, |h| h.height);
    Some(match g.kind {
        GearKind::Rack => return None,
        GearKind::Worm { length, .. } => g.outer_radius() + length,
        GearKind::Ring { rim, .. } => g.outer_radius() + rim + g.module * 3.0 + along,
        _ => g.outer_radius() + along,
    } + 1.0)
}

pub fn new_collisions(before: &Document, after: &Document, report: &MatchReport, solid: &dyn Fn(&crate::scene::Part) -> Option<Solid>) -> Vec<Collision> {
    let changed: Vec<Id> = report.gears.iter().filter(|g| g.changed()).map(|g| g.id).collect();
    if changed.is_empty() {
        return Vec::new();
    }
    let place = |doc: &Document, id: Id| {
        let p = doc.part(id).filter(|p| p.visible)?;
        Some(solid(p)?.transformed(&doc.pose(p)))
    };
    // The changed gears first: a gear far from all of them is not built at
    // all, which is what keeps a match quick in a project of hundreds.
    let own: Vec<(Id, Solid)> = changed.iter().filter_map(|id| Some((*id, place(after, *id)?))).collect();
    let boxes: Vec<(glam::DVec3, glam::DVec3)> = own.iter().map(|s| s.1.bounds()).collect();
    let far = |p: &crate::scene::Part| {
        let Some(reach) = reach(p) else { return false };
        let at = after.pose(p).w_axis.truncate();
        boxes.iter().all(|(lo, hi)| (at - at.clamp(*lo, *hi)).length() > reach)
    };
    let solids: Vec<(Id, Solid)> = after
        .parts
        .iter()
        .filter(|p| p.visible)
        .filter_map(|p| match own.iter().find(|s| s.0 == p.id) {
            Some(s) => Some(s.clone()),
            None if far(p) => None,
            None => Some((p.id, place(after, p.id)?)),
        })
        .collect();
    let related = |a: Id, b: Id| after.descendants(a).contains(&b) || after.descendants(b).contains(&a);
    let mut out: Vec<Collision> = Vec::new();
    for (i, (id, own)) in solids.iter().enumerate().filter(|(_, s)| changed.contains(&s.0)) {
        let (lo, hi) = own.bounds();
        for (j, (other, s)) in solids.iter().enumerate() {
            let (a, b) = s.bounds();
            // Two changed gears are looked at once.
            if i == j || changed.contains(other) && j < i || related(*id, *other) || lo.cmpgt(b).any() || a.cmpgt(hi).any() {
                continue;
            }
            let hit = find_clashes(&[(*id, own.clone()), (*other, s.clone())], 0.05);
            let Some(hit) = hit.first() else { continue };
            // It may have been inside the other part all along.
            let was = place(before, *id).zip(place(before, *other)).and_then(|(a, b)| find_clashes(&[(*id, a), (*other, b)], 0.05).first().map(|c| c.volume));
            if was.is_none_or(|w| hit.volume > w * 1.05) || changed.contains(other) {
                out.push(Collision { gear: *id, other: *other, volume: hit.volume });
            }
        }
    }
    out
}

impl Session {
    pub(super) fn dispatch_gears(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "match_gears" => self.match_gears(args),
            "optimize_gear_train" => self.optimize_gear_train(args),
            "mount_gears" => self.mount_gears(args),
            "gear_train_info" => self.gear_train_info(args),
            _ => return None,
        })
    }

    fn optimize_gear_train(&mut self, args: &Value) -> Result<Value> {
        let (input, output): (Id, Id) = (need(args, "input")?, need(args, "output")?);
        let between: Vec<Id> = arg(args, "between")?.unwrap_or_default();
        let options = crate::gear_train::TrainOptions { ratio: arg(args, "ratio")?, same_direction: arg(args, "same_direction")?, keep_all: arg::<bool>(args, "keep_all")?.unwrap_or(false) };
        let dry = arg::<bool>(args, "dry_run")?.unwrap_or(false);
        let mut doc = self.doc.clone();
        let plan = doc.plan_train(input, output, &between, &options)?;
        // What cannot be built is not left behind.
        for g in plan.report.gears.iter().filter(|g| g.changed()) {
            self.solid(doc.part(g.id).ok_or(KernelError::Empty)?)?;
        }
        let gears: Vec<Value> = plan
            .report
            .gears
            .iter()
            .map(|g| {
                let mut v = json!({"id": g.id, "name": g.name, "moved_mm": round(g.moved_mm), "turns_per_turn_of_input": round(g.ratio_to_main), "direction": g.turns});
                if let Some(t) = &g.old {
                    v["was"] = teeth(t);
                }
                if let Some(t) = &g.new {
                    v["is"] = teeth(t);
                }
                v
            })
            .collect();
        let out = json!({
            "order": plan.order, "spare": plan.spare, "ratio": plan.ratio, "same_direction": plan.same_direction, "bend_deg": round(plan.bend_deg),
            "layouts_considered": plan.considered, "layouts_tried": plan.tried, "dry_run": dry, "driving_joint": plan.report.gears[0].joint, "gears": gears,
            "note": "Turn the train with set_joint on driving_joint.",
        });
        if !dry {
            self.doc = doc;
        }
        Ok(out)
    }

    fn match_gears(&mut self, args: &Value) -> Result<Value> {
        let ids: Vec<Id> = need(args, "ids")?;
        let mut options = MatchOptions { ratio: arg(args, "ratio")?, as_linked: arg::<bool>(args, "keep_pairs")?.unwrap_or(false), change: None, keep_direction: arg::<bool>(args, "keep_direction")?.unwrap_or(false) };
        options.change = match arg::<String>(args, "change")?.as_deref() {
            None => None,
            Some("best") => self.doc.suggest_changes(&ids, &options)?.first().copied(),
            Some(name) => Some(Change::ALL.into_iter().find(|c| c.name() == name).ok_or_else(|| bad(format!("`{name}` is not a change; use best, {}", Change::ALL.map(Change::name).join(", "))))?),
        };
        let dry = arg::<bool>(args, "dry_run")?.unwrap_or(false);
        let mut doc = self.doc.clone();
        let report = doc.match_gears(&ids, &options)?;
        // What cannot be built is not left behind.
        for g in report.gears.iter().filter(|g| g.changed()) {
            self.solid(doc.part(g.id).ok_or(KernelError::Empty)?)?;
        }
        let hits = new_collisions(&self.doc, &doc, &report, &|p| self.solid(p).ok());
        let name = |id: Id| self.doc.part(id).map_or(String::new(), |p| p.name.clone());
        let gears: Vec<Value> = report
            .gears
            .iter()
            .map(|g| {
                let mut v = json!({"id": g.id, "name": g.name, "status": g.status, "notes": g.notes.iter().map(|n| n.text.clone()).collect::<Vec<_>>()});
                if let Some(t) = &g.old {
                    v["was"] = teeth(t);
                }
                if g.status == "skipped" {
                    if !g.could_become.is_empty() {
                        v["could_become"] = json!(g.could_become);
                    }
                    return v;
                }
                if let Some(t) = &g.new {
                    v["is"] = teeth(t);
                }
                v["joint"] = json!(g.joint);
                if let (Some(driver), Some(how)) = (g.driver, g.situation) {
                    v["driver"] = json!(driver);
                    v["mesh"] = json!(how);
                    v["moved_mm"] = json!(round(g.moved_mm));
                    v["center_distance"] = json!(round(g.center_distance));
                    v["turns_per_turn_of_driver"] = json!(round(g.ratio));
                    v["turns_per_turn_of_main"] = json!(round(g.ratio_to_main));
                    v["direction"] = json!(g.turns);
                }
                v
            })
            .collect();
        let out = json!({
            "matched": report.matched(), "skipped": report.gears.iter().filter(|g| g.status == "skipped").count(), "dry_run": dry,
            "driving_joint": report.gears[0].joint, "gears": gears,
            "loops_that_cannot_turn": report.trouble.iter().filter(|t| t.kind == "locked").map(|t| [t.a, t.b]).collect::<Vec<_>>(),
            "touching": report.trouble.iter().filter(|t| t.kind != "locked").map(|t| [t.a, t.b]).collect::<Vec<_>>(),
            "collisions": hits.iter().map(|c| json!({"gear": c.gear, "with": c.other, "name": name(c.other), "overlap_mm3": round(c.volume)})).collect::<Vec<_>>(),
            "note": "Turn the train with set_joint on driving_joint.",
        });
        if !dry {
            self.doc = doc;
        }
        Ok(out)
    }

    fn mount_gears(&mut self, args: &Value) -> Result<Value> {
        let ids: Vec<Id> = need(args, "gears")?;
        if ids.is_empty() {
            return Err(bad("`gears` is empty: name one part of a train, or all that are to be mounted"));
        }
        let flag = |name: &str, usual: bool| arg::<bool>(args, name).map(|v| v.unwrap_or(usual));
        let options = MountOptions {
            pins: match arg::<String>(args, "pins")?.as_deref().unwrap_or("printed") {
                "printed" => Pins::Printed,
                "metal" => Pins::Metal,
                other => return Err(bad(format!("`{other}` is not a kind of pin; use printed or metal"))),
            },
            board: arg(args, "board")?,
            pin: arg(args, "pin_diameter")?,
            caps: flag("caps", true)?,
            stops: flag("stops", true)?,
            thickness: arg(args, "thickness")?,
            clearance: arg(args, "clearance")?,
            other_side: flag("other_side", false)?,
        };
        // What fails half way leaves nothing behind.
        let mut doc = self.doc.clone();
        let report = doc.mount_gears(&ids, &options, &self.printer, self.fonts.as_ref())?;
        let name = |id: Id| doc.part(id).map_or(String::new(), |p| p.name.clone());
        let out = json!({
            "base": report.base,
            "mounted": report.gears.iter().filter(|g| g.mounted).count(),
            "left_out": report.gears.iter().filter(|g| !g.mounted).count(),
            "gears": report.gears.iter().map(|g| json!({
                "id": g.id, "name": g.name, "mounted": g.mounted, "pin_diameter": round(g.pin_mm), "hole_diameter": round(g.hole_mm), "posts": g.posts,
                "notes": g.notes.iter().map(|n| n.text.clone()).collect::<Vec<_>>(),
                "codes": g.notes.iter().map(|n| json!([n.code, n.args])).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "parts": report.parts.iter().map(|id| json!({"id": id, "name": name(*id)})).collect::<Vec<_>>(),
            "moved": report.moved.map(round),
            "touching": report.touching.iter().map(|t| json!({"part": t.part, "name": name(t.part), "with": t.with, "with_name": name(t.with), "overlap_mm3": round(t.volume)})).collect::<Vec<_>>(),
        });
        self.doc = doc;
        Ok(out)
    }

    fn gear_train_info(&self, args: &Value) -> Result<Value> {
        let drive = Drive {
            gear: need(args, "gear")?,
            speed: need(args, "speed")?,
            torque: need(args, "torque")?,
            material: arg::<String>(args, "material")?.map_or_else(|| self.printer.material.clone(), |m| m.trim().to_owned()),
        };
        self.part(drive.gear)?;
        let (loads, unknown) = gear_loads::survey(&self.doc, &drive)?;
        let weakest = loads.iter().filter_map(|l| Some((l.id, l.safety?))).min_by(|a, b| a.1.total_cmp(&b.1));
        let rack = |id: Id| self.doc.part(id).is_some_and(|p| matches!(&p.shape, Shape::Gear(g) if g.kind == GearKind::Rack));
        let rows: Vec<Value> = loads
            .iter()
            .map(|l| {
                let mut v = json!({
                    "id": l.id, "name": l.name, "teeth": l.teeth, "one_of_several": l.one_of_several, "driver": l.driver, "mesh": l.situation,
                    "tooth_force_n": round(l.tooth_force), "material": l.material, "stress_mpa": round(l.stress),
                    "strength_mpa": round(l.strength), "safety": l.safety.map(round), "efficiency": round(l.efficiency),
                });
                if rack(l.id) {
                    (v["speed_mm_s"], v["force_n"]) = (json!(round(l.speed)), json!(round(l.torque)));
                } else {
                    (v["speed_rpm"], v["torque_nmm"]) = (json!(round(l.speed)), json!(round(l.torque)));
                }
                // Only the teeth are worked out, not what holds them.
                if l.open_body {
                    v["body_not_counted"] = json!(true);
                }
                if l.self_locking {
                    v["self_locking"] = json!(true);
                }
                v
            })
            .collect();
        Ok(json!({
            "gears": rows,
            "weakest": weakest.map(|w| w.0),
            "lowest_safety": weakest.map(|w| round(w.1)),
            "verdict": weakest.map(|w| if unknown.is_empty() { gear_loads::verdict(w.1).to_owned() } else { format!("Not everything could be checked: see `not_checked`. Of the gears in the list: {}", gear_loads::verdict(w.1)) }),
            "not_checked": unknown.iter().filter_map(|id| self.doc.part(*id)).map(|p| json!({"id": p.id, "name": p.name})).collect::<Vec<_>>(),
            "assumptions": gear_loads::ASSUMPTIONS,
        }))
    }
}
