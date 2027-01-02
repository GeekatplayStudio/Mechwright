//! The part of the command API for what goes with gears: printed shafts,
//! several wheels in one piece, a hand crank, a closed planetary gearbox.

use serde_json::{Value, json};

use super::super::{Field, Session, ToolSpec, arg, bad, need, round};
use super::{AT, New, with};
use crate::bought::{Bought, Kind as Bit};
use crate::fits::{self, By, Fit, FitNote, Kind};
use crate::gear_parts::{Compound, Crank, Item, PlanetaryBox, PrintedShaft};
use crate::scene::{Id, JointKind};
use crate::shaft_bore::{BoreShape, Shaft};
use crate::shape::{Fill, Shape};
use crate::Result;
use glam::{DMat4, DVec3};

/// Kinds of shaft that can be printed.
const SHAFTS: &str = "round d double_d hex square spline";
const HOLES: &str = "round d double_d hex square keyway spline";

const BORE_KIND: Field = ("bore_kind", "string", "Shape of the shaft that goes in: round (default), d, double_d, hex, square, keyway or spline.", false);
const FLAT: Field = ("shaft_flat", "number", "D and double D: from the flat to the far side, or between the flats, mm. Default: as on common motor shafts.", false);
const BORE_ROOM: Field = ("shaft_clearance", "number", "Room round the shaft in its hole, mm per side. Default 0.1.", false);

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("add_printed_shaft", "Add a shaft to print, for the shaft holes of gears, knobs, hubs and cranks: with six ribs (spline), hexagonal, square, round, or with one or two flats. It has its plain size; the hole has the room. Lying, its layers run along it and it is much stronger; it then lies on a flat side.", with(&[&[
            ("kind", "string", "spline (default), hex, square, d, double_d or round.", false),
            ("size", "number", "Diameter over the ribs or of the round part; from flat to flat for hex and square, mm. Default 10.", false),
            ("length", "number", "Length, mm. Default 60.", false),
            FLAT,
            ("lying", "boolean", "true (default): lying, along X. false: standing.", false),
            ("name", "string", "Name shown in the parts list.", false),
        ], &AT]), false),
        t("add_compound_gear", "Add two or three spur gears of different size in one piece, on one shaft hole: the middle shaft of a train that gears down in steps. Between two wheels the smaller one is a little longer, so that its neighbour does not rub. With the largest wheel first it prints without supports. It gets a hinge.", with(&[&[
            ("teeth_1", "integer", "Teeth of the lowest wheel. Default 40.", false),
            ("teeth_2", "integer", "Teeth of the wheel on it. Default 12.", false),
            ("teeth_3", "integer", "Teeth of a third wheel; 0 for none. Default 0.", false),
            ("module", "number", "Tooth size of the wheels, mm. Default 1.5.", false),
            ("module_2", "number", "Another tooth size for the second wheel, mm. Default: as `module`.", false),
            ("module_3", "number", "Another tooth size for the third wheel, mm. Default: as `module`.", false),
            ("width", "number", "Width of the teeth of each wheel, mm. Default 8.", false),
            ("width_2", "number", "Another width for the second wheel, mm. Default: as `width`.", false),
            ("width_3", "number", "Another width for the third wheel, mm. Default: as `width`.", false),
            ("bore", "number", "Shaft hole, mm; 0 for none. Default 5.", false),
            BORE_KIND, FLAT, BORE_ROOM,
            ("gap", "number", "Free space beside each smaller wheel, mm. Default 0.5.", false),
            ("backlash", "number", "Play between meshing teeth, mm. Default: what this printer and material need.", false),
            ("name", "string", "Name shown in the parts list.", false),
        ], &AT]), false),
        t("add_crank", "Add a hand crank: an arm with a hub for the shaft, and a knob that turns on a post. One M3 screw goes down the middle of the post, holds the knob and keeps the post from breaking. Put together, with joints, or laid out as it prints. What has to be bought is under `buy`.", with(&[&[
            ("radius", "number", "From the shaft to the middle of the knob, mm. Default 50.", false),
            ("bore", "number", "Size of the shaft, mm. Default 8.", false),
            BORE_KIND, FLAT, BORE_ROOM,
            ("knob", "number", "Diameter of the knob, mm. Default 22.", false),
            ("knob_length", "number", "Length of the knob, mm. Default 40.", false),
            ("thickness", "number", "Thickness of the arm, mm. Default 8.", false),
            ("clearance", "number", "Room round the post of the knob, mm per side. Default 0.2.", false),
            ("assembled", "boolean", "true (default): put together, with joints. false: laid out as it prints.", false),
        ], &AT]), false),
        t("add_planetary_gearbox", "Add a planetary gearbox in a closed housing: the ring's teeth are part of the housing, a motor shaft turns the sun from below, and the carrier with the planets turns slower, the same way, with its shaft coming out through the cover. Put together, with joints and links, or every part laid out as it prints. What has to be bought is under `buy`.", with(&[&[
            ("sun_teeth", "integer", "Teeth of the sun. Default 12.", false),
            ("planet_teeth", "integer", "Teeth of each planet. Default 18. One turn of the output takes 2 x (sun + planet) / sun turns of the input.", false),
            ("planets", "integer", "How many planets, 2 to 8. Sun and ring teeth together must divide by it. Default 3.", false),
            ("module", "number", "Tooth size, mm. Default 1.5.", false),
            ("thickness", "number", "Width of the teeth, mm. Default 8.", false),
            ("bore", "number", "Size of the motor shaft that goes into the sun, mm. Default 5.", false),
            BORE_KIND, FLAT, BORE_ROOM,
            ("output", "number", "Size of the shaft that comes out, mm. Default 8.", false),
            ("output_kind", "string", "Its shape: d (default), round, double_d, hex, square or spline.", false),
            ("output_length", "number", "How far it stands out of the cover, mm. Default 15.", false),
            ("wall", "number", "Thickness of housing, floor and cover, mm. Default 3.", false),
            ("pins", "string", "What the planets turn on: printed pins (default), or metal rods that are bought and cut to length.", false),
            ("clearance", "number", "Room round what turns, mm per side; also the play between the teeth. Default 0.2.", false),
            ("assembled", "boolean", "true (default): put together, with joints. false: laid out as it prints.", false),
        ], &AT]), false),
    ]
}

pub(super) fn choices(tool: &str, field: &str) -> &'static str {
    match (tool, field) {
        ("add_printed_shaft", "kind") | ("add_planetary_gearbox", "output_kind") => SHAFTS,
        ("add_compound_gear" | "add_crank" | "add_planetary_gearbox", "bore_kind") => HOLES,
        ("add_planetary_gearbox", "pins") => "printed metal",
        _ => "",
    }
}

fn shape_of(args: &Value, name: &str, usual: BoreShape, allowed: &str) -> Result<BoreShape> {
    let Some(text) = arg::<String>(args, name)? else { return Ok(usual) };
    BoreShape::parse(&text).filter(|_| allowed.split(' ').any(|a| a == text)).ok_or_else(|| bad(format!("`{text}` is not one of the shafts here; use {}", allowed.replace(' ', ", "))))
}

fn hole(args: &Value) -> Result<Shaft> {
    Ok(Shaft { shape: shape_of(args, "bore_kind", BoreShape::Round, HOLES)?, flat: arg(args, "shaft_flat")?, clearance: arg(args, "shaft_clearance")?.unwrap_or(0.1) })
}

fn mm(args: &Value, name: &str, usual: f64) -> Result<f64> {
    Ok(arg::<f64>(args, name)?.unwrap_or(usual))
}

fn many(args: &Value, name: &str, usual: u32) -> Result<u32> {
    Ok(arg::<u32>(args, name)?.unwrap_or(usual))
}

/// What the inputs of `add_printed_shaft` ask for.
pub fn printed_shaft(args: &Value) -> Result<PrintedShaft> {
    Ok(PrintedShaft {
        shape: shape_of(args, "kind", BoreShape::Spline, SHAFTS)?,
        size: mm(args, "size", 10.0)?,
        flat: arg(args, "shaft_flat")?,
        length: mm(args, "length", 60.0)?,
        lying: arg(args, "lying")?.unwrap_or(true),
    })
}

/// What the inputs of `add_compound_gear` ask for.
pub fn compound_gear(args: &Value) -> Result<Compound> {
    let (module, width) = (mm(args, "module", 1.5)?, mm(args, "width", 8.0)?);
    let mut wheels = vec![(many(args, "teeth_1", 40)?, module, width), (many(args, "teeth_2", 12)?, mm(args, "module_2", module)?, mm(args, "width_2", width)?)];
    let third = many(args, "teeth_3", 0)?;
    if third > 0 {
        wheels.push((third, mm(args, "module_3", module)?, mm(args, "width_3", width)?));
    }
    Ok(Compound { wheels, bore: mm(args, "bore", 5.0)?, shaft: hole(args)?, backlash: mm(args, "backlash", 0.1)?, gap: mm(args, "gap", 0.5)? })
}

/// What the inputs of `add_crank` ask for.
pub fn crank(args: &Value) -> Result<Crank> {
    Ok(Crank {
        radius: mm(args, "radius", 50.0)?,
        thickness: mm(args, "thickness", 8.0)?,
        bore: mm(args, "bore", 8.0)?,
        shaft: hole(args)?,
        knob: mm(args, "knob", 22.0)?,
        knob_length: mm(args, "knob_length", 40.0)?,
        clearance: mm(args, "clearance", 0.2)?,
    })
}

/// What the inputs of `add_planetary_gearbox` ask for.
pub fn planetary_gearbox(args: &Value) -> Result<PlanetaryBox> {
    Ok(PlanetaryBox {
        module: mm(args, "module", 1.5)?,
        sun: many(args, "sun_teeth", 12)?,
        planet: many(args, "planet_teeth", 18)?,
        planets: many(args, "planets", 3)?,
        thickness: mm(args, "thickness", 8.0)?,
        bore: mm(args, "bore", 5.0)?,
        input: hole(args)?,
        output: mm(args, "output", 8.0)?,
        output_shape: shape_of(args, "output_kind", BoreShape::D, SHAFTS)?,
        output_length: mm(args, "output_length", 15.0)?,
        wall: mm(args, "wall", 3.0)?,
        clearance: mm(args, "clearance", 0.2)?,
    })
}

/// A row of the shopping list, as `add_case` has them.
/// The parts an answer names, in their order.
fn added(out: &Value) -> Vec<Id> {
    out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect()
}

/// The pieces in rows on the plate, as they print, the first in the middle.
fn shelves(items: &mut [New]) -> Result<()> {
    const WIDE: f64 = 230.0;
    const APART: f64 = 5.0;
    let (mut x, mut y, mut deep) = (0.0, 0.0, 0.0f64);
    let mut left = 0.0;
    for (i, it) in items.iter_mut().enumerate() {
        let (lo, hi) = super::super::build(&it.shape, &Fill::Solid, &crate::text::NoFonts)?.bounds();
        let (w, d) = (hi.x - lo.x, hi.y - lo.y);
        if i == 0 {
            left = -w / 2.0;
            (x, y) = (left, d / 2.0);
        } else if x + w > left + WIDE {
            (x, y, deep) = (left, y - deep - APART, 0.0);
        }
        it.place = DMat4::from_translation(DVec3::new(x - lo.x, y - d - lo.y, -lo.z));
        (it.ratio, it.parent) = (None, None);
        x += w + APART;
        deep = deep.max(d);
    }
    Ok(())
}

impl Session {
    pub(super) fn dispatch_gear_parts(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "add_printed_shaft" => self.add_printed_shaft(args),
            "add_compound_gear" => self.add_compound(args),
            "add_crank" => self.add_crank(args),
            "add_planetary_gearbox" => self.add_planetary_box(args),
            _ => return None,
        })
    }

    /// Add the pieces, together or laid out, and keep them as a group.
    fn add_items(&mut self, items: Vec<Item>, args: &Value, name: &str) -> Result<Value> {
        let assembled = arg(args, "assembled")?.unwrap_or(true);
        let free: Vec<usize> = (0..items.len()).filter(|i| assembled && items[*i].free).collect();
        let mut list: Vec<New> = items.into_iter().map(|i| New { name: i.name, shape: i.shape, place: i.place, ratio: i.ratio, parent: i.on }).collect();
        if !assembled {
            shelves(&mut list)?;
        }
        let (ids, mut rows) = self.add_moving(list, &Self::frame(args)?, args)?;
        for i in free {
            let at = self.part(ids[i])?.transform.pos;
            rows[i]["joint"] = json!(self.doc.add_joint(ids[i], JointKind::Hinge, at, [0.0, 0.0, 1.0]));
        }
        self.doc.group_parts(&ids, name);
        Ok(json!({"parts": rows, "assembled": assembled}))
    }

    /// One part with a name of its own.
    fn add_single(&mut self, shape: Shape, name: &str, args: &Value) -> Result<Value> {
        let name = arg::<String>(args, "name")?.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| name.into());
        let list = vec![New { name, shape, place: DMat4::IDENTITY, ratio: None, parent: None }];
        let (ids, rows) = self.add_moving(list, &Self::frame(args)?, args)?;
        let (lo, hi) = self.solid(self.part(ids[0])?)?.bounds();
        Ok(json!({"id": ids[0], "parts": rows, "size_mm": [round(hi.x - lo.x), round(hi.y - lo.y), round(hi.z - lo.z)]}))
    }

    fn add_printed_shaft(&mut self, args: &Value) -> Result<Value> {
        let s = printed_shaft(args)?;
        let mut out = self.add_single(Shape::Fixed(s.build()?.mesh().into()), "Shaft", args)?;
        let hole = Shaft { shape: s.shape, flat: s.flat, clearance: fits::gap(Fit::Snug, &self.printer) };
        out["hole_clearance_mm"] = json!(round(hole.clearance));
        out["notes"] = json!([format!("Give the hole the same size and shape, with {} mm of room on each side.", round(hole.clearance))]);
        Ok(out)
    }

    fn add_compound(&mut self, args: &Value) -> Result<Value> {
        let mut c = compound_gear(args)?;
        let typed = arg::<f64>(args, "backlash")?.is_some();
        if !typed {
            // One number for all: what the finest teeth can take.
            c.backlash = c.wheels.iter().map(|w| 2.0 * fits::teeth_gap(Fit::Snug, w.1, &self.printer)).fold(f64::INFINITY, f64::min);
        }
        let mut shape = c.shape()?;
        if let Shape::Group { children, .. } = &mut shape {
            for child in children {
                let (fit, by) = (Fit::Snug, if typed { By::Typed } else { By::Named });
                child.fits.push(FitNote { place: Kind::Teeth.id().into(), fit, gap: c.backlash / 2.0, by, inside: None });
            }
        }
        let mut out = self.add_single(shape, "Compound gear", args)?;
        let id: Id = need(&out, "id")?;
        let at = self.part(id)?.transform.pos;
        out["parts"][0]["joint"] = json!(self.doc.add_joint(id, JointKind::Hinge, at, [0.0, 0.0, 1.0]));
        out["wheels"] = c.gears()?.iter().map(|(z, g)| json!({"teeth": g.teeth, "module": round(g.module), "pitch_diameter": round(2.0 * g.pitch_radius()), "outer_diameter": round(2.0 * g.outer_radius()), "from_mm": round(*z), "width_mm": round(g.thickness)})).collect();
        out["needs_support"] = json!(c.overhangs());
        out["notes"] = if c.overhangs() { json!(["A wheel hangs over a smaller one below it. Put the largest first, or turn the part over, and it prints without supports."]) } else { json!([]) };
        Ok(out)
    }

    fn add_crank(&mut self, args: &Value) -> Result<Value> {
        let c = crank(args)?;
        let mut out = self.add_items(c.parts()?, args, "Crank")?;
        // The screws go into the arm, the first part.
        let arm = added(&out)[0];
        let buy: Vec<_> = [Bought::new(Bit::Screw, 3.0, c.screw(), 1)].into_iter().chain(c.set_screw()).map(|b| (arm, b)).collect();
        out["buy"] = self.put_in(&buy);
        out["reach_mm"] = json!(round(c.radius));
        Ok(out)
    }

    fn add_planetary_box(&mut self, args: &Value) -> Result<Value> {
        let g = planetary_gearbox(args)?;
        let metal = match arg::<String>(args, "pins")?.as_deref() {
            None | Some("printed") => false,
            Some("metal") => true,
            Some(s) => return Err(bad(format!("`{s}` is not a kind of pin; use printed or metal"))),
        };
        let mut items = g.parts()?;
        // A bought pin is not a part. Nothing hangs on one.
        let cover = items.pop();
        if metal {
            items.retain(|i| !i.name.starts_with("Planet pin"));
        }
        items.extend(cover);
        let mut out = self.add_items(items, args, "Planetary gearbox")?;
        let ((count, long), (pins, pin, length)) = (g.screws()?, g.pins()?);
        // The screws hold the cover on the housing, the first part.
        let box_id = added(&out)[0];
        let mut buy = vec![(box_id, Bought::new(Bit::Screw, 3.0, long, count as usize))];
        if metal {
            buy.push((box_id, Bought::new(Bit::Rod, pin, length, pins as usize)));
        }
        let (wide, high) = g.size()?;
        out["buy"] = self.put_in(&buy);
        out["output_turns_per_input_turn"] = json!(round(g.ratio()));
        out["input_turns_per_output_turn"] = json!(round(1.0 / g.ratio()));
        out["ring_teeth"] = json!(g.sun + 2 * g.planet);
        out["diameter_mm"] = json!(round(wide));
        out["height_mm"] = json!(round(high));
        out["notes"] = json!(["Grease the teeth and the pins. The sun goes in first, then the planets on the pins of the carrier, then the cover."]);
        Ok(out)
    }
}
