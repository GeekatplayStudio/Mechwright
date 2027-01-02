//! The fourth part of the command API: bought components and the seats they
//! need, printed parts that go with them, and shapes that carry loads.

use glam::{DMat4, DVec3};
use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, parse_color, round, schema};
use crate::bought::{self, Bought};
use crate::components::{self, Component};
use crate::fits::{self, By, CutShape, Fit, FitNote, How, Kind, Made};
use crate::materials::{self, Axis, FixedEnd, LoadCase, PrintSettings, Verdict};
use crate::mechanisms::Piece;
use crate::mesh::{BoolOp, Solid};
use crate::printed::{self, Bore, Hold};
use crate::drives::{Kind as Run, Strand};
use crate::scene::{Id, to_transform};
use crate::shape::{Fill, Shape};
use crate::springs::SpringSpec;
use crate::{Result, extras, structure};

const AT: [Field; 3] = [
    ("position", "vec3", "Where the middle of its underside goes, [x, y, z] in mm. Default [0, 0, 0].", false),
    ("name", "string", "Name shown in the parts list.", false),
    ("color", "string", "Display colour as #rrggbb.", false),
];
const BORE_KIND: Field = ("bore_kind", "string", "Shape of the shaft: round (default), d (one flat), double_d, hex, square, keyway or spline (six ribs; add_printed_shaft makes the shaft for it). Hex and square are measured from flat to flat.", false);
const BORE_FLAT: Field = ("shaft_flat", "number", "For d: from the flat to the far side, default half a millimetre less than the diameter. For double_d: between the flats, default 0.6 of the diameter. For a coupler: of the first shaft.", false);
const BORE_GAP: Field = ("clearance", "number", "Space around the shaft, mm per side. Default: what `fit` needs on this printer.", false);
const BORE_FIT: Field = ("fit", "string", "Kind of fit on the shaft, instead of a number for the gap. Default snug.", false);

fn placed(own: &[Field]) -> Value {
    let mut all = own.to_vec();
    all.extend_from_slice(&AT);
    schema(&all)
}

/// Fixed values of the inputs of these tools, separated by spaces.
pub(super) fn choices(tool: &str, field: &str) -> &'static str {
    match (tool, field) {
        ("list_components", "kind") => "bearing linear_bearing stepper gear_motor servo shaft lead_screw lead_nut magnet profile",
        ("add_component", "mount") => "plate face",
        ("add_component" | "cut_seat" | "add_pulley" | "add_knob" | "add_shaft_collar" | "add_coupler" | "add_hub", "fit") => "press snug slide loose print_in_place",
        ("add_pulley", "kind") => "gt2 v round",
        ("add_pulley" | "add_knob" | "add_shaft_collar" | "add_coupler" | "add_hub", "bore_kind") => "round d double_d hex square keyway spline",
        ("add_knob", "hold") => "nut shaft",
        ("add_shaft_collar", "kind") => "clamp set_screw",
        ("add_coupler", "kind") => "rigid flexible",
        ("add_corner_bracket", "profile") => "2020 2040 3030 4040",
        ("add_beam", "section") => "i l t u round_tube box solid",
        ("add_beam", "support") => "both_ends one_end",
        ("add_gusset", "kind") => "straight curved",
        ("cut_pattern", "pattern") => "isogrid hexagon",
        ("add_pulley" | "add_shaft_collar" | "add_coupler" | "add_hub" | "add_foot" | "add_handle" | "add_cable_clip" | "add_knob", "screw") => "M2 M2.5 M3 M4 M5 M6 M8",
        _ => "",
    }
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("list_components", "Search the library of bought parts: ball bearings, linear bearings, stepper motors, gear motors, servos, shafts, lead screws, magnets and aluminium profiles. Each entry gives its sizes and how far they can be trusted. Changes nothing.", schema(&[
            ("search", "string", "Words to look for: 608, nema 17, skate bearing.", false),
            ("kind", "string", "Only this kind.", false),
        ]), true),
        t("component_info", "Everything stored about one bought part: its sizes, the source they come from, and its load ratings where the maker gives them. Changes nothing.", schema(&[
            ("component", "string", "Component id or designation from list_components, for example bearing-608.", true),
        ]), true),
        t("add_component", "Add a bought part from the library as a stand-in to design around: a bearing, motor, servo, shaft, magnet or profile. It is left out of printing and exports, and the parts list names it as something to buy.", schema(&[
            ("component", "string", "Component id or designation from list_components, for example bearing-608.", true),
            ("length", "number", "For shafts, lead screws and profiles: length of the piece, mm. Default 100.", false),
            ("mount", "string", "plate (default): it stands with its underside at `position`. face: the side it is mounted with lies at `position` and it faces along `direction`.", false),
            ("position", "vec3", "Where it goes, [x, y, z] in mm. Default [0, 0, 0].", false),
            ("direction", "vec3", "With mount = face: the way into the part that holds it. Default [0, 0, -1], down into a top face.", false),
            ("body", "integer", "The part that holds it, for `seat`.", false),
            ("seat", "boolean", "Also cut the seat it needs into `body`. Default false.", false),
            ("fit", "string", "With `seat`: the kind of fit. Default: what suits this kind of part.", false),
            ("clearance", "number", "With `seat`: space around it, mm per side, instead of what `fit` needs on this printer.", false),
            ("name", "string", "Name shown in the parts list.", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]), false),
        t("cut_seat", "Cut what a bought part needs into the part that holds it, where it stands: the pocket and shoulder for a bearing, the opening and screw holes for a motor or servo, the pocket for a magnet, the trap for a nut. Only walls that meet the component are cut. The part becomes a plain mesh.", schema(&[
            ("component", "integer", "The placed component: a part from `add_component`, or a nut from `add_fastener`.", true),
            ("target", "integer", "The part to cut into.", true),
            ("clearance", "number", "Space around the component, mm per side. Default: what `fit` needs on this printer.", false),
            ("fit", "string", "Kind of fit, instead of a number for the gap. Default: press for bearings, snug for magnets, nuts and linear bearings, slide for the rest.", false),
            ("slit", "boolean", "For a linear bearing: also cut a slit through the housing, so that it can be clamped. Default false.", false),
        ]), false),
        t("add_pulley", "Add a belt pulley to print: GT2 toothed with 2 mm pitch, or grooved for a V-belt or a round belt.", placed(&[
            ("kind", "string", "gt2 (default), v or round.", false),
            ("teeth", "integer", "GT2: number of teeth. Default 20.", false),
            ("diameter", "number", "V and round belts: outside diameter, mm. Default 40.", false),
            ("belt_width", "number", "Width of a GT2 belt, top width of a V-belt, or thickness of a round belt, mm. Default 6.", false),
            ("bore", "number", "Diameter of the shaft, mm. Default 5.", false),
            BORE_KIND,
            BORE_FLAT,
            BORE_GAP,
            BORE_FIT,
            ("flanges", "boolean", "GT2: rims that keep the belt on. Default true.", false),
            ("hub", "number", "Height of the hub that takes the set screw, mm; 0 for none. Default 7.", false),
            ("screw", "string", "Set screw in the hub. Default M3.", false),
            ("ease", "number", "GT2: extra room in the tooth grooves for a printed pulley, mm per side. Default 0.1.", false),
        ]), false),
        t("belt_length", "Work out the belt for two toothed pulleys: its length for a distance between the shafts, the nearest belt with whole teeth, and the exact distance that belt sets. Changes nothing.", schema(&[
            ("teeth_1", "integer", "Teeth of the pulley that drives.", true),
            ("teeth_2", "integer", "Teeth of the other pulley.", true),
            ("centre_distance", "number", "Distance between the two shafts, mm.", true),
            ("pitch", "number", "Distance between two teeth of the belt, mm. Default 2, a GT2 belt.", false),
        ]), true),
        t("add_knob", "Add a knob to print, with a trap for a nut or a hole for a shaft in its underside.", placed(&[
            ("diameter", "number", "Diameter, mm. Default 30.", false),
            ("height", "number", "Height, mm. Default 15.", false),
            ("grips", "integer", "Hollows around the rim for the fingers, 3 to 40; 0 for a round knob. Default 7.", false),
            ("hold", "string", "nut (default): a nut is pressed in. shaft: it goes on a shaft.", false),
            ("screw", "string", "Size of the nut. Default M5.", false),
            ("bore", "number", "Diameter of the shaft, mm. Default 6.", false),
            BORE_KIND,
            BORE_FLAT,
            BORE_GAP,
            BORE_FIT,
        ]), false),
        t("add_shaft_collar", "Add a collar to print that is held on a shaft and keeps things in place on it.", placed(&[
            ("bore", "number", "Diameter of the shaft, mm. Default 8.", false),
            ("outer", "number", "Outside diameter, mm. Default 20.", false),
            ("width", "number", "Length along the shaft, mm. Default 10.", false),
            ("kind", "string", "clamp (default): slit, with a screw and nut. set_screw: a screw presses on the shaft.", false),
            ("screw", "string", "Size of the screw. Default M3.", false),
            BORE_KIND,
            BORE_FLAT,
            BORE_GAP,
            BORE_FIT,
        ]), false),
        t("add_coupler", "Add a coupler to print that joins two shafts end to end with set screws, rigid or with slits that let it bend a little.", placed(&[
            ("bore_1", "number", "Diameter of the shaft that goes in from below, mm. Default 5.", false),
            ("bore_2", "number", "Diameter of the shaft that goes in from above, mm. Default 8.", false),
            ("outer", "number", "Outside diameter, mm. Default 20.", false),
            ("length", "number", "Length, mm. Default 36.", false),
            ("kind", "string", "rigid (default) or flexible.", false),
            ("screw", "string", "Set screws. Default M3.", false),
            BORE_KIND,
            BORE_FLAT,
            BORE_GAP,
            BORE_FIT,
        ]), false),
        t("add_hub", "Add a hub to print that holds a wheel or an arm on a shaft: a flange with screw holes, a neck and a set screw.", placed(&[
            ("bore", "number", "Diameter of the shaft, mm. Default 8.", false),
            ("flange", "number", "Diameter of the flange, mm. Default 36.", false),
            ("thickness", "number", "Thickness of the flange, mm. Default 4.", false),
            ("hub", "number", "Diameter of the neck, mm. Default 16.", false),
            ("height", "number", "Whole height, mm. Default 14.", false),
            ("screws", "integer", "Screw holes in the flange. Default 4.", false),
            ("screw", "string", "Size of those screws. Default M3.", false),
            BORE_KIND,
            BORE_FLAT,
            BORE_GAP,
            BORE_FIT,
        ]), false),
        t("add_foot", "Add a round foot to print, with a sunk hole for its screw.", placed(&[
            ("diameter", "number", "Diameter of the sole, mm. Default 20.", false),
            ("height", "number", "Height, mm. Default 10.", false),
            ("screw", "string", "Size of its screw. Default M4.", false),
        ]), false),
        t("add_handle", "Add a bow handle to print, held by a screw in each leg. It lies on its side, as it prints strongest.", placed(&[
            ("span", "number", "Distance between its two screws, mm. Default 90.", false),
            ("height", "number", "How far it stands out, mm. Default 32.", false),
            ("thickness", "number", "Thickness of the bow, mm. Default 9.", false),
            ("width", "number", "Width of the bow, mm. Default 14.", false),
            ("screw", "string", "Size of its screws, which cut their own thread. Default M4.", false),
        ]), false),
        t("add_cable_clip", "Add a clip to print that snaps around a cable or a pipe and is screwed down beside it.", placed(&[
            ("cable", "number", "Diameter of the cable, mm. Default 6.", false),
            ("width", "number", "Width of the clip, mm. Default 10.", false),
            ("wall", "number", "Thickness of the clip, mm. Default 2.", false),
            ("screw", "string", "Size of its screw. Default M3.", false),
        ]), false),
        t("add_corner_bracket", "Add a corner bracket to print for two aluminium profiles that meet at a right angle.", placed(&[
            ("profile", "string", "The profile it is for: 2020 (default), 2040, 3030 or 4040. It sets the width and the screw.", false),
            ("leg", "number", "Length of each side, mm. Default: the width of the profile and 5 mm more.", false),
            ("thickness", "number", "Thickness of the plates, mm. Default 5.", false),
        ]), false),
        t("add_beam", "Add a beam along X with a standard section, and work out what it carries: the area and second moments of the section, its weight per metre, and how far it bends under a load.", schema(&[
            ("section", "string", "i, l (angle), t, u (channel), round_tube, box or solid. Default i.", false),
            ("height", "number", "Height of the section, mm. For a round tube the width counts. Default 20.", false),
            ("width", "number", "Width of the section, or the diameter of a round tube, mm. Default 15.", false),
            ("wall", "number", "Thickness of its walls, mm. Default 3.", false),
            ("length", "number", "Length, mm. Default 150.", false),
            ("load", "number", "Load to check it with, newtons (10 N is about 1 kg). Default 20.", false),
            ("support", "string", "both_ends (default): it rests on both ends with the load in the middle. one_end: held at one end with the load on the other.", false),
            ("material", "string", "Material id from list_materials. Default pla.", false),
            ("position", "vec3", "Where the middle of its underside goes. Default [0, 0, 0].", false),
            ("name", "string", "Name shown in the parts list.", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]), false),
        t("add_gusset", "Add gussets that stiffen the inner corner where two faces meet. Give a point on each face and the way the face looks.", schema(&[
            ("first", "vec3", "A point on the first face, mm. Default [10, 0, 0].", false),
            ("first_way", "vec3", "The way the first face looks. Default [0, 0, 1].", false),
            ("second", "vec3", "A point on the second face, mm. Default [0, 0, 10].", false),
            ("second_way", "vec3", "The way the second face looks. Default [1, 0, 0].", false),
            ("length", "number", "How far it reaches along the first face, mm. Default 20.", false),
            ("height", "number", "How far it reaches along the second face, mm. Default 20.", false),
            ("thickness", "number", "Thickness, mm. Default 3.", false),
            ("count", "integer", "How many, side by side. Default 1.", false),
            ("spacing", "number", "Distance between two gussets, middle to middle, mm. Default 20.", false),
            ("kind", "string", "straight (default) or curved, hollowed towards the corner.", false),
            ("body", "integer", "Join them to this part. Left out, they are a part of their own.", false),
            ("color", "string", "Display colour as #rrggbb, for a part of its own.", false),
        ]), false),
        t("add_truss_plate", "Add a flat frame filled with triangles: stiff in its plane for little material.", placed(&[
            ("length", "number", "Length, mm. Default 120.", false),
            ("height", "number", "Height of the frame, mm. Default 35.", false),
            ("thickness", "number", "Thickness, mm. Default 4.", false),
            ("bar", "number", "Width of its bars, mm. Default 4.", false),
            ("bays", "integer", "Number of triangles along it. Default 4.", false),
        ]), false),
        t("cut_pattern", "Hollow out a flat plate with a pattern of openings to save weight. Its edges, its holes and anything that stands on it stay whole. The plate becomes a plain mesh.", schema(&[
            ("body", "integer", "The plate.", true),
            ("pattern", "string", "isogrid (default): triangles, the stiffest. hexagon: honeycomb.", false),
            ("cell", "number", "Width of an opening, mm. Default 10.", false),
            ("rib", "number", "Material left between two openings, mm. Default 2.", false),
            ("edge", "number", "Material left along edges and around holes, mm. Default 4.", false),
        ]), false),
    ]
}

fn describe(c: &Component) -> Value {
    let sizes: serde_json::Map<String, Value> = c.numbers().into_iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
    let mut out = json!({"id": c.id, "name": c.name, "kind": c.kind(), "size": c.size_text(), "sizes_mm": sizes, "cut_to_length": c.is_stock(), "accuracy": c.accuracy});
    if let Some(l) = c.load {
        out["load_rating_n"] = json!({"dynamic": l.dynamic_n, "static": l.static_n});
    }
    if let Some(h) = c.holds_n {
        out["holds_n"] = json!(h);
    }
    out
}

fn component(name: &str) -> Result<&'static Component> {
    components::find(name).ok_or_else(|| bad(format!("there is no component called `{name}`; call list_components")))
}

/// Which gap a call asks for: a number, or a kind of fit by name.
struct Asked {
    fit: Fit,
    gap: Option<f64>,
    by: By,
}

fn asked(args: &Value, usual: &str) -> Result<Asked> {
    let (fit, gap) = (arg::<String>(args, "fit")?, arg::<f64>(args, "clearance")?);
    if gap.is_some_and(|g| !(0.0..=3.0).contains(&g)) {
        return Err(bad("`clearance` is 0 to 3 mm per side"));
    }
    let by = match (&fit, gap) {
        (Some(_), _) | (None, None) => By::Named,
        (None, Some(_)) => By::Typed,
    };
    Ok(Asked { fit: Fit::parse(fit.as_deref().unwrap_or(usual))?, gap, by })
}

/// The inputs that name the shaft of a printed part, as `fits` looks for
/// them too.
fn shaft_input(tool: &str) -> &'static str {
    if tool == "add_coupler" { "bore_1" } else { "bore" }
}

impl Session {
    /// The shaft hole of a printed part: the one place that turns the
    /// inputs into a hole.
    fn bore(&self, args: &Value, name: &str, usual: f64) -> Result<Bore> {
        let a = asked(args, "snug")?;
        let shaft: f64 = arg(args, name)?.unwrap_or(usual);
        let gap = a.gap.unwrap_or_else(|| fits::gap_around_bought(a.fit, shaft, &self.printer));
        Bore::parse(arg::<String>(args, "bore_kind")?.as_deref().unwrap_or("round"), shaft, if name == "bore_2" { None } else { arg(args, "shaft_flat")? }, gap)
    }

    /// Add one printed part. With a bore, its fit is written down and the
    /// part can be made anew with another one.
    fn add_printed(&mut self, solid: Solid, name: &str, tool: &str, bore: Option<Bore>, args: &Value) -> Result<Value> {
        let name = arg::<String>(args, "name")?.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| name.to_string());
        let was = fits::measure(&solid);
        let piece = Piece { name, solid, pos: [0.0; 3], turn_deg: 0.0, joint: None, ratio: None, curve: Vec::new(), parent: None };
        let mut out = self.add_pieces(vec![piece], args)?;
        out["id"] = out["parts"][0]["id"].clone();
        if let (Some(b), Some(id)) = (bore, out["id"].as_u64()) {
            let a = asked(args, "snug")?;
            let mut recipe = args.clone();
            for key in ["position", "color", "name", "fit"] {
                recipe.as_object_mut().and_then(|o| o.remove(key));
            }
            recipe["clearance"] = json!(b.gap());
            recipe[shaft_input(tool)] = json!(b.shaft);
            if let Some(part) = self.doc.part_mut(id) {
                part.made = Some(Made { how: How::Piece { set: id, tool: tool.to_owned(), args: recipe, piece: 0 }, was });
                part.fits.push(FitNote { place: Kind::Bore.id().into(), fit: a.fit, gap: b.gap(), by: a.by, inside: Some(b.shaft) });
            }
            out["fit"] = json!(a.fit.id());
            out["gap_per_side"] = json!(round(b.gap()));
        }
        Ok(out)
    }

    /// The same for a part that is held by something bought.
    fn add_held(&mut self, solid: Solid, name: &str, tool: &str, bore: Option<Bore>, takes: &[Bought], args: &Value) -> Result<Value> {
        let mut out = self.add_printed(solid, name, tool, bore, args)?;
        if let (Some(id), false) = (out["id"].as_u64(), takes.is_empty()) {
            out["buy"] = self.put_in(&takes.iter().map(|b| (id, *b)).collect::<Vec<_>>());
        }
        Ok(out)
    }

    /// Tools defined in this file; `None` when the name is not one of them.
    pub(super) fn dispatch_parts(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        let screw = |usual: &str| -> Result<String> { Ok(arg::<String>(args, "screw")?.unwrap_or_else(|| usual.into())) };
        let mm = |name: &str, usual: f64| -> Result<f64> { Ok(arg::<f64>(args, name)?.unwrap_or(usual)) };
        Some(match tool {
            "list_components" => (|| {
                let (search, kind) = (arg::<String>(args, "search")?.unwrap_or_default(), arg::<String>(args, "kind")?);
                let found: Vec<Value> = components::search(&search).into_iter().filter(|c| kind.as_deref().is_none_or(|k| k == c.kind())).map(describe).collect();
                Ok(json!({"count": found.len(), "components": found}))
            })(),
            "component_info" => (|| {
                let c = component(&need::<String>(args, "component")?)?;
                let mut out = describe(c);
                out["source"] = json!(c.source);
                out["notes"] = json!(c.notes);
                out["usual_fit"] = json!(components::usual_fit(c.kind()));
                Ok(out)
            })(),
            "add_component" => self.add_component(args),
            "cut_seat" => (|| self.cut_seat(need(args, "component")?, need(args, "target")?, args, arg(args, "slit")?.unwrap_or(false)))(),
            "add_pulley" => self.add_pulley(args),
            "belt_length" => (|| {
                let pitch = mm("pitch", crate::drives::GT2.pitch)?;
                let b = printed::belt(need(args, "teeth_1")?, need(args, "teeth_2")?, need(args, "centre_distance")?, pitch)?;
                Ok(json!({
                    "belt_length": round(b.length), "belt_teeth": b.teeth, "belt_to_buy": round(f64::from(b.teeth) * pitch),
                    "centre_distance": round(b.centre), "teeth_in_mesh": (b.in_mesh * 10.0).floor() / 10.0, "turns_of_second_per_turn_of_first": round(b.ratio),
                    "note": "The distance is for a belt that is neither slack nor stretched: leave a way to tighten it.",
                }))
            })(),
            "add_knob" => (|| {
                let (hold, bore) = match arg::<String>(args, "hold")?.as_deref().unwrap_or("nut") {
                    "nut" => (Hold::Nut(screw("M5")?), None),
                    "shaft" => {
                        let b = self.bore(args, "bore", 6.0)?;
                        (Hold::Shaft(b), Some(b))
                    }
                    other => return Err(bad(format!("`{other}` is not a way to hold a knob; use nut or shaft"))),
                };
                let (wide, high, grips) = (mm("diameter", 30.0)?, mm("height", 15.0)?, arg(args, "grips")?.unwrap_or(7));
                let solid = printed::knob(wide, high, grips, &hold)?;
                let takes: Vec<Bought> = printed::knob_takes(wide, high, grips, &hold)?.into_iter().collect();
                self.add_held(solid, "Knob", tool, bore, &takes, args)
            })(),
            "add_shaft_collar" => (|| {
                let bore = self.bore(args, "bore", 8.0)?;
                let clamp = match arg::<String>(args, "kind")?.as_deref().unwrap_or("clamp") {
                    "clamp" => true,
                    "set_screw" => false,
                    other => return Err(bad(format!("`{other}` is not a kind of collar; use clamp or set_screw"))),
                };
                let (outer, screw) = (mm("outer", 20.0)?, screw("M3")?);
                let solid = printed::collar(&bore, outer, mm("width", 10.0)?, clamp, &screw)?;
                self.add_held(solid, "Shaft collar", tool, Some(bore), &printed::collar_takes(&bore, outer, clamp, &screw)?, args)
            })(),
            "add_coupler" => (|| {
                let (first, second) = (self.bore(args, "bore_1", 5.0)?, self.bore(args, "bore_2", 8.0)?);
                let flexible = match arg::<String>(args, "kind")?.as_deref().unwrap_or("rigid") {
                    "rigid" => false,
                    "flexible" => true,
                    other => return Err(bad(format!("`{other}` is not a kind of coupler; use rigid or flexible"))),
                };
                let (outer, screw) = (mm("outer", 20.0)?, screw("M3")?);
                let solid = printed::coupler(&first, &second, outer, mm("length", 36.0)?, flexible, &screw)?;
                self.add_held(solid, "Coupler", tool, Some(first), &printed::coupler_takes(&first, &second, outer, &screw)?, args)
            })(),
            "add_hub" => (|| {
                let hub = printed::Hub { flange: mm("flange", 36.0)?, thickness: mm("thickness", 4.0)?, hub: mm("hub", 16.0)?, height: mm("height", 14.0)?, bore: self.bore(args, "bore", 8.0)?, screws: arg(args, "screws")?.unwrap_or(4), screw: screw("M3")? };
                let (solid, circle) = printed::hub(&hub)?;
                let mut out = self.add_held(solid, "Hub", tool, Some(hub.bore), &[hub.set_screw()], args)?;
                out["screw_circle"] = json!(round(circle));
                Ok(out)
            })(),
            "add_foot" => (|| {
                let solid = printed::foot(mm("diameter", 20.0)?, mm("height", 10.0)?, &screw("M4")?)?;
                self.add_printed(solid, "Foot", tool, None, args)
            })(),
            "add_handle" => (|| {
                let solid = printed::handle(mm("span", 90.0)?, mm("height", 32.0)?, mm("thickness", 9.0)?, mm("width", 14.0)?, &screw("M4")?)?;
                self.add_printed(solid, "Handle", tool, None, args)
            })(),
            "add_cable_clip" => (|| {
                let solid = printed::clip(mm("cable", 6.0)?, mm("width", 10.0)?, mm("wall", 2.0)?, &screw("M3")?)?;
                self.add_printed(solid, "Cable clip", tool, None, args)
            })(),
            "add_corner_bracket" => (|| {
                let name = arg::<String>(args, "profile")?.unwrap_or_else(|| "2020".into());
                let (size, screw) = match components::find(&name).map(|c| &c.geometry) {
                    Some(components::Geometry::Profile { cell, screw, .. }) => (*cell, screw.as_str()),
                    _ => return Err(bad(format!("`{name}` is not a profile; use 2020, 2040, 3030 or 4040"))),
                };
                let solid = printed::bracket(size, mm("leg", size + 5.0)?, mm("thickness", 5.0)?, screw)?;
                let mut out = self.add_printed(solid, "Corner bracket", tool, None, args)?;
                out["screw"] = json!(screw);
                Ok(out)
            })(),
            "add_beam" => self.add_beam(args),
            "add_gusset" => self.add_gusset(args),
            "add_truss_plate" => (|| {
                let solid = structure::truss(mm("length", 120.0)?, mm("height", 35.0)?, mm("thickness", 4.0)?, mm("bar", 4.0)?, arg(args, "bays")?.unwrap_or(4))?;
                self.add_printed(solid, "Truss plate", tool, None, args)
            })(),
            "cut_pattern" => self.cut_pattern(args),
            _ => return None,
        })
    }

    fn cut_pattern(&mut self, args: &Value) -> Result<Value> {
        let body: Id = need(args, "body")?;
        let triangles = match arg::<String>(args, "pattern")?.as_deref().unwrap_or("isogrid") {
            "isogrid" => true,
            "hexagon" => false,
            other => return Err(bad(format!("`{other}` is not a pattern; use isogrid or hexagon"))),
        };
        let part = self.part(body)?;
        if matches!(part.shape, Shape::Device(_)) {
            return Err(bad("this is a bought part; it cannot be hollowed out"));
        }
        let before = self.solid(part)?;
        let p = structure::Pattern { triangles, cell: arg(args, "cell")?.unwrap_or(10.0), rib: arg(args, "rib")?.unwrap_or(2.0), edge: arg(args, "edge")?.unwrap_or(4.0) };
        let (after, cells) = structure::pattern(&before, &p)?;
        let lighter = 100.0 * (1.0 - after.volume() / before.volume());
        if let Some(part) = self.doc.part_mut(body) {
            part.become_solid(&after);
        }
        Ok(json!({"body": body, "openings": cells, "lighter_percent": round(lighter)}))
    }

    fn add_component(&mut self, args: &Value) -> Result<Value> {
        let c = component(&need::<String>(args, "component")?)?;
        let length = arg::<f64>(args, "length")?.unwrap_or(100.0);
        let at = DVec3::from_array(arg::<[f64; 3]>(args, "position")?.unwrap_or_default());
        let solid = c.solid(length)?;
        let pose = match arg::<String>(args, "mount")?.as_deref().unwrap_or("plate") {
            "face" => extras::frame(at, DVec3::from_array(arg(args, "direction")?.unwrap_or([0.0, 0.0, -1.0])))?,
            "plate" => {
                let stands = c.standing();
                let low = solid.transformed(&stands).bounds().0.z;
                DMat4::from_translation(at - DVec3::Z * low) * stands
            }
            other => return Err(bad(format!("`{other}` is not a way to mount it; use plate or face"))),
        };
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let label = c.label(length);
        let name = arg::<String>(args, "name")?.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| label.clone());
        let id = self.doc.add(Shape::Device(c.key(length)), Fill::Solid, to_transform(&pose));
        if let Some(part) = self.doc.part_mut(id) {
            part.name = name;
            part.color = color.unwrap_or(c.color());
        }
        let mut out = describe(c);
        out["component"] = json!(c.id);
        out["id"] = json!(id);
        out["name"] = json!(label);
        out["parts"] = json!([{"id": id, "name": label}]);
        if arg::<bool>(args, "seat")?.unwrap_or(false) {
            let cut = match arg::<Id>(args, "body")? {
                Some(body) => self.cut_seat(id, body, &json!({"fit": args.get("fit"), "clearance": args.get("clearance")}), false),
                None => Err(bad("choose the part that holds it, so that its seat can be cut")),
            };
            match cut {
                Ok(seat) => out["seat"] = seat,
                Err(e) => {
                    self.doc.remove(&[id]);
                    return Err(e);
                }
            }
        }
        Ok(out)
    }

    fn cut_seat(&mut self, component: Id, target: Id, args: &Value, slit: bool) -> Result<Value> {
        if component == target {
            return Err(bad("choose the component and the part that holds it, not the same part twice"));
        }
        let of = self.part(component)?;
        let shape = of.shape.clone();
        let holder = self.part(target)?;
        if matches!(holder.shape, Shape::Device(_)) {
            return Err(bad("a seat is cut into a part you print, and this one is bought"));
        }
        let Some(kind) = components::seat_kind(&shape) else { return Err(bad("this part has no seat: choose a component from the library, or a nut")) };
        let a = asked(args, components::usual_fit(kind))?;
        let printer = self.printer.for_part(holder.material.as_deref());
        let gap = a.gap.unwrap_or_else(|| components::around(&shape).map_or_else(|| fits::gap(a.fit, &printer), |d| fits::gap_around_bought(a.fit, d, &printer)));
        let before = self.doc.clone();
        let at = self.doc.pose(holder).inverse() * self.doc.pose(of);
        let here = self.solid(holder)?;
        let (tool, sizes) = components::seat_tool(&shape, &here, &at, gap, slit)?;
        let tool = tool.transformed(&self.doc.pose(holder));
        let removed = self.carve(target, &tool)?;
        self.keep_shape(target, &before, CutShape::Seat { of: Box::new(shape), at: to_transform(&at), slit, from: Some(component), loose: false }, Kind::Pocket, a.fit, gap, a.by)?;
        let sizes: serde_json::Map<String, Value> = sizes.into_iter().map(|(k, v)| (k.to_string(), json!(round(v)))).collect();
        Ok(json!({"component": component, "target": target, "kind": kind, "fit": a.fit.id(), "gap_per_side": round(gap), "sizes_mm": sizes, "removed_mm3": round(removed)}))
    }

    fn add_pulley(&mut self, args: &Value) -> Result<Value> {
        let bore = self.bore(args, "bore", 5.0)?;
        let p = printed::Pulley {
            kind: arg::<String>(args, "kind")?.unwrap_or_else(|| "gt2".into()),
            teeth: arg(args, "teeth")?.unwrap_or(20),
            diameter: arg(args, "diameter")?.unwrap_or(40.0),
            belt: arg(args, "belt_width")?.unwrap_or(6.0),
            flanges: arg(args, "flanges")?.unwrap_or(true),
            bore,
            hub: arg(args, "hub")?.unwrap_or(7.0),
            screw: arg::<String>(args, "screw")?.unwrap_or_else(|| "M3".into()),
            ease: arg(args, "ease")?.unwrap_or(0.1),
        };
        let (solid, runs_at, screw) = printed::pulley(&p)?;
        let name = if p.kind == "gt2" { format!("GT2 pulley {}T", p.teeth) } else { "Belt pulley".to_string() };
        let screw: Vec<Bought> = screw.into_iter().collect();
        let mut out = self.add_held(solid, &name, "add_pulley", Some(bore), &screw, args)?;
        out["pitch_diameter"] = json!(round(runs_at));
        Ok(out)
    }

    fn add_beam(&mut self, args: &Value) -> Result<Value> {
        let section = arg::<String>(args, "section")?.unwrap_or_else(|| "i".into());
        let length: f64 = arg(args, "length")?.unwrap_or(150.0);
        let shape = structure::beam(&section, arg(args, "height")?.unwrap_or(20.0), arg(args, "width")?.unwrap_or(15.0), arg(args, "wall")?.unwrap_or(3.0), length)?;
        let at = DVec3::from_array(arg::<[f64; 3]>(args, "position")?.unwrap_or_default());
        let material = materials::require(arg::<String>(args, "material")?.as_deref().unwrap_or("pla").trim())?;
        let force_n: f64 = arg(args, "load")?.unwrap_or(20.0);
        let load = match arg::<String>(args, "support")?.as_deref().unwrap_or("both_ends") {
            "both_ends" => LoadCase::SimplySupported { force_n, along: Axis::X, load_dir: Axis::Z },
            "one_end" => LoadCase::Cantilever { force_n, along: Axis::X, load_dir: Axis::Z, fixed_end: FixedEnd::Min },
            other => return Err(bad(format!("`{other}` is not a way to hold a beam; use both_ends or one_end"))),
        };
        let pose = structure::lying(length);
        let solid = crate::shape::build(&shape, &Fill::Solid, self.fonts.as_ref())?.transformed(&pose);
        let cut = materials::section_properties(&solid, Axis::X, 0.0)?;
        let report = materials::analyse(&solid, material, &PrintSettings::solid(), &load, None)?;
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let name = arg::<String>(args, "name")?.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Beam".into());
        let id = self.doc.add(shape, Fill::Solid, to_transform(&(DMat4::from_translation(at) * pose)));
        if let Some(part) = self.doc.part_mut(id) {
            part.name = name;
            part.material = Some(material.id.clone());
            if let Some(c) = color {
                part.color = c;
            }
        }
        // Bending is a straight-line law, so the load that uses up the
        // margin follows from the one that was checked.
        let safe = report.safety_factor.is_finite() && force_n > 0.0;
        Ok(json!({
            "id": id, "parts": [{"id": id}],
            "area_mm2": round(cut.area), "ixx_mm4": round(cut.ixx), "iyy_mm4": round(cut.iyy),
            "weight_kg_per_m": (cut.area * material.density_g_cm3).round() / 1000.0,
            "load_n": force_n, "deflection_mm": round(report.deflection_mm), "stress_mpa": round(report.max_stress_mpa),
            "safety_factor": safe.then(|| round(report.safety_factor)),
            "carries_n": safe.then(|| round(force_n * report.safety_factor / report.target_safety_factor)),
            "target_safety_factor": report.target_safety_factor, "material": material.name,
            "verdict": match report.verdict { Verdict::Ok => "ok", Verdict::Marginal => "marginal", Verdict::Fails => "fails" },
            "assumptions": report.assumptions,
        }))
    }

    fn add_gusset(&mut self, args: &Value) -> Result<Value> {
        let v = |name: &str, usual: [f64; 3]| -> Result<DVec3> { Ok(DVec3::from_array(arg(args, name)?.unwrap_or(usual))) };
        let g = structure::Gusset {
            first: v("first", [10.0, 0.0, 0.0])?,
            first_way: v("first_way", [0.0, 0.0, 1.0])?,
            second: v("second", [0.0, 0.0, 10.0])?,
            second_way: v("second_way", [1.0, 0.0, 0.0])?,
            length: arg(args, "length")?.unwrap_or(20.0),
            height: arg(args, "height")?.unwrap_or(20.0),
            thickness: arg(args, "thickness")?.unwrap_or(3.0),
            count: arg(args, "count")?.unwrap_or(1),
            spacing: arg(args, "spacing")?.unwrap_or(20.0),
            curved: match arg::<String>(args, "kind")?.as_deref().unwrap_or("straight") {
                "straight" => false,
                "curved" => true,
                other => return Err(bad(format!("`{other}` is not a kind of gusset; use straight or curved"))),
            },
        };
        let Some(body) = arg::<Id>(args, "body")? else {
            let solid = structure::gusset(&g, 0.0)?;
            let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
            let (lo, hi) = solid.bounds();
            let middle = DVec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, lo.z);
            let id = self.add_fixed(&solid.translated(-middle), middle.to_array(), Some("Gusset".into()), color);
            return Ok(json!({"id": id, "parts": [{"id": id}]}));
        };
        let part = self.part(body)?;
        if matches!(part.shape, Shape::Device(_)) {
            return Err(bad("a gusset is joined to a part you print, and this one is bought"));
        }
        let pose = self.doc.pose(part);
        let before = self.placed(body)?;
        // A little into both faces, so that the two become one body.
        let after = before.boolean(&structure::gusset(&g, 0.2)?, BoolOp::Add)?;
        if after.pieces().len() > before.pieces().len() {
            return Err(bad("the gussets do not touch the part all the way; check the two faces, or make them smaller"));
        }
        if after.volume() - before.volume() < 1e-3 {
            return Err(bad("the gussets lie inside the part and change nothing"));
        }
        let local = after.transformed(&pose.inverse());
        if let Some(part) = self.doc.part_mut(body) {
            part.become_solid(&local);
        }
        Ok(json!({"body": body, "added_mm3": round(after.volume() - before.volume())}))
    }

    /// Note what is bought and goes into which part, and say all of it.
    pub(super) fn put_in(&mut self, list: &[(Id, Bought)]) -> Value {
        let mut all = Vec::new();
        for (id, b) in list {
            bought::add(&mut all, &[*b]);
            if let Some(part) = self.doc.part_mut(*id) {
                bought::add(&mut part.needs, &[*b]);
            }
        }
        all.iter().map(Bought::json).collect()
    }

    /// What has to be bought for these parts, alike ones counted.
    pub(super) fn to_buy(&self, given: &[Id]) -> Vec<Value> {
        let mut rows: Vec<(String, String, String, Vec<Id>)> = Vec::new();
        // What goes into printed parts: how many, and what it is.
        let mut inside: Vec<(String, u32, Bought)> = Vec::new();
        for part in self.doc.parts.iter().filter(|p| given.contains(&p.id)) {
            for b in &part.bought() {
                let key = b.key();
                match inside.iter_mut().find(|r| r.0 == key) {
                    Some(r) => r.1 += b.count,
                    None => inside.push((key, b.count, *b)),
                }
            }
            if !part.shape.is_bought() || crate::plugs::shown(&part.shape).is_some() {
                continue;
            }
            let key = match &part.shape {
                Shape::Device(key) => key.clone(),
                // Alike springs count together, however far they are pushed.
                Shape::Spring(s) => serde_json::to_string(&SpringSpec { shown_length: 0.0, travel: 0.0, moved: 0.0, ..s.clone() }).unwrap_or_default(),
                _ => continue,
            };
            if let Some(c) = crate::cables::Cable::from_id(&key) {
                let key = c.kind().id();
                match rows.iter_mut().find(|r| r.0 == key) {
                    Some(row) => row.3.push(part.id),
                    None => rows.push((key, format!("cable, {} mm thick", round(c.diameter)), format!("{}", round(c.to_buy())), vec![part.id])),
                }
                continue;
            }
            // Belts too, wherever they run.
            let belt = Strand::from_id(&key);
            let key = belt.as_ref().map_or(key, |b| Strand { wheels: Vec::new(), moved: 0.0, ..b.clone() }.id());
            if let Some(row) = rows.iter_mut().find(|r| r.0 == key) {
                row.3.push(part.id);
                continue;
            }
            if let Some(b) = belt {
                let size = if matches!(b.kind(), Ok(Run::Chain(_))) { format!("{}", round(b.length)) } else { format!("{} × {}", round(b.length), round(b.width)) };
                rows.push((key, b.to_buy(), size, vec![part.id]));
                continue;
            }
            if let Shape::Spring(s) = &part.shape {
                rows.push((key, format!("{} spring, {}", s.kind.name(), s.metal), s.size_text(), vec![part.id]));
                continue;
            }
            let (name, size) = match components::resolve(&key) {
                Some((c, length)) => (c.label(length), c.size_text()),
                None => match crate::devices::find(&key) {
                    Some(d) => (d.name.clone(), format!("{} × {}", round(d.board.width), round(d.board.depth))),
                    None => (part.name.clone(), String::new()),
                },
            };
            rows.push((key, name, size, vec![part.id]));
        }
        for (key, _, b) in inside.iter().filter(|i| !rows.iter().any(|r| r.0 == i.0)).collect::<Vec<_>>() {
            let (name, size) = components::resolve(key).map_or_else(|| (b.what(), b.size()), |(c, length)| (c.label(length), c.size_text()));
            rows.push((key.clone(), name, size, Vec::new()));
        }
        rows.into_iter().map(|(key, name, size, ids)| {
                let more = inside.iter().find(|i| i.0 == key);
                let mut row = json!({"component": key, "name": name, "size": size, "count": ids.len() as u32 + more.map_or(0, |m| m.1), "ids": ids});
                if let Some((_, _, b)) = more {
                    row["goes_into"] = self.doc.parts.iter().filter(|p| given.contains(&p.id) && p.bought().iter().any(|n| n.key() == key)).map(|p| p.id).collect();
                    row["item"] = json!({"kind": b.kind.id(), "diameter": b.diameter, "length": b.length});
                }
                // A spring has no id: it is all in its sizes.
                if let Ok(spring) = serde_json::from_str::<Value>(&key) {
                    row["spring"] = spring;
                    row["component"] = Value::Null;
                }
                row
            }).collect()
    }
}
