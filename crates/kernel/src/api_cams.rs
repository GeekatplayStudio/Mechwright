//! The part of the command API for cams made from the motion they give.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, need, round, schema};
use crate::Result;
use crate::cams::{self, Rides, Wanted};

/// Fixed values of the inputs of this tool, separated by spaces.
pub(super) fn choices(tool: &str, field: &str) -> &'static str {
    match (tool, field) {
        ("add_curve_cam", "between") => "stop through straight",
        ("add_curve_cam", "follower") => "roller flat",
        ("add_cam_follower", "follower") => "flat roller",
        _ => "",
    }
}

pub(super) fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "add_curve_cam",
        description: "Add a cam whose outline is worked out from the motion you want, with the follower that rides on it: say how high the follower stands at a few angles of the cam. Comes with a hinge on the shaft and a slider for the follower, linked as the outline moves it. The outline is checked by riding round it; a curve that is too sharp is refused, with the base radius that would do.",
        input_schema: schema(&[
            ("points", "points", "The motion over one turn, as [[angle of the cam in degrees, height of the follower in mm], ...]. The same height twice makes it wait. The lowest height is at `base_radius`.", true),
            ("between", "string", "How it gets from one point to the next: stop (default) comes to rest at each, through passes smoothly, straight moves evenly.", false),
            ("base_radius", "number", "From the shaft to the edge where the follower is lowest, mm. Default 20.", false),
            ("follower", "string", "roller (default): a wheel on a pin, which also follows hollow outlines. flat: a flat face, for outlines without hollows.", false),
            ("roller", "number", "Diameter of the roller, mm. Default 10.", false),
            ("thickness", "number", "Thickness of the cam, mm. Default 6.", false),
            ("bore", "number", "Shaft hole diameter, mm. Default 5; 0 for none.", false),
            ("length", "number", "Length of the follower, mm. Default 40.", false),
            ("clearance", "number", "Room round the pin of the roller, mm per side. Default 0.2.", false),
            ("assembled", "boolean", "true (default): put together, with its joints. false: the parts beside each other, as they print.", false),
            ("position", "vec3", "Where the middle of the shaft goes, [x, y, z] in mm. Default [0, 0, 0].", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]),
        read_only: false,
    }]
}

/// The cam that these inputs ask for.
pub fn curve_cam(args: &Value) -> Result<Wanted> {
    let mm = |name: &str, usual: f64| arg::<f64>(args, name).map(|v| v.unwrap_or(usual));
    let rides = match arg::<String>(args, "follower")?.as_deref() {
        None | Some("roller") => Rides::Roller(mm("roller", 10.0)?),
        Some("flat") => Rides::Flat,
        Some(s) => return Err(bad(format!("`{s}` is not a follower; use roller or flat"))),
    };
    Ok(Wanted {
        points: need(args, "points")?,
        between: arg(args, "between")?.unwrap_or_else(|| "stop".into()),
        base_radius: mm("base_radius", 20.0)?,
        rides,
        thickness: mm("thickness", 6.0)?,
        bore: mm("bore", 5.0)?,
        length: mm("length", 40.0)?,
        clearance: mm("clearance", 0.2)?,
    })
}

impl Session {
    pub(super) fn dispatch_cams(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        (tool == "add_curve_cam").then(|| {
            let wanted = curve_cam(args)?;
            let (pieces, cam) = if arg(args, "assembled")?.unwrap_or(true) { cams::build(&wanted)? } else { cams::laid_out(&wanted)? };
            let mut out = self.add_pieces(pieces, args)?;
            out["lift_mm"] = json!(round(cam.lift));
            out["cam_diameter_mm"] = json!(round(2.0 * cam.widest));
            match wanted.rides {
                Rides::Flat => out["face_mm"] = json!(round(cam.face)),
                Rides::Roller(_) => {
                    out["steepest_push_deg"] = json!(round(cam.push_deg));
                    out["steepest_at"] = json!(round(cam.push_at));
                    if cam.push_deg > cams::STEEP_DEG {
                        let gentle = cams::gentle_base(&wanted)?;
                        out["gentle_base_radius_mm"] = json!(gentle);
                        out["note"] = json!(format!("At {} degrees the cam pushes the roller {} degrees to the side; over 30 the follower can jam in its guide.{}", round(cam.push_at), round(cam.push_deg), gentle.map_or(String::new(), |b| format!(" A base radius of {b} mm keeps it under that."))));
                    }
                }
            }
            Ok(out)
        })
    }
}
