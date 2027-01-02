//! The third part of the command API: electronics openings, bars along a
//! path, board outlines, cutting a part in two, wall checks, the anchor
//! escapement and drawing sheets.

use std::path::PathBuf;

use glam::{DMat4, DVec3};
use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, parse_color, r3, round, schema};
use crate::clash::in_parallel;
use crate::mesh::{BoolOp, Solid};
use crate::scene::{Id, JointKind, Link};
use crate::shape::{Fill, Shape, Transform};
use crate::profile::Profile;
use crate::{Result, extras, linkage, surfaces, sweep};

const OPENING: [Field; 3] = [
    ("body", "integer", "Part to cut the opening into.", true),
    ("position", "vec3", "Middle of the opening, [x, y, z] in mm, in the wall it goes through.", true),
    ("direction", "vec3", "The way through the wall, as a vector. Default [0, 1, 0]. The opening stands upright for a side wall.", false),
];

fn opening(own: &[Field]) -> Value {
    let mut all = OPENING.to_vec();
    all.extend_from_slice(own);
    schema(&all)
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("add_path_bar", "Add a bar that follows a path: a pipe, a handle, a rail, a frame, a seal. The path goes through points, or round a drawn outline. The bar is round, rectangular or oval, or has the outline of a drawn part for its cross-section. With `cut_from` it is cut out of that part instead, leaving a channel or a groove.", schema(&[
            ("points", "points3", "The path, [[x, y, z], ...] in mm, at least two points. Needed without `follow`.", false),
            ("follow", "integer", "A drawn part whose outline, or whose line when it is a wall, is the path, at its underside. Used instead of `points`.", false),
            ("raise", "number", "With `follow`: how far above the underside of that part the path lies, mm. Default 0.", false),
            ("section", "string", "Form of the bar. Default round, or outline when `outline` is given.", false),
            ("diameter", "number", "Diameter of a round bar or channel, mm.", false),
            ("width", "number", "Width of a rectangular or oval bar, mm, to the sides of the path.", false),
            ("height", "number", "Height of a rectangular or oval bar, mm.", false),
            ("corner", "number", "Rounding of the edges of a rectangular bar, mm. Default 0.", false),
            ("outline", "integer", "A drawn part whose outline is the cross-section. Looking along the path, its X goes to the right and its Y up; its middle lies on the path.", false),
            ("turn", "number", "Turn the cross-section about the path, degrees, counter-clockwise as you look along it. Default 0.", false),
            ("bend", "number", "Radius of the bends at the corners of the path, mm, to the middle of the bar. Default 0: sharp corners, or round joints for a round bar.", false),
            ("closed", "boolean", "Go on from the last point to the first, as a ring. With `follow` that is as the outline is. Default false.", false),
            ("cut_from", "integer", "Part to cut the channel out of. Left out, the bar is added as a part.", false),
            ("name", "string", "Name shown in the parts list.", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]), false),
        t("cut_connector", "Cut an opening for a connector through a wall of a part: usb-c, micro-usb, mini-usb, usb-a, hdmi, mini-hdmi, micro-hdmi, rj45, sd, micro-sd, audio-3.5 or barrel-5.5.", opening(&[
            ("kind", "string", "Which connector.", true),
            ("clearance", "number", "Space left around the plug, mm per side. Default 0.3.", false),
            ("depth", "number", "How far the cut reaches along `direction`, centred on `position`, mm. Default 20.", false),
        ]), false),
        t("cut_fan_mount", "Cut the air opening and four screw holes for a fan through a wall of a part. Sizes 25, 30, 40, 50, 60, 80, 92, 120 and 140 mm.", opening(&[
            ("size", "number", "Fan frame size, mm.", true),
            ("grille", "boolean", "Leave rings and spokes in the opening as a finger guard. Default false.", false),
            ("depth", "number", "How far the cut reaches along `direction`, centred on `position`, mm. Default 20.", false),
        ]), false),
        t("import_board_outline", "Bring in the outline of a circuit board from a KiCad .kicad_pcb file (its Edge.Cuts layer) as a flat plate, to build an enclosure around. Cut-outs and drilled outlines inside the board become holes.", schema(&[
            ("path", "string", "Absolute path of the .kicad_pcb file.", true),
            ("thickness", "number", "Board thickness, mm. Default 1.6.", false),
            ("position", "vec3", "Where the middle of the board's underside goes. Default [0, 0, 0].", false),
        ]), false),
        t("add_box_with_lid", "Add a printable box and a lid that fits it: an open box, and a lid with a rim that drops inside the walls. The lid lies beside the box as it prints, rim up. The box stays a plain box whose sizes can be changed.", schema(&[
            ("width", "number", "Outside width of the box, mm.", true),
            ("depth", "number", "Outside depth, mm.", true),
            ("height", "number", "Outside height of the box without the lid, mm.", true),
            ("wall", "number", "Thickness of the walls, the floor and the lid, mm. Default 2.", false),
            ("clearance", "number", "Space between the lid's rim and the walls, mm per side. Default 0.2.", false),
            ("rim", "number", "How far the rim of the lid reaches into the box, mm. Default 4.", false),
            ("assembled", "boolean", "true: put the lid on the box. false (default): lay it beside the box as it prints.", false),
            ("position", "vec3", "Where the middle of the box's underside goes. Default [0, 0, 0].", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]), false),
        t("add_escapement", "Add an anchor escapement, as in a clock: an escape wheel and the anchor that lets it on by one tooth per swing. Each on its own hinge; the anchor rocks as the wheel turns.", schema(&[
            ("teeth", "integer", "Teeth on the escape wheel, 8-60. Default 30.", false),
            ("diameter", "number", "Outside diameter of the wheel, mm.", true),
            ("thickness", "number", "Thickness, mm. Default 4.", false),
            ("bore", "number", "Shaft hole diameter, mm. Default 3; 0 for none.", false),
            ("position", "vec3", "Where the wheel's centre goes. Default [0, 0, 0].", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]), false),
        t("add_four_bar", "Add a four-bar linkage lying flat: a ground bar, a crank that turns all the way round, a coupler and a rocker, with pin holes at the pivots. Turning the crank's joint moves the other bars as the real linkage would. With the ground bar the shortest, the second bar goes all the way round too. Where bars would run through a pivot, a frame holds them from below and from above. A point on the coupler draws a curve: give `point_along` and `point_out` for a hole there, and its `path` comes back. Lengths are between pin centres.", schema(&[
            ("crank", "number", "Length of the crank, the bar that is driven, mm. The shortest bar, unless the ground is.", true),
            ("coupler", "number", "Length of the bar joining crank and rocker, mm.", true),
            ("rocker", "number", "Length of the bar that swings, mm.", true),
            ("ground", "number", "Distance between the two fixed pivots, mm.", true),
            ("width", "number", "Width of the bars, mm. Default 8.", false),
            ("thickness", "number", "Thickness of the bars, mm. Default 4.", false),
            ("pin_diameter", "number", "Diameter of the pins or bolts at the pivots, mm. Holes are 0.4 mm larger. Default 3.", false),
            ("pen", "boolean", "Make a hole in the coupler for a pen or for what is to be moved. Default: only when its place is given.", false),
            ("point_along", "number", "That hole: how far along the coupler from the crank's pin, mm. May lie beyond its ends. Default: the middle.", false),
            ("point_out", "number", "How far beside the line between the pins, to the left seen from the crank, mm. Default: half the coupler.", false),
            ("position", "vec3", "Where the crank's pivot goes. Default [0, 0, 0].", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]), false),
        t("add_crank_slider", "Add a crank and slider lying flat: a crank, a connecting rod and a block that slides between two rails of a base, as in an engine or a pump. Turning the crank's joint moves the block to and fro by twice the crank length.", schema(&[
            ("crank", "number", "Length of the crank between pin centres, mm. The block travels twice this.", true),
            ("rod", "number", "Length of the connecting rod between pin centres, mm.", true),
            ("width", "number", "Width of the bars and the block, mm. Default 8.", false),
            ("thickness", "number", "Thickness of the bars, mm. Default 4.", false),
            ("pin_diameter", "number", "Diameter of the pins or bolts at the pivots, mm. Holes are 0.4 mm larger. Default 3.", false),
            ("position", "vec3", "Where the crank's pivot goes. Default [0, 0, 0].", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]), false),
        t("add_cam_follower", "Add a follower that rides on a cam, with a flat face or with a roller on a pin: a bar on a slider, linked to the cam's joint so that it moves in and out exactly as the cam's outline pushes it. Works for any part on a hinge, not only those from `add_cam`.", schema(&[
            ("cam", "integer", "The cam: a part with a hinge joint.", true),
            ("direction", "vec3", "The way the follower slides, away from the shaft. Default [1, 0, 0].", false),
            ("follower", "string", "flat (default): a flat face. roller: a wheel on a pin, which rubs less and also goes into hollows.", false),
            ("width", "number", "Width of the flat face, mm. Default 6.", false),
            ("roller", "number", "Diameter of the roller, mm. Default 10.", false),
            ("clearance", "number", "Room round the pin of the roller, mm a side. Default 0.2.", false),
            ("length", "number", "Length of the follower, mm. Default 30.", false),
            ("name", "string", "Name shown in the parts list.", false),
            ("color", "string", "Display colour as #rrggbb.", false),
        ]), false),
        t("cut_plane", "Cut a part in two along a flat plane, to print a tall or overhanging part as pieces. Both pieces stay where they are; the second is a new part.", schema(&[
            ("part", "integer", "Part to cut.", true),
            ("normal", "vec3", "Direction the plane faces. Default [0, 0, 1], a level cut.", false),
            ("offset", "number", "Where the plane is along `normal`, mm from the origin: for a level cut, its height.", true),
        ]), false),
        t("check_thin_walls", "Find walls too thin to print well: for each part the thinnest wall, where it is, and the surface area whose wall is under the limit. Changes nothing.", schema(&[
            ("ids", "ids", "Parts to check. Default: every visible part except stand-in boards.", false),
            ("min_wall", "number", "Thinnest wall that is fine, mm. Default 0.8 (two lines of a 0.4 nozzle).", false),
        ]), true),
        t("drawing_sheet", "Write a drawing of the model as an SVG sheet (A4 landscape): front, top and right views with hidden edges dashed, a pictorial view, the overall sizes and a title block, at a standard scale. For up to four parts also where their steps and holes are, and a list of the holes, round stubs and roundings with diameter and depth; the answer has the same list. Opens in a browser or Inkscape and prints to scale.", schema(&[
            ("path", "string", "Absolute path ending in .svg.", true),
            ("title", "string", "Title for the title block. Default: the name of the first part.", false),
            ("note", "string", "A second line for the title block: material, author, revision.", false),
            ("ids", "ids", "Parts to draw. Default: every visible part except stand-in boards.", false),
            ("only_overall", "boolean", "true: only the overall sizes, no holes and steps. Default false.", false),
            ("language", "string", "Language of the sheet: en (default) or ru.", false),
        ]), true),
    ]
}

impl Session {
    pub(super) fn printable(&self, args: &Value) -> Result<Vec<Id>> {
        Ok(match arg::<Vec<Id>>(args, "ids")? {
            Some(ids) => ids,
            None => self.doc.parts.iter().filter(|p| p.visible && p.shape.is_printed()).map(|p| p.id).collect(),
        })
    }

    pub(super) fn placed(&self, id: Id) -> Result<Solid> {
        let part = self.part(id)?;
        Ok(self.solid(part)?.transformed(&self.doc.pose(part)))
    }

    /// Take `tool` (in world position) out of a part. Returns the volume removed.
    pub(super) fn carve(&mut self, body: Id, tool: &Solid) -> Result<f64> {
        let pose = self.doc.pose(self.part(body)?);
        let before = self.placed(body)?;
        let after = before.boolean(tool, BoolOp::Subtract)?;
        let removed = before.volume() - after.volume();
        if removed < 1e-6 {
            return Err(bad("the cut does not touch the part; check `position` and `direction`"));
        }
        let local = after.transformed(&pose.inverse());
        if let Some(part) = self.doc.part_mut(body) {
            part.become_solid(&local);
        }
        Ok(removed)
    }

    pub(super) fn add_fixed(&mut self, solid: &Solid, pos: [f64; 3], name: Option<String>, color: Option<[u8; 3]>) -> Id {
        let id = self.doc.add(Shape::Fixed(solid.mesh().into()), Fill::Solid, Transform::at(pos));
        if let Some(part) = self.doc.part_mut(id) {
            if let Some(n) = name {
                part.name = n;
            }
            if let Some(c) = color {
                part.color = c;
            }
        }
        id
    }

    /// Tools defined in this file; `None` when the name is not one of them.
    pub(super) fn dispatch_extra(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "add_path_bar" => self.add_path_bar(args),
            "cut_connector" => self.cut_opening(args, false),
            "cut_fan_mount" => self.cut_opening(args, true),
            "import_board_outline" => self.import_board_outline(args),
            "add_box_with_lid" => self.add_box_with_lid(args),
            "add_escapement" => self.add_escapement(args),
            "add_four_bar" => (|| {
                let coupler: f64 = need(args, "coupler")?;
                let (along, out) = (arg::<f64>(args, "point_along")?, arg::<f64>(args, "point_out")?);
                let pen = arg::<bool>(args, "pen")?.unwrap_or(along.is_some() || out.is_some());
                let made = linkage::four_bar(&linkage::Bars {
                    crank: need(args, "crank")?,
                    coupler,
                    rocker: need(args, "rocker")?,
                    ground: need(args, "ground")?,
                    width: arg(args, "width")?.unwrap_or(8.0),
                    thickness: arg(args, "thickness")?.unwrap_or(4.0),
                    pin: arg(args, "pin_diameter")?.unwrap_or(3.0),
                    pen: pen.then(|| [along.unwrap_or(coupler / 2.0), out.unwrap_or(coupler / 2.0)]),
                })?;
                let at: [f64; 3] = arg(args, "position")?.unwrap_or_default();
                let mut out = self.add_pieces(made.pieces, args)?;
                out["rocker_swing_deg"] = json!(round(made.rocker_swing));
                out["framed"] = json!(made.framed);
                if !made.path.is_empty() {
                    let size = |k: usize| made.path.iter().map(|p| p[k]).fold(f64::MIN, f64::max) - made.path.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
                    out["path_size_mm"] = json!([round(size(0)), round(size(1))]);
                    // Every five degrees says enough.
                    out["path"] = json!(made.path.iter().step_by(5).map(|p| [round(at[0] + p[0]), round(at[1] + p[1])]).collect::<Vec<_>>());
                }
                Ok(out)
            })(),
            "add_crank_slider" => (|| {
                let crank: f64 = need(args, "crank")?;
                let pieces = linkage::crank_slider(crank, need(args, "rod")?, arg(args, "width")?.unwrap_or(8.0), arg(args, "thickness")?.unwrap_or(4.0), arg(args, "pin_diameter")?.unwrap_or(3.0))?;
                let mut out = self.add_pieces(pieces, args)?;
                out["stroke_mm"] = json!(round(2.0 * crank));
                Ok(out)
            })(),
            "add_cam_follower" => self.add_cam_follower(args),
            "cut_plane" => self.cut_plane(args),
            "check_thin_walls" => self.check_thin_walls(args),
            "drawing_sheet" => self.drawing_sheet(args),
            _ => return None,
        })
    }

    fn add_path_bar(&mut self, args: &Value) -> Result<Value> {
        let drawn = |name: &str| -> Result<Option<sweep::Drawn>> {
            let Some(id) = arg::<Id>(args, name)? else { return Ok(None) };
            let part = self.part(id)?;
            let plain = part.form.is_plain().then(|| sweep::drawn(&part.shape, self.doc.pose(part))).flatten();
            plain.map(Some).ok_or_else(|| bad(format!("`{name}` is a part that was drawn and pulled up, and is not scaled or bent")))
        };
        let bend = arg::<f64>(args, "bend")?.unwrap_or(0.0);
        let path = match drawn("follow")? {
            Some(d) => d.path(arg::<f64>(args, "raise")?.unwrap_or(0.0))?,
            None => {
                let points: Vec<[f64; 3]> = need(args, "points")?;
                sweep::Path { points: points.iter().map(|p| DVec3::from_array(*p)).collect(), closed: arg(args, "closed")?.unwrap_or(false) }
            }
        };
        let outline = drawn("outline")?;
        let section = arg::<String>(args, "section")?.unwrap_or_else(|| if outline.is_some() { "outline" } else { "round" }.into());
        let size = |name: &str| -> Result<f64> { crate::positive(name, need(args, name)?) };
        let profile = match section.as_str() {
            "round" => Profile::circle(size("diameter")? / 2.0),
            "rectangle" => Profile::Rect { w: size("width")?, h: size("height")?, radius: arg::<f64>(args, "corner")?.unwrap_or(0.0) },
            "oval" => Profile::Ellipse { rx: size("width")? / 2.0, ry: size("height")? / 2.0 },
            "outline" => outline.ok_or_else(|| bad("`outline` is missing: the drawn part that is the cross-section"))?.profile,
            _ => return Err(bad("`section` is round, rectangle, oval or outline")),
        };
        // Sharp corners of a round bar are closed with balls.
        let (bar, length) = if section == "round" && bend <= 0.0 && !path.closed && path.points.len() < 32 {
            (extras::sweep(&path.points, size("diameter")?)?, path.length())
        } else {
            let path = path.bent(bend)?;
            (sweep::along(&sweep::middled(&profile, arg::<f64>(args, "turn")?.unwrap_or(0.0))?, &path)?, path.length())
        };
        if let Some(body) = arg::<Id>(args, "cut_from")? {
            let removed = self.carve(body, &bar)?;
            return Ok(json!({"body": body, "length": round(length), "removed_mm3": round(removed)}));
        }
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let id = self.add_fixed(&bar, [0.0; 3], Some(arg::<String>(args, "name")?.unwrap_or_else(|| "Path bar".into())), color);
        Ok(json!({"parts": [{"id": id}], "id": id, "length": round(length)}))
    }

    fn cut_opening(&mut self, args: &Value, fan: bool) -> Result<Value> {
        let body: Id = need(args, "body")?;
        let position = DVec3::from_array(need(args, "position")?);
        let direction = DVec3::from_array(arg(args, "direction")?.unwrap_or([0.0, 1.0, 0.0]));
        let depth = arg::<f64>(args, "depth")?.unwrap_or(20.0);
        let (tool, what) = if fan {
            let size: f64 = need(args, "size")?;
            (extras::fan_cutter(size, depth, position, direction, arg(args, "grille")?.unwrap_or(false))?, json!({"fan": size}))
        } else {
            let kind: String = need(args, "kind")?;
            let clearance = arg::<f64>(args, "clearance")?.unwrap_or(0.3);
            if !(0.0..=3.0).contains(&clearance) {
                return Err(bad("`clearance` is 0 to 3 mm"));
            }
            let (lo, hi) = extras::connector_cutter(&kind, clearance, 1.0, DVec3::ZERO, DVec3::Z)?.bounds();
            (extras::connector_cutter(&kind, clearance, depth, position, direction)?, json!({"connector": kind, "opening_mm": [round(hi.x - lo.x), round(hi.y - lo.y)]}))
        };
        let removed = self.carve(body, &tool)?;
        let mut out = json!({"body": body, "removed_mm3": round(removed)});
        if let (Some(o), Some(w)) = (out.as_object_mut(), what.as_object()) {
            o.extend(w.clone());
        }
        Ok(out)
    }

    fn import_board_outline(&mut self, args: &Value) -> Result<Value> {
        let path: PathBuf = need::<String>(args, "path")?.into();
        let text = std::fs::read_to_string(&path).map_err(|e| bad(format!("cannot read {}: {e}", path.display())))?;
        let board = extras::board_outline(&text, arg::<f64>(args, "thickness")?.unwrap_or(1.6))?;
        let name = path.file_stem().map_or_else(|| "Board".to_string(), |s| s.to_string_lossy().into_owned());
        let id = self.add_fixed(&board.solid, arg(args, "position")?.unwrap_or_default(), Some(name), Some([0x1f, 0x7a, 0x4d]));
        Ok(json!({"parts": [{"id": id}], "id": id, "size_mm": [round(board.size[0]), round(board.size[1])], "holes": board.holes, "centre_in_file": [round(board.centre[0]), round(-board.centre[1])]}))
    }

    fn add_box_with_lid(&mut self, args: &Value) -> Result<Value> {
        let (w, d, h): (f64, f64, f64) = (need(args, "width")?, need(args, "depth")?, need(args, "height")?);
        let wall = arg::<f64>(args, "wall")?.unwrap_or(2.0);
        let gap = arg::<f64>(args, "clearance")?.unwrap_or(0.2);
        let rim = arg::<f64>(args, "rim")?.unwrap_or(4.0);
        if !(wall.is_finite() && wall >= 0.4) {
            return Err(bad("`wall` is at least 0.4 mm"));
        }
        if !(0.0..=2.0).contains(&gap) {
            return Err(bad("`clearance` is 0 to 2 mm"));
        }
        // What the rim has to fit into. A hair is given, so that sizes in
        // tenths are not refused for the way they are stored.
        let hair = 1e-6;
        let (iw, id) = (w - 2.0 * wall - 2.0 * gap, d - 2.0 * wall - 2.0 * gap);
        if !(iw >= 2.0 - hair && id >= 2.0 - hair) {
            return Err(bad("the walls leave no room inside: make the box wider or `wall` thinner"));
        }
        if !(h.is_finite() && h >= wall + 1.0) {
            return Err(bad("the box is lower than its floor: make `height` larger or `wall` thinner"));
        }
        if !(rim.is_finite() && rim >= 0.5 && rim <= h - wall + hair) {
            return Err(bad("`rim` is at least 0.5 mm and no more than the box is deep inside"));
        }
        let shape = Shape::Box { size: [w, d, h] };
        let fill = Fill::Shell { wall, open_top: true, infill: 0.0 };
        crate::shape::build(&shape, &fill, self.fonts.as_ref())?;
        // The lid as it prints: its outer face down, the rim standing on it.
        let block = |x: f64, y: f64, z: f64| crate::shape::build(&Shape::Box { size: [x, y, z] }, &Fill::Solid, self.fonts.as_ref());
        let mut ring = block(iw, id, rim + 0.05)?;
        // A rim as thick as the wall, but never so thick that it closes up.
        let thick = wall.min(2.0);
        if iw - 2.0 * thick >= 2.0 && id - 2.0 * thick >= 2.0 {
            ring = ring.boolean(&block(iw - 2.0 * thick, id - 2.0 * thick, rim + 1.0)?, BoolOp::Subtract)?;
        }
        let lid = block(w, d, wall)?.boolean(&ring.translated(DVec3::new(0.0, 0.0, wall - 0.05)), BoolOp::Add)?;
        let at = DVec3::from_array(arg::<[f64; 3]>(args, "position")?.unwrap_or_default());
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let base = self.doc.add(shape, fill, Transform::at(at.to_array()));
        if let Some(part) = self.doc.part_mut(base) {
            part.name = "Box".into();
            if let Some(c) = color {
                part.color = c;
            }
        }
        let top = self.add_fixed(&lid, [0.0; 3], Some("Lid".into()), color);
        let assembled = arg::<bool>(args, "assembled")?.unwrap_or(false);
        if let Some(part) = self.doc.part_mut(top) {
            // On the box turned over, the rim inside the walls.
            let on = Transform { pos: (at + DVec3::new(0.0, 0.0, h + wall)).to_array(), rot_deg: [180.0, 0.0, 0.0] };
            let beside = Transform::at((at + DVec3::new(w + 10.0, 0.0, 0.0)).to_array());
            let (now, other) = if assembled { (on, beside) } else { (beside, on) };
            part.transform = now;
            part.set_home(other, assembled);
        }
        if let Some(part) = self.doc.part_mut(base) {
            part.set_home(part.transform, assembled);
        }
        self.doc.group_parts(&[base, top], "Box");
        Ok(json!({
            "parts": [{"id": base, "name": "Box"}, {"id": top, "name": "Lid"}],
            "inside_mm": [round(w - 2.0 * wall), round(d - 2.0 * wall), round(h - wall)],
            "outside_mm": [round(w), round(d), round(h + wall)],
        }))
    }

    fn add_escapement(&mut self, args: &Value) -> Result<Value> {
        let teeth = arg::<u32>(args, "teeth")?.unwrap_or(30);
        let (pieces, sway) = extras::escapement(teeth, need(args, "diameter")?, arg(args, "thickness")?.unwrap_or(4.0), arg(args, "bore")?.unwrap_or(3.0))?;
        let mut out = self.add_pieces(pieces, args)?;
        // The anchor does not turn with the wheel: it rocks once per tooth.
        if let Some(link) = self.doc.links.last_mut() {
            link.ratio = 0.0;
            link.swing = sway;
            link.cycles = f64::from(teeth);
        }
        out["anchor_swing_deg"] = json!(round(sway));
        Ok(out)
    }

    fn add_cam_follower(&mut self, args: &Value) -> Result<Value> {
        let cam: Id = need(args, "cam")?;
        let part = self.part(cam)?.clone();
        let Some(joint) = self.doc.joints_of(cam).find(|j| j.kind == JointKind::Hinge).cloned() else {
            return Err(bad("the cam needs a hinge joint to turn on: add one with `add_joint`"));
        };
        // The cam as it stands with its own joints at zero.
        let rest = self.doc.motion_of(cam).inverse() * self.doc.pose(&part);
        let mesh = self.solid(&part)?.transformed(&rest).mesh();
        let direction = DVec3::from_array(arg(args, "direction")?.unwrap_or([1.0, 0.0, 0.0]));
        let touch = match arg::<String>(args, "follower")?.as_deref() {
            None | Some("flat") => linkage::Touch::Face(arg(args, "width")?.unwrap_or(6.0)),
            Some("roller") => linkage::Touch::Roller(arg(args, "roller")?.unwrap_or(10.0), arg(args, "clearance")?.unwrap_or(0.2)),
            Some(s) => return Err(bad(format!("`{s}` is not a follower; use flat or roller"))),
        };
        let made = linkage::cam_follower(&mesh, DVec3::from_array(joint.origin), DVec3::from_array(joint.axis), direction, touch, arg(args, "length")?.unwrap_or(30.0))?;
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let id = self.add_fixed(&made.solid, [0.0; 3], Some(arg::<String>(args, "name")?.unwrap_or_else(|| "Follower".into())), color);
        let slider = self.doc.add_joint(id, JointKind::Slider, joint.origin, made.direction.to_array());
        let mut link = Link::plain(joint.id, slider, 0.0);
        link.curve = made.curve.iter().map(|v| (v * 1e4).round() / 1e4).collect();
        self.doc.links.push(link);
        let mut out = json!({"parts": [{"id": id}], "id": id, "joint": slider, "lift_mm": round(made.lift)});
        if let Some((roller, at)) = &made.roller {
            let wheel = self.add_fixed(roller, [0.0; 3], Some("Roller".into()), color);
            out["roller_joint"] = json!(self.doc.add_joint(wheel, JointKind::Hinge, at.to_array(), joint.axis));
            if let Some(part) = self.doc.part_mut(wheel) {
                part.parent = Some(id);
            }
            out["parts"] = json!([{"id": id}, {"id": wheel}]);
        }
        if let Some([push, back]) = made.push_deg {
            out["steepest_push_deg"] = json!(round(push));
            out["steepest_push_backward_deg"] = json!(round(back));
            if push > crate::cams::STEEP_DEG && back <= crate::cams::STEEP_DEG {
                out["note"] = json!(format!("Turn this cam backward, to negative angles: forward it pushes the roller {} degrees to the side and can jam, backward at most {}.", round(push), round(back)));
            } else if push > crate::cams::STEEP_DEG {
                out["note"] = json!(format!("The cam pushes the roller {} degrees to the side; over 30 the follower can jam in its guide. A larger cam with the same lift is gentler.", round(push)));
            }
        }
        self.doc.drive(joint.id, joint.value);
        Ok(out)
    }

    fn cut_plane(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "part")?;
        let normal = DVec3::from_array(arg(args, "normal")?.unwrap_or([0.0, 0.0, 1.0])).try_normalize().ok_or_else(|| bad("`normal` has no length"))?;
        let offset: f64 = need(args, "offset")?;
        let source = self.part(id)?.clone();
        let whole = self.solid(&source)?.mesh();
        let pose = self.doc.pose(&source);
        let (front, behind) = self.placed(id)?.split(normal, offset);
        let (Some(front), Some(behind)) = (front, behind) else {
            return Err(bad("the plane does not pass through the part"));
        };
        let back = pose.inverse();
        let (a, b) = (front.transformed(&back), behind.transformed(&back));
        let [of_a, of_b] = [&a, &b].map(|piece| surfaces::carry_over(&source.surfaces, &whole, &piece.mesh(), &DMat4::IDENTITY));
        if let Some(part) = self.doc.part_mut(id) {
            part.become_solid(&b);
            part.surfaces = of_b;
        }
        // Half of it is another part now, which its copies would not get.
        self.doc.let_go(&[id]);
        let new = self.doc.add(Shape::from_solid(&a), Fill::Solid, source.transform);
        let jointed = self.doc.joints.iter().any(|j| j.part == id);
        if let Some(part) = self.doc.part_mut(new) {
            part.name = format!("{} (cut)", source.name);
            part.color = source.color;
            part.material = source.material.clone();
            part.surfaces = of_a;
            // A part on a joint takes its cut-off piece along.
            part.parent = if jointed { Some(id) } else { source.parent };
            part.group = source.group;
        }
        Ok(json!({"parts": [{"id": id, "volume": round(behind.volume())}, {"id": new, "volume": round(front.volume())}], "kept": id, "new": new}))
    }

    fn check_thin_walls(&mut self, args: &Value) -> Result<Value> {
        let limit = arg::<f64>(args, "min_wall")?.unwrap_or(0.8);
        if !(0.05..=20.0).contains(&limit) {
            return Err(bad("`min_wall` is 0.05 to 20 mm"));
        }
        let (mut parts, mut spots, mut thin) = (Vec::new(), Vec::new(), 0);
        let ids = self.printable(args)?;
        // The corners of a mesh are rounded: a wall of just the limit is none.
        let found = in_parallel(ids.len(), |i| self.placed(ids[i]).map(|s| extras::walls(&s, limit - 1e-3)));
        let mut skins = 0.0;
        for (id, found) in ids.into_iter().zip(found) {
            let found = found?;
            skins += found.skins;
            if found.thin_area > 0.0 {
                thin += 1;
                parts.push(json!({"id": id, "name": self.part(id)?.name, "thinnest_mm": round(found.thinnest), "at": r3(found.at), "thin_area_mm2": round(found.thin_area)}));
                spots.extend(found.spots.iter().take(40).map(|s| r3(*s)));
            }
        }
        Ok(json!({"min_wall": limit, "thin_parts": thin, "parts": parts, "spots": spots, "leftover_skins_mm2": round(skins)}))
    }

    fn drawing_sheet(&mut self, args: &Value) -> Result<Value> {
        let path: PathBuf = need::<String>(args, "path")?.into();
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
            return Err(bad("`path` must end in .svg"));
        }
        let ids = self.printable(args)?;
        let solids = ids.iter().map(|id| self.placed(*id)).collect::<Result<Vec<_>>>()?;
        let title = match arg::<String>(args, "title")? {
            Some(t) => t,
            None => ids.first().and_then(|id| self.doc.part(*id)).map_or_else(|| "Drawing".to_string(), |p| p.name.clone()),
        };
        let russian = match arg::<String>(args, "language")?.as_deref() {
            None | Some("en") => false,
            Some("ru") => true,
            Some(s) => return Err(bad(format!("`{s}` is not a language of the sheet; use en or ru"))),
        };
        let options = crate::drawing::Options { russian, plain: arg::<bool>(args, "only_overall")?.unwrap_or(false) };
        let sheet = crate::drawing::sheet(&solids, &title, &arg::<String>(args, "note")?.unwrap_or_default(), options)?;
        crate::licence::write(&path, sheet.svg.as_bytes())?;
        Ok(json!({"path": path, "scale": sheet.scale, "parts": ids.len(), "bytes": sheet.svg.len(), "round_features": sheet.list, "left_out": sheet.left_out}))
    }
}
