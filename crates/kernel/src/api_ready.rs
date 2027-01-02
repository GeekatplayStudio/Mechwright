//! The last look before printing: every check in one call, and only what
//! really stands in the way, worst first.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, round, schema};
use crate::scene::{Id, JointKind};
use crate::{Result, gear_train};

/// Play between teeth is measured round the gear, but they stand at a slant
/// to that: what is left between them is up to a tenth less.
const FREE_TEETH: f64 = 0.9;

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name: &'static str, description: &'static str, input: Value, read_only: bool| ToolSpec { name, description, input_schema: input, read_only };
    const IGNORE: Field = ("ignore", "pairs", "Pairs of part ids that may touch or overlap on purpose, as [[a, b], …].", false);
    vec![
        t("check_motion", "Move everything that can move through its whole range, one leading joint at a time with all linked joints following, and list the parts that run into each other on the way: for each pair the worst overlap, the joint position where it happens and where it begins. `clears_when` is given when another joint takes the pair apart for the whole way, as a latch, a stop pin or a clutch does. Parts that are fixed to each other do not count. A spring attached to a joint (attach_spring) bends along; one drawn by hand whose room is given there is listed under `springs` and is no collision. All other parts are taken as stiff. Changes nothing.", schema(&[
            ("joints", "ids", "Only these joints. Default: every joint that does not follow another.", false),
            ("steps", "integer", "Positions tried for each joint, 2 to 720. Default 48.", false),
            IGNORE,
        ]), true),
        t("ready_to_print", "The last look before printing: runs every check (closed parts, printer size, collisions through the whole motion, surfaces that start in mid-air, gaps that would print shut, thin walls) and lists only the real problems, worst first, each with its place and what to do about it. `verdict` is ready, ready_with_notes or not_ready. Changes nothing. Start here, and use the single checks only to look closer.", schema(&[
            ("ids", "ids", "Parts to print. Default: every visible part that is not bought.", false),
            ("printer", "vec3", "Width, depth and height the printer can build, mm. Without it the size is not checked.", false),
            ("nozzle", "number", "Nozzle diameter, mm. Default: the printer set in this session (usually 0.4).", false),
            ("min_wall", "number", "Thinnest wall, mm. Default: two lines of the nozzle.", false),
            ("min_gap", "number", "Smallest gap between parts that must stay apart, mm. Default: three quarters of the nozzle.", false),
            ("steps", "integer", "Positions tried for each moving joint. Default 48.", false),
            IGNORE,
        ]), true),
    ]
}

/// How bad a problem is; the worst comes first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    /// The print fails or the thing cannot work.
    Stops,
    /// It is likely to come out wrong.
    Risk,
    /// Worth knowing.
    Note,
}

struct Problem {
    level: Level,
    /// Larger is worse, among those of one level and check.
    size: f64,
    row: Value,
}

#[derive(Default)]
struct List(Vec<Problem>);

impl List {
    fn add(&mut self, level: Level, size: f64, check: &str, parts: Vec<Id>, what: String, at: Value, fix: &str) {
        let word = match level {
            Level::Stops => "stops",
            Level::Risk => "risk",
            Level::Note => "note",
        };
        let mut row = json!({"level": word, "check": check, "parts": parts, "what": what, "fix": fix});
        if !at.is_null() {
            row["at"] = at;
        }
        self.0.push(Problem { level, size, row });
    }

    fn of(&self, check: &str) -> usize {
        self.0.iter().filter(|p| p.row["check"] == check).count()
    }
}

impl Session {
    pub(super) fn dispatch_ready(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "check_motion" => self.check_motion(args),
            "ready_to_print" => self.ready_to_print(args),
            _ => return None,
        })
    }

    fn check_motion(&mut self, args: &Value) -> Result<Value> {
        let steps = arg::<u32>(args, "steps")?.unwrap_or(48);
        if !(2..=720).contains(&steps) {
            return Err(bad("`steps` is 2 to 720"));
        }
        let ignore: Vec<[Id; 2]> = arg(args, "ignore")?.unwrap_or_default();
        let leads: Vec<Id> = match arg::<Vec<Id>>(args, "joints")? {
            Some(ids) => {
                if let Some(id) = ids.iter().find(|id| !self.doc.joints.iter().any(|j| j.id == **id)) {
                    return Err(bad(format!("there is no joint with id {id}; call list_joints")));
                }
                ids
            }
            None => self.doc.joints.iter().filter(|j| !self.doc.links.iter().any(|l| l.driven == j.id) && self.doc.part(j.part).is_some_and(|p| p.visible)).map(|j| j.id).collect(),
        };
        let running = self.doc.on_wheels();
        let owner: HashMap<Id, (Id, bool)> = self.doc.parts.iter().map(|p| {
            let (body, moves) = self.doc.body_of(p.id);
            // A belt or chain has no joint of its own, but runs all the same.
            (p.id, (body, moves || running.iter().any(|r| r[0] == p.id)))
        }).collect();
        let skip = |a: Id, b: Id| {
            let ((ba, ma), (bb, mb)) = (owner[&a], owner[&b]);
            // Two pieces of one body are joined on purpose, and so are two
            // that never move.
            ba == bb || !(ma || mb) || running.iter().any(|p| *p == [a, b] || *p == [b, a]) || ignore.iter().any(|p| *p == [a, b] || *p == [b, a])
        };
        struct Hit {
            worst: f64,
            at: f64,
            from: f64,
            joint: Id,
            middle: [f64; 3],
            positions: u32,
        }
        // Where a joint can go. Nothing says how far a slider without limits may.
        let way = |j: &crate::scene::Joint| if j.limited { (j.min.min(j.max), j.max.max(j.min)) } else if j.kind == JointKind::Hinge { (0.0, 360.0) } else { (j.value, j.value) };
        let mut hits: HashMap<(Id, Id), Hit> = HashMap::new();
        // Where a spring drawn by hand is, which bends out of the way.
        let rooms: Vec<_> = self
            .doc
            .springs
            .iter()
            .filter_map(|s| Some((s.clone(), self.doc.joints.iter().find(|j| j.id == s.joint)?.clone())))
            .filter(|(s, _)| s.room.is_some())
            .collect();
        let is_spring = |region: &crate::TriMesh| rooms.iter().any(|(s, j)| region.positions.iter().all(|p| s.takes(j, glam::DVec3::from_array(*p))));
        let mut bending: Vec<(Id, Id)> = Vec::new();
        let (mut ranges, mut tested) = (Vec::new(), 0u32);
        let saved = self.doc.clone();
        for lead in &leads {
            let Some(j) = saved.joints.iter().find(|j| j.id == *lead) else { continue };
            let (lo, hi) = way(j);
            ranges.push(json!({"joint": lead, "part": j.part, "part_name": saved.part(j.part).map_or("", |p| p.name.as_str()), "from": round(lo), "to": round(hi), "no_limits": !j.limited && j.kind == JointKind::Slider}));
            let count = if hi > lo { steps } else { 0 };
            for i in 0..=count {
                let v = if count == 0 { j.value } else { lo + (hi - lo) * f64::from(i) / f64::from(count) };
                self.doc.drive(*lead, v);
                tested += 1;
                let bodies = self.bodies();
                let found = self.clashes.lock().unwrap_or_else(|e| e.into_inner()).find(&bodies, 0.01, &skip);
                for c in found {
                    if is_spring(&c.region) {
                        if !bending.contains(&(c.a, c.b)) {
                            bending.push((c.a, c.b));
                        }
                        continue;
                    }
                    let h = hits.entry((c.a, c.b)).or_insert(Hit { worst: 0.0, at: v, from: v, joint: *lead, middle: [0.0; 3], positions: 0 });
                    h.positions += 1;
                    if c.volume > h.worst {
                        let n = c.region.positions.len().max(1) as f64;
                        let sum = c.region.positions.iter().fold(glam::DVec3::ZERO, |s, p| s + glam::DVec3::from_array(*p));
                        (h.worst, h.at, h.joint, h.middle) = (c.volume, v, *lead, (sum / n).to_array());
                    }
                }
            }
            // A check must not move anything.
            self.doc = saved.clone();
        }
        let name = |id: Id| saved.part(id).map_or(String::new(), |p| p.name.clone());
        let mut list: Vec<_> = hits.into_iter().collect();
        list.sort_by(|a, b| b.1.worst.total_cmp(&a.1.worst).then(a.0.cmp(&b.0)));
        // A latch is in the way until it is drawn: is there a joint that
        // clears the pair for the whole way?
        let free: Vec<_> = saved.joints.iter().filter(|j| !saved.links.iter().any(|l| l.driven == j.id)).collect();
        let mut opens: Vec<Option<(Id, f64)>> = Vec::new();
        for (i, ((a, b), h)) in list.iter().enumerate() {
            let mut found = None;
            if let Some(lead) = saved.joints.iter().find(|j| j.id == h.joint).filter(|_| i < 12) {
                let (lo, hi) = way(lead);
                let pair: Vec<_> = self.bodies().into_iter().filter(|x| x.id == *a || x.id == *b).collect();
                let poses = |d: &crate::scene::Document| [*a, *b].map(|id| d.part(id).map_or(glam::DMat4::IDENTITY, |p| d.pose(p)));
                'other: for other in free.iter().filter(|j| j.id != h.joint) {
                    let (from, to) = way(other);
                    for v in [to, from] {
                        let mut doc = saved.clone();
                        doc.drive(h.joint, h.at);
                        let before = poses(&doc);
                        doc.drive(other.id, v);
                        if poses(&doc) == before {
                            continue;
                        }
                        let clear = (0..=steps).all(|i| {
                            doc.drive(h.joint, lo + (hi - lo) * f64::from(i) / f64::from(steps));
                            let now = poses(&doc);
                            let mut moved = pair.clone();
                            for m in &mut moved {
                                m.pose = now[usize::from(m.id == *b)];
                            }
                            crate::clash::Finder::default().find(&moved, 0.01, &|_, _| false).is_empty()
                        });
                        if clear {
                            found = Some((other.id, v));
                            break 'other;
                        }
                    }
                }
            }
            opens.push(found);
        }
        let rows: Vec<Value> = list
            .iter()
            .zip(opens)
            .map(|(((a, b), h), open)| {
                let mut row = json!({"a": a, "a_name": name(*a), "b": b, "b_name": name(*b), "worst_overlap_mm3": round(h.worst), "joint": h.joint, "at_value": round(h.at), "begins_at": round(h.from), "at": super::r3(h.middle), "positions": h.positions});
                if let Some((joint, v)) = open {
                    row["clears_when"] = json!({"joint": joint, "at_value": round(v)});
                }
                row
            })
            .collect();
        let mut out = json!({"moved": ranges, "positions_tested": tested, "collisions": rows});
        if !bending.is_empty() {
            out["springs"] = bending.iter().map(|(a, b)| json!({"a": a, "a_name": name(*a), "b": b, "b_name": name(*b)})).collect();
        }
        Ok(out)
    }

    fn ready_to_print(&mut self, args: &Value) -> Result<Value> {
        let ids = self.printable(args)?;
        if ids.is_empty() {
            return Err(bad("there is nothing to print"));
        }
        let nozzle = arg::<f64>(args, "nozzle")?.unwrap_or(self.printer.nozzle);
        if !(0.1..=2.0).contains(&nozzle) {
            return Err(bad("`nozzle` is 0.1 to 2 mm"));
        }
        let hundredths = |v: f64| (v * 100.0).round() / 100.0;
        let min_wall = arg::<f64>(args, "min_wall")?.unwrap_or(hundredths(nozzle * 2.0));
        let min_gap = arg::<f64>(args, "min_gap")?.unwrap_or(hundredths(nozzle * 0.75));
        let ignore: Vec<[Id; 2]> = arg(args, "ignore")?.unwrap_or_default();
        let names: HashMap<Id, String> = self.doc.parts.iter().map(|p| (p.id, p.name.clone())).collect();
        let name = |id: Id| names.get(&id).cloned().unwrap_or_default();
        let mut list = List::default();
        let mut passed: Vec<&str> = Vec::new();

        // Can every part be made at all? What cannot is left out below.
        let built = self.build_all();
        let mut sound = Vec::new();
        for id in &ids {
            let Some(i) = self.doc.parts.iter().position(|p| p.id == *id) else { return Err(bad(format!("there is no part with id {id}; call list_parts"))) };
            match &built[i].solid {
                Err(e) => list.add(Level::Stops, 1.0, "closed", vec![*id], format!("{} cannot be built: {e}", name(*id)), Value::Null, "Change its sizes, or hide it."),
                Ok(_) => sound.push(*id),
            }
        }
        let closed = super::in_parallel(sound.len(), |i| self.placed(sound[i]).map(|s| (s.print_mesh().report().is_printable(), s.bounds())));
        let (mut lo, mut hi) = (glam::DVec3::MAX, glam::DVec3::MIN);
        for (id, r) in sound.iter().zip(closed) {
            let (whole, (a, b)) = r?;
            (lo, hi) = (lo.min(a), hi.max(b));
            if !whole {
                list.add(Level::Stops, 1.0, "closed", vec![*id], format!("{} is not a closed solid, so a slicer cannot tell its inside from its outside", name(*id)), Value::Null, "Build it another way, or import it again with repair.");
            }
        }
        if sound.is_empty() {
            return Ok(answer(list.0, passed, "Nothing here can be built."));
        }
        if let Some(size) = arg::<[f64; 3]>(args, "printer")? {
            let (s, p) = (hi - lo, glam::DVec3::from_array(size) + 0.01);
            if s.z > p.z || !(s.x <= p.x && s.y <= p.y || s.y <= p.x && s.x <= p.y) {
                list.add(Level::Stops, s.max_element(), "size", ids.clone(), format!("It is {} × {} × {} mm, more than the printer can build", round(s.x), round(s.y), round(s.z)), Value::Null, "Lay the parts out for several plates, or cut the largest (split_model).");
            } else {
                passed.push("size");
            }
        }

        // Does it work?
        let mut hit: Vec<(Id, Id)> = Vec::new();
        if self.doc.joints.is_empty() {
            for c in self.clashes_except(&ignore, true).as_array().into_iter().flatten() {
                let (a, b, v) = (c["a"].as_u64().unwrap_or(0), c["b"].as_u64().unwrap_or(0), c["overlap_mm3"].as_f64().unwrap_or(0.0));
                hit.push((a, b));
                list.add(Level::Note, v, "motion", vec![a, b], format!("{} and {} share {v} mm³ and will print as one piece", name(a), name(b)), Value::Null, "Fine if they are meant to be one; otherwise move them apart or cut one with clearance.");
            }
        } else {
            let mut ask = json!({"ignore": ignore});
            if let Some(steps) = args.get("steps") {
                ask["steps"] = steps.clone();
            }
            let moved = self.check_motion(&ask)?;
            for c in moved["collisions"].as_array().into_iter().flatten() {
                let (a, b, v) = (c["a"].as_u64().unwrap_or(0), c["b"].as_u64().unwrap_or(0), c["worst_overlap_mm3"].as_f64().unwrap_or(0.0));
                if !(sound.contains(&a) && sound.contains(&b)) {
                    continue;
                }
                hit.push((a, b));
                if let Some(open) = c.get("clears_when") {
                    list.add(Level::Note, v, "motion", vec![a, b], format!("{} blocks {} until joint {} is at {}, and then nothing touches", name(b), name(a), open["joint"], open["at_value"]), c["at"].clone(), "Right for a latch, a stop or a clutch. Otherwise give them more room.");
                    continue;
                }
                list.add(Level::Stops, v, "motion", vec![a, b], format!("{} runs into {} when joint {} is at {} (they share {v} mm³ there)", name(a), name(b), c["joint"], c["at_value"]), c["at"].clone(), "Give them more room, or limit the joint; look at that position with set_joint. If one of them bends there in reality, as a spring does, or they are meant to touch, name the pair in `ignore`.");
            }
        }
        if hit.is_empty() {
            passed.push("motion");
        }

        // Will what should move come off the plate moving?
        let owner = |s: &Session, id: Id| s.doc.body_of(id);
        let meshed: Vec<(Id, Id)> = gear_train::pairs(&self.doc).iter().filter(|p| p.situation != gear_train::Situation::Shaft).map(|p| (p.driver, p.driven)).collect();
        let near = self.dispatch("check_clearance", &json!({"ids": sound, "nozzle": nozzle, "min_gap": min_gap}))?;
        for row in near["too_close"].as_array().into_iter().flatten() {
            let (a, b, gap) = (row["a"].as_u64().unwrap_or(0), row["b"].as_u64().unwrap_or(0), row["gap_mm"].as_f64().unwrap_or(0.0));
            let is = |p: &(Id, Id)| *p == (a, b) || *p == (b, a);
            let ((ba, ma), (bb, mb)) = (owner(self, a), owner(self, b));
            if ba == bb || !(ma || mb) && gap <= 1e-6 || hit.iter().any(is) || ignore.iter().any(|p| is(&(p[0], p[1]))) {
                continue;
            }
            let teeth = gap > 1e-6 && meshed.iter().any(is);
            if teeth && gap >= FREE_TEETH * min_gap {
                continue;
            }
            let text = if gap <= 1e-6 { format!("{} and {} touch and will print as one piece", name(a), name(b)) } else { format!("{} and {} are {} mm apart; under {min_gap} mm they may print as one piece", name(a), name(b), round(gap)) };
            if teeth {
                list.add(Level::Note, -gap, "gaps", vec![a, b], text, Value::Null, "Fine when the gears are printed apart. To print them already meshed, give the teeth more backlash.");
            } else {
                list.add(Level::Risk, -gap, "gaps", vec![a, b], text, Value::Null, "Widen the gap (cut_with_clearance, apply_fits), or print the parts apart. If they are meant to be joined, name the pair in `ignore`.");
            }
        }
        if list.of("gaps") == 0 {
            passed.push("gaps");
        }

        let air = self.dispatch("check_overhangs", &json!({"ids": sound}))?;
        let mut clean = true;
        // Equal parts of a ring or a set are one thing to look at.
        let mut alike: Vec<(u64, f64, bool, Vec<Id>, Value)> = Vec::new();
        for row in air["parts"].as_array().into_iter().flatten() {
            let id = row["id"].as_u64().unwrap_or(0);
            let count = row["with_nothing_under"].as_u64().unwrap_or(0);
            if count > 0 {
                clean = false;
                let hangs = row["starts"][0]["hangs_mm"].as_f64().unwrap_or(0.0);
                let free = row["on_plate_area_mm2"].as_f64().unwrap_or(0.0) <= 0.0;
                match alike.iter_mut().find(|x| x.0 == count && (x.1 - hangs).abs() < 0.05 && x.2 == free) {
                    Some(x) => x.3.push(id),
                    None => alike.push((count, hangs, free, vec![id], row["starts"][0]["at"].clone())),
                }
            }
        }
        for (count, hangs, free, ids, at) in alike {
            let who = several(&ids.iter().map(|id| name(*id)).collect::<Vec<_>>());
            let many = ids.len() > 1;
            let what = if free {
                format!("{who} {} nowhere on the plate and {} in mid-air in {count} place(s)", if many { "stand" } else { "stands" }, if many { "each start" } else { "starts" })
            } else {
                format!("{who} {} in mid-air in {count} place(s), hanging down up to {} mm", if many { "each start" } else { "starts" }, round(hangs))
            };
            list.add(Level::Risk, hangs, "mid_air", ids, what, at, "Turn supports on in the slicer, turn or lower the part, or put a chamfer or a thin post under the place.");
        }
        if clean {
            passed.push("mid_air");
        }
        let thin = self.dispatch("check_thin_walls", &json!({"ids": sound, "min_wall": min_wall}))?;
        let rows = thin["parts"].as_array().cloned().unwrap_or_default();
        for row in &rows {
            let (id, t, area) = (row["id"].as_u64().unwrap_or(0), row["thinnest_mm"].as_f64().unwrap_or(0.0), row["thin_area_mm2"].as_f64().unwrap_or(0.0));
            // Under one line of the nozzle a slicer may leave the wall out.
            let level = if t < nozzle * 0.75 { Level::Risk } else { Level::Note };
            list.add(level, area, "walls", vec![id], format!("{} has walls down to {t} mm, over {area} mm²; {min_wall} mm prints well", name(id)), row["at"].clone(), "Make the wall thicker, or turn on thin-wall printing in the slicer.");
        }
        if rows.is_empty() {
            passed.push("walls");
        }
        if list.of("closed") == 0 {
            passed.insert(0, "closed");
        }
        Ok(answer(list.0, passed, ""))
    }
}

/// The first names and how many more there are.
fn several(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

fn answer(mut problems: Vec<Problem>, passed: Vec<&str>, note: &str) -> Value {
    // What cannot be built comes before what cannot work, and so on down.
    let order = |p: &Problem| ["closed", "size", "motion", "gaps", "mid_air", "walls"].iter().position(|c| p.row["check"] == *c).unwrap_or(9);
    problems.sort_by(|a, b| a.level.cmp(&b.level).then(order(a).cmp(&order(b))).then(b.size.total_cmp(&a.size)));
    let count = |l: Level| problems.iter().filter(|p| p.level == l).count();
    let (stops, risks, notes) = (count(Level::Stops), count(Level::Risk), count(Level::Note));
    let verdict = if stops > 0 { "not_ready" } else if risks + notes > 0 { "ready_with_notes" } else { "ready" };
    let summary = match (stops, risks + notes) {
        (0, 0) => "Ready to print: every check passed.".to_string(),
        (0, n) => format!("Nothing stops it. {n} thing(s) to look at first."),
        (s, n) => format!("Not ready: {s} problem(s) must be solved{}.", if n > 0 { format!(", and {n} more are worth a look") } else { String::new() }),
    };
    json!({"verdict": verdict, "summary": if note.is_empty() { summary } else { note.to_string() }, "problems": problems.into_iter().map(|p| p.row).collect::<Vec<_>>(), "passed": passed})
}
