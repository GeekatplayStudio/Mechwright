//! The part of the command API about mechanisms that run: springs that push
//! a joint, and the calculation of what happens when they are let go.

use std::sync::Arc;

use glam::DVec3;
use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, round, schema};
use crate::materials::{self, PrintSettings};
use crate::run::{self, End, Setup, Weighed, Wheels};
use crate::scene::{Id, JointKind};
use crate::shape::Shape;
use crate::spring_work::{Known, SpringWork};
use crate::Result;

/// How much less and more friction than expected is looked at too.
const FRICTION_SPAN: [f64; 2] = [0.6, 1.5];
/// Less push to spare than this is not to be relied on.
pub const ENOUGH: f64 = 1.5;

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name: &'static str, description: &'static str, input: Value, read_only: bool| ToolSpec { name, description, input_schema: input, read_only };
    const RUN: [Field; 19] = [
        ("joint", "integer", "The joint all others follow. Default: the one a spring pushes.", false),
        ("wind", "number", "How far the spring is wound or pushed at the start, in its degrees or mm. Default: the movement it was made for.", false),
        ("from", "number", "Instead of `wind`: where the joint starts, degrees or mm.", false),
        ("to", "number", "Where the joint is stopped, degrees or mm. Default: nowhere before the end of its limits.", false),
        ("seconds", "number", "Look at no more than this, s. Default 120.", false),
        ("push", "number", "A steady push on the joint as well as the springs, or instead of them: N·mm on a hinge, N on a slider; below 0 it pushes backwards.", false),
        ("loads", "points", "What joints have to overcome besides friction, as [[joint, load], …], N·mm on a hinge, N on a slider.", false),
        ("down", "vec3", "The way things fall when it is used. Default [0, 0, -1]; [0, 0, 0] leaves gravity out.", false),
        ("friction", "number", "Friction, 0 to 1.5; about 0.15 with grease. Default: what was measured for the material (compare_test_print), else 0.3, dry plastic.", false),
        ("took", "number", "How long a printed one really ran from the same start, s: compared, and also says which friction would explain it.", false),
        ("went", "number", "How far a printed one really went: mm on the table with `wheels`, else turns of the leading joint, or mm of a slider. Tells the friction better than the time.", false),
        ("wheels", "ids", "Wheels that roll and carry the whole thing along: their hinges, or the parts themselves.", false),
        ("wheel_diameter", "number", "With `wheels`: their diameter, mm. Default: measured on the first.", false),
        ("weight", "number", "With `wheels`: what they carry, g. Default: the weight of all parts.", false),
        ("knocked", "ids", "Joints that are knocked to and fro, as the anchor of a clockwork is, so that they give nothing back. Default: those that swing six times or more in a turn of what moves them.", false),
        ("material", "string", "Material of the parts that have none of their own. Default: the one set for the printer.", false),
        ("walls_mm", "number", "Thickness of the printed outer walls, for the weight, mm. Default 1.2.", false),
        ("infill_percent", "number", "Percent of the inside filled, for the weight. Default 20.", false),
        ("points", "integer", "Points of the line of positions in time that is given back, 2 to 300. Default 40.", false),
    ];
    vec![
        t("attach_spring", "Let a spring push a joint. A spring part (add_clock_spring, add_coil_spring, …) is given by its id: how it moves with the joint is worked out from where it stands, and from then on it is drawn bent, wound or pushed together as the joint moves. The end it is made from (the bottom of a coil, the hub of a clock spring, the block of a leaf) stays with the part it is attached to (set_parent), its other end goes with the joint; attached to the moving part it is the other way round. A spring that was drawn by hand is given by its `rate` (see spring_info). A spring that already pushes a joint is moved to this one.", schema(&[
            ("joint", "integer", "The joint it pushes.", true),
            ("part", "integer", "The spring part. Leave out for a spring given by its rate.", false),
            ("spring", "integer", "Instead of adding one: the attached spring to change, by its id from this command or list_joints.", false),
            ("loaded", "number", "How far it is already wound or pushed when the joint is at 0, degrees or mm. Default 0.", false),
            ("rate", "number", "Without `part`: N·mm for each degree of a hinge, N for each mm of a slider.", false),
            ("most", "number", "Without `part`: how far it can be moved, degrees or mm.", false),
            ("released", "boolean", "Without `part`: it is let go, and not loaded, as the joint counts up. Default false.", false),
            ("room", "vec3", "Without `part`: the room the drawn spring takes around the axis of the joint, [diameter, from, to] in mm, the heights along the axis from the joint's pivot, counted upwards. check_motion then takes overlaps in there for the spring, which bends.", false),
        ]), false),
        t("detach_spring", "Take a spring off its joint. A spring part stays, and is drawn free again.", schema(&[("spring", "integer", "Id of the attached spring, from attach_spring or list_joints, or of the spring part.", true)]), false),
        t("run_mechanism", "Let a mechanism run by its springs, by gravity or by a steady push, and say whether it runs, how fast and for how long. Weighs all parts, follows the power through the gears, cams and links, and counts the friction in teeth, bearings (their size is measured), cams and wheels, and what a clockwork's anchor loses in its knocks. Also worked out with less and with more friction, since nobody knows it well. An estimate: springs of plastic get weaker when they stay wound. Changes nothing.", schema(&RUN), true),
    ]
}

pub(super) fn choices(tool: &str, field: &str) -> Vec<String> {
    match (tool, field) {
        ("run_mechanism", "material") => materials::library().iter().map(|m| m.id.clone()).collect(),
        _ => Vec::new(),
    }
}

/// A spring at work in words and numbers, for `list_joints` and others.
pub(super) fn describe(doc: &crate::scene::Document, w: &SpringWork) -> Value {
    let mut v = json!({"spring": w.id, "joint": w.joint, "movement_per_unit": round(w.gain), "loaded_at_0": round(w.loaded)});
    if let Some(p) = w.part {
        v["part"] = json!(p);
    }
    if w.part.is_none() {
        v["rate"] = json!(round(w.rate));
    }
    if let (Some(k), Some(j)) = (Known::of(doc, w), doc.joints.iter().find(|j| j.id == w.joint)) {
        let now = w.moved(j.value);
        v["moved_now"] = json!(round(now));
        v["load_now"] = json!(round(k.load(now)));
        v["unit"] = json!(if k.twists() { "degrees, N·mm" } else { "mm, N" });
        for (name, most) in [("closed_at", k.closed), ("limit", k.limit)] {
            if most.is_finite() {
                v[name] = json!(round(most));
            }
        }
        // At the ends of the joint it must neither be closed nor break.
        if j.limited {
            let far = [j.min, j.max].map(|x| w.moved(x)).into_iter().fold(f64::MIN, f64::max);
            if far > k.closed.min(k.limit) + 1e-6 {
                v["warning"] = json!(format!("At the end of the joint it would be moved by {}, but it {} at {}.", round(far), if k.closed <= k.limit { "is closed" } else { "breaks or stays bent" }, round(k.closed.min(k.limit))));
            }
        }
    }
    v
}

/// How far the wheels carry it in a run, mm.
fn rolled(r: &run::Run, w: &Wheels) -> f64 {
    let turned = r.joints.iter().find(|j| j.joint == w.joints[0]).map_or(0.0, |j| j.fastest);
    // Along the wheel, for all of the way.
    let ratio = if r.fastest > 0.0 { turned / r.fastest } else { 0.0 };
    r.way * ratio.to_radians() * w.diameter / 2.0
}

impl Session {
    pub(super) fn dispatch_run(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "attach_spring" => self.attach_spring(args),
            "detach_spring" => self.detach_spring(args),
            "run_mechanism" => self.run_mechanism(args),
            _ => return None,
        })
    }

    fn attach_spring(&mut self, args: &Value) -> Result<Value> {
        let joint: Id = need(args, "joint")?;
        let Some(j) = self.doc.joints.iter().find(|j| j.id == joint) else { return Err(bad(format!("there is no joint with id {joint}; call list_joints"))) };
        let value = j.value;
        let loaded = arg::<f64>(args, "loaded")?.unwrap_or(0.0);
        let work = match arg::<Id>(args, "part")? {
            Some(part) => {
                if let Some(name) = ["rate", "most", "released", "room"].iter().find(|n| !args[**n].is_null()) {
                    return Err(bad(format!("`{name}` is for a spring without a part: this one knows its own")));
                }
                if !matches!(self.part(part)?.shape, Shape::Spring(_)) {
                    return Err(bad("that part is not a spring made with add_clock_spring, add_coil_spring and so on. For a spring drawn by hand leave `part` out and give its `rate`"));
                }
                SpringWork { id: 0, joint, part: Some(part), rate: 0.0, most: 0.0, loaded, gain: self.doc.spring_gain(part, joint)?, room: None }
            }
            None => {
                let rate = crate::positive("`rate`", arg(args, "rate")?.ok_or_else(|| bad("give the spring's `part`, or its `rate`"))?)?;
                let most = arg::<f64>(args, "most")?.unwrap_or(0.0);
                if most < 0.0 {
                    return Err(bad("`most` must be greater than 0"));
                }
                let room = arg::<[f64; 3]>(args, "room")?;
                if room.is_some_and(|r| !(r[0] > 0.0 && r[2] > r[1])) {
                    return Err(bad("`room` is [diameter, from, to] with a diameter above 0 and `to` above `from`"));
                }
                let gain = if arg::<bool>(args, "released")?.unwrap_or(false) { -1.0 } else { 1.0 };
                SpringWork { id: 0, joint, part: None, rate, most, loaded, gain, room }
            }
        };
        let id = match arg::<Id>(args, "spring")? {
            Some(id) => {
                let before = self.doc.springs.len();
                self.doc.springs.retain(|s| s.id != id);
                if self.doc.springs.len() == before {
                    return Err(bad(format!("no attached spring has the id {id}; call list_joints")));
                }
                id
            }
            None => self.doc.fresh_id(),
        };
        // One part is one spring.
        self.doc.springs.retain(|s| s.part.is_none() || s.part != work.part);
        self.doc.springs.push(SpringWork { id, ..work });
        // Draws it as it is now; the joint stays where it is.
        self.doc.drive(joint, value);
        self.doc.tidy_springs();
        let work = self.doc.springs.last().cloned().ok_or(crate::KernelError::Empty)?;
        if let Some(part) = work.part {
            self.solid(self.part(part)?)?;
        }
        Ok(describe(&self.doc, &work))
    }

    fn detach_spring(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "spring")?;
        let before = self.doc.springs.len();
        self.doc.springs.retain(|s| s.id != id && s.part != Some(id));
        if self.doc.springs.len() == before {
            return Err(bad(format!("no spring with id {id} pushes a joint; call list_joints")));
        }
        self.doc.tidy_springs();
        Ok(json!({"springs": self.doc.springs.len()}))
    }

    /// Every visible part with its weight. Bought parts are taken for steel
    /// or, when they are more than a piece of metal, for something lighter.
    fn weighed(&self, usual: &str, settings: &PrintSettings) -> Result<Vec<Weighed>> {
        let parts: Vec<_> = self.doc.parts.iter().filter(|p| p.visible).collect();
        let found = super::in_parallel(parts.len(), |i| {
            let p = parts[i];
            let solid = self.solid(p).ok()?;
            let volume = solid.volume();
            let grams = match &p.shape {
                Shape::Fastener(_) => volume * 7.85e-3,
                Shape::Spring(s) if s.bought() => volume * 7.85e-3,
                Shape::Device(_) => volume * 2.7e-3,
                _ => {
                    let material = materials::find(p.material.as_deref().unwrap_or(usual)).or_else(|| materials::find("pla"))?;
                    // A spring is printed solid.
                    let settings = if matches!(p.shape, Shape::Spring(_)) { PrintSettings::solid() } else { *settings };
                    materials::mass_grams(volume.max(0.0), solid.surface_area(), material, &settings).ok()?
                }
            };
            Some(Weighed::new(p.id, Arc::new(solid.mesh()), grams))
        });
        Ok(found.into_iter().flatten().collect())
    }

    /// The hinge with this id, or the one of the part with this id.
    fn hinge_of(&self, id: Id) -> Result<Id> {
        let joint = self.doc.joints.iter().find(|j| j.id == id).or_else(|| self.doc.joints_of(id).find(|j| j.kind == JointKind::Hinge));
        joint.map(|j| j.id).ok_or_else(|| bad(format!("the wheel {id} does not turn: give it a hinge first")))
    }

    /// How wide a wheel is, measured about its hinge.
    fn across(&self, id: Id) -> Result<f64> {
        let id = self.hinge_of(id)?;
        let Some(joint) = self.doc.joints.iter().find(|j| j.id == id) else { return Err(crate::KernelError::Empty) };
        let part = self.part(joint.part)?;
        let (m, origin, axis) = (part.transform.matrix(), DVec3::from_array(joint.origin), DVec3::from_array(joint.axis).normalize_or(DVec3::Z));
        let far = self.solid(part)?.mesh().positions.iter().map(|p| (m.transform_point3(DVec3::from_array(*p)) - origin).cross(axis).length()).fold(0.0, f64::max);
        crate::positive("`wheel_diameter`", 2.0 * far)
    }

    fn run_mechanism(&mut self, args: &Value) -> Result<Value> {
        let doc = &self.doc;
        // The spring that is let go, and the joint all others follow.
        let root = |mut id: Id| {
            for _ in 0..doc.links.len() {
                match doc.links.iter().find(|l| l.driven == id) {
                    Some(l) => id = l.driver,
                    None => break,
                }
            }
            id
        };
        let joint = match arg::<Id>(args, "joint")? {
            Some(id) => {
                if !doc.joints.iter().any(|j| j.id == id) {
                    return Err(bad(format!("there is no joint with id {id}; call list_joints")));
                }
                root(id)
            }
            None => match doc.springs.first() {
                Some(s) => root(s.joint),
                None => {
                    let leads: Vec<Id> = doc.joints.iter().map(|j| j.id).filter(|id| root(*id) == *id).collect();
                    match leads.as_slice() {
                        [one] => *one,
                        [] => return Err(bad("nothing can move here: add a joint first (add_joint)")),
                        _ => return Err(bad("say which `joint` leads, or attach a spring to it (attach_spring)")),
                    }
                }
            },
        };
        let Some(lead) = doc.joints.iter().find(|j| j.id == joint) else { return Err(bad("that joint is gone")) };
        let push = arg::<f64>(args, "push")?.unwrap_or(0.0);
        let down = match arg::<[f64; 3]>(args, "down")? {
            Some(d) => DVec3::from_array(d).try_normalize(),
            None => Some(DVec3::NEG_Z),
        };
        let springs: Vec<Known> = doc.springs.iter().filter(|s| root(s.joint) == joint).filter_map(|s| Known::of(doc, s)).collect();
        let main = springs.iter().find(|s| s.work.joint == joint);
        let mut warnings: Vec<String> = Vec::new();
        // The same as codes and values, for a window in another language.
        let mut notes: Vec<Value> = Vec::new();
        let mut wound = None;
        let from = match (arg::<f64>(args, "from")?, arg::<f64>(args, "wind")?) {
            (Some(_), Some(_)) => return Err(bad("give `from` or `wind`, not both")),
            (Some(v), None) => v,
            (None, wind) => match main {
                Some(s) => {
                    let made_for = s.work.part.and_then(|id| doc.part(id)).map_or(0.0, |p| if let Shape::Spring(x) = &p.shape { x.travel } else { 0.0 });
                    let wind = wind.unwrap_or(if made_for > 0.0 { made_for } else if s.closed.is_finite() { s.closed } else { s.work.moved(lead.value) });
                    if wind > s.closed + 1e-6 {
                        return Err(bad(format!("the spring is closed when it is moved by {}: `wind` it less", round(s.closed))));
                    }
                    if wind > s.limit + 1e-6 {
                        notes.push(json!({"note": "past-limit", "values": [round(wind), round(s.limit)]}));
                        warnings.push(format!("Moved by {} the spring breaks or stays bent: it holds {}.", round(wind), round(s.limit)));
                    }
                    wound = Some((wind, s.load(wind)));
                    s.work.value_at(wind)
                }
                None if wind.is_some() => return Err(bad("no spring pushes this joint, so there is nothing to wind; attach_spring first, or give `from`")),
                None => lead.value,
            },
        };
        if springs.is_empty() && push == 0.0 && down.is_none() {
            return Err(bad("nothing pushes: attach a spring (attach_spring), give a `push`, or let it fall by its weight (`down`)"));
        }
        let usual = arg::<String>(args, "material")?.unwrap_or_else(|| self.printer.material.clone());
        materials::require(&usual)?;
        let fill = PrintSettings::default();
        let settings = PrintSettings { walls_mm: arg(args, "walls_mm")?.unwrap_or(fill.walls_mm), infill_percent: arg(args, "infill_percent")?.unwrap_or(fill.infill_percent), ..fill };
        if !(settings.walls_mm > 0.0 && (0.0..=100.0).contains(&settings.infill_percent)) {
            return Err(bad("`walls_mm` must be greater than 0 and `infill_percent` 0 to 100"));
        }
        let parts = self.weighed(&usual, &settings)?;
        let whole: f64 = parts.iter().map(|p| p.grams).sum();
        let wheels = match arg::<Vec<Id>>(args, "wheels")?.filter(|w| !w.is_empty()) {
            Some(ids) => Some(Wheels { diameter: arg::<f64>(args, "wheel_diameter")?.map_or_else(|| self.across(ids[0]), |d| crate::positive("`wheel_diameter`", d))?, joints: ids.into_iter().map(|id| self.hinge_of(id)).collect::<Result<_>>()?, grams: arg::<f64>(args, "weight")?.map_or(Ok(whole), |w| crate::positive("`weight`", w))? }),
            None => None,
        };
        let friction = arg::<f64>(args, "friction")?.or_else(|| materials::find(&usual).and_then(|m| m.friction)).unwrap_or(crate::trials::USUAL_FRICTION);
        let took = arg::<f64>(args, "took")?.map(|t| crate::positive("`took`", t)).transpose()?;
        let went = arg::<f64>(args, "went")?.map(|t| crate::positive("`went`", t)).transpose()?;
        let loads: Vec<(Id, f64)> = arg::<Vec<[f64; 2]>>(args, "loads")?.unwrap_or_default().into_iter().map(|l| (l[0] as Id, l[1])).collect();
        let setup = Setup { joint, from, to: arg(args, "to")?, seconds: arg::<f64>(args, "seconds")?.unwrap_or(120.0).max(took.map_or(0.0, |t| (3.0 * t).min(3600.0))), push, loads, down, friction, wheels, knocked: arg(args, "knocked")? };
        let points = arg::<usize>(args, "points")?.unwrap_or(40).clamp(2, 300);
        let doc = &self.doc;
        let mut runs = super::in_parallel(3, |i| {
            let friction = if i == 0 { friction } else { (friction * FRICTION_SPAN[i - 1]).min(1.5) };
            run::run(doc, &parts, &Setup { friction, ..setup.clone() })
        })
        .into_iter();
        let (Some(r), Some(easy), Some(hard)) = (runs.next(), runs.next(), runs.next()) else { return Err(crate::KernelError::Empty) };
        let (r, easy, hard) = (r?, easy?, hard?);

        let hinge = lead.kind == JointKind::Hinge;
        let name = |id: Id| doc.joints.iter().find(|j| j.id == id).and_then(|j| doc.part(j.part)).map_or(String::new(), |p| p.name.clone());
        let is_hinge = |id: Id| doc.joints.iter().any(|j| j.id == id && j.kind == JointKind::Hinge);
        let word = |e: End| match e {
            End::Stuck => "stuck",
            End::Rest => "rest",
            End::Arrived => "arrived",
            End::Closed => "closed",
            End::Running => "running",
        };
        let runs = r.way > 0.0;
        let mean = if r.seconds > 0.0 { r.way / r.seconds } else { 0.0 };
        let mut out = json!({
            "runs": runs, "ends": word(r.end), "joint": joint, "part_name": name(joint), "unit": if hinge { "degrees" } else { "mm" },
            "seconds": round(r.seconds), "from": round(r.from), "to": round(r.to), "way": round(r.way),
            "mean_speed": round(mean), "fastest_speed": round(r.fastest),
            "friction": round(friction),
            "with_less_friction": {"friction": round(friction * FRICTION_SPAN[0]), "ends": word(easy.end), "seconds": round(easy.seconds)},
            "with_more_friction": {"friction": round((friction * FRICTION_SPAN[1]).min(1.5)), "ends": word(hard.end), "seconds": round(hard.seconds)},
        });
        if hinge {
            out["turns"] = json!(round(r.way / 360.0));
            out["mean_rpm"] = json!(round(mean / 6.0));
        }
        if let Some((moved, load)) = wound {
            out["spring_at_start"] = json!({"moved": round(moved), "load": round(load), "unit": if main.is_some_and(Known::twists) { "degrees, N·mm" } else { "mm, N" }});
            if let Some(s) = main {
                if s.limit.is_finite() {
                    out["spring_at_start"]["limit"] = json!(round(s.limit));
                }
                out["spring_at_end"] = json!(round(s.work.moved(r.to)));
            }
        }
        if let Some((m, at)) = r.margin {
            out["push_to_need"] = json!({"times": round(m), "at_value": round(at)});
        }
        if let Some(w) = &setup.wheels {
            let way = rolled(&r, w);
            out["rolls_mm"] = json!(round(way));
            out["rolls_mm_per_s"] = json!(round(if r.seconds > 0.0 { way / r.seconds } else { 0.0 }));
        }
        if runs && (took.is_some() || went.is_some()) {
            // The way when it is known: a clockwork keeps its time whatever
            // the friction is, but not its way.
            let far = |r: &run::Run| match &setup.wheels {
                Some(w) => rolled(r, w),
                None if hinge => r.way / 360.0,
                None => r.way,
            };
            let time = |r: &run::Run| r.seconds;
            let by = match (went, took) {
                (Some(v), _) => run::friction_for(doc, &parts, &setup, v, far)?,
                (None, Some(v)) => run::friction_for(doc, &parts, &setup, v, time)?,
                _ => return Err(crate::KernelError::Empty),
            };
            let mut real = json!({"by": if went.is_some() { "way" } else { "time" }, "between": [round(by.least), round(by.most)]});
            if let Some(v) = took {
                real["seconds"] = json!(round(v));
                real["times"] = json!(round(v / r.seconds.max(1e-9)));
            }
            if let Some(v) = went {
                real["went"] = json!(round(v));
                real["went_unit"] = json!(if setup.wheels.is_none() && hinge { "turns" } else { "mm" });
                real["went_expected"] = json!(round(far(&r)));
            }
            if let Some(f) = by.friction {
                real["friction"] = json!(round(f));
                if went.is_some() && took.is_some() {
                    // The time is left as a check of all the rest.
                    real["seconds_with_it"] = json!(round(run::run(doc, &parts, &Setup { friction: f, ..setup.clone() })?.seconds));
                }
            }
            out["real"] = real;
        }
        let b = r.books;
        let all = b.given + (-b.lifted).max(0.0);
        if all > 0.0 {
            let part = |v: f64| round((v / all * 1000.0).round() / 10.0);
            out["energy_mj"] = json!(round(all));
            out["energy_percent"] = json!({"teeth": part(b.teeth), "bearings": part(b.bearings), "cams": part(b.rubbing), "knocks": part(b.knocks), "rolling": part(b.rolling), "load": part(b.load), "lifting": part(b.lifted.max(0.0)), "moving_at_end": part(b.moving)});
        }
        out["joints"] = r
            .joints
            .iter()
            .map(|j| {
                let turns = is_hinge(j.joint);
                let mut v = json!({"joint": j.joint, "part_name": name(j.joint), if turns { "fastest_rpm" } else { "fastest_mm_per_s" }: round(if turns { j.fastest / 6.0 } else { j.fastest })});
                if turns {
                    v["bearing_radius_mm"] = json!(round(j.bearing));
                    v["bearing_found"] = json!(j.found);
                }
                if all > 0.0 && j.lost > 0.0 {
                    v["bearing_percent"] = json!(round((j.lost / all * 1000.0).round() / 10.0));
                }
                if let Some(by) = j.by {
                    v["moved_by"] = json!(by);
                }
                if j.swings > 1.0 {
                    v["swings"] = json!(round(j.swings));
                    v["swings_per_s"] = json!(round(j.swings / r.seconds.max(1e-9)));
                }
                if j.knocked {
                    v["knocked"] = json!(true);
                }
                v
            })
            .collect();
        // Do the teeth take what the spring gives?
        let start: f64 = wound.map_or(0.0, |w| w.1 * main.map_or(1.0, |s| s.work.gain.abs())) + push.abs();
        if runs && start > 0.0 {
            let drive = crate::gear_loads::Drive { gear: lead.part, speed: (r.fastest / if hinge { 6.0 } else { 1.0 }).max(1e-3), torque: start, material: usual.clone() };
            if let Some(l) = crate::gear_loads::survey(doc, &drive).ok().and_then(|s| s.0.into_iter().filter(|l| l.safety.is_some()).min_by(|a, b| a.safety.unwrap_or(f64::MAX).total_cmp(&b.safety.unwrap_or(f64::MAX)))) {
                let safety = l.safety.unwrap_or(f64::MAX);
                out["weakest_teeth"] = json!({"part": l.id, "part_name": l.name, "safety": round(safety)});
                if safety < 2.0 {
                    notes.push(json!({"note": "teeth", "values": [l.name, round(safety)]}));
                    warnings.push(format!("The teeth of {} are close to breaking under the full spring (safety {}).", l.name, round(safety)));
                }
            }
        }
        if let Some((m, _)) = r.margin.filter(|m| runs && m.0 < ENOUGH) {
            notes.push(json!({"note": "little-push", "values": [round(m)]}));
            warnings.push(format!("There is little push to spare: {} times what it needs. A bit more friction stops it.", round(m)));
        }
        if runs && hard.way < 0.5 * r.way && r.end != End::Running {
            notes.push(json!({"note": "stops-early", "values": []}));
            warnings.push("With more friction it stops much earlier. Print a test of the bearings before the whole.".into());
        }
        if let Some(j) = r.joints.iter().filter(|_| all > 0.0).max_by(|a, b| a.lost.total_cmp(&b.lost)).filter(|j| j.lost > 0.2 * all) {
            notes.push(json!({"note": "bearing", "values": [name(j.joint), (j.lost / all * 100.0).round()]}));
            warnings.push(format!("The bearing of {} alone takes {} % of the energy: a thinner pin, a ball bearing or a little grease helps most there.", name(j.joint), (j.lost / all * 100.0).round()));
        }
        let unknown: Vec<String> = r.joints.iter().filter(|j| is_hinge(j.joint) && !j.found).map(|j| name(j.joint)).collect();
        if !unknown.is_empty() {
            notes.push(json!({"note": "no-bearing", "values": [unknown.join(", ")]}));
            warnings.push(format!("No bearing was found for {}: a pin of 6 mm is assumed.", unknown.join(", ")));
        }
        if !runs && springs.is_empty() && push == 0.0 {
            notes.push(json!({"note": "no-push", "values": []}));
            warnings.push("No spring is attached and no push is given: only its weight could move it.".into());
        }
        out["verdict"] = json!(match (runs, r.end) {
            (false, End::Arrived) => "It stands at its stop already.",
            (false, End::Closed) => "The spring is closed.",
            (false, _) => "It does not start: friction holds it.",
            (_, End::Rest) => "It runs until the push no longer overcomes the friction.",
            (_, End::Arrived) => "It runs to its stop.",
            (_, End::Closed) => "It runs until a spring is closed.",
            _ => "It still runs when the time is over.",
        });
        let every = (r.line.len() / points).max(1);
        let mut line: Vec<[f64; 2]> = r.line.iter().step_by(every).map(|p| [round(p[0]), round(p[1])]).collect();
        if let Some(last) = r.line.last().map(|p| [round(p[0]), round(p[1])]).filter(|p| line.last() != Some(p)) {
            line.push(last);
        }
        out["line"] = json!(line);
        out["weight_g"] = json!(round(whole));
        out["warnings"] = json!(warnings);
        out["notes"] = json!(notes);
        out["assumed"] = json!("Losses in teeth as for gear_train_info, more or less with the friction. Cams and followers rub on a slope of 30°. An anchor that is knocked gives nothing back. Air, stiff plastic, crooked shafts and springs that got weak are not in it.");
        Ok(out)
    }
}
