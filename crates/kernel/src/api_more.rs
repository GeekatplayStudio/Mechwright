//! The second half of the command API: mesh import, print checks,
//! clearances, mechanisms, springs, parts lists and animations. Kept apart
//! from `api.rs` only to keep both files readable; the tools are listed
//! and called the same way.

use std::path::PathBuf;

use glam::DVec3;
use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, parse_color, r3, round, schema};
use crate::mesh::{BoolOp, Solid};
use crate::scene::{Id, JointKind, Link};
use crate::shape::{Fill, Shape, Transform};
use crate::{KernelError, Result, TriMesh, export, mechanisms};

const AT: [Field; 2] = [
    ("position", "vec3", "Where the mechanism goes, [x, y, z] in mm. Default [0, 0, 0].", false),
    ("color", "string", "Display colour as #rrggbb.", false),
];

fn placed(own: &[Field]) -> Value {
    let mut all = own.to_vec();
    all.extend_from_slice(&AT);
    schema(&all)
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("import_mesh", "Bring in a model made elsewhere as parts, in millimetres, where the file puts them: a mesh (.stl, .obj or .3mf, also Bambu Studio and Orca projects) or the solids of a CAD program (.step, .stp; any unit, assemblies with names and colours). A file with several objects gives one part each; those of a STEP file are put in one group. The round and free faces of a STEP file become triangles within 0.02 mm of them. Meshes that are not closed solids are mended first: doubled points merged, faces turned the same way, holes closed with flat patches. `faces_lost` counts faces of a STEP part that could not be read and were closed flat.", schema(&[
            ("path", "string", "Absolute path of the file.", true),
            ("repair", "boolean", "Mend meshes that are not closed solids. Default true. With false such meshes are refused.", false),
            ("scale", "number", "Multiply every size by this, for meshes not in millimetres (25.4 for inches). A STEP file says its unit itself. Default 1.", false),
        ]), false),
        t("check_overhangs", "What a slicer would warn about when the model is printed as it stands, Z up: places that start in mid-air (\"floating cantilever\"), and the area of overhangs steeper than the limit. A start that rests on another part is named as such; `hangs_mm` is how far it reaches up before it joins the rest of its part, and bumps that join within two layers are only counted (`shallow_bumps`). Changes nothing.", schema(&[
            ("ids", "ids", "Parts to check. Default: every visible part except stand-in boards.", false),
            ("limit", "number", "Steepest overhang that prints without supports, degrees from the vertical. Default 45.", false),
            ("plate", "number", "Height of the build plate, mm. Default: the lowest point of the parts checked.", false),
        ]), true),
        t("check_clearance", "For a model printed in one go with moving parts: every pair of parts closer together than the printer can keep apart, so that they would fuse. Changes nothing.", schema(&[
            ("nozzle", "number", "Nozzle diameter, mm. Default 0.4.", false),
            ("min_gap", "number", "Smallest gap that stays open, mm. Default: 0.75 of the nozzle.", false),
            ("ids", "ids", "Parts to check. Default: every visible part except stand-ins that are not printed.", false),
        ]), true),
        t("cut_with_clearance", "Cut pockets for other parts into a body, with space left around them so the printed parts fit: the body loses the shape of each tool part made larger by `clearance` all round. The body becomes a plain mesh.", schema(&[
            ("body", "integer", "Part to cut into.", true),
            ("tools", "ids", "Parts whose shapes are cut out.", true),
            ("clearance", "number", "Space left around each tool part, mm per side. See fit_clearance. Default 0.2.", false),
            ("keep_tools", "boolean", "Keep the tool parts in the project. Default true.", false),
        ]), false),
        t("snap_parts", "Move one part against another: onto its top, under it, or against one of its sides, with a set gap between them, and centred on it in the other two directions.", schema(&[
            ("part", "integer", "Part that moves.", true),
            ("to", "integer", "Part it is placed against.", true),
            ("side", "string", "Side of `to` the part goes on: top, bottom, left (-X), right (+X), front (-Y) or back (+Y).", true),
            ("gap", "number", "Space between the two, mm. Default 0. Negative sinks one into the other.", false),
            ("center", "boolean", "Centre the part on `to` in the other two directions. Default true.", false),
        ]), false),
        t("set_visibility", "Hide or show parts. Hidden parts are left out of exports, pictures and checks.", schema(&[
            ("ids", "ids", "Parts to hide or show. With `isolate`, the parts to keep visible.", false),
            ("visible", "boolean", "true shows the parts, false hides them. Default false.", false),
            ("isolate", "boolean", "Hide every part except `ids`.", false),
            ("show_all", "boolean", "Show every part.", false),
        ]), false),
        t("parts_list", "A parts list for printing or for a shop listing: each part's size, volume, material, colour, estimated filament weight and length, and totals per colour and for the whole model. With what it costs: plastic, electricity and what is bought. Weights assume the given walls and infill; they are estimates.", schema(&[
            ("infill", "number", "Percent of the inside filled. Default 15.", false),
            ("wall", "number", "Total thickness of the outer walls, mm. Default 0.8.", false),
            ("flow", "number", "Plastic laid down per second, mm3. Default 10. Used for the time estimate.", false),
            ("material", "string", "Material of the parts that have none of their own. Default: the one set for the printer.", false),
            super::analysis::PRICES,
        ]), true),
        t("export_by_colour", "For printers with one nozzle: write one STL per colour into a folder, all in the same position so they line up in the slicer, with a text file listing which colour is which and between which heights each colour is used.", schema(&[
            ("folder", "string", "Absolute path of the folder to write. It is created if missing.", true),
        ]), false),
        t("animate", "Record a GIF or MP4 of the model: a turntable all the way round, or one joint moving through a range with everything linked to it following. Changes nothing.", schema(&[
            ("path", "string", "Absolute path ending in .gif, or in .mp4 when ffmpeg is installed.", true),
            ("joint", "integer", "Joint to move. Left out, the model turns on a turntable instead.", false),
            ("from", "number", "Joint value in the first frame, degrees or mm. Default 0.", false),
            ("to", "number", "Joint value in the last frame. Default 360.", false),
            ("there_and_back", "boolean", "For a joint recording: come back to the first position, so that it goes on without a jump. Default false.", false),
            ("frames", "integer", "Number of pictures, 2-120. Default 36.", false),
            ("frame_ms", "integer", "Time each picture is shown, ms. Default 80.", false),
            ("elevation", "number", "Height of the eye, degrees. Default 30.", false),
            ("azimuth", "number", "For a joint recording: turn around the vertical axis, degrees. Default -60.", false),
            ("explode", "number", "Push the parts apart from the middle by this factor (0.5 moves each half its distance further out). Default 0.", false),
            ("width", "integer", "Pixels, 64-640. Default 400.", false),
            ("height", "integer", "Pixels, 64-640. Default 300.", false),
        ]), true),
        t("add_cam", "Add a plate cam: `eccentric` (a round disc off its centre), `harmonic` (smooth rise and fall) or `snail` (slow rise, sudden drop). A follower riding on it moves between `base_radius` and `base_radius + lift` from the shaft. Comes with a hinge on its shaft.", placed(&[
            ("kind", "string", "eccentric, harmonic or snail. Default harmonic.", false),
            ("base_radius", "number", "Smallest distance from the shaft to the edge, mm.", true),
            ("lift", "number", "How far the follower is moved, mm.", true),
            ("lobes", "integer", "Rises per turn, for harmonic and snail. Default 1.", false),
            ("thickness", "number", "Thickness, mm. Default 6.", false),
            ("bore", "number", "Shaft hole diameter, mm. Default 5; 0 for none.", false),
        ]), false),
        t("add_ratchet", "Add a ratchet wheel with its pawl, each on its own hinge. The wheel turns freely anticlockwise seen from above; the pawl stops it turning back. The pawl is linked to the wheel: it climbs each tooth and falls in behind it.", placed(&[
            ("teeth", "integer", "Number of teeth, 6-120.", true),
            ("diameter", "number", "Outside diameter of the wheel, mm.", true),
            ("tooth_depth", "number", "Depth of the teeth, mm. Default: 0.3 of the tooth spacing.", false),
            ("thickness", "number", "Thickness, mm. Default 6.", false),
            ("bore", "number", "Shaft hole diameter, mm. Default 5.", false),
        ]), false),
        t("add_geneva", "Add a Geneva drive: each full turn of the driver moves the wheel on by one slot and then holds it still. Two parts, each on its own hinge.", placed(&[
            ("slots", "integer", "Slots in the wheel, 3-12: the wheel takes this many turns of the driver to go round once.", true),
            ("crank_radius", "number", "Distance from the driver's shaft to its pin, mm.", true),
            ("pin_diameter", "number", "Diameter of the pin, mm. Default: a fifth of the crank radius.", false),
            ("thickness", "number", "Thickness of each layer, mm. Default 5.", false),
            ("bore", "number", "Shaft hole diameter, mm. Default 3.", false),
            ("clearance", "number", "Space between the moving surfaces, mm. Default 0.2.", false),
        ]), false),
        t("add_pin_hinge", "Add a pin hinge that prints in one go, lying flat: two leaves with interleaved knuckles around a pin that is part of the first leaf. The second leaf gets a hinge joint.", placed(&[
            ("length", "number", "Length along the pin, mm.", true),
            ("leaf_width", "number", "Width of each leaf, mm. Default 15.", false),
            ("thickness", "number", "Thickness of the leaves, mm. Default 3.", false),
            ("knuckles", "integer", "Number of knuckles, odd, 3-21. Default 5.", false),
            ("pin_diameter", "number", "Diameter of the pin, mm. Default 3.", false),
            ("clearance", "number", "Space between the moving surfaces, mm. Default 0.3.", false),
        ]), false),
        t("add_dovetail", "Add a sliding dovetail: a rail with the tail on it and the block that slides along it, standing on end so both print without supports. The block gets a slider joint.", placed(&[
            ("length", "number", "Length of the slide, mm.", true),
            ("width", "number", "Width of the tail at its widest, mm. Default 12.", false),
            ("depth", "number", "Depth of the tail, mm. Default 5.", false),
            ("angle", "number", "Angle of the tail's sides, degrees. Default 60.", false),
            ("clearance", "number", "Space between the sliding surfaces, mm. Default 0.2.", false),
        ]), false),
        t("add_boss", "Add a round post with a hole for a screw: sized for a brass heat-set insert, for a screw that cuts its own thread, or for a screw that passes through.", placed(&[
            ("size", "string", "Metric thread, such as M3.", true),
            ("kind", "string", "heat_set (default), self_tap or through.", false),
            ("height", "number", "Height of the post, mm. Default: the hole's depth plus 2.", false),
            ("wall", "number", "Wall around the hole, mm. Default 1.6.", false),
        ]), false),
        t("add_planetary_gears", "Add a planetary gear set, meshed and linked: a sun gear, planets around it and a ring gear outside, with the planets' carrier held still. Turning the sun turns the ring the other way, slower by ring teeth over sun teeth. The ring has sun + 2 x planet teeth.", placed(&[
            ("module", "number", "Tooth size: pitch diameter in mm divided by tooth count.", true),
            ("sun_teeth", "integer", "Teeth on the sun gear.", true),
            ("planet_teeth", "integer", "Teeth on each planet.", true),
            ("planets", "integer", "Number of planets, 2-8. Default 3. Sun + ring teeth must divide by it.", false),
            ("thickness", "number", "Thickness, mm. Default 8.", false),
            ("bore", "number", "Shaft hole diameter, mm. Default 3.", false),
            ("rim", "number", "Material outside the ring's teeth, mm. Default 4.", false),
            ("backlash", "number", "Play between meshing teeth, mm. Default 0.1. For a set printed already together give `fit` print_in_place instead.", false),
        ]), false),
        t("spring_info", "Work out a printed or metal spring: its stiffness, the load and stress at a given movement, and how far it can move before the material gives. `coil` is round wire pushed or pulled, `spiral` a flat strip wound in a plane and twisted, `leaf` a flat strip held at one end and pushed at the other. Printed plastic also creeps under steady load: keep well below the limit.", schema(&[
            ("kind", "string", "coil, spiral or leaf.", true),
            ("material", "string", "Material id from list_materials, for stiffness and strength.", false),
            ("modulus", "number", "Instead of `material`: Young's modulus, MPa.", false),
            ("strength", "number", "Instead of `material`: tensile strength, MPa.", false),
            ("thickness", "number", "Wire diameter (coil) or strip thickness (spiral, leaf), mm.", true),
            ("width", "number", "Strip width, mm (spiral, leaf).", false),
            ("length", "number", "Working length of the strip, mm (spiral: unrolled; leaf: from the clamp to the load).", false),
            ("coil_diameter", "number", "Mean diameter of the coil, mm (coil).", false),
            ("turns", "number", "Active turns (coil).", false),
            ("movement", "number", "How far it is moved: mm for coil and leaf, degrees for a spiral. Default 1.", false),
        ]), true),
    ]
}

/// Push meshes apart from their common middle.
pub(super) fn explode(meshes: &mut [(TriMesh, [u8; 3])], factor: f64) {
    if factor == 0.0 || meshes.len() < 2 {
        return;
    }
    let middles: Vec<DVec3> = meshes
        .iter()
        .map(|(m, _)| {
            let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
            for p in &m.positions {
                lo = lo.min(DVec3::from_array(*p));
                hi = hi.max(DVec3::from_array(*p));
            }
            (lo + hi) / 2.0
        })
        .collect();
    let centre = middles.iter().copied().sum::<DVec3>() / middles.len() as f64;
    for ((mesh, _), middle) in meshes.iter_mut().zip(middles) {
        let shift = (middle - centre) * factor;
        for p in &mut mesh.positions {
            *p = (DVec3::from_array(*p) + shift).to_array();
        }
    }
}

/// Painted surfaces in their own colours, for a picture: a mesh for each
/// colour of a part. `finishes` has one for every mesh.
pub(super) fn in_colours(meshes: Vec<(TriMesh, [u8; 3])>, finishes: &[export::Finish]) -> Vec<(TriMesh, [u8; 3])> {
    meshes.into_iter().zip(finishes).flat_map(|((mesh, color), finish)| {
        let Some(paint) = &finish.painted else { return vec![(mesh, color)] };
        let of = |n: usize| TriMesh { positions: mesh.positions.clone(), tris: mesh.tris.iter().zip(&paint.of).filter(|t| *t.1 == n).map(|t| *t.0).collect() };
        std::iter::once(color).chain(paint.with.iter().map(|f| f.color)).enumerate().map(|(n, c)| (of(n), c)).filter(|m| !m.0.tris.is_empty()).collect()
    }).collect()
}

/// Write the pictures as an MP4 with ffmpeg, which must be installed and
/// on the PATH. The pictures go to it as raw pixels; nothing else is read.
fn video_file(path: &std::path::Path, pictures: &[Vec<u8>], width: u32, height: u32, frame_ms: u32) -> Result<u64> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    // Video sizes must be even.
    let (w, h) = (width & !1, height & !1);
    let rate = format!("{:.3}", 1000.0 / f64::from(frame_ms));
    let size = format!("{width}x{height}");
    let crop = format!("crop={w}:{h}:0:0");
    let mut command = Command::new("ffmpeg");
    // No console window flashing up beside the app.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let mut child = command
        .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &size, "-r", &rate, "-i", "-", "-vf", &crop, "-pix_fmt", "yuv420p", "-movflags", "+faststart"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| bad("an MP4 needs ffmpeg, which was not found on this computer; install it, or record a .gif instead"))?;
    if let Some(mut pipe) = child.stdin.take() {
        for p in pictures {
            if pipe.write_all(p).is_err() {
                break;
            }
        }
    }
    let done = child.wait_with_output().map_err(|e| bad(format!("ffmpeg did not finish: {e}")))?;
    if !done.status.success() {
        let _ = std::fs::remove_file(path);
        return Err(bad("ffmpeg could not write the video; check that the folder can be written to"));
    }
    Ok(std::fs::metadata(path).map(|m| m.len()).unwrap_or(0))
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

impl Session {
    fn printable_ids(&self, args: &Value) -> Result<Vec<Id>> {
        Ok(match arg::<Vec<Id>>(args, "ids")? {
            Some(ids) => ids,
            None => self.doc.parts.iter().filter(|p| p.visible && p.shape.is_printed()).map(|p| p.id).collect(),
        })
    }

    fn world(&self, id: Id) -> Result<Solid> {
        let part = self.part(id)?;
        Ok(self.solid(part)?.transformed(&self.doc.pose(part)))
    }

    /// Add the pieces of a mechanism with their joints and links.
    pub(super) fn add_pieces(&mut self, pieces: Vec<mechanisms::Piece>, args: &Value) -> Result<Value> {
        let at = DVec3::from_array(arg::<[f64; 3]>(args, "position")?.unwrap_or_default());
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let (mut parts, mut joints) = (Vec::new(), Vec::new());
        let mut ids: Vec<(Id, Option<usize>)> = Vec::new();
        let mut driver: Option<Id> = None;
        for piece in pieces {
            let pos = (at + DVec3::from_array(piece.pos)).to_array();
            let id = self.doc.add(Shape::Fixed(piece.solid.mesh().into()), Fill::Solid, Transform { pos, rot_deg: [0.0, 0.0, piece.turn_deg] });
            if let Some(part) = self.doc.part_mut(id) {
                part.name = piece.name.clone();
                if let Some(c) = color {
                    part.color = c;
                }
            }
            let mut entry = json!({"id": id, "name": piece.name});
            if let Some((origin, axis, slides)) = piece.joint {
                let kind = if slides { JointKind::Slider } else { JointKind::Hinge };
                let joint = self.doc.add_joint(id, kind, (at + DVec3::from_array(origin)).to_array(), axis);
                entry["joint"] = json!(joint);
                joints.push(joint);
                match (driver, piece.ratio) {
                    (Some(lead), Some(ratio)) => {
                        let mut link = Link::plain(lead, joint, ratio);
                        if piece.curve.is_empty() {
                            entry["turns_per_turn_of_first"] = json!(round(ratio));
                        } else {
                            link.curve = piece.curve.iter().map(|v| (v * 1e4).round() / 1e4).collect();
                            entry["follows_first"] = json!(true);
                        }
                        self.doc.links.push(link);
                    }
                    (None, _) => driver = Some(joint),
                    _ => {}
                }
            }
            ids.push((id, piece.parent));
            parts.push(entry);
        }
        // A piece carried by another follows that one's joint.
        for (id, parent) in &ids {
            if let (Some(up), Some(part)) = (parent.and_then(|i| ids.get(i)).map(|p| p.0), self.doc.part_mut(*id)) {
                part.parent = Some(up);
            }
        }
        Ok(json!({"parts": parts, "joints": joints}))
    }

    /// The parts as they are drawn: meshes in world position with colours.
    pub(super) fn drawn(&self, explode_by: f64) -> Vec<(TriMesh, [u8; 3])> {
        let (mut out, finishes): (Vec<_>, Vec<_>) = self.doc.parts.iter().filter(|p| p.visible).filter_map(|p| {
            let (solid, pose) = (self.solid(p).ok()?, self.doc.pose(p));
            let mesh = solid.transformed(&pose).mesh();
            let finish = p.finish_on(&mesh, &pose);
            Some(((mesh, p.color), finish))
        }).unzip();
        explode(&mut out, explode_by);
        in_colours(out, &finishes)
    }

    /// Tools defined in this file; `None` when the name is not one of them.
    pub(super) fn dispatch_more(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "import_mesh" => self.import_mesh(args),
            "check_overhangs" => self.check_overhangs(args),
            "check_clearance" => self.check_clearance(args),
            "cut_with_clearance" => self.cut_with_clearance(args),
            "snap_parts" => self.snap_parts(args),
            "set_visibility" => (|| {
                let ids: Vec<Id> = arg(args, "ids")?.unwrap_or_default();
                for id in &ids {
                    self.part(*id)?;
                }
                let show_all = arg::<bool>(args, "show_all")?.unwrap_or(false);
                let isolate = arg::<bool>(args, "isolate")?.unwrap_or(false);
                let visible = arg::<bool>(args, "visible")?.unwrap_or(false);
                if !show_all && ids.is_empty() {
                    return Err(bad("give `ids`, or `show_all`"));
                }
                for p in &mut self.doc.parts {
                    if show_all {
                        p.visible = true;
                    } else if isolate {
                        p.visible = ids.contains(&p.id);
                    } else if ids.contains(&p.id) {
                        p.visible = visible;
                    }
                }
                let hidden: Vec<Id> = self.doc.parts.iter().filter(|p| !p.visible).map(|p| p.id).collect();
                Ok(json!({"visible": self.doc.parts.len() - hidden.len(), "hidden": hidden}))
            })(),
            "parts_list" => self.parts_list(args).and_then(|list| self.with_prices(list, args)),
            "export_by_colour" => self.export_by_colour(args),
            "animate" => self.animate(args),
            "add_cam" => (|| {
                let kind = arg::<String>(args, "kind")?.unwrap_or_else(|| "harmonic".into());
                let solid = mechanisms::cam(&kind, need(args, "base_radius")?, need(args, "lift")?, arg(args, "lobes")?.unwrap_or(1), arg(args, "thickness")?.unwrap_or(6.0), arg(args, "bore")?.unwrap_or(5.0))?;
                let piece = mechanisms::Piece { name: "Cam".into(), solid, pos: [0.0; 3], turn_deg: 0.0, joint: Some(([0.0; 3], [0.0, 0.0, 1.0], false)), ratio: None, curve: Vec::new(), parent: None };
                self.add_pieces(vec![piece], args)
            })(),
            "add_ratchet" => (|| {
                let pieces = mechanisms::ratchet(need(args, "teeth")?, need(args, "diameter")?, arg(args, "tooth_depth")?, arg(args, "thickness")?.unwrap_or(6.0), arg(args, "bore")?.unwrap_or(5.0))?;
                self.add_pieces(pieces, args)
            })(),
            "add_geneva" => (|| {
                let crank: f64 = need(args, "crank_radius")?;
                let pieces = mechanisms::geneva(need(args, "slots")?, crank, arg(args, "pin_diameter")?.unwrap_or(crank / 5.0), arg(args, "thickness")?.unwrap_or(5.0), arg(args, "bore")?.unwrap_or(3.0), arg(args, "clearance")?.unwrap_or(0.2))?;
                self.add_pieces(pieces, args)
            })(),
            "add_pin_hinge" => (|| {
                let pieces = mechanisms::pin_hinge(need(args, "length")?, arg(args, "leaf_width")?.unwrap_or(15.0), arg(args, "thickness")?.unwrap_or(3.0), arg(args, "knuckles")?.unwrap_or(5), arg(args, "pin_diameter")?.unwrap_or(3.0), arg(args, "clearance")?.unwrap_or(0.3))?;
                self.add_pieces(pieces, args)
            })(),
            "add_dovetail" => (|| {
                let pieces = mechanisms::dovetail(need(args, "length")?, arg(args, "width")?.unwrap_or(12.0), arg(args, "depth")?.unwrap_or(5.0), arg(args, "angle")?.unwrap_or(60.0), arg(args, "clearance")?.unwrap_or(0.2))?;
                self.add_pieces(pieces, args)
            })(),
            "add_boss" => (|| {
                let size = crate::fasteners::MetricSize::parse(&need::<String>(args, "size")?)?;
                let info = crate::fasteners::info(size);
                let kind = arg::<String>(args, "kind")?.unwrap_or_else(|| "heat_set".into());
                let (hole, depth) = match kind.as_str() {
                    "heat_set" => match (info.heat_set_hole, info.heat_set_depth) {
                        (Some(h), Some(d)) => (h, d),
                        _ => return Err(bad(format!("no typical heat-set insert size is stored for {}; use M2 to M6", info.name))),
                    },
                    "self_tap" => (info.tap_drill, info.diameter * 3.0),
                    "through" => (info.clearance_normal, f64::INFINITY),
                    other => return Err(bad(format!("`{other}` is not a kind of boss; use heat_set, self_tap or through"))),
                };
                let height = arg::<f64>(args, "height")?.unwrap_or(if depth.is_finite() { depth + 2.0 } else { 10.0 });
                let wall = arg::<f64>(args, "wall")?.unwrap_or(1.6);
                let solid = mechanisms::boss(hole + 2.0 * wall, height, hole, depth)?;
                let piece = mechanisms::Piece { name: format!("{} boss", info.name), solid, pos: [0.0; 3], turn_deg: 0.0, joint: None, ratio: None, curve: Vec::new(), parent: None };
                let mut out = self.add_pieces(vec![piece], args)?;
                out["hole_diameter"] = json!(hole);
                out["hole_depth"] = json!(depth.min(height));
                out["outer_diameter"] = json!(round(hole + 2.0 * wall));
                Ok(out)
            })(),
            "add_planetary_gears" => (|| {
                let (sun, planet): (u32, u32) = (need(args, "sun_teeth")?, need(args, "planet_teeth")?);
                let (pieces, gears) = mechanisms::planetary(need(args, "module")?, sun, planet, arg(args, "planets")?.unwrap_or(3), arg(args, "thickness")?.unwrap_or(8.0), arg(args, "bore")?.unwrap_or(3.0), arg(args, "rim")?.unwrap_or(4.0), arg(args, "backlash")?.unwrap_or(0.1))?;
                let mut out = self.add_pieces(pieces, args)?;
                // They stay gears, so that they can be changed and matched.
                let ids: Vec<Id> = out["parts"].as_array().into_iter().flatten().filter_map(|p| p["id"].as_u64()).collect();
                for (id, gear) in ids.into_iter().zip(gears) {
                    if let Some(part) = self.doc.part_mut(id) {
                        part.shape = Shape::Gear(gear);
                    }
                }
                // The ring is turned by a planet, not by the sun: said so,
                // the two are known to be a pair.
                let joints: Vec<Id> = out["joints"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
                if let [_, first, .., last] = joints[..] {
                    if let Some(l) = self.doc.links.iter_mut().find(|l| l.driven == last) {
                        (l.driver, l.ratio) = (first, f64::from(planet) / f64::from(sun + 2 * planet));
                    }
                }
                let ring = sun + 2 * planet;
                out["ring_teeth"] = json!(ring);
                out["ring_turns_per_sun_turn"] = json!(round(-f64::from(sun) / f64::from(ring)));
                out["with_ring_held_carrier_turns_per_sun_turn"] = json!(round(f64::from(sun) / f64::from(sun + ring)));
                Ok(out)
            })(),
            "spring_info" => (|| {
                let kind: String = need(args, "kind")?;
                let material = arg::<String>(args, "material")?.map(|id| crate::materials::require(id.trim())).transpose()?;
                let modulus = arg::<f64>(args, "modulus")?.or(material.map(|m| m.tensile_modulus_mpa)).ok_or_else(|| bad("give a `material`, or `modulus` and `strength`"))?;
                let strength = arg::<f64>(args, "strength")?.or(material.map(|m| m.tensile_strength_mpa)).ok_or_else(|| bad("give a `material`, or `modulus` and `strength`"))?;
                let n = |name: &str| arg::<f64>(args, name).map(|v| v.unwrap_or(0.0));
                let movement = arg::<f64>(args, "movement")?.unwrap_or(1.0);
                let a = crate::springs::spring(&kind, modulus, strength, need(args, "thickness")?, n("width")?, n("length")?, n("coil_diameter")?, n("turns")?, movement)?;
                let (rate_unit, load_unit, move_unit) = if kind == "spiral" { ("N·mm per degree", "N·mm", "degrees") } else { ("N per mm", "N", "mm") };
                let safety = if a.stress > 0.0 { strength * if kind == "coil" { 0.58 } else { 1.0 } / a.stress } else { f64::INFINITY };
                Ok(json!({
                    "kind": kind, "rate": round(a.rate), "rate_unit": rate_unit,
                    "movement": movement, "movement_unit": move_unit,
                    "load": round(a.load), "load_unit": load_unit,
                    "stress_mpa": round(a.stress),
                    "safety_factor": if safety.is_finite() { json!(round(safety)) } else { Value::Null },
                    "movement_at_limit": round(a.movement_at_yield),
                    "verdict": if safety < 1.0 { "It breaks or bends for good before it gets this far." } else if safety < 2.0 { "It works, with little in reserve; printed plastic will slowly lose force." } else { "It works with a comfortable reserve." },
                    "note": "Beam and spring formulas for an even material. Printed parts are weaker across their layers: print the spring so its layers run along the strip.",
                }))
            })(),
            _ => return None,
        })
    }

    fn import_mesh(&mut self, args: &Value) -> Result<Value> {
        let path: PathBuf = need::<String>(args, "path")?.into();
        let mend = arg::<bool>(args, "repair")?.unwrap_or(true);
        let scale = arg::<f64>(args, "scale")?.unwrap_or(1.0);
        if !(scale.is_finite() && scale > 0.0) {
            return Err(bad("`scale` must be greater than 0"));
        }
        let (mut added, mut skipped, mut ids) = (Vec::new(), Vec::new(), Vec::new());
        let found = crate::import::read(&path)?;
        let tidied = super::in_parallel(found.len(), |i| {
            let mut mesh = found[i].mesh.clone();
            if scale != 1.0 {
                for p in &mut mesh.positions {
                    *p = p.map(|c| c * scale);
                }
            }
            let tidy = mesh.welded(Solid::PRINT_TOLERANCE).without_films().separated();
            let Err(e) = Solid::from_mesh(&tidy) else { return Ok((tidy, false)) };
            if !mend {
                return Err(e.to_string());
            }
            let tidy = crate::import::repair(&mesh);
            Solid::from_mesh(&tidy).map_err(|e| format!("could not be mended into a closed solid: {e}"))?;
            Ok((tidy, true))
        });
        for (body, tidy) in found.into_iter().zip(tidied) {
            let name = body.name;
            let (tidy, mended) = match tidy {
                Ok(t) => t,
                Err(why) => {
                    skipped.push(json!({"name": name, "why": why}));
                    continue;
                }
            };
            let triangles = tidy.tris.len();
            let id = self.doc.add(Shape::Fixed(tidy.into()), Fill::Solid, Transform::default());
            if let Some(part) = self.doc.part_mut(id) {
                part.name = name.clone();
                part.color = body.color.unwrap_or(part.color);
            }
            let mut entry = json!({"id": id, "name": name, "triangles": triangles, "repaired": mended});
            if body.lost > 0 {
                entry["faces_lost"] = json!(body.lost);
            }
            added.push(entry);
            ids.push(id);
        }
        if added.is_empty() {
            let why = skipped.first().and_then(|s| s["why"].as_str()).unwrap_or("it holds no solids").to_string();
            return Err(bad(format!("nothing could be imported from {}: {why}", path.display())));
        }
        let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if ids.len() > 1 && crate::import::is_step(&ending) {
            self.doc.group_parts(&ids, &path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned()));
        }
        Ok(json!({"parts": added, "skipped": skipped}))
    }

    fn check_overhangs(&mut self, args: &Value) -> Result<Value> {
        let ids = self.printable_ids(args)?;
        let limit = arg::<f64>(args, "limit")?.unwrap_or(45.0).clamp(5.0, 89.0);
        let mut solids = Vec::new();
        for id in &ids {
            solids.push((*id, self.world(*id)?));
        }
        if solids.is_empty() {
            return Err(bad("there is nothing to check"));
        }
        let lowest = solids.iter().map(|s| s.1.bounds().0.z).fold(f64::INFINITY, f64::min);
        let plate = arg::<f64>(args, "plate")?.unwrap_or(lowest);
        let (mut reports, mut floating, mut resting, mut bumps) = (Vec::new(), 0usize, 0usize, 0usize);
        // What joins the rest within two layers is laid over the air like
        // any underside: a slicer does not stop at it.
        let shallow = 2.0 * self.printer.layer;
        let looked = super::in_parallel(solids.len(), |i| crate::printcheck::overhangs(&solids[i].1.mesh(), plate, limit, 1e-4));
        for ((id, _), found) in solids.iter().zip(looked) {
            let (mut starts, mut alone) = (Vec::new(), 0usize);
            let kept: Vec<([f64; 3], f64)> = found.starts_in_air.iter().copied().zip(found.hangs.iter().copied()).filter(|s| s.1 > shallow + 1e-6).collect();
            bumps += found.starts_in_air.len() - kept.len();
            for (point, hangs) in &kept {
                let p = DVec3::from_array(*point);
                // Anything of another part just underneath holds it up.
                let under = solids.iter().filter(|o| o.0 != *id).find(|o| {
                    let (lo, hi) = o.1.bounds();
                    p.x >= lo.x - 0.5 && p.x <= hi.x + 0.5 && p.y >= lo.y - 0.5 && p.y <= hi.y + 0.5 && o.1.ray_cast(p + DVec3::Z * 0.05, p - DVec3::Z * 0.6).is_some()
                });
                match under {
                    Some(_) => resting += 1,
                    None => alone += 1,
                }
                let mut entry = json!({"at": r3(*point), "height_above_plate": round(point[2] - plate), "hangs_mm": round(*hangs)});
                if let Some(o) = under {
                    entry["rests_on"] = json!(o.0);
                }
                starts.push(entry);
            }
            floating += alone;
            // The worst first: those with nothing at all under them, and of
            // those the ones that hang down furthest.
            starts.sort_by(|a, b| a.get("rests_on").is_some().cmp(&b.get("rests_on").is_some()).then(b["hangs_mm"].as_f64().unwrap_or(0.0).total_cmp(&a["hangs_mm"].as_f64().unwrap_or(0.0))));
            starts.truncate(8);
            if !kept.is_empty() || found.overhang_area > 0.5 {
                let part = self.part(*id)?;
                reports.push(json!({
                    "id": id, "name": part.name,
                    "starts_in_air": kept.len(),
                    "with_nothing_under": alone,
                    "starts": starts,
                    "overhang_area_mm2": round(found.overhang_area),
                    "on_plate_area_mm2": round(found.on_plate_area),
                }));
            }
        }
        let verdict = if floating > 0 {
            format!("{floating} place(s) start in mid-air: turn supports on in the slicer, turn the model so they rest on the plate, or add a chamfer or a thin sacrificial post under them.")
        } else if resting > 0 {
            format!("Nothing starts in mid-air on its own, but {resting} place(s) rest on another part: printed as they stand they will fuse to it unless the slicer puts a gap or support there.")
        } else if reports.is_empty() {
            "Prints as it stands without supports.".to_string()
        } else {
            "Nothing starts in mid-air; some overhangs are steeper than the limit and may sag without supports.".to_string()
        };
        Ok(json!({"plate": round(plate), "limit_degrees": limit, "floating": floating, "resting_on_other_parts": resting, "shallow_bumps": bumps, "parts": reports, "verdict": verdict}))
    }

    fn check_clearance(&mut self, args: &Value) -> Result<Value> {
        let nozzle = arg::<f64>(args, "nozzle")?.unwrap_or(0.4);
        let limit = arg::<f64>(args, "min_gap")?.unwrap_or(0.75 * nozzle);
        let ids = match arg::<Vec<Id>>(args, "ids")? {
            Some(ids) => ids,
            None => self.doc.parts.iter().filter(|p| p.visible && p.shape.is_printed()).map(|p| p.id).collect(),
        };
        let mut solids = Vec::new();
        for id in &ids {
            solids.push((*id, self.world(*id)?));
        }
        let name = |id: Id| self.doc.part(id).map_or(String::new(), |p| p.name.clone());
        let mut close = Vec::new();
        let mut pairs = 0usize;
        for i in 0..solids.len() {
            let (alo, ahi) = solids[i].1.bounds();
            for j in i + 1..solids.len() {
                let (blo, bhi) = solids[j].1.bounds();
                if (alo - DVec3::splat(limit)).cmpgt(bhi).any() || (blo - DVec3::splat(limit)).cmpgt(ahi).any() {
                    continue;
                }
                pairs += 1;
                let gap = solids[i].1.min_gap(&solids[j].1, limit * 2.0 + 0.01);
                if gap < limit - 1e-9 {
                    close.push(json!({
                        "a": solids[i].0, "a_name": name(solids[i].0), "b": solids[j].0, "b_name": name(solids[j].0),
                        "gap_mm": round(gap),
                        "state": if gap <= 1e-6 { "touching or overlapping" } else { "too close" },
                    }));
                }
            }
        }
        let verdict = if close.is_empty() { format!("Every gap is at least {} mm: the parts stay separate.", round(limit)) } else { format!("{} pair(s) are closer than {} mm and would print as one piece. Parts meant to be joined can be ignored.", close.len(), round(limit)) };
        Ok(json!({"nozzle": nozzle, "min_gap": round(limit), "pairs_checked": pairs, "too_close": close, "verdict": verdict}))
    }

    fn cut_with_clearance(&mut self, args: &Value) -> Result<Value> {
        let body: Id = need(args, "body")?;
        let tools: Vec<Id> = need(args, "tools")?;
        let clearance = arg::<f64>(args, "clearance")?.unwrap_or(0.2);
        if !(0.0..=5.0).contains(&clearance) {
            return Err(bad("`clearance` is 0 to 5 mm"));
        }
        if tools.is_empty() || tools.contains(&body) {
            return Err(bad("give at least one tool part, and not the body itself"));
        }
        let pose = self.doc.pose(self.part(body)?);
        let mut result = self.world(body)?;
        let before = result.volume();
        for id in &tools {
            result = result.boolean(&self.world(*id)?.grown(clearance)?, BoolOp::Subtract)?;
        }
        let removed = before - result.volume();
        let local = result.transformed(&pose.inverse());
        if let Some(part) = self.doc.part_mut(body) {
            part.become_solid(&local);
        }
        if !arg::<bool>(args, "keep_tools")?.unwrap_or(true) {
            self.doc.remove(&tools);
        }
        Ok(json!({"body": body, "clearance": clearance, "removed_mm3": round(removed)}))
    }

    fn snap_parts(&mut self, args: &Value) -> Result<Value> {
        let (part, to): (Id, Id) = (need(args, "part")?, need(args, "to")?);
        if part == to {
            return Err(bad("a part cannot be placed against itself"));
        }
        let gap = arg::<f64>(args, "gap")?.unwrap_or(0.0);
        let (axis, positive) = match need::<String>(args, "side")?.as_str() {
            "top" => (2, true),
            "bottom" => (2, false),
            "right" => (0, true),
            "left" => (0, false),
            "back" => (1, true),
            "front" => (1, false),
            other => return Err(bad(format!("`{other}` is not a side; use top, bottom, left, right, front or back"))),
        };
        let (plo, phi) = self.world(part)?.bounds();
        let (tlo, thi) = self.world(to)?.bounds();
        let mut delta = DVec3::ZERO;
        if arg::<bool>(args, "center")?.unwrap_or(true) {
            delta = (tlo + thi) / 2.0 - (plo + phi) / 2.0;
        }
        delta[axis] = if positive { thi[axis] + gap - plo[axis] } else { tlo[axis] - gap - phi[axis] };
        if let Some(p) = self.doc.part_mut(part) {
            p.transform.pos = (DVec3::from_array(p.transform.pos) + delta).to_array();
        }
        for j in self.doc.joints.iter_mut().filter(|j| j.part == part) {
            j.origin = (DVec3::from_array(j.origin) + delta).to_array();
        }
        let p = self.part(part)?;
        Ok(json!({"part": part, "moved_by": r3(delta.to_array()), "position": r3(p.transform.pos)}))
    }

    fn parts_list(&mut self, args: &Value) -> Result<Value> {
        let infill = arg::<f64>(args, "infill")?.unwrap_or(15.0).clamp(0.0, 100.0) / 100.0;
        let wall = arg::<f64>(args, "wall")?.unwrap_or(0.8).max(0.0);
        let flow = arg::<f64>(args, "flow")?.unwrap_or(10.0).max(0.5);
        let usual = arg::<String>(args, "material")?.unwrap_or_else(|| self.printer.material.clone());
        let mut rows = Vec::new();
        let mut by_colour: Vec<(String, String, f64, f64)> = Vec::new();
        let (mut grams, mut printed_all, mut painted) = (0.0, 0.0, false);
        for part in self.doc.parts.iter().filter(|p| p.visible && p.shape.is_printed()) {
            let Ok(solid) = self.solid(part) else { continue };
            let material = part.material.as_deref().and_then(crate::materials::find);
            // Without a material of its own a part is printed with the usual one.
            let density = material.or_else(|| crate::materials::find(&usual)).map_or(1.24, |m| m.density_g_cm3);
            let volume = solid.volume();
            let shell = (solid.surface_area() * wall).min(volume);
            let printed = shell + (volume - shell) * infill;
            let weight = printed * density / 1000.0;
            let (lo, hi) = solid.transformed(&self.doc.pose(part)).bounds();
            let (colour, name) = (hex(part.color), material.map_or_else(|| "not set".to_string(), |m| m.name.clone()));
            let mut row = json!({
                "id": part.id, "name": part.name, "size": r3((hi - lo).to_array()),
                "volume_mm3": round(volume), "material": name, "colour": colour,
                "weight_g": (weight * 10.0).round() / 10.0,
                "filament_m": (printed / (std::f64::consts::PI * 0.875 * 0.875) / 100.0).round() / 10.0,
            });
            if !part.surfaces.is_empty() {
                painted = true;
                row["painted_surfaces"] = json!(self.told_surfaces(part, &solid.mesh()));
            }
            rows.push(row);
            match by_colour.iter_mut().find(|c| c.0 == colour && c.1 == name) {
                Some(c) => {
                    c.2 += weight;
                    c.3 += 1.0;
                }
                None => by_colour.push((colour, name, weight, 1.0)),
            }
            grams += weight;
            printed_all += printed;
        }
        let seen: Vec<Id> = self.doc.parts.iter().filter(|p| p.visible).map(|p| p.id).collect();
        let to_buy = self.to_buy(&seen);
        if rows.is_empty() && to_buy.is_empty() {
            return Err(bad("there are no parts to list"));
        }
        let hours = printed_all / flow / 3600.0 * 1.25;
        Ok(json!({
            "parts": rows,
            "to_buy": to_buy,
            "per_colour": by_colour.iter().map(|c| json!({"colour": c.0, "material": c.1, "parts": c.3 as u64, "weight_g": (c.2 * 10.0).round() / 10.0})).collect::<Vec<_>>(),
            "total_weight_g": (grams * 10.0).round() / 10.0,
            "print_time_hours": (hours * 10.0).round() / 10.0,
            "assumed": {"infill_percent": infill * 100.0, "wall_mm": wall, "flow_mm3_per_s": flow, "material_when_not_set": usual},
            "note": format!("Estimates from volume and surface area. Colour changes, supports and a purge tower are not counted; the slicer's figures replace these once the model is sliced.{}", if painted { " Painted surfaces are counted with the filament of their part: how much of their own they take is not worked out." } else { "" }),
        }))
    }

    fn export_by_colour(&mut self, args: &Value) -> Result<Value> {
        let folder: PathBuf = need::<String>(args, "folder")?.into();
        let (meshes, finishes) = self.print_parts()?;
        let refs: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
        let groups = export::colour_groups(&refs, &finishes);
        let written = export::colour_files(export::Format::Stl, &refs, &finishes, &groups, &[])?;
        std::fs::create_dir_all(&folder).map_err(|e| KernelError::Io(format!("{}: {e}", folder.display())))?;
        for (name, bytes) in &written {
            crate::licence::write(&folder.join(name), bytes)?;
        }
        let files: Vec<Value> = groups
            .iter()
            .zip(&written)
            .map(|(g, (name, _))| json!({"file": folder.join(name), "colour": hex(g.finish.color), "material": g.finish.material, "parts": g.members.len(), "from_z": round(g.from_z), "to_z": round(g.to_z)}))
            .collect();
        let mut out = json!({"folder": folder, "files": files, "notes": folder.join("colours.txt"), "units": "mm"});
        if self.doc.parts.iter().any(|p| p.visible && p.shape.is_printed() && !p.surfaces.is_empty()) {
            out["note"] = json!("Painted surfaces are not split off: each part is whole, in the file of its own colour. 3MF keeps them.");
        }
        Ok(out)
    }

    fn animate(&mut self, args: &Value) -> Result<Value> {
        use crate::snapshot::{View, render};
        let path: PathBuf = need::<String>(args, "path")?.into();
        let video = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
        if !video && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) {
            return Err(bad("`path` must end in .gif or .mp4"));
        }
        let frames = arg::<u32>(args, "frames")?.unwrap_or(36).clamp(2, 120);
        let explode_by = arg::<f64>(args, "explode")?.unwrap_or(0.0);
        let mut view = View { width: arg::<u32>(args, "width")?.unwrap_or(400).clamp(64, 640), height: arg::<u32>(args, "height")?.unwrap_or(300).clamp(64, 640), ..View::default() };
        view.elevation_deg = arg(args, "elevation")?.unwrap_or(30.0);
        view.azimuth_deg = arg(args, "azimuth")?.unwrap_or(-60.0);
        let mut pictures = Vec::new();
        match arg::<Id>(args, "joint")? {
            None => {
                let drawn = self.drawn(explode_by);
                if drawn.is_empty() {
                    return Err(bad("there is nothing to draw"));
                }
                for i in 0..frames {
                    view.azimuth_deg = -60.0 + 360.0 * f64::from(i) / f64::from(frames);
                    pictures.push(render(&drawn, &view));
                }
            }
            Some(joint) => {
                if !self.doc.joints.iter().any(|j| j.id == joint) {
                    return Err(bad(format!("there is no joint with id {joint}; call list_joints")));
                }
                let (from, to) = (arg::<f64>(args, "from")?.unwrap_or(0.0), arg::<f64>(args, "to")?.unwrap_or(360.0));
                let saved = self.doc.clone();
                // There and back, or once round: the last picture is not the
                // first again.
                let back = arg::<bool>(args, "there_and_back")?.unwrap_or(false);
                let round = !back && to - from == 360.0;
                for i in 0..frames {
                    let t = f64::from(i) / f64::from(if back || round { frames } else { frames - 1 });
                    let t = if back { 1.0 - (2.0 * t - 1.0).abs() } else { t };
                    self.doc.drive(joint, from + (to - from) * t);
                    pictures.push(render(&self.drawn(explode_by), &view));
                }
                self.doc = saved;
            }
        }
        let frame_ms = arg::<u32>(args, "frame_ms")?.unwrap_or(80).clamp(10, 5000);
        if video {
            let bytes = video_file(&path, &pictures, view.width, view.height, frame_ms)?;
            return Ok(json!({"path": path, "frames": frames, "width": view.width, "height": view.height, "bytes": bytes}));
        }
        let file = crate::gif::animation(&pictures, view.width, view.height, frame_ms);
        export::write_atomic(&path, &file)?;
        Ok(json!({"path": path, "frames": frames, "width": view.width, "height": view.height, "bytes": file.len()}))
    }
}
