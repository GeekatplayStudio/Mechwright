//! The command API: everything Mechwright can do, as named tools with JSON
//! arguments and JSON results. The MCP server, the command line and tests all
//! go through [`Session::call`], so there is one behaviour to document.
//!
//! All lengths are millimetres, angles degrees, Z is up. Parts and joints are
//! referred to by the integer `id` the tools return.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::gears::{GearKind, mesh_pair};
use crate::mesh::{BoolOp, Solid};
use crate::profile::Profile;
use crate::clash::{Body, Finder, Skin, in_parallel};
use crate::scene::{Document, Id, JointKind, Part};
use crate::shape::{Fill, Shape, Transform, build};
use crate::text::FontProvider;
use crate::{KernelError, Result, export, licence};

#[path = "api_more.rs"]
mod more;
#[path = "api_extra.rs"]
mod extra;
#[path = "api_parts.rs"]
mod parts;
#[path = "api_form.rs"]
mod formed;
#[path = "api_storage.rs"]
mod storage;
pub use storage::{case, container, holder};
#[path = "api_drawers.rs"]
mod drawer;
pub use drawer::layout;
#[path = "api_splitting.rs"]
mod pieces;
pub use pieces::split;
#[path = "api_nozzles.rs"]
mod hoses;
#[path = "api_trace.rs"]
mod traced;
#[path = "api_plugs.rs"]
mod plugged;
#[path = "api_cams.rs"]
mod curved;
pub use curved::curve_cam;
#[path = "api_sketch.rs"]
mod drawn;
#[path = "api_follow.rs"]
mod following;
#[path = "api_variables.rs"]
mod named;
#[path = "api_pieces.rs"]
mod made_of;
#[path = "api_clamps.rs"]
mod clamped;
pub use clamped::pipe_clamp;
pub use hoses::{hose_barb, hose_branch, hose_coupling, hose_side, nozzle};
#[path = "api_drives.rs"]
mod drive;
pub use drive::{compound_gear, crank, planetary_gearbox, printed_shaft};
#[path = "api_springs.rs"]
mod spring;
pub use spring::{spring_problem, spring_report};
#[path = "api_fits.rs"]
mod fitted;
#[path = "api_analysis.rs"]
mod analysis;
#[path = "api_ready.rs"]
mod ready;
#[path = "api_run.rs"]
mod running;
#[path = "api_blender.rs"]
mod blending;
#[path = "api_trials.rs"]
mod trying;
#[path = "api_gears.rs"]
mod geared;
pub use geared::{Collision, new_collisions};
use geared::{GEAR, gear_spec};

/// One callable tool: its name, what it does, and its arguments as a JSON
/// Schema object.
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
    /// True when the tool only reads; clients may call it freely.
    pub read_only: bool,
}

/// (name, JSON type, description, required)
type Field = (&'static str, &'static str, &'static str, bool);

fn schema(fields: &[Field]) -> Value {
    let mut props = serde_json::Map::new();
    for (name, ty, desc, _) in fields {
        let v = match *ty {
            "vec3" => json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": desc}),
            "vec2" => json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": desc}),
            "ids" => json!({"type": "array", "items": {"type": "integer"}, "description": desc}),
            "strings" => json!({"type": "array", "items": {"type": "string"}, "description": desc}),
            "points3" => json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3}, "description": desc}),
            "pairs" => json!({"type": "array", "items": {"type": "array", "items": {"type": "integer"}, "minItems": 2, "maxItems": 2}, "description": desc}),
            "calls" => json!({"type": "array", "items": {"type": "object", "properties": {"tool": {"type": "string"}, "args": {"type": "object"}}, "required": ["tool"]}, "description": desc}),
            "array" => json!({"type": "array", "items": {"type": "object"}, "description": desc}),
            "rects" => json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 4, "maxItems": 4}, "description": desc}),
            "points" => json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "description": desc}),
            t => json!({"type": t, "description": desc}),
        };
        props.insert((*name).into(), v);
    }
    let required: Vec<&str> = fields.iter().filter(|f| f.3).map(|f| f.0).collect();
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

const PLACE: [Field; 9] = [
    ("position", "vec3", "Where the centre of the part's base sits, [x, y, z] in mm. Default [0, 0, 0].", false),
    ("rotation", "vec3", "Rotation about X, then Y, then Z, in degrees. Default [0, 0, 0].", false),
    ("name", "string", "Name shown in the parts list.", false),
    ("wall", "number", "Wall thickness in mm. Omit or 0 for a solid part; otherwise the part is hollow.", false),
    ("open_top", "boolean", "With `wall`: leave the top open (a container). Default true.", false),
    ("infill", "number", "With `wall`: percent (0-100) of the hollow filled with a rib grid. Default 0; slicers normally add infill.", false),
    ("color", "string", "Display colour as #rrggbb.", false),
    // New fields go at the end: other tools pick the ones above by number.
    ("center", "vec3", "Instead of `position`: where the middle of the part goes, [x, y, z] in mm.", false),
    ("direction", "vec3", "Instead of `rotation`: the way the part's own up (its Z axis) points, as a vector. [1, 0, 0] lays a cylinder along X.", false),
];

fn with_place(own: &[Field]) -> Value {
    let mut all = own.to_vec();
    all.extend_from_slice(&PLACE);
    schema(&all)
}

fn parse_axis(s: &str) -> Result<crate::materials::Axis> {
    use crate::materials::Axis;
    match s.trim().to_ascii_lowercase().as_str() {
        "x" => Ok(Axis::X),
        "y" => Ok(Axis::Y),
        "z" => Ok(Axis::Z),
        other => Err(bad(format!("`{other}` is not an axis; use x, y or z"))),
    }
}

fn parse_process(s: &str) -> Result<crate::materials::Process> {
    use crate::materials::Process;
    match s.trim().to_ascii_lowercase().as_str() {
        "fdm" => Ok(Process::Fdm),
        "resin" => Ok(Process::Resin),
        "sls" => Ok(Process::Sls),
        other => Err(bad(format!("`{other}` is not a process; use fdm, resin or sls"))),
    }
}

/// The groups of board parts an opening can be cut for.
pub const OPENING_GROUPS: [&str; 6] = ["connectors", "buttons", "leds", "screens", "cards", "sensors"];

/// The component kinds behind the opening groups a caller named.
pub fn opening_kinds(groups: &[String]) -> Result<Vec<crate::devices::ComponentKind>> {
    use crate::devices::ComponentKind as K;
    let mut out = Vec::new();
    for g in groups {
        let kinds: &[K] = match g.as_str() {
            "connectors" => &[K::UsbC, K::UsbMicro, K::UsbMini, K::UsbA, K::UsbB, K::Hdmi, K::MicroHdmi, K::MiniHdmi, K::Ethernet, K::AudioJack, K::BarrelJack, K::TerminalBlock, K::BatteryConnector, K::CameraConnector, K::GpioHeader, K::PinHeader],
            "buttons" => &[K::Button, K::Switch],
            "leds" => &[K::Led],
            "screens" => &[K::Screen],
            "cards" => &[K::SdCard],
            "sensors" => &[K::SensorWindow],
            other => return Err(bad(format!("`{other}` is not a group of openings; use {}", OPENING_GROUPS.join(", ")))),
        };
        out.extend_from_slice(kinds);
    }
    Ok(out)
}

const ENCLOSURE: [Field; 10] = [
    ("device", "string", "Device id or name from list_devices, for example raspberry-pi-5.", true),
    ("wall", "number", "Wall and floor thickness of a new case, mm. Default 2.", false),
    ("clearance", "number", "Gap around the board, mm. Default 0.5.", false),
    ("posts", "string", "How the board is held: pilot (posts with a hole for a self-tapping screw, default), bolt (through hole for a bolt from below) or peg (locating pegs, no screws).", false),
    ("screw", "number", "Force a screw diameter in mm (1.6, 2, 2.5, 3 or 4). Default: the largest that passes the board's holes.", false),
    ("standoff_height", "number", "Height of the posts under the board, mm. Default: enough to clear the parts on the underside.", false),
    ("openings", "strings", "Which board parts get an opening: any of connectors, buttons, leds, screens, cards, sensors. Default: all of them. An empty list cuts none.", false),
    ("opening_margin", "number", "Extra room around each opening, mm. Default 0.5.", false),
    ("plug_room", "boolean", "Where the wall would keep the body of a plug out, or fingers from a card, make the opening as large as the plug instead of the connector. Default true.", false),
    ("with_board", "boolean", "Also add the board itself as a stand-in part, seated in place. Default true.", false),
];

fn enclosure_options(args: &Value) -> Result<crate::devices::EnclosureOptions> {
    use crate::devices::{EnclosureOptions, PostStyle};
    let d = EnclosureOptions::default();
    let wall = arg(args, "wall")?.unwrap_or(d.wall);
    Ok(EnclosureOptions {
        wall,
        floor: wall,
        clearance: arg(args, "clearance")?.unwrap_or(d.clearance),
        standoff_height: arg(args, "standoff_height")?,
        screw: arg(args, "screw")?,
        post_style: match arg::<String>(args, "posts")?.as_deref().unwrap_or("pilot") {
            "pilot" => PostStyle::PilotHole,
            "bolt" => PostStyle::ThroughHoleForBolt,
            "peg" => PostStyle::PegSnap,
            other => return Err(bad(format!("`{other}` is not a way to hold the board; use pilot, bolt or peg"))),
        },
        cutouts: arg::<Vec<String>>(args, "openings")?.map(|g| opening_kinds(&g)).transpose()?,
        cutout_margin: arg(args, "opening_margin")?.unwrap_or(d.cutout_margin),
        plug_room: arg(args, "plug_room")?.unwrap_or(d.plug_room),
        ..d
    })
}

fn device(args: &Value) -> Result<&'static crate::devices::Device> {
    let name: String = need(args, "device")?;
    crate::devices::find(&name).ok_or_else(|| bad(format!("there is no device called `{name}`; call list_devices")))
}

fn fields(own: &[Field], more: &[Field]) -> Value {
    let mut all = own.to_vec();
    all.extend_from_slice(more);
    schema(&all)
}

/// Every tool, in the order they are documented.
pub fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    let id = ("id", "integer", "Part id.", true);
    let mut all = vec![
        t("new_project", "Start an empty project, discarding the one in memory.", schema(&[]), false),
        t("open_project", "Load a .gpb project file.", schema(&[("path", "string", "Absolute path of the .gpb file.", true)]), false),
        t("save_project", "Save the project as a .gpb file. Without `path`, saves where it was opened from or last saved.", schema(&[("path", "string", "Absolute path to write.", false)]), false),
        t("list_parts", "List every part with its id, name, kind, position, size and whether it is print ready.", schema(&[]), true),
        t("get_part", "Full details of one part: parameters, placement, measured size, volume, triangle count and printability.", schema(&[id]), true),
        t("add_box", "Add a box resting on Z = 0 at `position`.", with_place(&[
            ("width", "number", "Size along X, mm.", true),
            ("depth", "number", "Size along Y, mm.", true),
            ("height", "number", "Size along Z, mm.", true),
        ]), false),
        t("add_cylinder", "Add a cylinder, or a cone when `top_diameter` differs from `diameter` (0 gives a point).", with_place(&[
            ("diameter", "number", "Diameter at the base, mm.", true),
            ("height", "number", "Height, mm.", true),
            ("top_diameter", "number", "Diameter at the top, mm. Default: same as `diameter`.", false),
            ("segments", "integer", "Flat faces around the circle. Default 48; fewer gives a lighter mesh.", false),
        ]), false),
        t("add_sphere", "Add a sphere or, with `size`, an ellipsoid.", with_place(&[
            ("diameter", "number", "Diameter, mm. Ignored when `size` is given.", false),
            ("size", "vec3", "Ellipsoid diameters along X, Y, Z, mm.", false),
            ("segments", "integer", "Segments around the equator. Default 32.", false),
        ]), false),
        t("add_pyramid", "Add a regular pyramid, or a prism when `top_scale` is 1.", with_place(&[
            ("sides", "integer", "Number of sides (3 or more).", true),
            ("diameter", "number", "Corner-to-corner diameter of the base, mm.", true),
            ("height", "number", "Height, mm.", true),
            ("top_scale", "number", "Size of the top relative to the base: 0 a point (default), 1 a prism.", false),
        ]), false),
        t("add_extrusion", "Pull a 2D outline up into a solid. Give exactly one of `rect`, `circle_diameter`, `polygon` or `path`.", with_place(&[
            ("height", "number", "Height, mm.", true),
            ("rect", "array", "[width, depth] of a centred rectangle, mm.", false),
            ("corner_radius", "number", "With `rect`: rounds the corners, mm.", false),
            ("circle_diameter", "number", "Diameter of a centred circle, mm.", false),
            ("polygon", "points", "Closed outline as [[x, y], ...] relative to `position`, mm.", false),
            ("path", "points", "Centre line of a wall as [[x, y], ...]; needs `path_width`.", false),
            ("path_width", "number", "With `path`: thickness of the wall, mm.", false),
            ("path_closed", "boolean", "With `path`: join the last point back to the first.", false),
            ("top_scale", "number", "Taper: size of the top relative to the base. Default 1.", false),
            ("twist", "number", "Twist over the height, degrees. Default 0.", false),
            ("segments", "integer", "Segments in a full circle for curved outlines. Default 48.", false),
        ]), false),
        t("add_text", "Add raised text. Use `list_fonts` for font names.", with_place(&[
            ("text", "string", "The text (one line).", true),
            ("size", "number", "Letter height (em size), mm. Default 16.", false),
            ("height", "number", "How far the text stands up, mm. Default 2.", false),
            ("font", "string", "Font name from `list_fonts`. Default: a bold sans serif.", false),
            ("bevel", "number", "Width of a slope cut along the front edges of the letters, mm. Default 0.", false),
            ("round", "number", "Radius the corners of the letters are rounded to, mm. Default 0.", false),
            ("weight", "number", "Makes every stroke thicker by this much on each side, mm; negative makes it thinner. Default 0.", false),
            ("bend", "vec3", "Bend of the whole line in degrees: about X it curls from bottom to top, about Y it wraps as round a column, about Z it arches in its own plane. Default [0, 0, 0].", false),
        ]), false),
        t("list_fonts", "Names of the fonts available for `add_text`.", schema(&[("contains", "string", "Only names containing this text.", false)]), true),
        t("add_fastener", "Add a metric bolt, nut, washer or standoff with a real printable thread. A bolt's axis is Z: the underside of its head is at the part's position and the shank points down (-Z); a countersunk bolt's top is flush at the position. Place the bolt where it should sit, then call cut_fastener_holes.", with_place(&[
            ("size", "string", "Thread size: M1.6, M2, M2.5, M3, M4, M5, M6, M8, M10 or M12.", true),
            ("kind", "string", "bolt (default), nut, washer or standoff.", false),
            ("head", "string", "For a bolt: socket_cap (default), hex, countersunk, pan, or none (threaded rod).", false),
            ("length", "number", "For a bolt: shank length in mm. For a standoff: its height.", false),
            ("outer", "number", "For a standoff: outside diameter in mm.", false),
            ("simplified", "boolean", "Model the thread as a plain cylinder (far fewer triangles; for layout, not for printing the thread). Default false.", false),
        ]), false),
        t("fastener_info", "Standard dimensions of a metric size: pitch, head, nut and washer sizes, tap drill, clearance holes, heat-set insert hole. Changes nothing.", schema(&[("size", "string", "Thread size, for example M3.", true)]), true),
        t("cut_fastener_holes", "Cut the hole a placed bolt needs into the parts it passes through: an internal thread the printed bolt screws into, or a clearance hole. Countersunk bolts get a countersink. The bolt stays; each cut part gets a new id (returned).", schema(&[
            ("bolt", "integer", "Id of the bolt part.", true),
            ("targets", "ids", "Parts to cut. Default: every part the bolt overlaps.", false),
            ("thread", "boolean", "true (default): cut a thread to screw into. false: a clearance hole the bolt passes through.", false),
        ]), false),
        t("add_gear", "Add one gear. Axis is Z; at rotation 0 a tooth points along +X.", {
            let mut f = GEAR.to_vec();
            f.extend_from_slice(&PLACE[..3]);
            f.push(PLACE[6]);
            schema(&f)
        }, false),
        t("add_gear_pair", "Add two spur, helical, herringbone or bevel gears, or a crown gear with its spur gear, already meshed in the right place, each on its own hinge, linked so that turning the first turns the second. Returns both part ids, the driving joint id, the ratio and, for parallel shafts, the centre distance.", {
            let mut f = GEAR.to_vec();
            f.push(("mate_teeth", "integer", "Teeth of the second gear.", true));
            f.push(PLACE[0]);
            schema(&f)
        }, false),
        t("gear_info", "Compute gear geometry without adding anything: pitch and outer diameters, the smallest tooth count without undercut and, with `mate_teeth`, the ratio and centre distance.", {
            let mut f = GEAR.to_vec();
            f.push(("mate_teeth", "integer", "Teeth of a mating gear.", false));
            schema(&f)
        }, true),
        t("update_part", "Change a part. Only the fields given are changed. `shape` replaces the shape parameters with an object in the form `get_part` returns.", schema(&[
            id, PLACE[0], PLACE[1], PLACE[2], PLACE[3], PLACE[4], PLACE[5], PLACE[6],
            ("visible", "boolean", "Show or hide the part.", false),
            ("locked", "boolean", "Lock the part, so that it cannot be selected or moved by hand in the window. Commands can still change it.", false),
            ("see_through", "boolean", "Draw the part see-through in the window. Exports are not affected.", false),
            ("shape", "object", "New shape parameters, as returned by `get_part`.", false),
        ]), false),
        t("delete_parts", "Delete parts, with their joints.", schema(&[("ids", "ids", "Part ids.", true)]), false),
        t("duplicate_parts", "Copy parts. Returns the new ids.", schema(&[("ids", "ids", "Part ids.", true), ("offset", "vec3", "Shift of the copies, mm. Default [10, 10, 0].", false)]), false),
        t("list_elements", "List the points, edges and flat faces of a part with their ids and measurements, for the edit tools. Edges report their length, the angle between their two faces and whether they are convex. Changes nothing.", schema(&[
            ("id", "integer", "Part id.", true),
            ("kind", "string", "vertex, edge or face. Default edge.", false),
            ("sharp_only", "boolean", "For edges: leave out edges where the surface bends less than 20 degrees (the facets of round surfaces). Default true.", false),
        ]), true),
        t("chamfer_edges", "Cut a flat bevel along edges (or fill one into inner corners). The part becomes an editable mesh; element ids change, so call list_elements again afterwards.", schema(&[
            ("id", "integer", "Part id.", true),
            ("edges", "ids", "Edge ids from list_elements. Edges that continue each other are bevelled as one run.", true),
            ("distance", "number", "Setback along each face, mm.", true),
        ]), false),
        t("fillet_edges", "Round edges off (or round inner corners in, which lowers stress there). The part becomes an editable mesh; element ids change, so call list_elements again afterwards.", schema(&[
            ("id", "integer", "Part id.", true),
            ("edges", "ids", "Edge ids from list_elements.", true),
            ("radius", "number", "Radius, mm.", true),
            ("segments", "integer", "Flat strips per round, 1-64. Default 6.", false),
        ]), false),
        t("push_pull_face", "Move a flat face out (adding material) or in (cutting). With `inset`, only the middle of the face moves, making a boss or a pocket. The part becomes an editable mesh; element ids change.", schema(&[
            ("id", "integer", "Part id.", true),
            ("face", "integer", "Face id from list_elements.", true),
            ("distance", "number", "mm; positive outward, negative inward.", true),
            ("inset", "number", "Margin kept around the moved area, mm. Default 0 (the whole face).", false),
        ]), false),
        t("move_elements", "Move points, edges or faces of a part, reshaping it. Refused if the result would not be a valid solid. The part becomes an editable mesh; ids are kept where possible.", schema(&[
            ("id", "integer", "Part id.", true),
            ("vertices", "ids", "Vertex ids.", false),
            ("edges", "ids", "Edge ids.", false),
            ("faces", "ids", "Face ids.", false),
            ("delta", "vec3", "Shift in the part's own axes, mm.", true),
        ]), false),
        t("split_edge", "Put a new point on an edge so that it can be moved. Returns the new vertex id.", schema(&[
            ("id", "integer", "Part id.", true),
            ("edge", "integer", "Edge id.", true),
            ("t", "number", "Where along the edge, 0-1 exclusive. Default 0.5.", false),
        ]), false),
        t("combine", "Combine parts into one: `join` adds them, `cut` removes the others from the first id, `intersect` keeps only what they share. Returns the new part id.", schema(&[
            ("ids", "ids", "Two or more part ids. For `cut` the first is the body.", true),
            ("operation", "string", "One of: join, cut, intersect.", true),
        ]), false),
        t("separate", "Undo `combine`: the members come back as separate parts. Returns their ids.", schema(&[id]), false),
        t("add_joint", "Let a part turn (hinge) or slide (slider) about an axis so motion and fit can be tested. Replaces any joint the part already has, unless `keep` is true. Returns the joint id.", schema(&[
            ("part", "integer", "Part id.", true),
            ("kind", "string", "hinge or slider.", true),
            ("pivot", "vec3", "A point on the axis in world coordinates, mm. Default: the part's position.", false),
            ("axis", "vec3", "Axis direction. Default [0, 0, 1].", false),
            ("min", "number", "Lower limit (degrees or mm). Give both limits or neither.", false),
            ("max", "number", "Upper limit (degrees or mm).", false),
            ("opens", "boolean", "For a lid, a door or a latch with limits: it is shut at 0 and open at the limit farthest from 0, and the program opens and shuts it with one command. Default false.", false),
            ("keep", "boolean", "Keep the joints the part has and add this one after them, for a part that moves in two ways, such as a key that turns and slides. Every joint can follow a link of its own; the new one carries the earlier ones along. Give pivot and axis as they are with all joints at zero. Default false.", false),
        ]), false),
        t("set_joint", "Move a joint to a value (degrees for a hinge, mm for a slider). Linked joints, such as meshed gears, follow. Returns the collisions at the new position.", schema(&[
            ("joint", "integer", "Joint id.", true),
            ("value", "number", "Degrees or mm.", true),
            ("axis", "vec3", "Change what the joint turns about or slides along, before moving it. For a ball joint this is how to lean it any way: the axis to turn about, then the angle.", false),
        ]), false),
        t("remove_joint", "Remove a joint and any links to it.", schema(&[("joint", "integer", "Joint id.", true)]), false),
        t("link_joints", "Make one joint follow another, so that moving the driver moves the driven joint too: `driven = offset + ratio * driver + swing * sin(cycles * driver + phase)`. `ratio` alone couples gears, belts and racks (two meshed gears: minus the driver's teeth over the driven gear's teeth). `swing` adds a rocking motion for cams, cranks and escapements, `cycles` times per turn of the driver. Replaces any link that already drives the driven joint. Without `offset` nothing moves when the link is made.", schema(&[
            ("driver", "integer", "Joint id that leads.", true),
            ("driven", "integer", "Joint id that follows.", true),
            ("ratio", "number", "Driven movement per unit of driver movement. Negative turns the other way. Default 1; use 0 for a pure rocking link.", false),
            ("offset", "number", "Driven value when the driver is at 0 (degrees or mm). Default: chosen so that nothing moves now.", false),
            ("swing", "number", "Size of the rocking motion, degrees or mm to each side. Default 0.", false),
            ("cycles", "number", "Rocks per full turn of the driver. Default 1.", false),
            ("phase", "number", "Where in its rock the driven joint is when the driver is at 0, degrees. Default 0.", false),
        ]), false),
        t("set_cam_curve", "Make one joint follow another along a curve of your own, as a cam does: name the driver's angle and the driven value at a few points of the turn, and the program draws the curve through them and repeats it every turn. For cams with dwells, several rises, or any motion that `ratio` and `swing` of `link_joints` cannot describe. Replaces any link that already drives the driven joint. Returns the curve's lowest and highest value and how steep it gets.", schema(&[
            ("driver", "integer", "Joint id that leads: a hinge.", true),
            ("driven", "integer", "Joint id that follows.", true),
            ("points", "points", "[[angle, value], …]: angle of the driver in degrees, 0 to 360, and where the driven joint stands there (mm or degrees). Two points with the same value make a dwell. At least 2.", true),
            ("between", "string", "How it goes from point to point: `stop` (default) comes to rest at every point, as at the top and the foot of a cam; `through` passes smoothly without stopping; `straight` moves evenly.", false),
        ]), false),
        t("unlink_joint", "Remove the link that drives a joint, so that it moves on its own again.", schema(&[("joint", "integer", "The driven joint id.", true)]), false),
        t("list_joints", "List joints with their part, kind, axis, limits, current value and links.", schema(&[]), true),
        t("list_devices", "Search the library of electronics boards and modules (Raspberry Pi, Arduino, ESP32, displays, sensors, switches…). Each entry gives the board size, mounting holes and how trustworthy the dimensions are. Changes nothing.", schema(&[
            ("search", "string", "Words to look for in the name, maker or aliases. Omit for everything.", false),
            ("family", "string", "Only this family: raspberry_pi, arduino, esp32, esp8266, pico, display, sensor, module or other.", false),
        ]), true),
        t("device_info", "Everything known about one device: outline, mounting holes, every connector, button, light and screen with its position and size, the source of the dimensions and their accuracy. Board coordinates start at the lower-left corner seen from above, underside at Z = 0. Changes nothing.", schema(&[("device", "string", "Device id or name.", true)]), true),
        t("add_device", "Add a board from the library as a stand-in part to design around. It is not meant to be printed.", with_place(&[("device", "string", "Device id or name from list_devices.", true)]), false),
        t("add_enclosure", "Make a printable case for a device: a base with mounting posts under the board's holes and openings for its connectors, and a lid. Returns the new part ids, the layout and any warnings.", fields(&ENCLOSURE, &[
            ("lid", "string", "lipped (a lid with a rim that drops into the base, default), flat or none.", false),
            ("lid_screws", "boolean", "Hold the lid with screws in corner lugs. Default false.", false),
            ("vents", "boolean", "Cut cooling slots. Default false.", false),
            ("top_clearance", "number", "Air above the tallest part, mm. Default 2.", false),
            ("corner_radius", "number", "Outer corner radius, mm. Default 2.", false),
            ("assembled", "boolean", "true: place the lid on the base. false (default): lay the parts side by side as they print.", false),
            ("position", "vec3", "Where the base goes, mm. Default [0, 0, 0].", false),
        ]), false),
        t("fit_device", "Fit a device into a hollow box you already made: add mounting posts under the board's holes and cut openings for its connectors, buttons, lights and screens in the walls (and in the top, if the box is closed). The board sits centred with its long side along the box's X. Returns the new id of the box, the layout and any warnings.", fields(&ENCLOSURE, &[
            ("id", "integer", "The hollow part to fit the device into.", true),
            ("resize", "boolean", "For a plain box: first set its size to exactly what the board needs (and hollow it if solid). Default false.", false),
        ]), false),
        t("list_materials", "The bundled 3D-printing materials with strength, stiffness, heat resistance, print settings and what each is good or bad for. Changes nothing.", schema(&[("process", "string", "Only this process: fdm, resin or sls.", false)]), true),
        t("recommend_material", "Rank the materials for a use. Changes nothing.", schema(&[
            ("max_temp_c", "number", "Highest temperature the part sees in use, in C.", false),
            ("outdoor", "boolean", "Sun and weather. Default false.", false),
            ("flexible", "boolean", "true for rubber-like, false for rigid; omit for either.", false),
            ("food_contact", "boolean", "Touches food or drink (adds a warning; no material is declared safe).", false),
            ("max_cost", "integer", "Highest acceptable cost class, 1 (cheap) to 5.", false),
            ("process", "string", "fdm, resin or sls.", false),
        ]), true),
        t("set_material", "Assign a material to parts, or clear it with an empty string.", schema(&[("ids", "ids", "Part ids.", true), ("material", "string", "Material id from list_materials, for example petg.", true)]), false),
        t("estimate_strength", "Estimate whether a part carries a load: peak stress, safety factor, deflection, mass and cost, with suggestions (more infill, thicker walls, bigger section, other print orientation, other material) when it is too weak. Classical beam formulas on the part's real cross-sections, not a finite-element analysis: use it to compare options, not to certify a part. Axes are the part's own, before its rotation. Changes nothing.", schema(&[
            ("id", "integer", "Part id.", true),
            ("load", "string", "tension, compression, cantilever (clamped at one end, force at the other) or supported (resting on both ends, force in the middle).", true),
            ("force_n", "number", "Force in newtons (1 kg of weight is about 9.8 N).", true),
            ("axis", "string", "x, y or z: the direction of pull or push, or the direction the beam runs.", true),
            ("load_dir", "string", "For beams: x, y or z, the direction the force pushes. Default z (y when the beam runs along z).", false),
            ("fixed_end", "string", "For cantilever: min or max end of the axis is clamped. Default min.", false),
            ("material", "string", "Material id. Default: the part's material, else pla.", false),
            ("walls_mm", "number", "Total wall thickness printed solid, mm. Default 1.2.", false),
            ("infill_percent", "number", "Infill, 0-100. Default 20.", false),
            ("layer_direction", "string", "x, y or z: the part's axis that points up on the printer. Default z.", false),
            ("safety_factor", "number", "Wanted safety factor. Default 2.", false),
        ]), true),
        t("check_fit", "Find parts that overlap at the current joint positions, and parts that are not print ready. With `sweep_joint`, moves that joint through its range and reports where collisions happen.", schema(&[
            ("sweep_joint", "integer", "Joint id to move through its limits (or 0-360 for an unlimited hinge).", false),
            ("steps", "integer", "Positions to test during a sweep. Default 24.", false),
            ("ignore", "pairs", "Pairs of part ids, [[a, b], …], that are allowed to overlap.", false),
            ("ignore_attached", "boolean", "Leave out overlaps between a part and the parts attached to it with set_parent. Default true.", false),
        ]), true),
        t("check_mesh", "Look for broken surfaces: holes (open edges), edges shared by more than two faces or wound both ways, faces with no area, and surfaces that are inside out. Says in plain words what is wrong with each part and what to do. Changes nothing.", schema(&[
            ("ids", "ids", "Parts to check. Default: every visible part.", false),
        ]), true),
        t("export_package", "Write everything needed to publish or sell a model into one folder: the model as a coloured 3MF, one STL per part, pictures from five sides, and a listing text (title, summary, description, parts table, sizes, tags, licence) ready to paste into MakerWorld, Printables, Cults3D, Thingiverse or Gumroad.", schema(&[
            ("folder", "string", "Absolute path of the folder to write. It is created if missing.", true),
            ("title", "string", "Name of the model as buyers see it.", false),
            ("summary", "string", "One sentence for the top of the listing.", false),
            ("description", "string", "The full description. Left out, the listing holds a prompt to fill in.", false),
            ("author", "string", "Designer or studio name.", false),
            ("license", "string", "Licence line. Default: personal use, no resale of the files.", false),
            ("price", "string", "Price for a shop listing, such as \"$6\". Left out for free models.", false),
            ("tags", "strings", "Search tags.", false),
            ("print_notes", "string", "Printer, material, layer height, supports and other advice for whoever prints it.", false),
        ]), false),
        t("measure_gap", "Smallest distance between the surfaces of two parts, in mm. 0 means they touch or overlap.", schema(&[
            ("a", "integer", "First part id.", true),
            ("b", "integer", "Second part id.", true),
            ("search", "number", "Give up beyond this distance, mm. Default 100.", false),
        ]), true),
        t("export", "Write parts to a file; the extension of `path` chooses the format. .3mf (preferred for printing: keeps millimetres, separate parts, and each part's colour, material name and filament number for Bambu Studio and Orca Slicer; call set_material first to have a material written), .stl (read by everything, one merged mesh), .obj (modelling programs, keeps part names), .glb (viewers, web and game engines; keeps colours; metres, Y up), .ply or .step (other CAD programs: solids with names and colours; curved surfaces become narrow flat faces, except parts that are still a plain cylinder, cone or sphere). A path ending in .zip writes a pack: one file per part inside one archive. Parts are exported where they are in the scene; call split_parts or arrange_plate first to lay them out for printing.", schema(&[
            ("path", "string", "Absolute path ending in .3mf, .stl, .obj, .glb, .ply, .step or .zip.", true),
            ("ids", "ids", "Part ids. Default: every visible part except stand-in boards. Give one id to export a single part.", false),
            ("separate", "boolean", "Write one file per part next to each other, named after `path` with the part's number and name added. Default false.", false),
            ("format", "string", "For a .zip pack: the format of the files inside: 3mf (default), stl, obj, glb, ply or step.", false),
            ("quads", "boolean", "For a single .obj: write flat neighbouring triangles as four-sided faces, for sculpting and subdivision programs. Default false.", false),
        ]), false),
        t("split_parts", "Prepare a model for printing piece by piece. Every part made of bodies that do not touch becomes one part per body, and then all the parts are laid side by side on the plate, each resting on Z = 0. A part that is split loses its shape history and its joint; the pieces keep its colour and material.", schema(&[
            ("ids", "ids", "Parts to split and lay out. Default: every visible part except stand-in boards.", false),
            ("arrange", "boolean", "Lay the parts out on the plate afterwards. Default true. With false the pieces stay where they are.", false),
            ("gap", "number", "Space between parts on the plate, mm. Default 5.", false),
            ("plate_width", "number", "Start a new row beyond this width, mm. Default 220.", false),
            PLATE_DEPTH,
            PLATE_EDGE,
            PLATE_TURN,
            PLATE_TOWER,
        ]), false),
        t("list_export_formats", "The file formats `export` can write, and what each is for.", schema(&[]), true),
        t("add_hull", "Add the smallest convex solid around a set of points: wedges, crystals, facets, any shape without hollows.", with_place(&[
            ("points", "points3", "At least four [x, y, z] points in mm, not all in one plane, in the part's own axes.", true),
        ]), false),
        t("add_rock", "Add an irregular rock-like solid resting on Z = 0. The same seed always gives the same rock.", with_place(&[
            ("width", "number", "Size along X, mm.", true),
            ("depth", "number", "Size along Y, mm.", true),
            ("height", "number", "Size along Z, mm.", true),
            ("seed", "integer", "Any whole number; change it for a different rock. Default 1.", false),
            ("roughness", "number", "0 is a smooth pebble, 0.9 very jagged. Default 0.35.", false),
            ("facets", "integer", "How many corner points, 8-400. Fewer gives bigger flat faces. Default 40.", false),
        ]), false),
        t("set_parent", "Attach parts to another part, so that they follow every joint of it and of the parts above it: a foot follows its shin, the shin its thigh. Attached parts are not reported as colliding with each other. Omit `parent` to detach.", schema(&[
            ("ids", "ids", "Parts to attach.", true),
            ("parent", "integer", "The part they follow. Omit to detach.", false),
        ]), false),
        t("add_ball_joint", "Join two parts with a printable ball joint in one step. A ball on a stem is added to `ball_part`; a matching socket with an opening and flex slots is cut into `socket_part`. Both parts get new ids. The moving side gets a joint at the ball's centre and is attached to the other side. Pose it with set_joint: `axis` is what it turns about, `value` the angle.", schema(&[
            ("ball_part", "integer", "Part that gets the ball.", true),
            ("socket_part", "integer", "Part that gets the socket. The ball's centre must be inside it, with at least 1.5 mm of material around.", true),
            ("center", "vec3", "Middle of the ball, [x, y, z] in mm.", true),
            ("direction", "vec3", "From the socket out along the stem, toward the ball's part. Default [0, 0, 1].", false),
            ("diameter", "number", "Ball diameter, mm. Default 8.", false),
            ("clearance", "number", "Gap between ball and socket all round, mm. Default 0.15; less grips harder.", false),
            ("stem_diameter", "number", "Default half the ball.", false),
            ("stem_length", "number", "Stem beyond the ball's surface, mm. Default half the ball. 0 for no stem, when the part already reaches the ball.", false),
            ("opening_deg", "number", "Half-angle of the socket's mouth, degrees. Smaller holds the ball tighter and lets it tilt less. Default 55.", false),
            ("slots", "integer", "Flex slots across the socket's rim, 0-6. Default 2 (four fingers).", false),
            ("slot_width", "number", "mm. Default 0.8.", false),
            ("socket_moves", "boolean", "true if the socket's part is the one that moves. Default false: the ball's part moves.", false),
        ]), false),
        t("mirror_parts", "Make mirror images of parts across a plane. The copies are free-form parts.", schema(&[
            ("ids", "ids", "Parts to mirror.", true),
            ("normal", "vec3", "Direction square to the mirror plane. [1, 0, 0] mirrors left to right.", true),
            ("point", "vec3", "A point on the mirror plane. Default [0, 0, 0].", false),
            ("keep_original", "boolean", "Default true. false replaces the parts with their mirror images.", false),
        ]), false),
        t("circular_copy", "Make copies of parts turned about an axis: four legs from one, spokes, bolt circles. With `angle` 360 the copies and the original are spaced evenly round the circle. Returns the new ids.", schema(&[
            ("ids", "ids", "Parts to copy.", true),
            ("count", "integer", "How many copies to add (3 copies of one leg make four legs).", true),
            ("axis", "vec3", "Direction of the axis. Default [0, 0, 1].", false),
            ("origin", "vec3", "A point on the axis. Default [0, 0, 0].", false),
            ("angle", "number", "Degrees covered. Default 360.", false),
        ]), false),
        t("arrange_plate", "Lay parts out side by side on the print plate, each resting on Z = 0, with a gap between them. Parts keep the way up they have.", schema(&[
            ("ids", "ids", "Parts to arrange. Default: every visible part except stand-in boards.", false),
            ("gap", "number", "Space between parts, mm. Default 5.", false),
            ("plate_width", "number", "Start a new row beyond this width, mm. Default 220.", false),
            PLATE_DEPTH,
            PLATE_EDGE,
            PLATE_TURN,
            PLATE_TOWER,
        ]), false),
        t("snapshot", "A picture of the model, to check the work by eye. Parts are drawn in their colours with parallel projection. A cut plane shows the inside. Returns the picture and, with `path`, also writes a PNG file. Changes nothing.", schema(&[
            ("view", "string", "iso (default), front, back, left, right, top or bottom.", false),
            ("azimuth", "number", "Instead of `view`: turn around the vertical axis, degrees. 0 looks from +X, 90 from +Y.", false),
            ("elevation", "number", "Instead of `view`: height of the eye, degrees. 90 looks straight down.", false),
            ("zoom", "number", "1 fits the parts in the picture (default); 2 is twice as close.", false),
            ("ids", "ids", "Only these parts. Default: every visible part.", false),
            ("cut_axis", "string", "x, y or z: cut the model open square to this axis.", false),
            ("cut_at", "number", "Where the cut is along that axis, mm. Default 0.", false),
            ("cut_keep_above", "boolean", "Keep the side above the cut instead of the side below. Default false.", false),
            ("explode", "number", "Push the parts apart from the middle for an exploded view: 0.5 moves each part half its distance further out. Default 0.", false),
            ("width", "integer", "Pixels, 64-1024. Default 640.", false),
            ("height", "integer", "Pixels, 64-1024. Default 480.", false),
            ("path", "string", "Absolute path ending in .png to write the picture to.", false),
        ]), true),
        t("undo", "Take back the last change to the project.", schema(&[]), false),
        t("redo", "Bring back the change that undo took away.", schema(&[]), false),
        t("checkpoint", "Remember the project as it is now under a name, to return to with restore_checkpoint. Kept until the session ends.", schema(&[("name", "string", "A name of your choice.", true)]), false),
        t("restore_checkpoint", "Put the project back to a named checkpoint. Undo takes this back.", schema(&[("name", "string", "The checkpoint's name.", true)]), false),
        t("batch", "Run many tool calls as one step: either all of them happen or none. An argument may use the result of an earlier call in the batch: the text \"$0.id\" stands for the `id` in the result of the first call, \"$3.cut.0\" for the first item of `cut` in the fourth. Undo takes the whole batch back at once.", schema(&[
            ("calls", "calls", "The calls in order, each {\"tool\": name, \"args\": {…}}.", true),
        ]), false),
        t("run_script", "Run a build script: a text file of tool calls with names and arithmetic, one statement a line (`wall = 2`, `tray = add_box width=60 depth=40 height=wall*10`, `set_material ids=[tray.id] material=\"petg\"`). Either everything in the script happens or nothing. Undo takes the whole script back at once.", schema(&[
            ("path", "string", "Absolute path of the script file (.mws).", false),
            ("text", "string", "The script itself, instead of `path`.", false),
            ("fresh", "boolean", "Start from an empty project first. Default false: build on top of what is there.", false),
        ]), false),
        t("save_script", "Write down every change made to the project since it was new or opened, as a build script that rebuilds it. Returns the script; with `path`, also writes it to a file. Changes nothing.", schema(&[
            ("path", "string", "Absolute path to write, ending in .mws.", false),
        ]), true),
    ];
    all.extend(more::tools());
    all.extend(extra::tools());
    all.extend(parts::tools());
    all.extend(storage::tools());
    all.extend(drawer::tools());
    all.extend(pieces::tools());
    all.extend(named::tools());
    all.extend(hoses::tools());
    all.extend(clamped::tools());
    all.extend(following::tools());
    all.extend(curved::tools());
    all.extend(plugged::tools());
    all.extend(drawn::tools());
    all.extend(made_of::tools());
    all.extend(traced::tools());
    all.extend(formed::tools());
    all.extend(drive::tools());
    all.extend(spring::tools());
    all.extend(fitted::tools());
    all.extend(analysis::tools());
    all.extend(blending::tools());
    all.extend(geared::tools());
    all.extend(ready::tools());
    all.extend(running::tools());
    all.extend(trying::tools());
    all.iter_mut().for_each(fitted::extend);
    // Inputs with a fixed set of values say so, for forms and for checking.
    for spec in &mut all {
        let name = spec.name;
        for (field, prop) in spec.input_schema["properties"].as_object_mut().into_iter().flatten() {
            let values = choices(name, field);
            if !values.is_empty() {
                prop["enum"] = json!(values);
            }
        }
    }
    all
}

/// The values an input can take, when there is a fixed set of them.
fn choices(tool: &str, field: &str) -> Vec<String> {
    let list = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
    let materials = || crate::materials::library().iter().map(|m| m.id.clone());
    match (tool, field) {
        ("add_fastener", "head") => list("socket_cap hex countersunk pan none"),
        ("add_fastener", "kind") => list("bolt nut washer standoff"),
        ("add_fastener" | "fastener_info", "size") => list("M1.6 M2 M2.5 M3 M4 M5 M6 M8 M10 M12"),
        ("list_elements", "kind") => list("vertex edge face"),
        ("combine", "operation") => list("join cut intersect"),
        ("add_joint", "kind") => list("hinge slider"),
        ("set_cam_curve", "between") => list("stop through straight"),
        ("list_devices", "family") => list("raspberry_pi arduino esp32 esp8266 pico display sensor module other"),
        ("add_enclosure", "lid") => list("lipped flat none"),
        ("add_enclosure" | "fit_device", "posts") => list("pilot bolt peg"),
        ("list_materials" | "recommend_material", "process") => list("fdm resin sls"),
        ("estimate_strength", "axis" | "layer_direction" | "load_dir") | ("snapshot", "cut_axis") => list("x y z"),
        ("estimate_strength", "fixed_end") => list("min max"),
        ("estimate_strength", "load") => list("tension compression cantilever supported"),
        ("export", "format") => list("3mf stl obj glb ply step"),
        ("snapshot", "view") => list("iso front back left right top bottom"),
        ("snap_parts", "side") => list("top bottom left right front back"),
        ("add_cam", "kind") => list("eccentric harmonic snail"),
        ("add_boss", "kind") => list("heat_set self_tap through"),
        ("run_mechanism", _) => running::choices(tool, field),
        ("add_test_print" | "compare_test_print", _) => trying::choices(field),
        ("spring_info", "kind") => list("coil spiral leaf"),
        ("cut_connector", "kind") => crate::extras::CONNECTORS.iter().map(|c| c.0.to_string()).collect(),
        ("estimate_strength" | "spring_info" | "add_beam" | "add_gearbox", "material") => materials().collect(),
        ("set_material", "material") => std::iter::once(String::new()).chain(materials()).collect(),
        _ => match [parts::choices(tool, field), storage::choices(tool, field), pieces::choices(tool, field), hoses::choices(tool, field), clamped::choices(tool, field), curved::choices(tool, field), traced::choices(tool, field), drive::choices(tool, field)].concat().as_str() {
            "" => spring::choices(tool, field).unwrap_or_else(|| [fitted::choices(tool, field), geared::choices(tool, field)].concat()),
            own => list(own),
        },
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Place {
    position: Option<[f64; 3]>,
    rotation: Option<[f64; 3]>,
    center: Option<[f64; 3]>,
    direction: Option<[f64; 3]>,
    name: Option<String>,
    wall: Option<f64>,
    open_top: Option<bool>,
    infill: Option<f64>,
    color: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct GearArgs {
    teeth: u32,
    module: Option<f64>,
    kind: Option<String>,
    thickness: Option<f64>,
    bore: Option<f64>,
    pressure_angle: Option<f64>,
    backlash: Option<f64>,
    helix_angle: Option<f64>,
    length: Option<f64>,
    diameter_factor: Option<f64>,
    bevel_mate_teeth: Option<u32>,
    shaft_angle: Option<f64>,
    spiral_angle: Option<f64>,
    crown_mate_teeth: Option<u32>,
    flank_points: Option<u32>,
    mate_teeth: Option<u32>,
    shaft: Option<String>,
    shaft_flat: Option<f64>,
    shaft_clearance: Option<f64>,
    hub_diameter: Option<f64>,
    hub_height: Option<f64>,
    hub_screw: Option<f64>,
    web: Option<String>,
    web_count: Option<u32>,
    rim: Option<f64>,
    smallest_mate: Option<u32>,
    starts: Option<u32>,
    left_hand: Option<bool>,
}

fn bad(msg: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(msg.into())
}

fn arg<T: serde::de::DeserializeOwned>(args: &Value, name: &str) -> Result<Option<T>> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => serde_json::from_value(v.clone()).map(Some).map_err(|e| bad(format!("argument `{name}`: {e}"))),
    }
}

fn need<T: serde::de::DeserializeOwned>(args: &Value, name: &str) -> Result<T> {
    arg(args, name)?.ok_or_else(|| bad(format!("argument `{name}` is required")))
}

/// Arguments are named, so a list or a bare number would be read as "no
/// arguments at all" and the call would fail with a misleading message.
/// Nothing at all (null) counts as no arguments.
fn object_args(args: &Value) -> Result<()> {
    if args.is_object() || args.is_null() {
        Ok(())
    } else {
        Err(bad("the arguments must be an object, like {\"teeth\": 20}"))
    }
}

/// Refuse to write a file under another ending than its kind has: a
/// project saved as `part.stl` would not open anywhere.
fn ends_in(path: &Path, ext: &str, what: &str) -> Result<()> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
        Ok(())
    } else {
        Err(bad(format!("{what} is saved as a .{ext} file; give a `path` ending in .{ext}")))
    }
}

fn parse_color(s: &str) -> Result<[u8; 3]> {
    let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    let n = hex.and_then(|h| u32::from_str_radix(h, 16).ok()).ok_or_else(|| bad(format!("`{s}` is not a colour; write it like #d9a441")))?;
    let [_, r, g, b] = n.to_be_bytes();
    Ok([r, g, b])
}

const PLATE_DEPTH: Field = ("plate_depth", "number", "Depth of the plate, mm. With it, parts that find no room go onto more plates, in a row to the right of the first and a fifth of a plate apart, and stand in the middle of each. Without it there is one plate, as deep as needed.", false);
const PLATE_EDGE: Field = ("plate_edge", "number", "Kept free along the edges of the plate, mm. Default 0.", false);

const PLATE_TURN: Field = ("turn", "boolean", "Parts may be given a quarter turn on the plate where that saves a plate. Needs `plate_depth`. Default false.", false);
const PLATE_TOWER: Field = ("tower", "number", "The side of a square at the back left corner of every plate that is kept free, mm: room for the purge tower of a print in several colours. Default 0.", false);

/// Width of the plate, and what stays free at its edges.
fn plate(args: &Value) -> Result<[f64; 2]> {
    let (width, edge) = (arg::<f64>(args, "plate_width")?.unwrap_or(220.0), arg::<f64>(args, "plate_edge")?.unwrap_or(0.0));
    let least = arg::<f64>(args, "plate_depth")?.unwrap_or(width).min(width);
    if !(least > 0.0 && edge >= 0.0 && 2.0 * edge < least) {
        return Err(bad("the plate needs a width and a depth above 0, and more than its free edges"));
    }
    Ok([width, edge])
}

fn round(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn r3(v: [f64; 3]) -> [f64; 3] {
    v.map(round)
}

/// A project held in memory, driven by tool calls.
pub struct Session {
    pub doc: Document,
    pub path: Option<PathBuf>,
    /// The printer and material that kinds of fit are turned into gaps for.
    pub printer: crate::fits::Conditions,
    fonts: Box<dyn FontProvider + Send + Sync>,
    /// Solids built so far, so that one is made again only when its part
    /// has changed.
    built: Mutex<HashMap<Id, Arc<Built>>>,
    /// Collisions found so far.
    clashes: Mutex<Finder>,
    font_names: Vec<String>,
    /// Every call that changed the project since it was new or opened, in
    /// order: replayed on an empty project, they rebuild it.
    log: Vec<Call>,
    /// The calls made inside the batch or script that is running.
    trace: Vec<Call>,
    // Each step also holds the file the project belonged to, so that
    // saving after an undo does not write over another project's file.
    undo: Vec<(Document, Vec<Call>, Option<PathBuf>)>,
    redo: Vec<(Document, Vec<Call>, Option<PathBuf>)>,
    checkpoints: Vec<(String, Document, Vec<Call>, Option<PathBuf>)>,
}

/// A project that was put aside, with its steps: see [`Session::set_aside`].
pub struct Aside {
    doc: Document,
    path: Option<PathBuf>,
    log: Vec<Call>,
    undo: Vec<(Document, Vec<Call>, Option<PathBuf>)>,
    redo: Vec<(Document, Vec<Call>, Option<PathBuf>)>,
    checkpoints: Vec<(String, Document, Vec<Call>, Option<PathBuf>)>,
}

/// A part's solid with what it was made from.
struct Built {
    from: (Shape, Fill, crate::form::Form),
    solid: Result<Arc<Solid>>,
    /// Its surface, prepared for collision checks when first needed.
    skin: OnceLock<Arc<Skin>>,
}

impl Built {
    fn body(&self, id: Id, pose: glam::DMat4) -> Option<Body> {
        let solid = self.solid.as_ref().ok()?.clone();
        let skin = self.skin.get_or_init(|| Arc::new(Skin::new(&solid.mesh()))).clone();
        Some(Body { id, solid, skin, pose })
    }
}

/// Move a part in the world together with its own joints. `carry` is what
/// the joints of the parts it sits on do to it: the move is turned back into
/// the part's own numbers.
fn shove(doc: &mut Document, id: Id, carry: glam::DMat4, by: glam::DMat4) {
    let by = carry.inverse() * by * carry;
    let turns = !by.transform_vector3(glam::DVec3::X).abs_diff_eq(glam::DVec3::X, 1e-12) || !by.transform_vector3(glam::DVec3::Y).abs_diff_eq(glam::DVec3::Y, 1e-12);
    if let Some(p) = doc.part_mut(id) {
        if turns {
            p.transform = crate::scene::to_transform(&(by * p.transform.matrix()));
        } else {
            p.transform.pos = by.transform_point3(p.transform.pos.into()).to_array();
        }
    }
    for j in doc.joints.iter_mut().filter(|j| j.part == id) {
        j.origin = by.transform_point3(j.origin.into()).to_array();
        if turns {
            j.axis = by.transform_vector3(j.axis.into()).to_array();
        }
    }
}

/// How parts are to be laid out, from the arguments of a call.
fn bed(args: &Value, gap: f64, width: f64, edge: f64) -> Result<crate::layout::Bed> {
    let depth = arg::<f64>(args, "plate_depth")?;
    let tower = arg::<f64>(args, "tower")?.unwrap_or(0.0);
    if !(0.0..=width / 2.0).contains(&tower) {
        return Err(bad("`tower` must be from 0 to half the width of the plate"));
    }
    Ok(crate::layout::Bed { wide: width - 2.0 * edge, deep: depth.map(|d| d - 2.0 * edge), gap, turn: arg(args, "turn")?.unwrap_or(false), tower: (tower - edge).max(0.0) })
}

/// A tool name with its arguments.
type Call = (String, Value);

/// Steps of undo kept.
const HISTORY: usize = 100;

/// Tools that manage the session itself and so cannot run inside a batch
/// or a script.
const OUTER_ONLY: [&str; 8] = ["batch", "run_script", "undo", "redo", "checkpoint", "restore_checkpoint", "new_project", "open_project"];

/// Replace `"$2.id"`-style text in batch arguments with values from the
/// results of earlier calls in the same batch.
///
/// Only `$` + a number, then `.name` steps of letters, digits or `_`, is a
/// reference, so ordinary text such as "$ off" or "$5 each" stays text. For
/// text that does look like a reference, write `$$`: "$$5" gives "$5".
fn resolve(value: &Value, results: &[Value]) -> Result<Value> {
    fn is_reference(s: &str) -> bool {
        let Some(rest) = s.strip_prefix('$') else { return false };
        let mut steps = rest.split('.');
        steps.next().is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            && steps.all(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    }
    Ok(match value {
        Value::String(s) if s.starts_with("$$") => Value::String(s[1..].to_string()),
        Value::String(s) if is_reference(s) => {
            let mut path = s[1..].split('.');
            let index: usize = path.next().and_then(|i| i.parse().ok()).ok_or_else(|| bad(format!("`{s}` is not a reference; write it like $0.id")))?;
            let mut at = results.get(index).ok_or_else(|| bad(format!("`{s}` refers to call {index}, which has not run yet")))?;
            for key in path {
                at = match key.parse::<usize>() {
                    Ok(i) if at.is_array() => at.get(i),
                    _ => at.get(key),
                }
                .ok_or_else(|| bad(format!("`{s}`: there is no `{key}` in that result")))?;
            }
            at.clone()
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| resolve(v, results)).collect::<Result<_>>()?),
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| Ok((k.clone(), resolve(v, results)?))).collect::<Result<_>>()?),
        other => other.clone(),
    })
}

/// Points spread evenly over a ball, pushed in and out at random: the
/// corners of a rock. The same seed always gives the same rock.
fn rock_points(size: [f64; 3], seed: u64, roughness: f64, count: u32) -> Vec<[f64; 3]> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0x1234_5678_9ABC_DEF1);
    let mut random = move || {
        // xorshift: small, fast and repeatable everywhere.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    let n = count.clamp(8, 400);
    let golden = std::f64::consts::PI * (3.0 - 5.0f64.sqrt());
    let mut points: Vec<[f64; 3]> = (0..n)
        .map(|i| {
            let z = 1.0 - 2.0 * (f64::from(i) + 0.5) / f64::from(n);
            let ring = (1.0 - z * z).sqrt();
            let turn = golden * f64::from(i) + random() * 0.6;
            let reach = 1.0 - roughness.clamp(0.0, 0.9) * random();
            [turn.cos() * ring * reach * size[0] / 2.0, turn.sin() * ring * reach * size[1] / 2.0, z * reach * size[2] / 2.0]
        })
        .collect();
    // Rest it on the plate.
    let low = points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    for p in &mut points {
        p[2] -= low;
    }
    points
}

impl Session {
    pub fn new(fonts: Box<dyn FontProvider + Send + Sync>, font_names: Vec<String>) -> Self {
        Self { doc: Document::default(), path: None, printer: Default::default(), fonts, built: Default::default(), clashes: Default::default(), font_names, log: Vec::new(), trace: Vec::new(), undo: Vec::new(), redo: Vec::new(), checkpoints: Vec::new() }
    }

    /// Put the project aside with all its steps, and go on with an empty one.
    pub fn set_aside(&mut self) -> Aside {
        Aside {
            doc: std::mem::take(&mut self.doc),
            path: self.path.take(),
            log: std::mem::take(&mut self.log),
            undo: std::mem::take(&mut self.undo),
            redo: std::mem::take(&mut self.redo),
            checkpoints: std::mem::take(&mut self.checkpoints),
        }
    }

    /// Take a project up again where it was put aside.
    pub fn take_up(&mut self, aside: Aside) {
        Aside { doc: self.doc, path: self.path, log: self.log, undo: self.undo, redo: self.redo, checkpoints: self.checkpoints } = aside;
    }

    /// Go on with a project as somebody else has left it. The steps taken
    /// before belong to another state and are forgotten; what was built is
    /// kept for the parts that are still the same.
    pub fn take_over(&mut self, doc: Document, path: Option<PathBuf>) {
        (self.doc, self.path) = (doc, path);
        self.undo.clear();
        self.redo.clear();
        self.checkpoints.clear();
        self.log.clear();
    }

    fn part(&self, id: Id) -> Result<&Part> {
        self.doc.part(id).ok_or_else(|| bad(format!("there is no part with id {id}; call list_parts")))
    }

    /// The part as an editable mesh: its own if it is one already.
    fn edit_mesh(&self, id: Id) -> Result<crate::edit::EditMesh> {
        let part = self.part(id)?;
        match &part.shape {
            Shape::Mesh(mesh) => Ok(mesh.clone()),
            _ => crate::edit::EditMesh::open(&self.solid(part)?),
        }
    }

    /// Lay parts out on the plate, each resting on Z = 0. Says the width and
    /// depth used, how many plates, and what was turned. With a depth, what
    /// finds no room goes onto more plates, and on each the parts stand in
    /// the middle.
    fn arrange(&mut self, ids: &[Id], width: f64, bed: &crate::layout::Bed) -> Result<Value> {
        // What the joints of the parts it sits on do to a part, and how many
        // such parts there are.
        let carry = |doc: &Document, part: &Part| {
            let (mut carry, mut steps) = (glam::DMat4::IDENTITY, 0);
            let mut at = part.parent.and_then(|p| doc.part(p));
            while let (Some(p), true) = (at, steps < 64) {
                carry = doc.motion_of(p.id) * carry;
                at = p.parent.and_then(|p| doc.part(p));
                steps += 1;
            }
            (carry, steps)
        };
        // Measured where the part really is: one that sits on another part,
        // or is turned by a joint, is not where its own numbers say.
        let boxed = |s: &Self, id: Id| -> Result<(glam::DVec3, glam::DVec3)> {
            let part = s.part(id)?;
            Ok(s.solid(part)?.transformed(&s.doc.pose(part)).bounds())
        };
        let mut sizes = Vec::new();
        for id in ids {
            let (lo, hi) = boxed(self, *id)?;
            sizes.push([hi.x - lo.x, hi.y - lo.y]);
        }
        let laid = crate::layout::lay(&sizes, bed);
        let whole = self.doc.parts.iter().filter(|p| p.visible && !p.shape.is_bought()).all(|p| ids.contains(&p.id));
        let mut plates = self.doc.plates.filter(|_| !whole).unwrap_or_else(|| crate::scene::Plates::of_width(width));
        if bed.deep.is_some() {
            plates.count = plates.count.max(laid.used.len() as u32);
            self.doc.plates = (plates.count > 1).then_some(plates);
        }
        // What carries others goes first: where it ends up decides where
        // those are then.
        let mut order: Vec<usize> = (0..ids.len()).collect();
        order.sort_by_key(|i| self.doc.part(ids[*i]).map_or(0, |p| carry(&self.doc, p).1));
        for i in order {
            let (id, place) = (ids[i], laid.places[i]);
            let (x, y) = match bed.deep {
                Some(deep) => (place.at[0] - bed.wide / 2.0 + plates.middle(place.plate), place.at[1] - deep / 2.0),
                None => (place.at[0], place.at[1]),
            };
            let carry = carry(&self.doc, self.part(id)?).0;
            if place.turned {
                shove(&mut self.doc, id, carry, glam::DMat4::from_rotation_z(std::f64::consts::FRAC_PI_2));
            }
            let (lo, _) = boxed(self, id)?;
            shove(&mut self.doc, id, carry, glam::DMat4::from_translation(glam::DVec3::new(x - lo.x, y - lo.y, -lo.z)));
        }
        let most = |i: usize| round(laid.used.iter().fold(0.0, |m, u| u[i].max(m)));
        let turned: Vec<Id> = (0..ids.len()).filter(|i| laid.places[*i].turned).map(|i| ids[i]).collect();
        let mut out = json!({"plate_used": [most(0), most(1)], "plates": self.doc.plates.map_or(1, |p| p.count)});
        if !turned.is_empty() {
            out["turned"] = json!(turned);
        }
        Ok(out)
    }

    /// Every visible part that can be printed, as it is written to a file
    /// (stand-in boards left out), with its colour and material.
    pub fn print_parts(&self) -> Result<(Vec<(String, crate::TriMesh)>, Vec<export::Finish>)> {
        let (mut meshes, mut finishes) = (Vec::new(), Vec::new());
        for part in self.doc.parts.iter().filter(|p| p.visible && !p.shape.is_bought()) {
            let mesh = self.solid(&part.at_rest())?.transformed(&self.doc.pose(part)).print_mesh();
            if !mesh.report().is_printable() {
                return Err(bad(format!("part {} ({}) is not a closed solid and was not exported", part.id, part.name)));
            }
            meshes.push((part.name.clone(), mesh));
            finishes.push(part.finish());
        }
        if meshes.is_empty() {
            return Err(KernelError::Empty);
        }
        Ok((meshes, finishes))
    }

    fn solid(&self, part: &Part) -> Result<Solid> {
        self.built(part).solid.clone().map(|s| Solid::clone(&s))
    }

    /// The part's solid, made now or kept from before.
    fn built(&self, part: &Part) -> Arc<Built> {
        let kept = |map: &HashMap<Id, Arc<Built>>| map.get(&part.id).filter(|b| b.from.0 == part.shape && b.from.1 == part.fill && b.from.2 == part.form).cloned();
        if let Some(b) = kept(&self.built.lock().unwrap_or_else(|e| e.into_inner())) {
            return b;
        }
        let made = Arc::new(Built { from: (part.shape.clone(), part.fill, part.form), solid: part.solid(self.fonts.as_ref()).map(Arc::new), skin: OnceLock::new() });
        let mut map = self.built.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|id, _| self.doc.part(*id).is_some());
        map.insert(part.id, made.clone());
        made
    }

    /// Every part's solid, made on several cores where it has to be made.
    fn build_all(&self) -> Vec<Arc<Built>> {
        in_parallel(self.doc.parts.len(), |i| self.built(&self.doc.parts[i]))
    }

    /// The visible parts where they stand now, ready for collision checks.
    fn bodies(&self) -> Vec<Body> {
        let parts: Vec<&Part> = self.doc.parts.iter().filter(|p| p.visible).collect();
        in_parallel(parts.len(), |i| self.built(parts[i]).body(parts[i].id, self.doc.pose(parts[i]))).into_iter().flatten().collect()
    }

    fn clashes(&self) -> Value {
        self.clashes_except(&[], true)
    }

    /// Collisions, leaving out the listed pairs and, with `attached`,
    /// parts that are attached to each other (a head and its horns are
    /// meant to touch).
    fn clashes_except(&self, ignore: &[[Id; 2]], attached: bool) -> Value {
        let name = |id| self.doc.part(id).map_or(String::new(), |p| p.name.clone());
        let related = |a: Id, b: Id| attached && (self.doc.descendants(a).contains(&b) || self.doc.descendants(b).contains(&a));
        let skip = |a: Id, b: Id| ignore.iter().any(|p| (p[0] == a && p[1] == b) || (p[0] == b && p[1] == a)) || related(a, b);
        let mut finder = self.clashes.lock().unwrap_or_else(|e| e.into_inner());
        finder.keep(|id| self.doc.part(id).is_some());
        finder
            .find(&self.bodies(), 0.01, &skip)
            .iter()
            .map(|c| json!({"a": c.a, "a_name": name(c.a), "b": c.b, "b_name": name(c.b), "overlap_mm3": round(c.volume)}))
            .collect()
    }

    fn summary(&self, part: &Part, full: bool) -> Value {
        let mut v = json!({
            "id": part.id,
            "name": part.name,
            "kind": part.shape.kind(),
            "position": r3(part.transform.pos),
            "rotation": r3(part.transform.rot_deg),
            "visible": part.visible,
        });
        if let Some(parent) = part.parent {
            v["parent"] = json!(parent);
        }
        if part.locked {
            v["locked"] = json!(true);
        }
        if part.see_through {
            v["see_through"] = json!(true);
        }
        match self.solid(part) {
            Ok(solid) => {
                let world = solid.transformed(&self.doc.pose(part));
                let report = solid.mesh().report();
                let (lo, hi) = world.bounds();
                v["size"] = json!(r3((hi - lo).to_array()));
                v["print_ready"] = json!(report.is_printable());
                if full {
                    v["bounds"] = json!({"min": r3(lo.to_array()), "max": r3(hi.to_array())});
                    v["volume_mm3"] = json!(round(report.volume));
                    v["surface_area_mm2"] = json!(round(solid.surface_area()));
                    v["triangles"] = json!(report.triangles);
                    v["open_edges"] = json!(report.open_edges);
                    v["non_manifold_edges"] = json!(report.non_manifold_edges);
                }
            }
            Err(e) => {
                v["print_ready"] = json!(false);
                v["error"] = json!(e.to_string());
            }
        }
        if full {
            v["shape"] = serde_json::to_value(&part.shape).unwrap_or(Value::Null);
            v["fill"] = serde_json::to_value(part.fill).unwrap_or(Value::Null);
            if !part.formulas.is_empty() {
                v["formulas"] = named::told(&part.formulas);
            }
            if !part.form.is_plain() {
                v["form"] = serde_json::to_value(part.form).unwrap_or(Value::Null);
            }
            v["color"] = json!(format!("#{:02x}{:02x}{:02x}", part.color[0], part.color[1], part.color[2]));
            if let Some(j) = self.doc.joint_of(part.id) {
                v["joint"] = json!(j.id);
                if self.doc.joints_of(part.id).nth(1).is_some() {
                    v["joints"] = json!(self.doc.joints_of(part.id).map(|j| j.id).collect::<Vec<_>>());
                }
            }
        }
        v
    }

    /// Add a shape with the common placement arguments; returns its summary.
    fn place(&mut self, shape: Shape, args: &Value) -> Result<Value> {
        let p: Place = serde_json::from_value(Value::Object(
            args.as_object().cloned().unwrap_or_default().into_iter().filter(|(k, _)| PLACE.iter().any(|f| f.0 == k)).collect(),
        ))
        .map_err(|e| bad(e.to_string()))?;
        let fill = match p.wall {
            Some(w) if w > 0.0 && shape.supports_shell() => {
                Fill::Shell { wall: w, open_top: p.open_top.unwrap_or(true), infill: p.infill.unwrap_or(0.0) / 100.0 }
            }
            Some(w) if w > 0.0 => return Err(bad(format!("a {} cannot be hollow", shape.kind()))),
            _ => Fill::Solid,
        };
        // Refuse shapes that cannot be built, rather than adding a broken part.
        let solid = build(&shape, &fill, self.fonts.as_ref())?;
        let color = p.color.as_deref().map(parse_color).transpose()?;
        let mut transform = Transform { pos: p.position.unwrap_or_default(), rot_deg: p.rotation.unwrap_or_default() };
        if let Some(d) = p.direction {
            if p.rotation.is_some() {
                return Err(bad("give `rotation` or `direction`, not both"));
            }
            let dir = glam::DVec3::from_array(d).try_normalize().ok_or_else(|| bad("`direction` has no length"))?;
            let turn = glam::DMat4::from_quat(glam::DQuat::from_rotation_arc(glam::DVec3::Z, dir));
            transform.rot_deg = crate::scene::to_transform(&turn).rot_deg;
        }
        if let Some(c) = p.center {
            if p.position.is_some() {
                return Err(bad("give `position` or `center`, not both"));
            }
            let (lo, hi) = solid.bounds();
            let middle = Transform { pos: [0.0; 3], rot_deg: transform.rot_deg }.matrix().transform_vector3((lo + hi) / 2.0);
            transform.pos = (glam::DVec3::from_array(c) - middle).to_array();
        }
        let id = self.doc.add(shape, fill, transform);
        if let Some(part) = self.doc.part_mut(id) {
            if let Some(name) = p.name {
                part.name = name;
            }
            if let Some(c) = color {
                part.color = c;
            }
        }
        Ok(self.summary(self.part(id)?, true))
    }

    /// Run one tool. Errors are sentences a person or an agent can act on.
    pub fn call(&mut self, tool: &str, args: &Value) -> Result<Value> {
        if !tools().iter().any(|t| t.name == tool) {
            return Err(bad(format!("unknown tool `{tool}`")));
        }
        object_args(args)?;
        match tool {
            "undo" | "redo" => {
                let (from, to) = if tool == "undo" { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
                let Some((doc, log, path)) = from.pop() else {
                    return Err(bad(format!("there is nothing to {tool}")));
                };
                to.push((std::mem::replace(&mut self.doc, doc), std::mem::replace(&mut self.log, log), std::mem::replace(&mut self.path, path)));
                return Ok(json!({"parts": self.doc.parts.len(), "undo_steps": self.undo.len(), "redo_steps": self.redo.len()}));
            }
            "checkpoint" => {
                let name: String = need(args, "name")?;
                self.checkpoints.retain(|c| c.0 != name);
                self.checkpoints.push((name, self.doc.clone(), self.log.clone(), self.path.clone()));
                return Ok(json!({"checkpoints": self.checkpoints.iter().map(|c| c.0.clone()).collect::<Vec<_>>()}));
            }
            "restore_checkpoint" => {
                let name: String = need(args, "name")?;
                let Some((_, doc, log, path)) = self.checkpoints.iter().find(|c| c.0 == name).cloned() else {
                    let known: Vec<&str> = self.checkpoints.iter().map(|c| c.0.as_str()).collect();
                    return Err(bad(format!("there is no checkpoint called `{name}`; there are: {}", if known.is_empty() { "none".to_string() } else { known.join(", ") })));
                };
                self.undo.push((std::mem::replace(&mut self.doc, doc), std::mem::replace(&mut self.log, log), std::mem::replace(&mut self.path, path)));
                self.redo.clear();
                return Ok(json!({"restored": name, "parts": self.doc.parts.len()}));
            }
            _ => {}
        }
        // A failed call must leave the project exactly as it was.
        let before = self.doc.clone();
        let log_before = self.log.clone();
        let path_before = self.path.clone();
        self.trace.clear();
        let result = crate::guarded(|| {
            let mut out = self.dispatch(tool, args)?;
            self.go_along(tool, &before, &mut out);
            Ok(out)
        });
        if result.is_err() {
            self.doc = before;
            self.path = path_before;
        } else {
            let fresh = tool == "new_project" || (tool == "run_script" && args.get("fresh").and_then(Value::as_bool).unwrap_or(false));
            if fresh {
                self.log.clear();
            }
            if tool == "open_project" {
                // The script of a loaded project starts by loading it.
                self.log = vec![(tool.to_string(), args.clone())];
            } else if self.doc != before {
                if !self.trace.is_empty() {
                    let inner = std::mem::take(&mut self.trace);
                    self.log.extend(inner);
                } else if tool != "new_project" {
                    self.log.push((tool.to_string(), args.clone()));
                }
            }
            if self.doc != before {
                self.undo.push((before, log_before, path_before));
                if self.undo.len() > HISTORY {
                    self.undo.remove(0);
                }
                self.redo.clear();
            }
        }
        self.trace.clear();
        result
    }

    /// One call made from inside a batch or a script.
    fn inner(&mut self, tool: &str, args: &Value) -> Result<Value> {
        let all = tools();
        let Some(spec) = all.iter().find(|t| t.name == tool) else {
            return Err(bad(format!("unknown tool `{tool}`")));
        };
        if OUTER_ONLY.contains(&tool) {
            return Err(bad(format!("`{tool}` cannot be used inside a batch or a script")));
        }
        object_args(args)?;
        let changed = self.doc.clone();
        let mut out = self.dispatch(tool, args)?;
        self.go_along(tool, &changed, &mut out);
        if !spec.read_only && self.doc != changed {
            self.trace.push((tool.to_string(), args.clone()));
        }
        Ok(out)
    }

    fn dispatch_plain(&mut self, tool: &str, args: &Value) -> Result<Value> {
        let seg = |default: u32| -> Result<u32> { Ok(arg::<u32>(args, "segments")?.unwrap_or(default)) };
        match tool {
            "new_project" => {
                self.doc = Document::default();
                self.path = None;
                Ok(json!({"parts": 0}))
            }
            "open_project" => {
                let path: PathBuf = need::<String>(args, "path")?.into();
                let text = std::fs::read_to_string(&path).map_err(|e| KernelError::Io(format!("{}: {e}", path.display())))?;
                self.doc = Document::from_json(&text)?;
                self.path = Some(path);
                Ok(json!({"parts": self.doc.parts.len(), "joints": self.doc.joints.len()}))
            }
            "save_project" => {
                let path = arg::<String>(args, "path")?.map(PathBuf::from).or_else(|| self.path.clone());
                let path = path.ok_or_else(|| bad("give a `path`: this project has not been saved before"))?;
                ends_in(&path, "gpb", "a project")?;
                licence::write(&path, licence::project_text(&self.doc)?.as_bytes())?;
                self.path = Some(path.clone());
                Ok(json!({"path": path}))
            }
            "list_parts" => {
                self.build_all();
                Ok(json!({"parts": self.doc.parts.iter().map(|p| self.summary(p, false)).collect::<Vec<_>>()}))
            }
            "get_part" => Ok(self.summary(self.part(need(args, "id")?)?, true)),
            "add_box" => {
                let size = [need(args, "width")?, need(args, "depth")?, need(args, "height")?];
                self.place(Shape::Box { size }, args)
            }
            "add_cylinder" => {
                let d: f64 = need(args, "diameter")?;
                let top = arg::<f64>(args, "top_diameter")?.unwrap_or(d);
                self.place(Shape::Cylinder { radius: d / 2.0, top_radius: top / 2.0, height: need(args, "height")?, segments: seg(48)? }, args)
            }
            "add_sphere" => match arg::<[f64; 3]>(args, "size")? {
                Some(s) => self.place(Shape::Ellipsoid { radii: s.map(|v| v / 2.0), segments: seg(32)? }, args),
                None => {
                    let d: f64 = need(args, "diameter")?;
                    self.place(Shape::Sphere { radius: d / 2.0, segments: seg(32)? }, args)
                }
            },
            "add_pyramid" => {
                let d: f64 = need(args, "diameter")?;
                let shape = Shape::Pyramid {
                    sides: need(args, "sides")?,
                    radius: d / 2.0,
                    top_scale: arg(args, "top_scale")?.unwrap_or(0.0),
                    height: need(args, "height")?,
                };
                self.place(shape, args)
            }
            "add_extrusion" => {
                let rect = arg::<[f64; 2]>(args, "rect")?;
                let circle = arg::<f64>(args, "circle_diameter")?;
                let polygon = arg::<Vec<[f64; 2]>>(args, "polygon")?;
                let path = arg::<Vec<[f64; 2]>>(args, "path")?;
                let given = [rect.is_some(), circle.is_some(), polygon.is_some(), path.is_some()].iter().filter(|b| **b).count();
                if given != 1 {
                    return Err(bad("give exactly one of `rect`, `circle_diameter`, `polygon` or `path`"));
                }
                let profile = if let Some([w, h]) = rect {
                    Profile::Rect { w, h, radius: arg(args, "corner_radius")?.unwrap_or(0.0) }
                } else if let Some(d) = circle {
                    Profile::circle(d / 2.0)
                } else if let Some(points) = polygon {
                    Profile::Polygon { points }
                } else {
                    Profile::Path {
                        points: path.unwrap_or_default(),
                        width: arg(args, "path_width")?.ok_or_else(|| bad("`path` needs `path_width`"))?,
                        closed: arg(args, "path_closed")?.unwrap_or(false),
                    }
                };
                let shape = Shape::Extrude {
                    profile,
                    height: need(args, "height")?,
                    top_scale: arg(args, "top_scale")?.unwrap_or(1.0),
                    twist_deg: arg(args, "twist")?.unwrap_or(0.0),
                    segments: seg(48)?,
                };
                self.place(shape, args)
            }
            "add_text" => {
                let font = match arg::<String>(args, "font")? {
                    Some(f) => f.to_lowercase(),
                    None => ["arialbd", "arial", "dejavusans-bold", "dejavusans"]
                        .iter()
                        .find(|n| self.font_names.iter().any(|f| f == *n))
                        .map(|n| (*n).to_owned())
                        .or_else(|| self.font_names.first().cloned())
                        .ok_or_else(|| KernelError::Font("no fonts were found on this computer".into()))?,
                };
                let shape = Shape::Text {
                    text: need(args, "text")?,
                    font,
                    size: arg(args, "size")?.unwrap_or(16.0),
                    height: arg(args, "height")?.unwrap_or(2.0),
                    style: crate::text::TextStyle {
                        bevel: arg(args, "bevel")?.unwrap_or(0.0),
                        round: arg(args, "round")?.unwrap_or(0.0),
                        weight: arg(args, "weight")?.unwrap_or(0.0),
                        bend: arg(args, "bend")?.unwrap_or_default(),
                    },
                };
                self.place(shape, args)
            }
            "list_fonts" => {
                let filter = arg::<String>(args, "contains")?.unwrap_or_default().to_lowercase();
                let names: Vec<&String> = self.font_names.iter().filter(|n| n.contains(&filter)).collect();
                Ok(json!({"fonts": names}))
            }
            "add_fastener" => {
                use crate::fasteners::{FastenerKind, FastenerSpec, Head, MetricSize};
                let size = MetricSize::parse(&need::<String>(args, "size")?)?;
                let length = arg::<f64>(args, "length")?;
                let kind = match arg::<String>(args, "kind")?.as_deref().unwrap_or("bolt") {
                    "bolt" => {
                        let head = match arg::<String>(args, "head")?.as_deref().unwrap_or("socket_cap") {
                            "socket_cap" => Head::SocketCap,
                            "hex" => Head::Hex,
                            "countersunk" => Head::Countersunk,
                            "pan" => Head::Pan,
                            "none" => Head::None,
                            other => return Err(bad(format!("`{other}` is not a head; use socket_cap, hex, countersunk, pan or none"))),
                        };
                        FastenerKind::Bolt { head, length: length.unwrap_or(size.diameter() * 4.0) }
                    }
                    "nut" => FastenerKind::Nut,
                    "washer" => FastenerKind::Washer,
                    "standoff" => FastenerKind::Standoff { height: length.unwrap_or(6.0), outer: arg::<f64>(args, "outer")?.unwrap_or(size.diameter() + 3.0) },
                    other => return Err(bad(format!("`{other}` is not a fastener; use bolt, nut, washer or standoff"))),
                };
                let spec = FastenerSpec { size, kind, simplified: arg::<bool>(args, "simplified")?.unwrap_or(false), ..FastenerSpec::default() };
                self.place(Shape::Fastener(spec), args)
            }
            "fastener_info" => {
                let size = crate::fasteners::MetricSize::parse(&need::<String>(args, "size")?)?;
                serde_json::to_value(crate::fasteners::info(size)).map_err(|e| bad(e.to_string()))
            }
            "cut_fastener_holes" => {
                let bolt: Id = need(args, "bolt")?;
                let targets = match arg::<Vec<Id>>(args, "targets")? {
                    Some(t) => t,
                    None => {
                        // Everything the bolt overlaps.
                        let b = self.part(bolt)?;
                        let solid = self.solid(b)?.transformed(&self.doc.pose(b));
                        let mut hit = Vec::new();
                        for p in self.doc.parts.iter().filter(|p| p.id != bolt && p.visible && !p.locked) {
                            let other = self.solid(p)?.transformed(&self.doc.pose(p));
                            if solid.intersection_opt(&other).is_some_and(|i| i.volume() > 1e-6) {
                                hit.push(p.id);
                            }
                        }
                        hit
                    }
                };
                let cut = self.doc.cut_for_fastener(bolt, &targets, arg::<bool>(args, "thread")?.unwrap_or(true))?;
                // Make sure every result still builds; the caller's document is restored if not.
                for id in &cut {
                    self.solid(self.part(*id)?)?;
                }
                Ok(json!({"cut": cut}))
            }
            "add_gear" => {
                let g: GearArgs = serde_json::from_value(strip(args, &PLACE)).map_err(|e| bad(e.to_string()))?;
                self.place(Shape::Gear(gear_spec(&g)?), args)
            }
            "add_gear_pair" => {
                let g: GearArgs = serde_json::from_value(strip(args, &PLACE)).map_err(|e| bad(e.to_string()))?;
                let teeth = g.mate_teeth.ok_or_else(|| bad("argument `mate_teeth` is required"))?;
                let driver = gear_spec(&g)?.for_mate(teeth);
                let mut driven = driver.mate(teeth);
                if g.bore.is_none() {
                    driven.bore = driven.bore.min((driven.widest_hole() * 10.0).floor() / 10.0);
                }
                driven.check_hole()?;
                driver.build()?;
                driven.build()?;
                let at = arg::<[f64; 3]>(args, "position")?.unwrap_or_default();
                if !driver.is_cylindrical() {
                    let (joint, [a, b]) = self.doc.add_gear_pair(driver, driven, at)?;
                    let ratio = self.doc.links.iter().rfind(|l| l.driver == joint).map(|l| round(l.ratio));
                    return Ok(json!({
                        "driver": a, "driven": b, "driver_joint": joint, "ratio": ratio,
                        "note": "Turn the pair with set_joint on driver_joint; the driven gear follows.",
                    }));
                }
                let m = mesh_pair(&driver, &driven)?;
                let (joint, [a, b]) = self.doc.add_gear_pair(driver, driven, at)?;
                Ok(json!({
                    "driver": a, "driven": b, "driver_joint": joint,
                    "ratio": round(m.ratio), "center_distance": round(m.center_distance),
                    "note": "Turn the pair with set_joint on driver_joint; the driven gear follows.",
                }))
            }
            "gear_info" => {
                let g: GearArgs = serde_json::from_value(args.clone()).map_err(|e| bad(e.to_string()))?;
                let spec = gear_spec(&g)?;
                let mut v = json!({
                    "pitch_diameter": round(spec.pitch_radius() * 2.0),
                    "outer_diameter": round(spec.outer_radius() * 2.0),
                    "min_teeth_without_undercut": spec.min_teeth_without_undercut(),
                    "profile_shift": round(spec.profile_shift()),
                });
                if let Some(z) = g.mate_teeth {
                    let mut mate = spec.clone();
                    mate.teeth = z;
                    if let GearKind::Ring { .. } = spec.kind {
                        // The other gear runs inside.
                        mate.kind = GearKind::Spur;
                        let m = crate::gears::mesh_inside(&mate, &spec)?;
                        v["ratio"] = json!(round(1.0 / m.ratio));
                        v["center_distance"] = json!(round(m.center_distance));
                        return Ok(v);
                    }
                    if let GearKind::Helical { helix_deg } | GearKind::Herringbone { helix_deg } = &mut mate.kind {
                        *helix_deg = -*helix_deg;
                    }
                    let m = mesh_pair(&spec, &mate)?;
                    v["ratio"] = json!(round(m.ratio));
                    v["center_distance"] = json!(round(m.center_distance));
                }
                Ok(v)
            }
            "update_part" => {
                let id: Id = need(args, "id")?;
                self.part(id)?;
                let shape = arg::<Shape>(args, "shape")?;
                let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
                let (position, rotation) = (arg::<[f64; 3]>(args, "position")?, arg::<[f64; 3]>(args, "rotation")?);
                let (name, visible) = (arg::<String>(args, "name")?, arg::<bool>(args, "visible")?);
                let (locked, see_through) = (arg::<bool>(args, "locked")?, arg::<bool>(args, "see_through")?);
                let (wall, open_top, infill) = (arg::<f64>(args, "wall")?, arg::<bool>(args, "open_top")?, arg::<f64>(args, "infill")?);
                if wall.is_some_and(|w| !(w.is_finite() && w >= 0.0)) {
                    return Err(bad("`wall` must be 0 (solid) or more, in millimetres"));
                }
                if infill.is_some_and(|p| !(0.0..=100.0).contains(&p)) {
                    return Err(bad("`infill` is a percentage, from 0 to 100"));
                }
                let fonts = self.fonts.as_ref();
                let part = self.doc.part_mut(id).ok_or(KernelError::Empty)?;
                if let Some(s) = shape {
                    part.shape = s;
                }
                // Only when a wall is asked for here: a part that already has
                // one keeps working as before.
                if wall.is_some_and(|w| w > 0.0) && !part.shape.supports_shell() {
                    return Err(bad(format!("a {} cannot be hollow", part.shape.kind())));
                }
                if wall.is_some() || open_top.is_some() || infill.is_some() {
                    let (w0, o0, i0) = match part.fill {
                        Fill::Shell { wall, open_top, infill } => (wall, open_top, infill),
                        Fill::Solid => (0.0, true, 0.0),
                    };
                    let w = wall.unwrap_or(w0);
                    part.fill = if w > 0.0 {
                        Fill::Shell { wall: w, open_top: open_top.unwrap_or(o0), infill: infill.map_or(i0, |p| p / 100.0) }
                    } else {
                        Fill::Solid
                    };
                }
                part.solid(fonts)?;
                if let Some(p) = position {
                    part.transform.pos = p;
                }
                if let Some(r) = rotation {
                    part.transform.rot_deg = r;
                }
                if let Some(n) = name {
                    part.name = n;
                }
                if let Some(c) = color {
                    part.color = c;
                }
                if let Some(v) = visible {
                    part.visible = v;
                }
                part.locked = locked.unwrap_or(part.locked);
                part.see_through = see_through.unwrap_or(part.see_through);
                Ok(self.summary(self.part(id)?, true))
            }
            "delete_parts" => {
                let ids: Vec<Id> = need(args, "ids")?;
                for id in &ids {
                    self.part(*id)?;
                }
                self.doc.remove(&ids);
                Ok(json!({"deleted": ids.len(), "parts": self.doc.parts.len()}))
            }
            "duplicate_parts" => {
                let ids: Vec<Id> = need(args, "ids")?;
                for id in &ids {
                    self.part(*id)?;
                }
                let new = self.doc.duplicate(&ids, arg(args, "offset")?.unwrap_or([10.0, 10.0, 0.0]));
                Ok(json!({"ids": new}))
            }
            "list_elements" => {
                use crate::edit::{Element, ElementInfo};
                let mesh = self.edit_mesh(need(args, "id")?)?;
                let sharp_only = arg::<bool>(args, "sharp_only")?.unwrap_or(true);
                let v3 = |v: glam::DVec3| json!([v.x, v.y, v.z]);
                let kind = arg::<String>(args, "kind")?.unwrap_or_else(|| "edge".into());
                let list: Vec<Value> = match kind.as_str() {
                    "vertex" => mesh.vertices().iter().enumerate().map(|(i, p)| json!({"id": i, "position": v3(*p)})).collect(),
                    "edge" => (0..mesh.edges().len() as u32)
                        .filter_map(|i| match mesh.element_info(Element::Edge(i))? {
                            ElementInfo::Edge { length, dihedral_deg, convex, start, end } => {
                                if sharp_only && (dihedral_deg - 180.0).abs() < 20.0 {
                                    return None;
                                }
                                Some(json!({"id": i, "length": length, "angle_deg": dihedral_deg, "convex": convex, "start": v3(start), "end": v3(end)}))
                            }
                            _ => None,
                        })
                        .collect(),
                    "face" => (0..mesh.faces().len() as u32)
                        .filter_map(|i| match mesh.element_info(Element::Face(i))? {
                            ElementInfo::Face { area, perimeter, normal, centroid } => Some(json!({"id": i, "area": area, "perimeter": perimeter, "normal": v3(normal), "centre": v3(centroid)})),
                            _ => None,
                        })
                        .collect(),
                    other => return Err(bad(format!("`{other}` is not an element kind; use vertex, edge or face"))),
                };
                Ok(json!({"kind": kind, "count": list.len(), "elements": list}))
            }
            "chamfer_edges" | "fillet_edges" | "push_pull_face" => {
                let id: Id = need(args, "id")?;
                let mesh = self.edit_mesh(id)?;
                let solid = match tool {
                    "chamfer_edges" => mesh.chamfer(&need::<Vec<u32>>(args, "edges")?, need(args, "distance")?)?,
                    "fillet_edges" => mesh.fillet(&need::<Vec<u32>>(args, "edges")?, need(args, "radius")?, arg(args, "segments")?.unwrap_or(6))?,
                    _ => match arg::<f64>(args, "inset")? {
                        Some(inset) if inset > 0.0 => mesh.inset_push_pull(need(args, "face")?, inset, need(args, "distance")?)?,
                        _ => mesh.push_pull(need(args, "face")?, need(args, "distance")?)?,
                    },
                };
                self.doc.set_mesh(id, crate::edit::EditMesh::from_solid(&solid)?)?;
                Ok(self.summary(self.part(id)?, true))
            }
            "move_elements" => {
                use crate::edit::Element;
                let id: Id = need(args, "id")?;
                let mut elements: Vec<Element> = Vec::new();
                elements.extend(arg::<Vec<u32>>(args, "vertices")?.unwrap_or_default().into_iter().map(Element::Vertex));
                elements.extend(arg::<Vec<u32>>(args, "edges")?.unwrap_or_default().into_iter().map(Element::Edge));
                elements.extend(arg::<Vec<u32>>(args, "faces")?.unwrap_or_default().into_iter().map(Element::Face));
                if elements.is_empty() {
                    return Err(bad("give at least one of `vertices`, `edges` or `faces`"));
                }
                let d: [f64; 3] = need(args, "delta")?;
                let moved = self.edit_mesh(id)?.translate(&elements, glam::DVec3::from_array(d))?;
                let renumbered = moved.renumbered();
                self.doc.set_mesh(id, moved)?;
                let mut out = self.summary(self.part(id)?, true);
                out["ids_changed"] = json!(renumbered);
                Ok(out)
            }
            "split_edge" => {
                let id: Id = need(args, "id")?;
                let mesh = self.edit_mesh(id)?;
                let split = mesh.split_edge(need(args, "edge")?, arg(args, "t")?.unwrap_or(0.5))?;
                let vertex = split.vertices().len() - 1;
                self.doc.set_mesh(id, split)?;
                Ok(json!({"id": id, "vertex": vertex}))
            }
            "combine" => {
                let ids: Vec<Id> = need(args, "ids")?;
                for id in &ids {
                    self.part(*id)?;
                }
                let op = match need::<String>(args, "operation")?.as_str() {
                    "join" => BoolOp::Add,
                    "cut" => BoolOp::Subtract,
                    "intersect" => BoolOp::Intersect,
                    other => return Err(bad(format!("unknown operation `{other}`; use join, cut or intersect"))),
                };
                let id = self.doc.combine(&ids, op)?;
                let part = self.part(id)?;
                self.solid(part)?;
                Ok(self.summary(part, true))
            }
            "separate" => {
                let id: Id = need(args, "id")?;
                if !matches!(self.part(id)?.shape, Shape::Group { .. }) {
                    return Err(bad("that part was not made with combine"));
                }
                Ok(json!({"ids": self.doc.separate(id)}))
            }
            "add_joint" => {
                let part: Id = need(args, "part")?;
                let pos = self.part(part)?.transform.pos;
                let kind = match need::<String>(args, "kind")?.as_str() {
                    "hinge" => JointKind::Hinge,
                    "slider" => JointKind::Slider,
                    other => return Err(bad(format!("unknown joint kind `{other}`; use hinge or slider"))),
                };
                let axis = arg::<[f64; 3]>(args, "axis")?.unwrap_or([0.0, 0.0, 1.0]);
                if axis.iter().map(|v| v * v).sum::<f64>() < 1e-12 {
                    return Err(bad("`axis` cannot be [0, 0, 0]"));
                }
                let pivot = arg(args, "pivot")?.unwrap_or(pos);
                let id = if arg::<bool>(args, "keep")?.unwrap_or(false) { self.doc.add_another_joint(part, kind, pivot, axis) } else { self.doc.add_joint(part, kind, pivot, axis) };
                let (min, max) = (arg::<f64>(args, "min")?, arg::<f64>(args, "max")?);
                if let Some(j) = self.doc.joints.iter_mut().find(|j| j.id == id) {
                    match (min, max) {
                        (Some(lo), Some(hi)) => {
                            j.limited = true;
                            j.min = lo;
                            j.max = hi;
                        }
                        (None, None) => {}
                        _ => return Err(bad("give both `min` and `max`, or neither")),
                    }
                    j.opens = arg::<bool>(args, "opens")?.unwrap_or(false);
                }
                Ok(json!({"joint": id}))
            }
            "set_joint" => {
                let joint: Id = need(args, "joint")?;
                if !self.doc.joints.iter().any(|j| j.id == joint) {
                    return Err(bad(format!("there is no joint with id {joint}; call list_joints")));
                }
                if let Some(axis) = arg::<[f64; 3]>(args, "axis")? {
                    if glam::DVec3::from_array(axis).length() < 1e-9 {
                        return Err(bad("`axis` has no direction"));
                    }
                    if let Some(j) = self.doc.joints.iter_mut().find(|j| j.id == joint) {
                        j.axis = axis;
                    }
                }
                self.doc.drive(joint, need(args, "value")?);
                let value = self.doc.joints.iter().find(|j| j.id == joint).map_or(0.0, |j| j.value);
                Ok(json!({"joint": joint, "value": round(value), "collisions": self.clashes()}))
            }
            "remove_joint" => {
                let joint: Id = need(args, "joint")?;
                let before = self.doc.joints.len();
                self.doc.joints.retain(|j| j.id != joint);
                if self.doc.joints.len() == before {
                    return Err(bad(format!("there is no joint with id {joint}")));
                }
                self.doc.links.retain(|l| l.driver != joint && l.driven != joint);
                self.doc.tidy_springs();
                Ok(json!({"joints": self.doc.joints.len()}))
            }
            "link_joints" | "set_cam_curve" => {
                let (driver, driven): (Id, Id) = (need(args, "driver")?, need(args, "driven")?);
                if driver == driven {
                    return Err(bad("a joint cannot drive itself"));
                }
                for id in [driver, driven] {
                    if !self.doc.joints.iter().any(|j| j.id == id) {
                        return Err(bad(format!("there is no joint with id {id}; call list_joints")));
                    }
                }
                // Walking back from the driver must never arrive at the driven joint.
                let mut at = driver;
                for _ in 0..self.doc.links.len() {
                    match self.doc.links.iter().find(|l| l.driven == at) {
                        Some(l) if l.driver == driven => return Err(bad("that would make a loop: the driver already follows the driven joint")),
                        Some(l) => at = l.driver,
                        None => break,
                    }
                }
                let value = |id: Id| self.doc.joints.iter().find(|j| j.id == id).map_or(0.0, |j| j.value);
                if tool == "set_cam_curve" {
                    if self.doc.joints.iter().any(|j| j.id == driver && j.kind != JointKind::Hinge) {
                        return Err(bad("the driver of a cam curve must turn: give a hinge"));
                    }
                    let points: Vec<[f64; 2]> = need(args, "points")?;
                    let between = arg::<String>(args, "between")?.unwrap_or_else(|| "stop".into());
                    let curve = crate::linkage::motion_curve(&points, &between)?;
                    let step = 360.0 / curve.len() as f64;
                    let steepest = (0..curve.len()).map(|i| ((curve[(i + 1) % curve.len()] - curve[i]) / step, i)).max_by(|a, b| a.0.abs().total_cmp(&b.0.abs())).unwrap_or_default();
                    let (low, high) = curve.iter().fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
                    let mut out = json!({"driver": driver, "driven": driven, "lowest": round(low), "highest": round(high), "steepest_per_degree": round(steepest.0), "steepest_at": round(steepest.1 as f64 * step)});
                    if let Some(j) = self.doc.joints.iter().find(|j| j.id == driven && j.limited && (low < j.min.min(j.max) - 1e-6 || high > j.max.max(j.min) + 1e-6)) {
                        out["note"] = json!(format!("The curve goes beyond the limits of the driven joint ({} to {}); there the joint stops.", round(j.min), round(j.max)));
                    }
                    let mut link = crate::scene::Link::plain(driver, driven, 0.0);
                    link.curve = curve;
                    let lead = value(driver);
                    self.doc.links.retain(|l| l.driven != driven);
                    self.doc.links.push(link);
                    self.doc.drive(driver, lead);
                    return Ok(out);
                }
                let (lead, follow) = (value(driver), value(driven));
                let mut link = crate::scene::Link {
                    driver,
                    driven,
                    ratio: arg(args, "ratio")?.unwrap_or(1.0),
                    offset: 0.0,
                    swing: arg(args, "swing")?.unwrap_or(0.0),
                    cycles: arg(args, "cycles")?.unwrap_or(1.0),
                    phase: arg(args, "phase")?.unwrap_or(0.0),
                    curve: Vec::new(),
                };
                link.offset = match arg::<f64>(args, "offset")? {
                    Some(o) => o,
                    None => follow - link.at(lead),
                };
                self.doc.links.retain(|l| l.driven != driven);
                self.doc.links.push(link);
                self.doc.drive(driver, lead);
                Ok(json!({"driver": driver, "driven": driven, "links": self.doc.links.len()}))
            }
            "unlink_joint" => {
                let joint: Id = need(args, "joint")?;
                let before = self.doc.links.len();
                self.doc.links.retain(|l| l.driven != joint);
                if self.doc.links.len() == before {
                    return Err(bad(format!("joint {joint} is not driven by another joint")));
                }
                Ok(json!({"links": self.doc.links.len()}))
            }
            "list_joints" => {
                let joints: Vec<Value> = self
                    .doc
                    .joints
                    .iter()
                    .map(|j| {
                        let mut v = json!({
                            "id": j.id, "part": j.part,
                            "kind": if j.kind == JointKind::Hinge { "hinge" } else { "slider" },
                            "pivot": r3(j.origin), "axis": r3(j.axis), "value": round(j.value),
                        });
                        if j.limited {
                            v["min"] = json!(j.min);
                            v["max"] = json!(j.max);
                        }
                        let springs: Vec<Value> = self.doc.springs.iter().filter(|s| s.joint == j.id).map(|s| running::describe(&self.doc, s)).collect();
                        if !springs.is_empty() {
                            v["springs"] = json!(springs);
                        }
                        if let Some(l) = self.doc.links.iter().find(|l| l.driven == j.id) {
                            v["driven_by"] = json!({"joint": l.driver, "ratio": round(l.ratio)});
                            if !l.curve.is_empty() {
                                v["driven_by"]["follows_a_curve"] = json!(true);
                                let n = l.curve.len();
                                let sample: Vec<[f64; 2]> = (0..n.min(24)).map(|i| i * n / n.min(24)).map(|i| [round(i as f64 * 360.0 / n as f64), round(l.curve[i])]).collect();
                                v["driven_by"]["curve"] = json!(sample);
                            }
                            if l.swing != 0.0 {
                                v["driven_by"]["swing"] = json!(round(l.swing));
                                v["driven_by"]["cycles"] = json!(round(l.cycles));
                            }
                        }
                        v
                    })
                    .collect();
                Ok(json!({"joints": joints}))
            }
            "list_devices" => {
                let search = arg::<String>(args, "search")?.unwrap_or_default();
                let family = arg::<String>(args, "family")?;
                let found: Vec<&crate::devices::Device> = if search.trim().is_empty() { crate::devices::library().iter().collect() } else { crate::devices::search(&search) };
                let mut list = Vec::new();
                for d in found {
                    let fam = serde_json::to_value(d.family).map_err(|e| bad(e.to_string()))?;
                    if family.as_deref().is_some_and(|f| fam.as_str() != Some(f)) {
                        continue;
                    }
                    list.push(json!({"id": d.id, "name": d.name, "maker": d.maker, "family": fam, "size": [d.board.width, d.board.depth, d.board.thickness], "mounting_holes": d.holes.len(), "components": d.components.len(), "accuracy": d.accuracy}));
                }
                Ok(json!({"count": list.len(), "devices": list}))
            }
            "device_info" => serde_json::to_value(device(args)?).map_err(|e| bad(e.to_string())),
            "add_device" => self.place(Shape::Device(device(args)?.id.clone()), args).map(|mut v| {
                v["note"] = json!("A stand-in for the real board: hide or delete it before exporting.");
                v
            }),
            "add_enclosure" => {
                use crate::devices::LidStyle;
                let dev = device(args)?;
                let mut options = enclosure_options(args)?;
                options.lid = match arg::<String>(args, "lid")?.as_deref().unwrap_or("lipped") {
                    "lipped" => LidStyle::Lipped,
                    "flat" => LidStyle::Flat,
                    "none" => LidStyle::None,
                    other => return Err(bad(format!("`{other}` is not a lid; use lipped, flat or none"))),
                };
                options.lid_screws = arg(args, "lid_screws")?.unwrap_or(false);
                options.vents = arg(args, "vents")?.unwrap_or(false);
                options.top_clearance = arg(args, "top_clearance")?.unwrap_or(options.top_clearance);
                options.corner_radius = arg(args, "corner_radius")?.unwrap_or(options.corner_radius);
                let assembled = arg(args, "assembled")?.unwrap_or(false);
                let with_board = arg(args, "with_board")?.unwrap_or(true) && assembled;
                let (parts, board, report) = self.doc.add_enclosure(dev, &options, arg(args, "position")?.unwrap_or_default(), assembled, with_board)?;
                let mut buy = Vec::new();
                self.doc.parts.iter().filter(|p| parts.contains(&p.id)).for_each(|p| crate::bought::add(&mut buy, &p.needs));
                let buy: Vec<Value> = buy.iter().map(crate::bought::Bought::json).collect();
                Ok(json!({"parts": parts, "board": board, "accuracy": dev.accuracy, "source": dev.source, "layout": report, "buy": buy}))
            }
            "fit_device" => {
                let dev = device(args)?;
                let options = enclosure_options(args)?;
                let (id, board, report) = self.doc.fit_device(need(args, "id")?, dev, &options, arg(args, "resize")?.unwrap_or(false), arg(args, "with_board")?.unwrap_or(true), self.fonts.as_ref())?;
                self.solid(self.part(id)?)?;
                let buy: Vec<Value> = report.buy.iter().map(crate::bought::Bought::json).collect();
                Ok(json!({"id": id, "board": board, "accuracy": dev.accuracy, "source": dev.source, "layout": report, "buy": buy}))
            }
            "list_materials" => {
                let process = arg::<String>(args, "process")?.map(|p| parse_process(&p)).transpose()?;
                let list: Vec<_> = crate::materials::library().iter().filter(|m| process.is_none_or(|p| m.process == p)).collect();
                Ok(json!({"materials": list}))
            }
            "recommend_material" => {
                let req = crate::materials::Requirements {
                    min_temp_c: arg(args, "max_temp_c")?,
                    outdoor: arg(args, "outdoor")?.unwrap_or(false),
                    flexible: arg(args, "flexible")?,
                    food_contact: arg(args, "food_contact")?.unwrap_or(false),
                    max_cost: arg(args, "max_cost")?,
                    process: arg::<String>(args, "process")?.map(|p| parse_process(&p)).transpose()?,
                };
                let list: Vec<Value> = crate::materials::recommend_materials(&req)
                    .into_iter()
                    .map(|r| json!({"id": r.material.id, "name": r.material.name, "score": r.score, "reasons": r.reasons, "cautions": r.cautions}))
                    .collect();
                Ok(json!({"recommendations": list}))
            }
            "set_material" => {
                let ids: Vec<Id> = need(args, "ids")?;
                let material: String = need(args, "material")?;
                let material = if material.trim().is_empty() { None } else { Some(crate::materials::require(material.trim())?.id.clone()) };
                for id in &ids {
                    self.part(*id)?;
                }
                for p in self.doc.parts.iter_mut().filter(|p| ids.contains(&p.id)) {
                    p.material = material.clone();
                }
                Ok(json!({"ids": ids, "material": material}))
            }
            "estimate_strength" => {
                use crate::materials::{Axis, FixedEnd, LoadCase, PrintSettings};
                let part = self.part(need(args, "id")?)?;
                let force_n: f64 = need(args, "force_n")?;
                let axis = parse_axis(&need::<String>(args, "axis")?)?;
                let load_dir = match arg::<String>(args, "load_dir")? {
                    Some(d) => parse_axis(&d)?,
                    None if axis == Axis::Z => Axis::Y,
                    None => Axis::Z,
                };
                let load = match need::<String>(args, "load")?.as_str() {
                    "tension" => LoadCase::Tension { force_n, axis },
                    "compression" => LoadCase::Compression { force_n, axis },
                    "cantilever" => {
                        let fixed_end = match arg::<String>(args, "fixed_end")?.as_deref().unwrap_or("min") {
                            "min" => FixedEnd::Min,
                            "max" => FixedEnd::Max,
                            other => return Err(bad(format!("`{other}` is not an end; use min or max"))),
                        };
                        LoadCase::Cantilever { force_n, along: axis, load_dir, fixed_end }
                    }
                    "supported" => LoadCase::SimplySupported { force_n, along: axis, load_dir },
                    other => return Err(bad(format!("`{other}` is not a load; use tension, compression, cantilever or supported"))),
                };
                let id = arg::<String>(args, "material")?.or_else(|| part.material.clone()).unwrap_or_else(|| "pla".into());
                let material = crate::materials::require(&id)?;
                let defaults = PrintSettings::default();
                let settings = PrintSettings {
                    walls_mm: arg(args, "walls_mm")?.unwrap_or(defaults.walls_mm),
                    infill_percent: arg(args, "infill_percent")?.unwrap_or(defaults.infill_percent),
                    layer_direction: match arg::<String>(args, "layer_direction")? {
                        Some(d) => parse_axis(&d)?,
                        None => defaults.layer_direction,
                    },
                };
                let mut report = crate::materials::analyse(&self.solid(part)?, material, &settings, &load, arg(args, "safety_factor")?)?;
                // The outline of the cut is for drawing; it would swamp the answer.
                report.section.outline.clear();
                let mut out = serde_json::to_value(&report).map_err(|e| bad(e.to_string()))?;
                out["material"] = json!(material.id);
                Ok(out)
            }
            "check_fit" => {
                self.build_all();
                let not_ready: Vec<Value> = self
                    .doc
                    .parts
                    .iter()
                    .filter_map(|p| match self.solid(p) {
                        Ok(s) if s.mesh().report().is_printable() => None,
                        Ok(_) => Some(json!({"id": p.id, "name": p.name, "problem": "the mesh is not a closed solid"})),
                        Err(e) => Some(json!({"id": p.id, "name": p.name, "problem": e.to_string()})),
                    })
                    .collect();
                let ignore: Vec<[Id; 2]> = arg(args, "ignore")?.unwrap_or_default();
                let attached = arg(args, "ignore_attached")?.unwrap_or(true);
                let mut out = json!({"collisions": self.clashes_except(&ignore, attached), "not_print_ready": not_ready});
                if let Some(joint) = arg::<Id>(args, "sweep_joint")? {
                    let j = self.doc.joints.iter().find(|j| j.id == joint).cloned().ok_or_else(|| bad(format!("there is no joint with id {joint}")))?;
                    let steps = arg::<u32>(args, "steps")?.unwrap_or(24).clamp(2, 360);
                    let (lo, hi) = if j.limited { (j.min.min(j.max), j.max.max(j.min)) } else if j.kind == JointKind::Hinge { (0.0, 360.0) } else { (0.0, 50.0) };
                    let saved = self.doc.clone();
                    let mut hits = Vec::new();
                    for i in 0..=steps {
                        let v = lo + (hi - lo) * f64::from(i) / f64::from(steps);
                        self.doc.drive(joint, v);
                        let c = self.clashes_except(&ignore, attached);
                        if c.as_array().is_some_and(|a| !a.is_empty()) {
                            hits.push(json!({"value": round(v), "collisions": c}));
                        }
                    }
                    // A check must not move anything.
                    self.doc = saved;
                    out["sweep"] = json!({"joint": joint, "from": lo, "to": hi, "positions_tested": steps + 1, "positions_with_collisions": hits});
                }
                Ok(out)
            }
            "add_hull" => {
                let points: Vec<[f64; 3]> = need(args, "points")?;
                self.place(Shape::Hull { points }, args)
            }
            "add_rock" => {
                let size = [need(args, "width")?, need(args, "depth")?, need(args, "height")?];
                if size.iter().any(|v: &f64| !(v.is_finite() && *v > 0.0)) {
                    return Err(bad("width, depth and height must be greater than 0"));
                }
                // Any whole number is a seed, negative ones too.
                let seed = arg::<i64>(args, "seed")?.unwrap_or(1) as u64;
                let points = rock_points(size, seed, arg(args, "roughness")?.unwrap_or(0.35), arg(args, "facets")?.unwrap_or(40));
                self.place(Shape::Hull { points }, args)
            }
            "set_parent" => {
                let ids: Vec<Id> = need(args, "ids")?;
                let parent: Option<Id> = arg(args, "parent")?;
                for id in &ids {
                    self.part(*id)?;
                    self.doc.set_parent(*id, parent)?;
                }
                Ok(json!({"ids": ids, "parent": parent}))
            }
            "add_ball_joint" => {
                use crate::scene::BallJoint;
                let d = BallJoint::default();
                let diameter = arg(args, "diameter")?.unwrap_or(d.diameter);
                let spec = BallJoint {
                    diameter,
                    clearance: arg(args, "clearance")?.unwrap_or(d.clearance),
                    stem_diameter: arg(args, "stem_diameter")?.unwrap_or(diameter / 2.0),
                    stem_length: arg(args, "stem_length")?.unwrap_or(diameter / 2.0),
                    opening_deg: arg(args, "opening_deg")?.unwrap_or(d.opening_deg),
                    slots: arg(args, "slots")?.unwrap_or(d.slots),
                    slot_width: arg(args, "slot_width")?.unwrap_or(d.slot_width),
                    segments: d.segments,
                    socket_moves: arg(args, "socket_moves")?.unwrap_or(false),
                };
                let (ball_part, socket_part): (Id, Id) = (need(args, "ball_part")?, need(args, "socket_part")?);
                self.part(ball_part)?;
                self.part(socket_part)?;
                let (ball, socket, joint) = self.doc.add_ball_joint(ball_part, socket_part, need(args, "center")?, arg(args, "direction")?.unwrap_or([0.0, 0.0, 1.0]), &spec)?;
                // Both sides must still be buildable solids.
                self.solid(self.part(ball)?)?;
                self.solid(self.part(socket)?)?;
                Ok(json!({
                    "ball_part": ball,
                    "socket_part": socket,
                    "joint": joint,
                    "tilt_deg": round(spec.tilt_deg()),
                    "snap_mm": round(spec.snap_mm()),
                    "note": "snap_mm is how much wider the ball is than the socket's mouth: about 0.3-0.8 mm snaps in and holds on most printers. Grip has to be tried on a print.",
                }))
            }
            "mirror_parts" => {
                let ids: Vec<Id> = need(args, "ids")?;
                let normal = glam::DVec3::from_array(need(args, "normal")?).try_normalize().ok_or_else(|| bad("`normal` has no direction"))?;
                let point = glam::DVec3::from_array(arg(args, "point")?.unwrap_or_default());
                let mut new = Vec::new();
                for id in &ids {
                    let part = self.part(*id)?.clone();
                    // Where the part really is, also when it sits on another part.
                    let world = self.solid(&part)?.transformed(&self.doc.pose(&part)).translated(-point);
                    let flipped = Solid(world.0.mirror(manifold_rust::linalg::Vec3::new(normal.x, normal.y, normal.z))).translated(point);
                    let copy = self.doc.add(Shape::from_solid(&flipped), Fill::Solid, Transform::default());
                    if let Some(p) = self.doc.part_mut(copy) {
                        p.name = format!("{} mirrored", part.name);
                        p.color = part.color;
                        p.material = part.material.clone();
                        p.group = part.group;
                    }
                    new.push(copy);
                }
                if !arg::<bool>(args, "keep_original")?.unwrap_or(true) {
                    self.doc.remove(&ids);
                }
                Ok(json!({"ids": new}))
            }
            "circular_copy" => {
                let ids: Vec<Id> = need(args, "ids")?;
                for id in &ids {
                    self.part(*id)?;
                }
                let new = self.doc.circular_copy(&ids, arg(args, "origin")?.unwrap_or_default(), arg(args, "axis")?.unwrap_or([0.0, 0.0, 1.0]), need(args, "count")?, arg(args, "angle")?.unwrap_or(360.0))?;
                Ok(json!({"ids": new}))
            }
            "arrange_plate" => {
                let ids: Vec<Id> = match arg(args, "ids")? {
                    Some(ids) => ids,
                    None => self.doc.parts.iter().filter(|p| p.visible && !p.shape.is_bought()).map(|p| p.id).collect(),
                };
                let gap = arg::<f64>(args, "gap")?.unwrap_or(5.0).max(0.0);
                let [width, edge] = plate(args)?;
                let mut out = self.arrange(&ids, width, &bed(args, gap, width, edge)?)?;
                out["parts"] = json!(ids.len());
                Ok(out)
            }
            "snapshot" => {
                use crate::snapshot::{View, base64, png, render};
                let mut view = View::default();
                if let Some(name) = arg::<String>(args, "view")? {
                    let (az, el) = View::named(&name).ok_or_else(|| bad(format!("`{name}` is not a view; use iso, front, back, left, right, top or bottom")))?;
                    view.azimuth_deg = az;
                    view.elevation_deg = el;
                }
                view.azimuth_deg = arg(args, "azimuth")?.unwrap_or(view.azimuth_deg);
                view.elevation_deg = arg(args, "elevation")?.unwrap_or(view.elevation_deg);
                view.zoom = arg(args, "zoom")?.unwrap_or(1.0);
                view.width = arg::<u32>(args, "width")?.unwrap_or(640).clamp(64, 1024);
                view.height = arg::<u32>(args, "height")?.unwrap_or(480).clamp(64, 1024);
                let ids: Vec<Id> = match arg(args, "ids")? {
                    Some(ids) => ids,
                    None => self.doc.parts.iter().filter(|p| p.visible).map(|p| p.id).collect(),
                };
                let cut = match arg::<String>(args, "cut_axis")?.as_deref() {
                    None => None,
                    Some("x") => Some(0),
                    Some("y") => Some(1),
                    Some("z") => Some(2),
                    Some(other) => return Err(bad(format!("`{other}` is not an axis; use x, y or z"))),
                };
                let cut_at = arg::<f64>(args, "cut_at")?.unwrap_or(0.0);
                let above = arg::<bool>(args, "cut_keep_above")?.unwrap_or(false);
                let mut drawn = Vec::new();
                for id in ids {
                    let part = self.part(id)?;
                    let Ok(mut solid) = self.solid(part).map(|s| s.transformed(&self.doc.pose(part))) else { continue };
                    if let Some(axis) = cut {
                        // A block far larger than any part, covering the side that is kept.
                        let big = 1.0e5;
                        let block = build(&Shape::Box { size: [big, big, big] }, &Fill::Solid, self.fonts.as_ref())?;
                        let mut shift = glam::DVec3::new(0.0, 0.0, -big / 2.0);
                        shift[axis] += if above { cut_at + big / 2.0 } else { cut_at - big / 2.0 };
                        match solid.boolean(&block.translated(shift), BoolOp::Intersect) {
                            Ok(kept) => solid = kept,
                            // Nothing of this part is on the kept side.
                            Err(_) => continue,
                        }
                    }
                    drawn.push((solid.mesh(), part.color));
                }
                if drawn.is_empty() {
                    return Err(bad("there is nothing to draw"));
                }
                more::explode(&mut drawn, arg::<f64>(args, "explode")?.unwrap_or(0.0));
                let file = png(&render(&drawn, &view), view.width, view.height);
                let mut out = json!({"width": view.width, "height": view.height, "parts": drawn.len(), "azimuth": view.azimuth_deg, "elevation": view.elevation_deg});
                if let Some(path) = arg::<String>(args, "path")? {
                    let path = PathBuf::from(path);
                    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
                        return Err(bad("`path` must end in .png"));
                    }
                    export::write_atomic(&path, &file)?;
                    out["path"] = json!(path);
                }
                out["image_png_base64"] = json!(base64(&file));
                Ok(out)
            }
            "undo" | "redo" | "checkpoint" | "restore_checkpoint" => Err(bad(format!("`{tool}` cannot be used inside a batch or a script"))),
            "batch" => {
                #[derive(Deserialize)]
                struct One {
                    tool: String,
                    #[serde(default)]
                    args: Value,
                }
                let calls: Vec<One> = need(args, "calls")?;
                let mut results: Vec<Value> = Vec::new();
                for (i, call) in calls.iter().enumerate() {
                    let given = if call.args.is_null() { json!({}) } else { resolve(&call.args, &results)? };
                    let out = self.inner(&call.tool, &given).map_err(|e| bad(format!("call {i} ({}): {e}", call.tool)))?;
                    results.push(out);
                }
                Ok(json!({"calls": results.len(), "results": results}))
            }
            "run_script" => {
                let source = match (arg::<String>(args, "text")?, arg::<String>(args, "path")?) {
                    (Some(text), _) => text,
                    (None, Some(path)) => std::fs::read_to_string(&path).map_err(|e| KernelError::Io(format!("{path}: {e}")))?,
                    (None, None) => return Err(bad("give the script as `path` or as `text`")),
                };
                if arg::<bool>(args, "fresh")?.unwrap_or(false) {
                    self.doc = Document::default();
                }
                let names: Vec<&'static str> = tools().iter().map(|t| t.name).collect();
                let steps = crate::script::run(&source, &|word| names.iter().any(|n| *n == word), &mut |tool, given| self.inner(tool, given))?;
                let calls = steps.iter().filter(|s| s.tool.is_some()).count();
                Ok(json!({"statements": steps.len(), "calls": calls, "parts": self.doc.parts.len(), "last_result": steps.iter().rev().find(|s| s.tool.is_some()).map(|s| s.result.clone())}))
            }
            "save_script" => {
                let title = self.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| "Untitled".to_string(), |s| s.to_string_lossy().into_owned());
                let text = crate::script::write(&title, &self.log);
                let mut out = json!({"calls": self.log.len(), "script": text});
                if let Some(path) = arg::<String>(args, "path")? {
                    ends_in(Path::new(&path), "mws", "a script")?;
                    export::write_atomic(Path::new(&path), text.as_bytes())?;
                    out["path"] = json!(path);
                }
                Ok(out)
            }
            "measure_gap" => {
                let (a, b): (Id, Id) = (need(args, "a")?, need(args, "b")?);
                let (pa, pb) = (self.part(a)?, self.part(b)?);
                let (sa, sb) = (self.solid(pa)?.transformed(&self.doc.pose(pa)), self.solid(pb)?.transformed(&self.doc.pose(pb)));
                let search = arg::<f64>(args, "search")?.unwrap_or(100.0);
                let gap = sa.min_gap(&sb, search);
                Ok(json!({"gap_mm": round(gap), "beyond_search": gap >= search}))
            }
            "export" => {
                let path: PathBuf = need::<String>(args, "path")?.into();
                let is_pack = check_export_path(&path)?;
                let ids = match arg::<Vec<Id>>(args, "ids")? {
                    Some(ids) => ids,
                    // Stand-in boards are for designing around, not for printing.
                    None => self.doc.parts.iter().filter(|p| p.visible && !p.shape.is_bought()).map(|p| p.id).collect(),
                };
                let (mut meshes, mut colors) = (Vec::new(), Vec::new());
                let mut exacts = Vec::new();
                for id in ids {
                    let part = self.part(id)?;
                    exacts.push(crate::step::exact(&part.at_rest(), self.doc.pose(part)));
                    let mesh = self.solid(&part.at_rest())?.transformed(&self.doc.pose(part)).print_mesh();
                    if !mesh.report().is_printable() {
                        return Err(bad(format!("part {} ({}) is not a closed solid and was not exported", id, part.name)));
                    }
                    meshes.push((part.name.clone(), mesh));
                    colors.push(part.finish());
                }
                if meshes.is_empty() {
                    return Err(KernelError::Empty);
                }
                let refs: Vec<(String, &crate::TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
                let triangles: usize = meshes.iter().map(|m| m.1.tris.len()).sum();
                let separate = arg::<bool>(args, "separate")?.unwrap_or(false);
                if is_pack {
                    if separate {
                        return Err(bad("a .zip pack already holds one file per part; leave `separate` out"));
                    }
                    let name = arg::<String>(args, "format")?.unwrap_or_else(|| "3mf".to_string());
                    let format = export::Format::from_extension(&name).ok_or_else(|| bad(format!("`{name}` is not a format; use 3mf, stl, obj, glb, ply or step")))?;
                    licence::write(&path, &export::pack_bytes(&export::part_files(format, &refs, &colors, &exacts)?)?)?;
                    return Ok(json!({"path": path, "pack_of": format.extension(), "parts": meshes.len(), "triangles": triangles, "units": "mm"}));
                }
                if arg::<String>(args, "format")?.is_some() {
                    return Err(bad("`format` is only for a .zip pack; otherwise the extension of `path` chooses the format"));
                }
                if separate {
                    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    let ext = path.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    let mut files = Vec::new();
                    for (i, part) in refs.iter().enumerate() {
                        let file = path.with_file_name(format!("{stem}_{:02}_{}.{ext}", i + 1, export::safe_name(&part.0)));
                        licence::write(&file, &export::bytes_exact(export::Format::from_path(&file), std::slice::from_ref(part), &colors[i..=i], &exacts[i..=i])?)?;
                        files.push(file);
                    }
                    return Ok(json!({"files": files, "parts": meshes.len(), "units": "mm"}));
                }
                if arg::<bool>(args, "quads")?.unwrap_or(false) {
                    if export::Format::from_path(&path) != export::Format::Obj {
                        return Err(bad("`quads` is only for .obj files"));
                    }
                    let (bytes, quads) = export::obj_quads_bytes(&refs)?;
                    licence::write(&path, &bytes)?;
                    return Ok(json!({"path": path, "parts": meshes.len(), "quads": quads, "triangles_left": triangles - 2 * quads, "units": "mm"}));
                }
                licence::write(&path, &export::bytes_exact(export::Format::from_path(&path), &refs, &colors, &exacts)?)?;
                Ok(json!({"path": path, "parts": meshes.len(), "triangles": triangles, "units": "mm"}))
            }
            "check_mesh" => {
                let ids: Vec<Id> = match arg(args, "ids")? {
                    Some(ids) => ids,
                    None => self.doc.parts.iter().filter(|p| p.visible).map(|p| p.id).collect(),
                };
                let (mut parts, mut broken) = (Vec::new(), 0);
                for id in ids {
                    let part = self.part(id)?;
                    let mut v = json!({"id": id, "name": part.name});
                    let mut problems: Vec<String> = Vec::new();
                    match self.solid(part) {
                        Ok(solid) => {
                            let r = solid.mesh().report();
                            if r.open_edges > 0 {
                                problems.push(format!("{} open edges: the surface has holes, so it has no inside; close them or rebuild the shape", r.open_edges));
                            }
                            if r.non_manifold_edges > 0 {
                                problems.push(format!("{} edges are shared by more than two faces or wound both ways; separate the touching pieces or join them properly", r.non_manifold_edges));
                            }
                            if r.degenerate_triangles > 0 {
                                problems.push(format!("{} faces have no area; they are harmless for printing but can confuse other programs", r.degenerate_triangles));
                            }
                            if r.volume < 0.0 {
                                problems.push("the surface is inside out: its faces point inward; flip the normals".to_string());
                            }
                            v["triangles"] = json!(r.triangles);
                            v["open_edges"] = json!(r.open_edges);
                            v["non_manifold_edges"] = json!(r.non_manifold_edges);
                            v["faces_without_area"] = json!(r.degenerate_triangles);
                            v["inside_out"] = json!(r.volume < 0.0);
                            v["pieces"] = json!(solid.pieces().len());
                            v["print_ready"] = json!(r.is_printable());
                        }
                        Err(e) => problems.push(format!("the shape cannot be built: {e}")),
                    }
                    // Faces without area alone do not stop a print.
                    if problems.iter().any(|p| !p.contains("no area")) {
                        broken += 1;
                    }
                    v["problems"] = json!(problems);
                    parts.push(v);
                }
                Ok(json!({"ok": broken == 0, "parts_with_problems": broken, "parts": parts}))
            }
            "export_package" => {
                use crate::snapshot::{View, png, render};
                let folder: PathBuf = need::<String>(args, "folder")?.into();
                let text = |key: &str| arg::<String>(args, key).map(Option::unwrap_or_default);
                let title = arg::<String>(args, "title")?.unwrap_or_else(|| "Untitled model".to_string());
                let (summary, description, author, price, notes) = (text("summary")?, text("description")?, text("author")?, text("price")?, text("print_notes")?);
                let license = arg::<String>(args, "license")?.unwrap_or_else(|| "Personal use only. Do not share or resell the files.".to_string());
                let tags: Vec<String> = arg(args, "tags")?.unwrap_or_default();
                let (mut rows, mut meshes, mut colors, mut drawn) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                let (mut lo, mut hi, mut volume) = (glam::DVec3::splat(f64::MAX), glam::DVec3::splat(f64::MIN), 0.0);
                let mut shades = std::collections::BTreeSet::new();
                for part in self.doc.parts.iter().filter(|p| p.visible && !p.shape.is_bought()) {
                    let world = self.solid(&part.at_rest())?.transformed(&self.doc.pose(part));
                    let mesh = world.print_mesh();
                    if !mesh.report().is_printable() {
                        return Err(bad(format!("part {} ({}) is not a closed solid; run check_mesh and fix it before packaging", part.id, part.name)));
                    }
                    let (a, b) = world.bounds();
                    lo = lo.min(a);
                    hi = hi.max(b);
                    volume += world.volume();
                    let shade = format!("#{:02x}{:02x}{:02x}", part.color[0], part.color[1], part.color[2]);
                    shades.insert(shade.clone());
                    rows.push(json!({"name": part.name, "size_mm": r3((b - a).to_array()), "color": shade, "material": part.material.clone().unwrap_or_default()}));
                    drawn.push((world.mesh(), part.color));
                    meshes.push((part.name.clone(), mesh));
                    colors.push(part.finish());
                }
                if meshes.is_empty() {
                    return Err(KernelError::Empty);
                }
                let make = |p: &Path| std::fs::create_dir_all(p).map_err(|e| bad(format!("cannot make the folder {}: {e}", p.display())));
                let (pictures, files) = (folder.join("images"), folder.join("files"));
                make(&pictures)?;
                make(&files.join("parts"))?;
                let slug = export::safe_name(&title);
                let refs: Vec<(String, &crate::TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
                export::export_colored(&files.join(format!("{slug}.3mf")), &refs, &colors)?;
                for (i, part) in refs.iter().enumerate() {
                    let file = files.join("parts").join(format!("{:02}_{}.stl", i + 1, export::safe_name(&part.0)));
                    export::export_colored(&file, std::slice::from_ref(part), &colors[i..=i])?;
                }
                let mut images = Vec::new();
                for (i, name) in ["iso", "front", "right", "back", "top"].iter().enumerate() {
                    let (az, el) = View::named(name).unwrap_or((35.0, 25.0));
                    let view = View { azimuth_deg: az, elevation_deg: el, width: 1024, height: 768, ..View::default() };
                    let file = pictures.join(format!("{:02}_{name}.png", i + 1));
                    export::write_atomic(&file, &png(&render(&drawn, &view), view.width, view.height))?;
                    images.push(file);
                }
                if drawn.len() > 1 {
                    // The parts pushed apart, to show how it goes together.
                    let mut apart = drawn.clone();
                    more::explode(&mut apart, 0.6);
                    let view = View { width: 1024, height: 768, ..View::default() };
                    let file = pictures.join("06_exploded.png");
                    export::write_atomic(&file, &png(&render(&apart, &view), view.width, view.height))?;
                    images.push(file);
                }
                let size = hi - lo;
                let mut md = format!("# {title}\n\n");
                if !summary.is_empty() {
                    md += &format!("{summary}\n\n");
                }
                if !author.is_empty() {
                    md += &format!("By {author}\n\n");
                }
                md += "## Description\n\n";
                md += if description.is_empty() { "(Say what it is, who it is for, and what makes it worth printing.)" } else { description.as_str() };
                md += &format!("\n\n## At a glance\n\n- Size: {:.0} x {:.0} x {:.0} mm\n- Parts: {}\n- Colours: {}\n- Solid volume: {:.0} cm3\n", size.x, size.y, size.z, rows.len(), shades.len(), volume / 1000.0);
                if !price.is_empty() {
                    md += &format!("- Price: {price}\n");
                }
                md += "\n## Printing\n\n";
                md += if notes.is_empty() { "(Printer, material, layer height, supports, anything to watch for.)" } else { notes.as_str() };
                md += "\n\n## Parts\n\n| Part | Size, mm | Colour | Material |\n| --- | --- | --- | --- |\n";
                for r in &rows {
                    let s = &r["size_mm"];
                    md += &format!("| {} | {} x {} x {} | {} | {} |\n", r["name"].as_str().unwrap_or(""), s[0], s[1], s[2], r["color"].as_str().unwrap_or(""), r["material"].as_str().unwrap_or(""));
                }
                md += &format!("\n## In this package\n\n- `files/{slug}.3mf`: the whole model with colours, for slicers\n- `files/parts/`: one STL per part\n- `images/`: pictures from five sides, and the parts pushed apart when there are several; use `01_iso.png` as the cover\n");
                if !tags.is_empty() {
                    md += &format!("\n## Tags\n\n{}\n", tags.join(", "));
                }
                md += &format!("\n## Licence\n\n{license}\n");
                md += "\n## Posting it\n\n- MakerWorld, Printables, Thingiverse, Cults3D: paste the title, summary and description, upload the 3MF and the pictures, add the tags.\n- Gumroad or another shop: zip the `files` folder as the product, use the pictures as cover and gallery, and paste the description.\n- Add at least one photo of a real print before you publish: buyers trust photos more than renders.\n";
                export::write_atomic(&folder.join("LISTING.md"), md.as_bytes())?;
                let data = json!({"title": title, "summary": summary, "description": description, "author": author, "license": license, "price": price, "tags": tags, "print_notes": notes,
                    "size_mm": r3(size.to_array()), "volume_cm3": round(volume / 1000.0), "colors": shades, "parts": rows});
                export::write_atomic(&folder.join("listing.json"), serde_json::to_string_pretty(&data).unwrap_or_default().as_bytes())?;
                Ok(json!({"folder": folder, "model": files.join(format!("{slug}.3mf")), "parts": rows.len(), "images": images, "listing": folder.join("LISTING.md")}))
            }
            "list_export_formats" => {
                let formats: Vec<Value> = export::FORMATS.iter().map(|f| json!({"extension": f.1, "about": f.2})).collect();
                Ok(json!({"formats": formats, "pack": "a path ending in .zip writes one file per part into one archive; `format` chooses the files inside"}))
            }
            "split_parts" => {
                let ids: Vec<Id> = match arg(args, "ids")? {
                    Some(ids) => ids,
                    None => self.doc.parts.iter().filter(|p| p.visible && !p.shape.is_bought()).map(|p| p.id).collect(),
                };
                if ids.is_empty() {
                    return Err(KernelError::Empty);
                }
                let gap = arg::<f64>(args, "gap")?.unwrap_or(5.0).max(0.0);
                let [width, edge] = plate(args)?;
                let (mut out, mut split) = (Vec::new(), 0usize);
                for id in ids {
                    let part = self.part(id)?.clone();
                    let mut pieces = self.solid(&part)?.pieces();
                    if pieces.len() < 2 {
                        out.push(id);
                        continue;
                    }
                    split += 1;
                    // Biggest first, so piece 1 is the main body.
                    pieces.sort_by(|a, b| b.volume().total_cmp(&a.volume()));
                    for (i, piece) in pieces.iter().enumerate() {
                        // The pieces already have the part's walls; they must not be hollowed again.
                        let new = self.doc.add(Shape::from_solid(piece), Fill::Solid, part.transform);
                        if let Some(p) = self.doc.part_mut(new) {
                            p.name = format!("{} {}", part.name, i + 1);
                            p.color = part.color;
                            p.material = part.material.clone();
                            p.parent = part.parent;
                            p.group = part.group;
                        }
                        out.push(new);
                    }
                    self.doc.remove(&[id]);
                }
                let mut result = json!({"ids": out, "parts": out.len(), "parts_split": split});
                if arg::<bool>(args, "arrange")?.unwrap_or(true) {
                    let laid = self.arrange(&out, width, &bed(args, gap, width, edge)?)?;
                    laid.as_object().into_iter().flatten().for_each(|(k, v)| result[k] = v.clone());
                }
                Ok(result)
            }
            other => match self.dispatch_more(other, args) {
                Some(done) => done,
                None => self
                    .dispatch_extra(other, args)
                    .or_else(|| self.dispatch_parts(other, args))
                    .or_else(|| self.dispatch_storage(other, args))
                    .or_else(|| self.dispatch_drawer(other, args))
                    .or_else(|| self.dispatch_splitting(other, args))
                    .or_else(|| self.dispatch_hoses(other, args))
                    .or_else(|| self.dispatch_clamps(other, args))
                    .or_else(|| self.dispatch_follow(other, args))
                    .or_else(|| self.dispatch_cams(other, args))
                    .or_else(|| self.dispatch_plugs(other, args))
                    .or_else(|| self.dispatch_sketch(other, args))
                    .or_else(|| self.dispatch_pieces(other, args))
                    .or_else(|| self.dispatch_variables(other, args))
                    .or_else(|| self.dispatch_traced(other, args))
                    .or_else(|| self.dispatch_form(other, args))
                    .or_else(|| self.dispatch_drives(other, args))
                    .or_else(|| self.dispatch_gears(other, args))
                    .or_else(|| self.dispatch_ready(other, args))
                    .or_else(|| self.dispatch_run(other, args))
                    .or_else(|| self.dispatch_trials(other, args))
                    .or_else(|| self.dispatch_blender(other, args))
                    .or_else(|| self.dispatch_springs(other, args))
                    .unwrap_or_else(|| Err(bad(format!("unknown tool `{other}`")))),
            },
        }
    }
}

/// Whether the path names a pack (.zip); an error if it names no format.
fn check_export_path(path: &Path) -> Result<bool> {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("zip") => Ok(true),
        Some(ext) if export::Format::from_extension(ext).is_some() => Ok(false),
        _ => Err(bad("`path` must end in .3mf, .stl, .obj, .glb, .ply, .step or .zip")),
    }
}

/// `args` without the placement fields, for strict parsing of the rest.
fn strip(args: &Value, drop: &[Field]) -> Value {
    Value::Object(args.as_object().cloned().unwrap_or_default().into_iter().filter(|(k, _)| !drop.iter().any(|f| f.0 == k)).collect())
}
