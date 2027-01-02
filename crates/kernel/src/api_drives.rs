//! Belts, chains, reducers and gear trains in the command API.

use std::collections::HashSet;

use glam::{DMat4, DVec2, DVec3, DVec4};
use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, parse_color, round, schema};
use crate::drives::{self, Drive, Setup};
use crate::follow::{OnWheel, OnWheels};
use crate::fits::{self, By, Fit, FitNote, Kind};
use crate::gears::{driven_angle, mesh_pair};
use crate::reducers::{self, Cycloid, FlexCup, Plan, Wanted};
use crate::scene::{Id, JointKind, Link, to_transform};
use crate::shape::{Child, Fill, Shape, Transform};
use crate::mesh::BoolOp;
use crate::{KernelError, Result, materials};

const AT: [Field; 2] = [
    ("position", "vec3", "Where the middle of the first shaft goes, [x, y, z] in mm. Default [0, 0, 0].", false),
    ("color", "string", "Display colour as #rrggbb.", false),
];

const SHAFTS: [Field; 4] = [
    ("center_distance", "number", "Wanted distance of the two shafts, mm. The nearest one that suits a whole belt or chain is used, unless there is an idler. Default 60.", false),
    ("shafts", "ids", "Instead of `center_distance`: parts of the project that are the shafts, two or more, the driving one first. The wheels are put on them, made as wide inside as each shaft, and turn with them.", false),
    ("move_second", "boolean", "With two `shafts`: move the second one, with what is attached to it, until the belt or chain fits exactly and the wheels have room. Default false: the shafts stay.", false),
    ("idler", "boolean", "Add a wheel that takes up the slack, so any distance suits. It sits on the side that does not pull and is pressed in just enough. Default false.", false),
];

fn with(lists: &[&[Field]]) -> Value {
    schema(&lists.concat())
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    let own = vec![
        t("add_belt_drive", "Add a belt drive: pulleys with the true tooth form of a GT2 or HTD 5M belt, or with a V groove for a round belt, on hinges that turn together at the right ratio, and the belt as a stand-in that is not printed. Works out the length of the belt in whole teeth, the exact distance of the shafts for it and how many teeth hold. The answer says which belt to buy.", with(&[&[
            ("kind", "string", "gt2 (default, 2 mm pitch, for motion), htd5m (5 mm pitch, for more force) or round (a smooth cord that slips when overloaded).", false),
            ("driver_teeth", "integer", "Teeth of the driving pulley. Default 20.", false),
            ("driven_teeth", "integer", "Teeth of the driven pulley. Default 40.", false),
            ("driver_diameter", "number", "For a round belt: diameter of the driving pulley at the middle of the belt, mm. Default 20.", false),
            ("driven_diameter", "number", "For a round belt: diameter of the driven pulley, mm. Default 40.", false),
            ("sizes", "points", "With more than two `shafts`: teeth (round belt: diameter) of each wheel as [[size, 0], ...], in the order of `shafts`. Default: the driven size for all but the first.", false),
        ], &SHAFTS, &[
            ("width", "number", "Width of the toothed belt, mm. Default 6 (HTD 5M: 15).", false),
            ("cord", "number", "Thickness of the round belt, mm. Default 4.", false),
            ("bore", "number", "Shaft hole diameter, mm. Default 5; 0 for none. Not used for round `shafts`.", false),
            ("rims", "boolean", "Rims that keep the belt on the pulleys. Default true.", false),
            ("clearance", "number", "Room on each side of a belt tooth, mm. Default 0.1. On round `shafts` also the room round the shaft.", false),
            ("printed_belt", "boolean", "Also make the toothed belt to print in a flexible material (TPU). It has no cord inside, so it stretches. Default false.", false),
        ], &AT]), false),
        t("add_chain_drive", "Add a chain drive: sprockets for a roller chain with the tooth form of ISO 606, on hinges that turn together, and the chain as a stand-in that is not printed. Works out the number of links (always even) and the exact distance of the shafts for it. The answer says which chain to buy.", with(&[&[
            ("chain", "string", "ANSI size of the chain: 25 (default, 6.35 mm pitch) or 35 (9.525 mm pitch).", false),
            ("driver_teeth", "integer", "Teeth of the driving sprocket. Default 13.", false),
            ("driven_teeth", "integer", "Teeth of the driven sprocket. Default 26.", false),
            ("sizes", "points", "With more than two `shafts`: teeth of each sprocket as [[teeth, 0], ...], in the order of `shafts`.", false),
        ], &SHAFTS, &[
            ("bore", "number", "Shaft hole diameter, mm. Default 5; 0 for none. Not used for round `shafts`.", false),
            ("clearance", "number", "Room round a roller, mm. Default 0.1. On round `shafts` also the room round the shaft.", false),
        ], &AT]), false),
        t("add_cycloidal_drive", "Add a cycloidal reducer: an eccentric shaft presses one or two lobed discs round inside a ring of pins, and pins through holes in the discs turn the output, slowly and the other way. A large reduction in a flat case, with many lobes sharing the load. All parts are linked: turning the shaft moves the discs as they really move.", with(&[&[
            ("ratio", "integer", "Turns of the shaft for one turn of the output, 5-60. Default 11.", false),
            ("diameter", "number", "Outside diameter of the housing, mm. Default 70.", false),
            ("discs", "integer", "1, or 2 half a turn apart, which balance each other. Default 2.", false),
            ("thickness", "number", "Thickness of each disc, mm. Default 6.", false),
            ("bore", "number", "Hole in the eccentric for the motor shaft, mm. Default 5.", false),
            ("clearance", "number", "Play between the moving surfaces, mm. Default 0.15.", false),
            ("assembled", "boolean", "true (default): put together, with joints. false: every part beside the other on the plate, as it prints.", false),
        ], &AT]), false),
        t("add_strain_wave_drive", "Add a strain-wave (harmonic) drive: an oval plug bends a thin toothed cup into a ring with two teeth more, so the cup turns slowly the other way. A demonstration to print: when it moves, the cup is shown bending, but its force and life are not worked out. Bearings are left out: the plug rubs.", with(&[&[
            ("ratio", "integer", "Turns of the plug for one turn of the cup, 15-80. Default 30.", false),
            ("diameter", "number", "Outside diameter of the ring, mm. Default 70.", false),
            ("width", "number", "Width of the teeth, mm. Default 8.", false),
            ("wall", "number", "Thickness of the wall that bends, mm. Default 0.8.", false),
            ("bore", "number", "Shaft hole in plug and cup, mm. Default 5.", false),
            ("clearance", "number", "Play between the moving surfaces, mm. Default 0.1.", false),
            ("assembled", "boolean", "true (default): put together, with joints. false: every part beside the other on the plate and the cup round, as it prints.", false),
        ], &AT]), false),
        t("add_gearbox", "Plan a train of spur gears from a motor speed, a wanted speed and a torque, and build it, meshed and linked. Three plans are worked out: `few` (fewest gears), `small` (smallest) and `exact` (closest speed), each with its tooth counts, size and estimated efficiency. Teeth are sized with the Lewis formula at a third of the material's strength.", with(&[&[
            ("motor_rpm", "number", "Speed of the motor, turns per minute.", true),
            ("output_rpm", "number", "Wanted speed at the end, turns per minute.", true),
            ("torque", "number", "Torque wanted at the end, N m. Default 0.5.", false),
            ("material", "string", "Material of the gears, an id from list_materials. Default petg.", false),
            ("bore", "number", "Shaft hole diameter, mm. Default 5.", false),
            ("plan", "string", "Which plan to build: small (default), few or exact.", false),
            ("only_plan", "boolean", "Only give the plans; build nothing. Default false.", false),
        ], &AT]), false),
    ];
    own.into_iter().chain(parts::tools()).collect()
}

/// The fixed choices of the inputs above, with spaces between them.
pub(super) fn choices(tool: &str, field: &str) -> &'static str {
    match (tool, field) {
        ("add_belt_drive", "kind") => "gt2 htd5m round",
        ("add_chain_drive", "chain") => "25 35",
        ("add_gearbox", "plan") => "small few exact",
        _ => parts::choices(tool, field),
    }
}

#[path = "api_gear_parts.rs"]
mod parts;
pub use parts::{compound_gear, crank, planetary_gearbox, printed_shaft};

/// A part to add, seen from the frame of the drive.
struct New {
    name: String,
    shape: Shape,
    place: DMat4,
    /// Turns for each turn of the first part that has a hinge.
    ratio: Option<f64>,
    parent: Option<usize>,
}

/// A shaft of the project that a wheel goes on.
struct Shaft {
    id: Id,
    at: DVec3,
    axis: DVec3,
    radius: Option<f64>,
    from: f64,
    to: f64,
}

fn turned(at: DVec3, degrees: f64) -> DMat4 {
    DMat4::from_translation(at) * DMat4::from_rotation_z(degrees.to_radians())
}

impl Session {
    pub(super) fn dispatch_drives(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "add_belt_drive" | "add_chain_drive" => self.add_belt(tool == "add_chain_drive", args),
            "add_cycloidal_drive" => self.add_cycloidal(args),
            "add_strain_wave_drive" => self.add_strain_wave(args),
            "add_gearbox" => self.add_gearbox(args),
            _ => return self.dispatch_gear_parts(tool, args),
        })
    }

    /// Add the parts, each on its own hinge where it turns, linked to the
    /// first of them.
    fn add_moving(&mut self, list: Vec<New>, frame: &DMat4, args: &Value) -> Result<(Vec<Id>, Vec<Value>)> {
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let up = frame.transform_vector3(DVec3::Z).to_array();
        let (mut ids, mut rows, mut lead) = (Vec::new(), Vec::new(), None);
        for new in &list {
            let place = to_transform(&(*frame * new.place));
            let id = self.doc.add(new.shape.clone(), Fill::Solid, place);
            if let Some(part) = self.doc.part_mut(id) {
                part.name = new.name.clone();
                part.color = color.unwrap_or(part.color);
            }
            let mut row = json!({"id": id, "name": new.name});
            if let Some(ratio) = new.ratio {
                let joint = self.doc.add_joint(id, JointKind::Hinge, place.pos, up);
                row["joint"] = json!(joint);
                match lead {
                    None => lead = Some((joint, ratio)),
                    Some((lead, first)) => {
                        self.doc.links.push(Link::plain(lead, joint, ratio / first));
                        row["turns_per_turn_of_first"] = json!(round(ratio / first));
                    }
                }
            }
            ids.push(id);
            rows.push(row);
        }
        for (new, id) in list.iter().zip(&ids) {
            if let (Some(up), Some(part)) = (new.parent.map(|i| ids[i]), self.doc.part_mut(*id)) {
                part.parent = Some(up);
            }
        }
        Ok((ids, rows))
    }

    fn frame(args: &Value) -> Result<DMat4> {
        Ok(DMat4::from_translation(DVec3::from_array(arg::<[f64; 3]>(args, "position")?.unwrap_or_default())))
    }

    // ---- belts and chains ----

    fn shaft(&self, id: Id) -> Result<Shaft> {
        let part = self.part(id)?;
        let m = part.transform.matrix();
        let solid = self.solid(part)?.transformed(&m);
        let (lo, hi) = solid.bounds();
        let own_up = m.transform_vector3(DVec3::Z).normalize_or(DVec3::Z);
        let round = match part.shape {
            Shape::Cylinder { radius, top_radius, .. } if (radius - top_radius).abs() < 1e-9 => Some(radius),
            _ => None,
        };
        let hinge = self.doc.joint_of(id).filter(|j| j.kind == JointKind::Hinge);
        let (at, axis) = match hinge {
            Some(j) => (DVec3::from_array(j.origin), DVec3::from_array(j.axis).normalize_or(DVec3::Z)),
            None if round.is_some() => (m.transform_point3(DVec3::ZERO), own_up),
            None => ((lo + hi) / 2.0, DVec3::Z),
        };
        // Round only when the hinge runs along its middle.
        let off = (m.transform_point3(DVec3::ZERO) - at).cross(axis).length();
        let radius = round.filter(|_| own_up.cross(axis).length() < 1e-6 && off < 1e-4);
        let along: Vec<f64> = solid.mesh().positions.iter().map(|p| DVec3::from_array(*p).dot(axis)).collect();
        Ok(Shaft { id, at, axis, radius, from: along.iter().copied().fold(f64::MAX, f64::min), to: along.iter().copied().fold(f64::MIN, f64::max) })
    }

    /// The shafts named in a call, and the frame of a drive on them: the
    /// first shaft at the origin along Z, the second in the direction of X.
    fn shafts(&self, ids: &[Id]) -> Result<(Vec<Shaft>, DMat4)> {
        if ids.len() < 2 || ids.iter().collect::<HashSet<_>>().len() != ids.len() {
            return Err(bad("`shafts` needs at least two different parts"));
        }
        let mut list = ids.iter().map(|id| self.shaft(*id)).collect::<Result<Vec<_>>>()?;
        let z = list[0].axis;
        if list.iter().any(|s| s.axis.cross(z).length() > 1e-4) {
            return Err(bad("the shafts are not parallel: a belt or chain needs shafts that point the same way"));
        }
        for s in &mut list {
            if s.axis.dot(z) < 0.0 {
                (s.from, s.to) = (-s.to, -s.from);
            }
        }
        // On round shafts in the middle of what they share, otherwise on top.
        let (low, high) = (list.iter().map(|s| s.from).fold(f64::MIN, f64::max), list.iter().map(|s| s.to).fold(f64::MAX, f64::min));
        let level = if list.iter().all(|s| s.radius.is_some()) && high > low { (low + high) / 2.0 } else { list.iter().map(|s| s.to).fold(f64::MIN, f64::max) };
        let way = list[1].at - list[0].at;
        let x = (way - z * way.dot(z)).normalize_or_zero();
        if x == DVec3::ZERO {
            return Err(bad("the shafts are in the same line: a belt or chain needs shafts beside each other"));
        }
        let origin = list[0].at + z * (level - list[0].at.dot(z));
        let y = z.cross(x);
        Ok((list, DMat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), DVec4::new(origin.x, origin.y, origin.z, 1.0))))
    }

    fn add_belt(&mut self, chain: bool, args: &Value) -> Result<Value> {
        let kind = if chain {
            match arg::<String>(args, "chain")?.as_deref().unwrap_or("25") {
                "25" => drives::Kind::Chain(&drives::ANSI25),
                "35" => drives::Kind::Chain(&drives::ANSI35),
                other => return Err(bad(format!("`{other}` is not a chain; use 25 or 35"))),
            }
        } else {
            match arg::<String>(args, "kind")?.as_deref().unwrap_or("gt2") {
                "gt2" => drives::Kind::Toothed(&drives::GT2),
                "htd5m" => drives::Kind::Toothed(&drives::HTD5M),
                "round" => drives::Kind::Round(arg(args, "cord")?.unwrap_or(4.0)),
                other => return Err(bad(format!("`{other}` is not a belt; use gt2, htd5m or round"))),
            }
        };
        let is_round = matches!(kind, drives::Kind::Round(_));
        let ids: Vec<Id> = arg(args, "shafts")?.unwrap_or_default();
        let sizes = if is_round {
            [arg(args, "driver_diameter")?.unwrap_or(20.0), arg(args, "driven_diameter")?.unwrap_or(40.0)]
        } else {
            let usual = if chain { [13, 26] } else { [20, 40] };
            [f64::from(arg::<u32>(args, "driver_teeth")?.unwrap_or(usual[0])), f64::from(arg::<u32>(args, "driven_teeth")?.unwrap_or(usual[1]))]
        };
        let count = ids.len().max(2);
        let mut sizes: Vec<f64> = (0..count).map(|i| sizes[i.min(1)]).collect();
        if let Some(own) = arg::<Vec<[f64; 2]>>(args, "sizes")? {
            if own.len() != count || !is_round && own.iter().any(|s| s[0].fract() != 0.0 || s[0] < 1.0) {
                return Err(bad("`sizes` needs one whole number of teeth for each shaft"));
            }
            sizes = own.iter().map(|s| s[0]).collect();
        }
        let play = arg(args, "clearance")?.unwrap_or(0.1);
        let bore = arg(args, "bore")?.unwrap_or(5.0);
        let has_idler = arg(args, "idler")?.unwrap_or(false);
        let move_second = arg(args, "move_second")?.unwrap_or(false);
        let (shafts, frame) = if ids.is_empty() { (Vec::new(), Self::frame(args)?) } else { self.shafts(&ids)? };
        let mut places = vec![DVec2::ZERO, DVec2::new(arg(args, "center_distance")?.unwrap_or(60.0), 0.0)];
        if !places[1].is_finite() || places[1].x <= 0.0 {
            return Err(bad("the distance of the shafts must be more than zero"));
        }
        let mut order: Vec<usize> = (0..count).collect();
        if !shafts.is_empty() {
            let seen = frame.inverse();
            places = shafts.iter().map(|s| seen.transform_point3(s.at).truncate()).collect();
            if count > 2 {
                order = drives::order(&places);
            }
        }
        if places.iter().any(|a| places.iter().any(|b| a.distance(*b) > 5000.0)) {
            return Err(bad("the shafts are more than 5000 mm apart: too far for a belt or chain here"));
        }
        if move_second && count > 2 {
            return Err(bad("`move_second` works with two shafts; use an idler with more"));
        }
        // Small round holes come out too small; the gap of the teeth does not
        // know that.
        let small_hole = |d: f64| fits::gap_around_bought(Fit::Snug, d, &self.printer) - fits::gap(Fit::Snug, &self.printer);
        let bores = order.iter().map(|i| shafts.get(*i).and_then(|s| s.radius).map_or(bore, |r| 2.0 * (r + play + small_hole(2.0 * r)))).collect::<Vec<_>>();
        let fixed = !shafts.is_empty() && !move_second;
        let mut setup = Setup {
            kind,
            sizes: order.iter().map(|i| sizes[*i]).collect(),
            shafts: order.iter().map(|i| places[*i]).collect(),
            fixed: fixed || has_idler,
            idler: has_idler,
            bores,
            width: arg(args, "width")?.unwrap_or(if matches!(kind, drives::Kind::Toothed(b) if b.pitch > 3.0) { 15.0 } else { 6.0 }),
            rims: arg(args, "rims")?.unwrap_or(true),
            play,
            printed: arg(args, "printed_belt")?.unwrap_or(false),
        };
        if move_second && !shafts.is_empty() {
            // Out of the way of the first wheel, if it must be.
            let (now, least) = (setup.shafts[1].x, drives::least_distance(&setup)?);
            setup.shafts[1].x = now.max(least);
        }
        let d = drives::drive(&setup).map_err(|e| match e {
            // The shafts are not to be moved by a number here.
            KernelError::InvalidDimension(text) if !shafts.is_empty() && text.contains("must be at least") => bad(format!("the shafts are too close together: {text}")),
            e => e,
        })?;
        // What a belt can be stretched or a chain can hang through.
        let slack = if chain { 0.4 } else { 0.25 };
        if (d.way - d.length).abs() > 2.0 * slack {
            let right = d.right_distance.map_or(String::new(), |r| format!(" The nearest distance that suits one is {} mm, now it is {} mm.", round(r), round(d.distance)));
            return Err(bad(format!("no whole {} fits these shafts.{right} Set `idler` to take up the slack{}", if chain { "chain" } else { "belt" }, if count == 2 { ", or `move_second` to move the second shaft." } else { "." })));
        }
        self.place_belt(&d, &setup, &shafts, &order, &frame, args, chain)
    }

    #[allow(clippy::too_many_arguments)]
    fn place_belt(&mut self, d: &Drive, setup: &Setup, shafts: &[Shaft], order: &[usize], frame: &DMat4, args: &Value, chain: bool) -> Result<Value> {
        let middle = d.wheels.iter().map(|w| w.wheel.middle).fold(0.0, f64::max);
        let what = if chain { "Sprocket" } else { "Pulley" };
        let mut list: Vec<New> = Vec::new();
        // Which shaft each wheel is on. The driving wheel is the first, and
        // stays first in the list.
        let mut on: Vec<Option<usize>> = Vec::new();
        for (i, w) in d.wheels.iter().enumerate() {
            let name = if w.idler { "Idler".to_owned() } else { format!("{what} {}", if w.size.fract() == 0.0 { format!("{:.0}", w.size) } else { format!("{:.1}", w.size) }) };
            // An idler stands second.
            let has = d.wheels[..i].iter().any(|w| w.idler);
            on.push(if w.idler || shafts.is_empty() { None } else { order.get(i - usize::from(has)).copied() });
            list.push(New {
                name,
                shape: Shape::Fixed(w.wheel.solid.mesh().into()),
                place: turned(w.at.extend(middle - w.wheel.middle), w.turn_deg),
                ratio: shafts.is_empty().then_some(w.ratio),
                parent: None,
            });
        }
        let name = match d.strand.kind()? {
            drives::Kind::Toothed(b) => format!("{} belt", b.name),
            drives::Kind::Chain(c) => format!("{} chain", c.name),
            drives::Kind::Round(_) => "Round belt".into(),
        };
        list.push(New { name: format!("{name} (not printed)"), shape: Shape::Device(d.strand.id()), place: DMat4::from_translation(DVec3::new(0.0, 0.0, middle)), ratio: None, parent: None });
        if let Some(belt) = &d.printed {
            let (lo, _) = belt.bounds();
            let front = d.wheels.iter().map(|w| w.at.y - w.wheel.reach).fold(f64::MAX, f64::min);
            let (_, hi) = belt.bounds();
            list.push(New { name: format!("{name} to print"), shape: Shape::Fixed(belt.mesh().into()), place: DMat4::from_translation(DVec3::new(-lo.x, front - 8.0 - hi.y, 0.0)), ratio: None, parent: None });
        }
        let joints_before = self.doc.clone();
        let (ids, mut rows) = self.add_moving(list, frame, args)?;
        // It goes along when its wheels are moved.
        let n = d.wheels.len();
        let bore = |i: usize| setup.bores.get(i).or(setup.bores.last()).copied().unwrap_or(0.0);
        let mut nth = 0;
        let wheels = d.wheels.iter().zip(&ids).map(|(w, id)| {
            let own = bore(if w.idler { usize::MAX } else { nth });
            nth += usize::from(!w.idler);
            OnWheel { part: *id, size: w.size, middle: w.wheel.middle, bore: own, idler: w.idler }
        });
        let wheels_of = OnWheels { wheels: wheels.collect(), rims: setup.rims, play: setup.play, printed: d.printed.as_ref().and(ids.get(n + 1).copied()), loose: false };
        if let Some(part) = ids.get(n).and_then(|id| self.doc.part_mut(*id)) {
            part.belt = Some(wheels_of);
        }
        if d.printed.is_some() {
            if let Some(part) = ids.last().and_then(|id| self.doc.part_mut(*id)) {
                part.material = materials::find("tpu-95a").map(|m| m.id.clone());
            }
        }
        if !shafts.is_empty() {
            if let Err(e) = self.join_shafts(d, shafts, &on, &ids, &mut rows, frame) {
                self.doc = joints_before;
                return Err(e);
            }
        }
        let small = d.wheels.iter().filter(|w| !w.idler).min_by(|a, b| a.holds.total_cmp(&b.holds));
        let mut notes = Vec::new();
        let few = small.filter(|_| d.strand.count().is_some()).filter(|w| if chain { w.wrap_deg < 119.0 } else { w.holds < 5.5 });
        if let Some(w) = few {
            notes.push(if chain { format!("The chain goes only {:.0} degrees round the wheel with {:.0} teeth; 120 or more keeps it from jumping. Put the shafts further apart.", w.wrap_deg, w.size) } else { format!("Only {:.1} teeth hold on the wheel with {:.0} teeth; 6 or more give the belt its full strength.", w.holds, w.size) });
        }
        if (d.way - d.length).abs() > 0.02 {
            notes.push(format!("The shafts are {} mm away from the exact distance: leave a way to tighten it.", round((d.right_distance.unwrap_or(d.distance) - d.distance).abs())));
        }
        if d.wheels.iter().any(|w| w.idler) {
            notes.push("The idler needs a shaft of its own; it turns the other way.".into());
        }
        let driven = d.wheels.iter().rfind(|w| !w.idler);
        Ok(json!({
            "parts": rows,
            "to_buy": d.strand.to_buy(),
            "length_mm": round(d.length),
            "count": d.strand.count(),
            "center_distance_mm": round(d.distance),
            "driven_turns_per_driver_turn": driven.map(|w| round(w.ratio)),
            "holds": small.map(|w| round(w.holds)),
            "wrap_deg": small.map(|w| round(w.wrap_deg)),
            "few_hold": few.is_some(),
            "mismatch_mm": round((d.way - d.length).abs()),
            "notes": notes,
        }))
    }

    /// Fix the wheels to the shafts they are on and make the shafts turn
    /// together.
    fn join_shafts(&mut self, d: &Drive, shafts: &[Shaft], on: &[Option<usize>], ids: &[Id], rows: &mut [Value], frame: &DMat4) -> Result<()> {
        // The second shaft goes where the belt fits.
        let (_, _, at) = frame.to_scale_rotation_translation();
        let wanted = |i: usize| at + frame.transform_vector3(d.wheels[i].at.extend(0.0));
        for (i, s) in on.iter().enumerate().filter_map(|(i, s)| Some((i, &shafts[(*s)?]))) {
            let (goal, axis) = (wanted(i), s.axis);
            let off = goal - s.at;
            let off = off - axis * off.dot(axis);
            if off.length() > 1e-6 {
                crate::follow::shift(&mut self.doc, s.id, off);
            }
            if self.doc.joint_of(s.id).is_none_or(|j| j.kind != JointKind::Hinge) {
                let at = s.at + off;
                self.doc.add_joint(s.id, JointKind::Hinge, at.to_array(), s.axis.to_array());
            }
        }
        let up = frame.transform_vector3(DVec3::Z);
        let mut lead: Option<(Id, f64)> = None;
        for (i, w) in d.wheels.iter().enumerate() {
            let (joint, way) = match on[i] {
                Some(s) => {
                    if let Some(part) = self.doc.part_mut(ids[i]) {
                        part.parent = Some(shafts[s].id);
                    }
                    rows[i]["on"] = json!(shafts[s].id);
                    let j = self.doc.joint_of(shafts[s].id).ok_or_else(|| bad("a shaft lost its hinge"))?;
                    (j.id, DVec3::from_array(j.axis).dot(up).signum())
                }
                None => (self.doc.add_joint(ids[i], JointKind::Hinge, wanted(i).to_array(), up.to_array()), 1.0),
            };
            rows[i]["joint"] = json!(joint);
            let Some((driver, first)) = lead else {
                lead = Some((joint, way));
                continue;
            };
            // The first shaft must not already be driven by this one.
            let (mut at, mut steps) = (driver, 0);
            while let Some(l) = self.doc.links.iter().find(|l| l.driven == at) {
                at = l.driver;
                steps += 1;
                if at == joint || steps > 64 {
                    return Err(bad("this would make a loop: the first shaft is already driven by the other one. Name the driving shaft first"));
                }
            }
            self.doc.links.retain(|l| l.driven != joint);
            let ratio = w.ratio * way * first;
            // Everything stands in its first position while it is linked.
            self.doc.links.push(Link::plain(driver, joint, ratio));
            rows[i]["turns_per_turn_of_first"] = json!(round(ratio));
        }
        if let Some((driver, value)) = lead.and_then(|l| self.doc.joints.iter().find(|j| j.id == l.0)).map(|j| (j.id, j.value)) {
            self.doc.drive(driver, value);
        }
        Ok(())
    }

    // ---- reducers ----

    /// The parts beside each other on the plate, as they print.
    fn lay_out(list: Vec<New>, flip: &[bool]) -> Result<Vec<New>> {
        let mut x = 0.0;
        let mut out = Vec::new();
        for (new, flip) in list.into_iter().zip(flip) {
            let turn = if *flip { DMat4::from_rotation_x(std::f64::consts::PI) } else { DMat4::IDENTITY };
            let (lo, hi) = super::build(&new.shape, &Fill::Solid, &crate::text::NoFonts)?.transformed(&turn).bounds();
            // The first stays where it was asked for.
            let at = if out.is_empty() { DVec3::new(0.0, 0.0, -lo.z) } else { DVec3::new(x - lo.x, -(lo.y + hi.y) / 2.0, -lo.z) };
            x = at.x + hi.x + 4.0;
            out.push(New { place: DMat4::from_translation(at) * turn, ratio: None, parent: None, ..new });
        }
        Ok(out)
    }

    fn add_cycloidal(&mut self, args: &Value) -> Result<Value> {
        let c = Cycloid::plan(
            arg(args, "ratio")?.unwrap_or(11),
            arg(args, "diameter")?.unwrap_or(70.0),
            arg(args, "discs")?.unwrap_or(2),
            arg(args, "thickness")?.unwrap_or(6.0),
            arg(args, "bore")?.unwrap_or(5.0),
            arg(args, "clearance")?.unwrap_or(0.15),
        )?;
        let parts = c.parts()?;
        let flip: Vec<bool> = parts.iter().map(|p| p.flip).collect();
        let mut list: Vec<New> = parts
            .into_iter()
            .map(|p| New { name: p.name.into(), shape: Shape::Fixed(p.solid.mesh().into()), place: turned(DVec3::from_array(p.at), p.turn_deg), ratio: p.ratio, parent: p.parent })
            .collect();
        let assembled = arg(args, "assembled")?.unwrap_or(true);
        if !assembled {
            list = Self::lay_out(list, &flip)?;
        }
        let (_, rows) = self.add_moving(list, &Self::frame(args)?, args)?;
        let mut notes = vec!["The play adds up to a little free turning at the output. Grease the pins."];
        if c.discs == 1 {
            notes.push("The disc turns off centre: a single one shakes at speed, two balance each other.");
        }
        Ok(json!({
            "parts": rows,
            "output_turns_per_input_turn": round(-1.0 / f64::from(c.ratio)),
            "ring_pins": c.ratio + 1,
            "ring_pin_diameter_mm": round(2.0 * c.pin),
            "eccentricity_mm": round(c.offset),
            "output_pins": c.out_pins,
            "height_mm": round(c.height()),
            "backlash_deg": round(c.backlash_deg()),
            "assembled": assembled,
            "notes": notes,
        }))
    }

    fn add_strain_wave(&mut self, args: &Value) -> Result<Value> {
        let s = reducers::strain_wave(
            arg(args, "ratio")?.unwrap_or(30),
            arg(args, "diameter")?.unwrap_or(70.0),
            arg(args, "width")?.unwrap_or(8.0),
            arg(args, "wall")?.unwrap_or(0.8),
            arg(args, "bore")?.unwrap_or(5.0),
            arg(args, "clearance")?.unwrap_or(0.1),
        )?;
        let assembled = arg(args, "assembled")?.unwrap_or(true);
        let up = DMat4::from_translation(DVec3::new(0.0, 0.0, s.band_at));
        let cup = FlexCup { bent: assembled, ..s.cup };
        s.cup.build()?;
        let mut list = vec![
            New { name: "Oval plug".into(), shape: Shape::Fixed(s.plug.mesh().into()), place: up, ratio: Some(1.0), parent: None },
            New { name: "Toothed cup".into(), shape: Shape::FlexCup(cup), place: DMat4::IDENTITY, ratio: Some(-1.0 / f64::from(s.ratio)), parent: None },
            New { name: "Toothed ring".into(), shape: Shape::Fixed(s.ring.mesh().into()), place: up, ratio: None, parent: None },
        ];
        if !assembled {
            list = Self::lay_out(list, &[false; 3])?;
        }
        let (_, rows) = self.add_moving(list, &Self::frame(args)?, args)?;
        let strain = s.cup.strain() * 100.0;
        Ok(json!({
            "parts": rows,
            "output_turns_per_input_turn": round(-1.0 / f64::from(s.ratio)),
            "cup_teeth": s.cup.teeth,
            "ring_teeth": s.cup.teeth + 2,
            "module_mm": round(s.cup.module),
            "strain_percent": (strain * 100.0).round() / 100.0,
            "assembled": assembled,
            "notes": ["The cup is drawn bent as a ring would bend. Its force and life are not worked out: print the cup in a tough material such as PETG or nylon and see the drive as a demonstration."],
        }))
    }

    // ---- a train of gears ----

    fn add_gearbox(&mut self, args: &Value) -> Result<Value> {
        let id = arg::<String>(args, "material")?.unwrap_or_else(|| "petg".into());
        let material = materials::find(&id).ok_or_else(|| bad(format!("there is no material called `{id}`")))?;
        let wanted = Wanted {
            motor_rpm: need(args, "motor_rpm")?,
            out_rpm: need(args, "output_rpm")?,
            torque: arg(args, "torque")?.unwrap_or(0.5),
            strength: material.tensile_strength_mpa,
            bore: arg(args, "bore")?.unwrap_or(5.0),
            printer: self.printer.for_part(Some(&material.id)),
        };
        let chosen = arg::<String>(args, "plan")?.unwrap_or_else(|| "small".into());
        let plans = reducers::plan_gearbox(&wanted)?;
        let names = ["few", "small", "exact"];
        let pick = names.iter().position(|n| *n == chosen).ok_or_else(|| bad(format!("`{chosen}` is not a plan; use small, few or exact")))?;
        let row = |name: &str, p: &Plan| {
            json!({
                "plan": name,
                "stages": p.stages.iter().map(|s| json!({"pinion_teeth": s.pinion, "wheel_teeth": s.wheel, "module": s.module, "width_mm": s.width, "center_distance_mm": round(s.center), "safety": round(s.safety)})).collect::<Vec<_>>(),
                "ratio": round(p.ratio()),
                "output_rpm": round(p.out_rpm),
                "efficiency": round(p.efficiency),
                "motor_torque_nm": round(p.motor_torque),
                "size_mm": p.size.map(round),
            })
        };
        let mut out = json!({
            "plans": names.iter().zip(&plans).map(|(n, p)| row(n, p)).collect::<Vec<_>>(),
            "notes": ["Efficiency is an estimate: 4 % is lost in each pair of printed teeth. The motor needs some torque to spare for starting.", "Shafts and the case are yours to add; the first and last shaft need bearings when it runs for long."],
        });
        if arg(args, "only_plan")?.unwrap_or(false) {
            return Ok(out);
        }
        let plan = &plans[pick];
        let x = plan.shafts();
        // On each shaft the wheel of the stage before and the pinion of the
        // next, each turned so that its teeth meet.
        let mut shafts: Vec<Vec<Child>> = vec![Vec::new(); x.len()];
        let mut level = 0.0;
        for (i, s) in plan.stages.iter().enumerate() {
            let (a, b) = s.gears(i == 0, &wanted);
            let m = mesh_pair(&a, &b)?;
            let way: f64 = if x[i + 1] > x[i] { 0.0 } else { std::f64::consts::PI };
            let low = if i == 0 { 0.0 } else { level - reducers::LEVEL_GAP };
            let meets = driven_angle(&m, a.teeth, b.teeth, 0.0, way);
            let turn = |z: f64, angle: f64| Transform { pos: [0.0, 0.0, z], rot_deg: [0.0, 0.0, angle.to_degrees()] };
            shafts[i].push(Child::new(Shape::Gear(a), Fill::Solid, turn(low, 0.0)));
            shafts[i + 1].push(Child::new(Shape::Gear(b), Fill::Solid, turn(level, meets)));
            level += s.width + reducers::LEVEL_GAP;
        }
        let mut ratio = 1.0;
        let mut list = Vec::new();
        for (i, gears) in shafts.into_iter().enumerate() {
            if i > 0 {
                ratio *= -f64::from(plan.stages[i - 1].pinion) / f64::from(plan.stages[i - 1].wheel);
            }
            let name = if i == 0 { "Motor gear".into() } else if i + 1 == x.len() { "Output gear".into() } else { format!("Double gear {i}") };
            let mut place = DMat4::from_translation(DVec3::new(x[i], 0.0, 0.0));
            let mut gears = gears.into_iter();
            let shape = match (gears.next(), gears.next()) {
                (Some(a), None) => {
                    place *= a.transform.matrix();
                    a.shape
                }
                (Some(mut a), Some(mut b)) => {
                    // The part begins where its lower gear begins.
                    let z = a.transform.pos[2];
                    place *= DMat4::from_translation(DVec3::new(0.0, 0.0, z));
                    a.transform.pos[2] = 0.0;
                    b.transform.pos[2] -= z;
                    Shape::Group { op: BoolOp::Add, children: vec![a, b] }
                }
                _ => continue,
            };
            list.push(New { name, shape, place, ratio: Some(ratio), parent: None });
        }
        let (ids, rows) = self.add_moving(list, &Self::frame(args)?, args)?;
        // Each shaft is turned by the one before it, as its teeth are.
        let joints: Vec<Id> = rows.iter().filter_map(|r| r["joint"].as_u64()).collect();
        for (i, s) in plan.stages.iter().enumerate() {
            if let Some(l) = self.doc.links.iter_mut().find(|l| l.driven == joints[i + 1]) {
                (l.driver, l.ratio) = (joints[i], -f64::from(s.pinion) / f64::from(s.wheel));
            }
        }
        for part in self.doc.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
            part.material = Some(material.id.clone());
            // The play came from the printer, so it can follow it.
            let note = |shape: &Shape| match shape {
                Shape::Gear(g) => Some(FitNote { place: Kind::Teeth.id().into(), fit: Fit::Snug, gap: g.backlash / 2.0, by: By::Named, inside: None }),
                _ => None,
            };
            part.fits.extend(note(&part.shape));
            if let Shape::Group { children, .. } = &mut part.shape {
                for c in children {
                    c.fits.extend(note(&c.shape));
                }
            }
        }
        out["parts"] = json!(rows);
        out["built"] = json!(chosen);
        out["output_turns_per_motor_turn"] = json!((ratio * 1e6).round() / 1e6);
        Ok(out)
    }
}

/// The gap of a drive on shafts that are already there comes from its fit
/// like any other, but it cannot be set again: the shafts are not known to
/// the recipe.
pub(super) fn can_be_made_again(args: &Value) -> bool {
    args.get("shafts").and_then(Value::as_array).is_none_or(Vec::is_empty)
}
