//! The part of the command API that lays cables.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, parse_color, round, schema};
use crate::cables::{self, Blocked, Cable, End, Laid, Other, Start, Wanted};
use crate::mesh::Solid;
use crate::scene::Id;
use crate::shape::{Fill, Shape, Transform};
use crate::{Result, plugs};

const NAME: &str = "Cable";
const HOLE: &str = "Hole for a cable";

pub(super) fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "lay_cable",
        description: "Lay a cable from one connector to another, or from any place to any other: it finds a free way round all visible parts, bends no tighter than it is allowed to where there is room, and says how long a cable to buy. The cable is a stand-in: never printed, on the list of what to buy. Parts named in `through` get a hole where the shortest way goes through them; each of those gets a new id (returned). Give `cable` to lay one again after parts moved, with the inputs it had unless others are given.",
        input_schema: schema(&[
            ("from", "object", "Where it begins: {\"board\": id, \"connector\": \"USB-C power\"}, with \"turned\": \"up\", \"down\", \"left\" or \"right\" for a right-angled plug; or {\"point\": [x, y, z], \"way\": [0, 0, 1]}, where `way` is the direction in which it leaves. Required for a new cable.", false),
            ("to", "object", "Where it ends, in the same manner. `way` points away from what it is fixed to there too. Required for a new cable.", false),
            ("diameter", "number", "Thickness of the cable, mm. Default 4.", false),
            ("bend", "number", "Tightest bend allowed, mm to the middle of the cable. Default 4 times its thickness.", false),
            ("gap", "number", "Room between the cable and everything else, mm. Default 0.5.", false),
            ("through", "ids", "Printed parts it may go through.", false),
            ("cable", "integer", "Lay this cable again instead of adding one.", false),
            ("name", "string", "Name shown in the parts list.", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]),
        read_only: false,
    }]
}

impl Session {
    pub(super) fn dispatch_cables(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        (tool == "lay_cable").then(|| self.lay_cable(args))
    }

    fn lay_cable(&mut self, args: &Value) -> Result<Value> {
        let again: Option<Id> = arg(args, "cable")?;
        let old = match again {
            Some(id) => Some(Cable::of(&self.part(id)?.shape).ok_or_else(|| bad("`cable` is a part that lay_cable made"))?),
            None => None,
        };
        let end = |name: &str, old: Option<&End>| -> Result<End> {
            match args.get(name).filter(|v| !v.is_null()) {
                Some(v) => serde_json::from_value(v.clone()).map_err(|_| bad(format!("`{name}` is an object with `board` and `connector`, or with `point` and `way`"))),
                None => old.cloned().ok_or_else(|| bad(format!("`{name}` is missing: where the cable begins and ends"))),
            }
        };
        let (from, to) = (end("from", old.as_ref().map(|c| &c.from))?, end("to", old.as_ref().map(|c| &c.to))?);
        let was = old.as_ref();
        let diameter = arg(args, "diameter")?.or(was.map(|c| c.diameter)).unwrap_or(4.0);
        let want = Wanted { diameter, bend: arg(args, "bend")?.or(was.map(|c| c.bend)).unwrap_or(diameter * 4.0), gap: arg(args, "gap")?.or(was.map(|c| c.gap)).unwrap_or(0.5) };
        let ends = [cables::start(&self.doc, &from)?, cables::start(&self.doc, &to)?];
        let through: Vec<Id> = arg(args, "through")?.unwrap_or_default();
        for id in &through {
            if !self.part(*id)?.shape.is_printed() || self.part(*id)?.locked {
                return Err(bad("a cable goes only through printed parts that are not locked"));
            }
        }
        let solids: Vec<(Id, Solid, bool)> = self
            .doc
            .parts
            .iter()
            .filter(|p| p.visible && Some(p.id) != again && plugs::shown(&p.shape).is_none())
            .map(|p| Ok((p.id, self.placed(p.id)?, p.shape.is_printed() && !p.locked)))
            .collect::<Result<_>>()?;
        let others = |open: &dyn Fn(Id, bool) -> bool| -> Vec<Other> { solids.iter().map(|(id, solid, printed)| Other { id: *id, solid, through: open(*id, *printed) }).collect() };
        let laid = match cables::lay(ends[0], ends[1], &want, &others(&|id, _| through.contains(&id)))? {
            Ok(laid) => laid,
            Err(why) => return Err(self.no_way(why, ends, &want, &others(&|_, printed| printed))),
        };
        let cable = Cable {
            diameter,
            bend: want.bend,
            gap: want.gap,
            from,
            to,
            length: round(laid.length),
            tightest: round(laid.tightest),
            points: laid.points.iter().map(|p| p.to_array().map(round)).collect(),
        };
        // Fail before anything changes.
        cable.solid()?;
        let hole = if laid.through.is_empty() { None } else { Some(cables::hole(&laid.points, &want)?) };
        let shape = Shape::Device(cable.id());
        let id = match again {
            Some(id) => id,
            None => self.doc.add(shape.clone(), Fill::Solid, Transform::default()),
        };
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let name: Option<String> = arg(args, "name")?;
        let parent = self.doc.part(id).and_then(|p| p.parent);
        if parent.is_some() {
            self.doc.set_parent(id, None)?;
        }
        if let Some(p) = self.doc.part_mut(id) {
            (p.shape, p.transform) = (shape, Transform::default());
            if again.is_none() {
                (p.name, p.color) = (NAME.into(), [90, 140, 190]);
            }
            if let Some(n) = name { p.name = n }
            if let Some(c) = color { p.color = c }
        }
        let cut = match hole {
            None => Vec::new(),
            Some(hole) => self.doc.cut_plug_room(laid.through.iter().map(|id| (*id, hole.clone())).collect(), HOLE)?,
        };
        for (_, id) in &cut {
            self.solid(self.part(*id)?)?;
        }
        let mut out = json!({"id": id, "parts": [{"id": id}], "length_mm": cable.length, "buy_mm": cable.to_buy(), "tightest_bend_mm": cable.tightest, "cut": cut.iter().map(|(was, id)| json!({"was": was, "id": id})).collect::<Vec<_>>()});
        if cable.is_tight() {
            out["warning"] = json!(format!("in one place the cable bends to {} mm, tighter than the {} mm allowed: give it more room there, or lay a thinner cable", round(cable.tightest), round(cable.bend)));
        }
        Ok(out)
    }

    /// Say what shuts the way.
    fn no_way(&self, why: Blocked, ends: [Start; 2], want: &Wanted, open: &[Other]) -> crate::KernelError {
        let need = round(want.diameter / 2.0 + want.gap);
        match why {
            Blocked::End(0) => bad(format!("the cable has no room where it begins: something is nearer than {need} mm to its middle")),
            Blocked::End(_) => bad(format!("the cable has no room where it ends: something is nearer than {need} mm to its middle")),
            Blocked::NoWay => match cables::lay(ends[0], ends[1], want, open) {
                Ok(Ok(Laid { through, .. })) if !through.is_empty() => {
                    let names: Vec<&str> = through.iter().filter_map(|id| self.doc.part(*id)).map(|p| p.name.as_str()).collect();
                    bad(format!("there is no free way for this cable: {} would need a hole. Name it in `through`, or lay a thinner cable", names.join(", ")))
                }
                Ok(Ok(_)) => bad("there is no free way for this cable: lay a thinner one, or make room"),
                _ => bad("there is no free way for this cable, not even through the printed parts"),
            },
        }
    }
}
