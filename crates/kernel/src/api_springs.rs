//! The part of the command API about springs, snap fits and living hinges:
//! adding them by their sizes or by what they must do, with the numbers
//! that say whether they will hold.

use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, parse_color, round, schema};
use crate::materials;
use crate::shape::{Fill, Shape, Transform};
use crate::snaps::{Hold, LivingHinge, SnapClip, SnapHook};
use crate::springs::{Order, Problem, SpringKind, SpringSpec, Stuff};
use crate::{Result, springs};

const PLACE: [Field; 4] = [
    ("nozzle", "number", "Nozzle of the printer, mm. When given, wire and strips thinner than two lines of it are refused.", false),
    ("position", "vec3", "Where it goes, [x, y, z] in mm. Default [0, 0, 0].", false),
    ("name", "string", "Name shown in the parts list.", false),
    ("color", "string", "Display colour as #rrggbb.", false),
];
const MATERIAL: Field = ("material", "string", "Material id from list_materials, or spring-steel or stainless-spring for a bought spring, which is drawn but not printed. Default petg.", false);
const PRINTED: Field = ("material", "string", "Material id from list_materials. Default petg.", false);
/// The wire of a coil.
const WIRE: [Field; 4] = [
    ("section", "string", "flat, which prints better, or round. Default flat printed, round for metal.", false),
    ("wire", "number", "Thickness of the wire, mm; of flat wire, the side that points away from the axis. Default 2.4.", false),
    ("wire_height", "number", "Flat wire: its side along the axis, mm. Default: as `wire`.", false),
    ("diameter", "number", "Outside diameter, mm. Default 24 pushed, 20 pulled or twisted.", false),
];

fn with(first: Field, wire: bool, own: &[Field]) -> Value {
    let mut all = vec![first];
    if wire {
        all.extend_from_slice(&WIRE);
    }
    all.extend_from_slice(own);
    all.extend_from_slice(&PLACE);
    schema(&all)
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema| ToolSpec { name, description, input_schema, read_only: false };
    vec![
        t("design_spring", "Add a spring chosen by what it must do: a force at a movement, in the room there is, in a material. Picks the wire, the turns and the diameter, or the strip, that use the least of the material's strength. When nothing fits, says what would: more room, less movement, or metal.", with(MATERIAL, false, &[
            ("kind", "string", "coil (pushed, default), pull (with hooks), zigzag (flat, prints without supports) or leaf (a strip held at one end).", false),
            ("force", "number", "Force it has to give at `travel`, N. 1 kg weighs about 10 N.", true),
            ("travel", "number", "How far it is moved then, mm.", true),
            ("across", "number", "Room across: the outside diameter of a coil at most, or the width, mm.", true),
            ("length", "number", "Room along, for the spring when it is free, mm.", true),
            ("often", "string", "once, sometimes (default) or many: how often it is moved.", false),
        ])),
        t("add_coil_spring", "Add a coil spring that is pushed, with a flat ring at each end to stand on; a cone when `top_diameter` differs. Says its force, stiffness, stress, height when closed, and whether it bends out sideways.", with(MATERIAL, true, &[
            ("top_diameter", "number", "Outside diameter at the top, for a cone, mm. Default: as `diameter`.", false),
            ("length", "number", "Length when free, mm. Default 45.", false),
            ("turns", "number", "Turns that work, between the end rings. Default 6.", false),
            ("ends", "string", "Round wire: ground (default, cut flat to stand well) or closed.", false),
            ("travel", "number", "How far it is pushed, for the answer, mm. Default 8.", false),
            ("shown_length", "number", "Draw it pushed to this length, mm. Set it back to its free length before printing.", false),
        ])),
        t("add_pull_spring", "Add a coil spring that is pulled, with a hook at each end. Says its force, stiffness and stress; the hooks usually give first.", with(MATERIAL, true, &[
            ("turns", "number", "Turns. Default 8.", false),
            ("travel", "number", "How far it is pulled, for the answer, mm. Default 8.", false),
            ("gap", "number", "Space between the turns when free, mm. Default 0.4 printed, tight when bought.", false),
        ])),
        t("add_torsion_spring", "Add a coil spring that is twisted by two straight legs, as in a clothes peg. Says the turning force for each degree, and the pin it still fits on when twisted.", with(MATERIAL, true, &[
            ("turns", "number", "Turns; the part of a turn sets the angle between the legs. Default 5.", false),
            ("leg", "number", "Length of each leg, mm. Default 20.", false),
            ("travel", "number", "How far it is twisted, the way that winds it up, degrees. Default 45.", false),
            ("gap", "number", "Space between the turns, mm. Default 0.4 printed, tight when bought.", false),
        ])),
        t("add_clock_spring", "Add a flat spiral spring, as in a clock: a strip wound around a hub with a square hole, with an eye at its outer end. Prints flat without supports.", with(MATERIAL, false, &[
            ("thickness", "number", "Thickness of the strip, mm. Default 1.2.", false),
            ("width", "number", "Width of the strip, its height when printed, mm. Default 8.", false),
            ("diameter", "number", "Outside diameter of the coil without the eye, mm. Default 50.", false),
            ("turns", "number", "Turns of the strip. Default 5.", false),
            ("shaft", "number", "Side of the square hole in the hub, mm. Default 5.", false),
            ("travel", "number", "How far it is wound up, degrees. Default 180.", false),
        ])),
        t("add_leaf_spring", "Add a leaf spring: a strip held by a block at one end (single), or a bow that lies on both ends and is pushed in the middle (arch). Prints on its side without supports.", with(MATERIAL, false, &[
            ("kind", "string", "single (default) or arch.", false),
            ("thickness", "number", "Thickness of the strip, mm. Default 1.6.", false),
            ("width", "number", "Width of the strip, mm. Default 10 single, 12 arch.", false),
            ("length", "number", "Free length of the strip, or from end to end of the bow, mm. Default 40 single, 60 arch.", false),
            ("rise", "number", "Height of the bow, mm. Default 8.", false),
            ("travel", "number", "How far it is pushed, mm. Default 4.", false),
        ])),
        t("add_disc_spring", "Add a disc spring (Belleville washer): a shallow cone that gives a large force over a short way. Calculated as in DIN 2092.", with(MATERIAL, false, &[
            ("diameter", "number", "Outside diameter, mm. Default 40.", false),
            ("hole", "number", "Diameter of the hole, mm. Default 16.", false),
            ("thickness", "number", "Thickness, mm. Default 1.6.", false),
            ("rise", "number", "Height of the cone without the thickness, mm. Default 1.6.", false),
            ("travel", "number", "How far it is pushed flat, mm. Default 1.", false),
        ])),
        t("add_wave_spring", "Add a wave spring: wavy rings stacked crest to crest in one piece, for a short space. Calculated with Smalley's formulas.", with(MATERIAL, false, &[
            ("diameter", "number", "Outside diameter, mm. Default 40.", false),
            ("thickness", "number", "Thickness of a ring, mm. Default 1.2.", false),
            ("waves", "integer", "Waves around each ring, 3-12. Default 3.", false),
            ("rise", "number", "Height of a wave, mm. Default 4.", false),
            ("rings", "integer", "Rings on each other. Default 3.", false),
            ("ring", "number", "Width of the rings, mm. Default: a tenth of the diameter.", false),
            ("travel", "number", "How far it is pushed, mm. Default 4.", false),
        ])),
        t("add_zigzag_spring", "Add a flat zigzag spring with a pad at each end. It can be pushed and pulled, and prints lying down without supports with its layers along the strip.", with(MATERIAL, false, &[
            ("thickness", "number", "Thickness of the strip, mm. Default 1.6.", false),
            ("width", "number", "Height of the strip above the plate, mm. Default 8.", false),
            ("across", "number", "Width across the way it moves, mm. Default 25.", false),
            ("length", "number", "Length from pad to pad, mm. Default 50.", false),
            ("folds", "integer", "Bends to and fro. Default 6.", false),
            ("travel", "number", "How far it is pushed or pulled, mm. Default 6.", false),
        ])),
        t("add_snap_hook", "Add a snap hook: an arm with a hook at its end, on a block to join to a part. Says the strain when it bends, how often it takes that, and the force to push it in and to pull it out.", with(PRINTED, false, &[
            ("length", "number", "Length of the arm from its root to the face that holds, mm. Default 20.", false),
            ("thickness", "number", "Thickness of the arm at its root, mm. Default 2.", false),
            ("width", "number", "Width of the arm, mm. Default 8.", false),
            ("depth", "number", "How far the hook reaches behind the edge, mm. Default 1.2.", false),
            ("hold", "number", "Slope of the face that holds, degrees: 90 does not come off by pulling, 45 does. Default 90.", false),
            ("lead", "number", "Slope of the face that slides in, degrees. Default 30.", false),
            ("taper", "boolean", "Half as thick at the hook, which bends more evenly. Default true.", false),
            ("catch", "boolean", "Also add the edge it grips, in its place. Default false.", false),
            ("clearance", "number", "Space between the hook and that edge, mm. Default 0.2.", false),
        ])),
        t("add_snap_clip", "Add a clip that snaps over a round bar, pipe or cable, with a flat foot. Says the strain when the bar goes in and the forces in and out.", with(PRINTED, false, &[
            ("bar", "number", "Diameter of the bar, mm. Default 10.", false),
            ("wall", "number", "Thickness of the clip, mm. Default 1.6.", false),
            ("width", "number", "Width of the clip along the bar, mm. Default 8.", false),
            ("mouth", "number", "Width of the opening the bar goes through, mm. Default 9.2.", false),
        ])),
        t("add_living_hinge", "Add a living hinge: two leaves with a thin strip between them that bends, printed flat in one piece. Lasts in polypropylene and flexible plastics.", with(PRINTED, false, &[
            ("length", "number", "Length along the fold, mm. Default 40.", false),
            ("leaf", "number", "Width of each leaf, mm. Default 20.", false),
            ("web", "number", "Thickness of the strip that bends, mm: two or three layers. Default 0.4.", false),
            ("gap", "number", "Length of the strip between the leaves, mm. Default 4.", false),
            ("angle", "number", "How far it folds, degrees. Default 90.", false),
            ("thickness", "number", "Thickness of the leaves, mm. Default 2.", false),
        ])),
    ]
}

/// The values an input can take, for those of this file.
pub(super) fn choices(tool: &str, field: &str) -> Option<Vec<String>> {
    let list = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
    let spring = tool == "design_spring" || SpringKind::of_tool(tool).is_some();
    let snap = matches!(tool, "add_snap_hook" | "add_snap_clip" | "add_living_hinge");
    let plastics = materials::library().iter().map(|m| m.id.clone());
    Some(match (tool, field) {
        (_, "material") if spring => plastics.chain(springs::METALS.map(str::to_owned)).collect(),
        (_, "material") if snap => plastics.collect(),
        ("design_spring", "kind") => list("coil pull zigzag leaf"),
        ("design_spring", "often") => list("once sometimes many"),
        ("add_leaf_spring", "kind") => list("single arch"),
        (_, "section") if spring => list("flat round"),
        (_, "ends") if spring => list("ground closed"),
        _ => return None,
    })
}

/// What the arguments of a command describe.
enum Made {
    Spring(SpringSpec),
    Hook(SnapHook),
    Clip(SnapClip),
    Hinge(LivingHinge),
}

fn order(args: &Value) -> Result<Order> {
    let kind = match arg::<String>(args, "kind")?.as_deref().unwrap_or("coil") {
        "coil" => SpringKind::Coil,
        "pull" => SpringKind::Pull,
        "zigzag" => SpringKind::Zigzag,
        "leaf" => SpringKind::Leaf,
        other => return Err(bad(format!("`{other}` cannot be chosen by its force; use coil, pull, zigzag or leaf"))),
    };
    let often = match arg::<String>(args, "often")?.as_deref().unwrap_or("sometimes") {
        "once" => 0,
        "sometimes" => 1,
        "many" => 2,
        other => return Err(bad(format!("`{other}`: use once, sometimes or many"))),
    };
    Ok(Order { kind, material: material(args)?, force: need(args, "force")?, travel: need(args, "travel")?, across: need(args, "across")?, length: need(args, "length")?, often, nozzle: arg(args, "nozzle")?.unwrap_or(0.4) })
}

fn material(args: &Value) -> Result<String> {
    Ok(arg::<String>(args, "material")?.filter(|m| !m.is_empty()).unwrap_or_else(|| "petg".into()))
}

fn read(tool: &str, args: &Value) -> Result<Option<Made>> {
    let n = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
    Ok(Some(match tool {
        "add_snap_hook" => Made::Hook(SnapHook { length: n("length", 20.0)?, thickness: n("thickness", 2.0)?, width: n("width", 8.0)?, depth: n("depth", 1.2)?, lead: n("lead", 30.0)?, hold: n("hold", 90.0)?, taper: arg(args, "taper")?.unwrap_or(true), catch: None }),
        "add_snap_clip" => Made::Clip(SnapClip { bar: n("bar", 10.0)?, wall: n("wall", 1.6)?, width: n("width", 8.0)?, mouth: n("mouth", 9.2)? }),
        "add_living_hinge" => Made::Hinge(LivingHinge { length: n("length", 40.0)?, leaf: n("leaf", 20.0)?, thickness: n("thickness", 2.0)?, web: n("web", 0.4)?, gap: n("gap", 4.0)?, angle: n("angle", 90.0)? }),
        _ => {
            let Some(mut kind) = SpringKind::of_tool(tool) else { return Ok(None) };
            if kind == SpringKind::Leaf {
                match arg::<String>(args, "kind")?.as_deref().unwrap_or("single") {
                    "single" => {}
                    "arch" => kind = SpringKind::Arch,
                    other => return Err(bad(format!("`{other}` is not a leaf spring; use single or arch"))),
                }
            }
            let mut spec = SpringSpec::usual(kind);
            for (name, ..) in kind.sizes() {
                if let (Some(v), Some(size)) = (arg::<f64>(args, name)?, spec.size_mut(name)) {
                    *size = v;
                }
            }
            let material = material(args)?;
            // Wire that is bought is round.
            let usual = if springs::is_metal(&material) { "round" } else { "flat" };
            spec.round = match arg::<String>(args, "section")?.as_deref().unwrap_or(usual) {
                "flat" => false,
                "round" => true,
                other => return Err(bad(format!("`{other}` is not a wire; use flat or round"))),
            };
            spec.ground = match arg::<String>(args, "ends")?.as_deref().unwrap_or("ground") {
                "ground" => true,
                "closed" => false,
                other => return Err(bad(format!("`{other}` is not an end; use ground or closed"))),
            };
            if springs::is_metal(&material) {
                spec.metal = material;
            }
            Made::Spring(spec)
        }
    }))
}

/// Sizes of the snaps, with the smallest and largest that are taken.
fn limits(tool: &str) -> &'static [(&'static str, f64, f64)] {
    match tool {
        "add_snap_hook" => &[("length", 3.0, 200.0), ("thickness", 0.4, 20.0), ("width", 1.0, 200.0), ("depth", 0.3, 20.0), ("hold", 30.0, 90.0), ("lead", 15.0, 60.0), ("clearance", 0.05, 1.0)],
        "add_snap_clip" => &[("bar", 2.0, 200.0), ("wall", 0.4, 30.0), ("width", 1.0, 200.0), ("mouth", 1.0, 200.0)],
        "add_living_hinge" => &[("length", 2.0, 500.0), ("leaf", 2.0, 300.0), ("web", 0.2, 3.0), ("gap", 0.4, 100.0), ("angle", 5.0, 180.0), ("thickness", 0.6, 20.0)],
        _ => &[],
    }
}

/// What cannot work in the arguments of a spring or a snap: the first size
/// that is wrong, and the number that would do. `None` also for commands
/// that make something else.
pub fn spring_problem(tool: &str, args: &Value) -> Option<Problem> {
    if tool == "design_spring" {
        return order(args).ok()?.find().ok()?.err();
    }
    for (field, from, to) in limits(tool) {
        let v = args.get(field).and_then(Value::as_f64).unwrap_or(*from);
        if v < *from - 1e-9 {
            return Some(Problem { field, why: "spring-low", value: *from });
        }
        if v > *to + 1e-9 || v.is_nan() {
            return Some(Problem { field, why: "spring-high", value: *to });
        }
    }
    let nozzle = arg::<f64>(args, "nozzle").ok()?;
    let id = material(args).ok()?;
    let plastic = || materials::require(&id).ok().map(Stuff::printed);
    match read(tool, args).ok()?? {
        Made::Spring(spec) => spec.check(&spec.stuff(Some(&id)).ok()?, nozzle),
        Made::Hook(h) => h.check(&plastic()?, nozzle),
        Made::Clip(c) => c.check(&plastic()?, nozzle),
        Made::Hinge(h) => h.check(&plastic()?),
    }
}

/// What a spring does, for people and programs. `material` is that of its
/// part when it is printed.
pub fn spring_report(spec: &SpringSpec, material: Option<&str>) -> Result<Value> {
    let stuff = spec.stuff(material)?;
    let a = spec.answer(&stuff);
    let or_null = |v: Option<f64>| v.map_or(Value::Null, |v| json!(round(v)));
    let (load, way) = if spec.kind.twists() { ("N·mm", "°") } else { ("N", "mm") };
    // How it lies when it prints, and whether that needs supports.
    let (lies, supports) = match spec.kind {
        _ if spec.bought() => ("bought", false),
        SpringKind::Coil => ("stands", true),
        SpringKind::Pull | SpringKind::Torsion => ("close", true),
        SpringKind::Disc | SpringKind::Wave => ("flat", true),
        _ => ("side", false),
    };
    let verdict = match a.life {
        "never" => "It breaks or stays bent before it gets this far.",
        "once" => "It holds this once or a few times, not again and again.",
        "sometimes" => "It works for now and then, not for thousands of times.",
        _ => "It works many times.",
    };
    let size = |name: &str| round(spec.size(name));
    let mut sizes = serde_json::Map::new();
    for (name, ..) in spec.kind.sizes() {
        if size(name) != 0.0 {
            sizes.insert((*name).into(), json!(size(name)));
        }
    }
    Ok(json!({
        "spring": spec.kind.name(), "made_of": stuff.id, "bought": spec.bought(), "sizes": sizes,
        "rate": round(a.rate), "load": round(a.load), "load_unit": load,
        "travel": round(spec.travel), "travel_unit": way,
        "stress_mpa": round(a.stress), "limit_mpa": round(a.limit), "used_percent": round(a.stress / a.limit * 100.0),
        "travel_at_limit": round(a.travel_at_limit), "closed_at": or_null(a.touches_at), "closed_height": or_null(a.solid),
        "bends_out_at": or_null(a.buckles_at), "overall_length": or_null(a.overall), "fits_pin": or_null(a.pin),
        "life": a.life, "rough": a.rough, "prints": lies, "supports": supports, "creeps": !spec.bought(), "shown_pushed": spec.kind == SpringKind::Coil && spec.shown_length > 0.0 && spec.shown_length < spec.length - 0.005,
        "verdict": verdict,
        "note": if spec.bought() { "Drawn to design around; it is left out of what is printed. The strength is typical of new wire of this kind: check the maker's sheet." } else { "About: formulas for an even material. Printed springs differ by a third or more, and plastic slowly gives way when it is kept under load." },
    }))
}

fn hold_report(what: &str, id: &str, hold: &Hold) -> Value {
    json!({
        "snap": what, "made_of": id,
        "strain_percent": round(hold.strain * 100.0), "limit_percent": round(hold.limit * 100.0), "bends": round(hold.bends),
        "push_n": round(hold.push), "pull_n": hold.pull.map_or(Value::Null, |v| json!(round(v))), "life": hold.life,
        "note": "About: friction between plastics is taken as 0.3, and the forces go with it. The part it sits on is taken as stiff.",
    })
}

impl Session {
    fn finish(&mut self, id: crate::scene::Id, args: &Value, name: &str, material: &str) -> Result<()> {
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let own = arg::<String>(args, "name")?;
        if let Some(part) = self.doc.part_mut(id) {
            part.name = own.unwrap_or_else(|| name.into());
            if let Some(c) = color {
                part.color = c;
            }
            if !springs::is_metal(material) {
                part.material = Some(material.into());
            }
        }
        Ok(())
    }

    fn add_spring(&mut self, spec: SpringSpec, material: &str, args: &Value) -> Result<Value> {
        let name = match spec.kind {
            SpringKind::Coil if spec.top_diameter > 0.0 && spec.top_diameter != spec.diameter => "Cone spring",
            SpringKind::Coil => "Coil spring",
            SpringKind::Pull => "Pull spring",
            SpringKind::Torsion => "Torsion spring",
            SpringKind::Clock => "Clock spring",
            SpringKind::Leaf => "Leaf spring",
            SpringKind::Arch => "Bow spring",
            SpringKind::Disc => "Disc spring",
            SpringKind::Wave => "Wave spring",
            SpringKind::Zigzag => "Zigzag spring",
        };
        spec.build()?;
        let mut out = spring_report(&spec, Some(material))?;
        let id = self.doc.add(Shape::Spring(spec), Fill::Solid, Transform::at(arg(args, "position")?.unwrap_or_default()));
        self.finish(id, args, name, material)?;
        out["id"] = json!(id);
        out["parts"] = json!([{"id": id, "name": name}]);
        Ok(out)
    }

    /// Tools defined in this file; `None` when the name is not one of them.
    pub(super) fn dispatch_springs(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        if tool == "design_spring" {
            return Some((|| {
                let order = order(args)?;
                let spec = order.find()??;
                let mut out = self.add_spring(spec, &order.material, args)?;
                out["chosen"] = json!(true);
                Ok(out)
            })());
        }
        let made = match read(tool, args) {
            Ok(made) => made?,
            Err(e) => return Some(Err(e)),
        };
        Some((|| {
            let id = material(args)?;
            if !springs::is_metal(&id) || !matches!(made, Made::Spring(_)) {
                materials::require(&id)?;
            }
            if let Some(problem) = spring_problem(tool, args) {
                return Err(problem.into());
            }
            let stuff = materials::find(&id).map(Stuff::printed);
            let (pieces, report) = match (made, stuff) {
                (Made::Spring(spec), _) => return self.add_spring(spec, &id, args),
                (Made::Hook(mut hook), Some(stuff)) => {
                    if arg::<bool>(args, "catch")?.unwrap_or(false) {
                        hook.catch = Some(arg(args, "clearance")?.unwrap_or(0.2));
                    }
                    (hook.build()?, hold_report("hook", &id, &hook.hold(&stuff)))
                }
                (Made::Clip(clip), Some(stuff)) => (clip.build()?, hold_report("clip", &id, &clip.hold(&stuff))),
                (Made::Hinge(hinge), Some(stuff)) => {
                    let mut report = hold_report("hinge", &id, &hinge.hold(&stuff));
                    report["angle"] = json!(hinge.angle);
                    report["note"] = json!("About. Fold it a few times while it is new, towards the side where the strip is, and let the lines of the first layers run across the fold.");
                    (hinge.build()?, report)
                }
                _ => return Err(bad("this cannot be made of metal here")),
            };
            let mut out = self.add_pieces(pieces, args)?;
            let parts: Vec<_> = out["parts"].as_array().into_iter().flatten().filter_map(|p| Some((p["id"].as_u64()?, p["name"].as_str()?.to_owned()))).collect();
            for (part, name) in &parts {
                // A name that is given is that of the first piece.
                let first = json!({"color": args["color"], "name": if *part == parts[0].0 { args["name"].clone() } else { Value::Null }});
                self.finish(*part, &first, name, &id)?;
            }
            if let (Some(all), Some(more)) = (out.as_object_mut(), report.as_object()) {
                all.extend(more.clone());
            }
            out["id"] = json!(parts[0].0);
            Ok(out)
        })())
    }
}
