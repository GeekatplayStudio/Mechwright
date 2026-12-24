//! The command API: everything Mechwright can do, as named tools with JSON
//! arguments and JSON results. The MCP server, the command line and tests all
//! go through [`Session::call`], so there is one behaviour to document.
//!
//! All lengths are millimetres, angles degrees, Z is up. Parts and joints are
//! referred to by the integer `id` the tools return.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::gears::{GearKind, GearSpec, mesh_pair};
use crate::mesh::{BoolOp, Solid};
use crate::profile::Profile;
use crate::scene::{Document, Id, JointKind, Part, find_clashes};
use crate::shape::{Fill, Shape, Transform, build};
use crate::text::FontProvider;
use crate::{KernelError, Result, export};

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
            "ids" => json!({"type": "array", "items": {"type": "integer"}, "description": desc}),
            "strings" => json!({"type": "array", "items": {"type": "string"}, "description": desc}),
            "points" => json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "description": desc}),
            t => json!({"type": t, "description": desc}),
        };
        props.insert((*name).into(), v);
    }
    let required: Vec<&str> = fields.iter().filter(|f| f.3).map(|f| f.0).collect();
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

const PLACE: [Field; 7] = [
    ("position", "vec3", "Where the centre of the part's base sits, [x, y, z] in mm. Default [0, 0, 0].", false),
    ("rotation", "vec3", "Rotation about X, then Y, then Z, in degrees. Default [0, 0, 0].", false),
    ("name", "string", "Name shown in the parts list.", false),
    ("wall", "number", "Wall thickness in mm. Omit or 0 for a solid part; otherwise the part is hollow.", false),
    ("open_top", "boolean", "With `wall`: leave the top open (a container). Default true.", false),
    ("infill", "number", "With `wall`: percent (0-100) of the hollow filled with a rib grid. Default 0; slicers normally add infill.", false),
    ("color", "string", "Display colour as #rrggbb.", false),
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

const ENCLOSURE: [Field; 9] = [
    ("device", "string", "Device id or name from list_devices, for example raspberry-pi-5.", true),
    ("wall", "number", "Wall and floor thickness of a new case, mm. Default 2.", false),
    ("clearance", "number", "Gap around the board, mm. Default 0.5.", false),
    ("posts", "string", "How the board is held: pilot (posts with a hole for a self-tapping screw, default), bolt (through hole for a bolt from below) or peg (locating pegs, no screws).", false),
    ("screw", "number", "Force a screw diameter in mm (1.6, 2, 2.5, 3 or 4). Default: the largest that passes the board's holes.", false),
    ("standoff_height", "number", "Height of the posts under the board, mm. Default: enough to clear the parts on the underside.", false),
    ("openings", "strings", "Which board parts get an opening: any of connectors, buttons, leds, screens, cards, sensors. Default: all of them. An empty list cuts none.", false),
    ("opening_margin", "number", "Extra room around each opening, mm. Default 0.5.", false),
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
    vec![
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
        t("add_gear_pair", "Add two spur, helical or herringbone gears already meshed at the correct centre distance, each on its own hinge, linked so that turning the first turns the second. Returns both part ids, the driving joint id, the ratio and the centre distance.", {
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
        t("add_joint", "Let a part turn (hinge) or slide (slider) about an axis so motion and fit can be tested. Replaces any joint the part already has. Returns the joint id.", schema(&[
            ("part", "integer", "Part id.", true),
            ("kind", "string", "hinge or slider.", true),
            ("pivot", "vec3", "A point on the axis in world coordinates, mm. Default: the part's position.", false),
            ("axis", "vec3", "Axis direction. Default [0, 0, 1].", false),
            ("min", "number", "Lower limit (degrees or mm). Give both limits or neither.", false),
            ("max", "number", "Upper limit (degrees or mm).", false),
        ]), false),
        t("set_joint", "Move a joint to a value (degrees for a hinge, mm for a slider). Linked joints, such as meshed gears, follow. Returns the collisions at the new position.", schema(&[
            ("joint", "integer", "Joint id.", true),
            ("value", "number", "Degrees or mm.", true),
        ]), false),
        t("remove_joint", "Remove a joint and any links to it.", schema(&[("joint", "integer", "Joint id.", true)]), false),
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
        ]), true),
        t("measure_gap", "Smallest distance between the surfaces of two parts, in mm. 0 means they touch or overlap.", schema(&[
            ("a", "integer", "First part id.", true),
            ("b", "integer", "Second part id.", true),
            ("search", "number", "Give up beyond this distance, mm. Default 100.", false),
        ]), true),
        t("export", "Write parts to a 3MF (preferred: keeps millimetres and separate parts) or STL file, chosen by the file extension. Parts are exported where they are in the scene.", schema(&[
            ("path", "string", "Absolute path ending in .3mf or .stl.", true),
            ("ids", "ids", "Part ids. Default: every visible part.", false),
        ]), false),
    ]
}

const GEAR: [Field; 12] = [
    ("teeth", "integer", "Number of teeth (number of starts for a worm).", true),
    ("module", "number", "Tooth size in mm: pitch diameter / teeth. Gears only mesh with the same module. Default 2.", false),
    ("kind", "string", "spur (default), helical, herringbone, rack, worm or bevel.", false),
    ("thickness", "number", "Face width along the axis, mm. Default 8.", false),
    ("bore", "number", "Shaft hole diameter, mm. Default 5; 0 for none.", false),
    ("pressure_angle", "number", "Degrees. Default 20.", false),
    ("backlash", "number", "Play between meshing teeth, mm. Default 0.1, good for FDM printing.", false),
    ("helix_angle", "number", "For helical and herringbone gears, degrees. Default 20.", false),
    ("length", "number", "For a worm: length along the axis, mm. Default 30.", false),
    ("diameter_factor", "number", "For a worm: pitch diameter / module. Default 10.", false),
    ("bevel_mate_teeth", "integer", "For a bevel gear: teeth of the gear it meshes with at 90 degrees. Default: same as `teeth`.", false),
    ("flank_points", "integer", "Points per tooth flank. Default 4; more is smoother and heavier.", false),
];

#[derive(Deserialize, Default)]
#[serde(default)]
struct Place {
    position: Option<[f64; 3]>,
    rotation: Option<[f64; 3]>,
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
    flank_points: Option<u32>,
    mate_teeth: Option<u32>,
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

fn parse_color(s: &str) -> Result<[u8; 3]> {
    let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
    let n = hex.and_then(|h| u32::from_str_radix(h, 16).ok()).ok_or_else(|| bad(format!("`{s}` is not a colour; write it like #d9a441")))?;
    let [_, r, g, b] = n.to_be_bytes();
    Ok([r, g, b])
}

fn gear_spec(g: &GearArgs) -> Result<GearSpec> {
    let d = GearSpec::default();
    let helix = g.helix_angle.unwrap_or(20.0);
    let kind = match g.kind.as_deref().unwrap_or("spur") {
        "spur" => GearKind::Spur,
        "helical" => GearKind::Helical { helix_deg: helix },
        "herringbone" => GearKind::Herringbone { helix_deg: helix },
        "rack" => GearKind::Rack,
        "worm" => GearKind::Worm { diameter_factor: g.diameter_factor.unwrap_or(10.0), length: g.length.unwrap_or(30.0) },
        "bevel" => GearKind::Bevel { mate_teeth: g.bevel_mate_teeth.unwrap_or(g.teeth) },
        other => return Err(bad(format!("unknown gear kind `{other}`; use spur, helical, herringbone, rack, worm or bevel"))),
    };
    Ok(GearSpec {
        kind,
        module: g.module.unwrap_or(d.module),
        teeth: g.teeth,
        pressure_angle_deg: g.pressure_angle.unwrap_or(d.pressure_angle_deg),
        thickness: g.thickness.unwrap_or(d.thickness),
        bore: g.bore.unwrap_or(d.bore),
        backlash: g.backlash.unwrap_or(d.backlash),
        flank_points: g.flank_points.unwrap_or(d.flank_points),
    })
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
    fonts: Box<dyn FontProvider + Send>,
    font_names: Vec<String>,
}

impl Session {
    pub fn new(fonts: Box<dyn FontProvider + Send>, font_names: Vec<String>) -> Self {
        Self { doc: Document::default(), path: None, fonts, font_names }
    }

    fn part(&self, id: Id) -> Result<&Part> {
        self.doc.part(id).ok_or_else(|| bad(format!("there is no part with id {id}; call list_parts")))
    }

    /// The part as an editable mesh: its own if it is one already.
    fn edit_mesh(&self, id: Id) -> Result<crate::edit::EditMesh> {
        let part = self.part(id)?;
        match &part.shape {
            Shape::Mesh(mesh) => Ok(mesh.clone()),
            _ => crate::edit::EditMesh::from_solid(&self.solid(part)?),
        }
    }

    fn solid(&self, part: &Part) -> Result<Solid> {
        build(&part.shape, &part.fill, self.fonts.as_ref())
    }

    fn posed(&self) -> Vec<(Id, Solid)> {
        self.doc
            .parts
            .iter()
            .filter(|p| p.visible)
            .filter_map(|p| Some((p.id, self.solid(p).ok()?.transformed(&self.doc.pose(p)))))
            .collect()
    }

    fn clashes(&self) -> Value {
        let name = |id| self.doc.part(id).map_or(String::new(), |p| p.name.clone());
        find_clashes(&self.posed(), 0.01)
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
            v["color"] = json!(format!("#{:02x}{:02x}{:02x}", part.color[0], part.color[1], part.color[2]));
            if let Some(j) = self.doc.joint_of(part.id) {
                v["joint"] = json!(j.id);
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
        build(&shape, &fill, self.fonts.as_ref())?;
        let color = p.color.as_deref().map(parse_color).transpose()?;
        let id = self.doc.add(shape, fill, Transform { pos: p.position.unwrap_or_default(), rot_deg: p.rotation.unwrap_or_default() });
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
        // A failed call must leave the project exactly as it was.
        let before = self.doc.clone();
        let result = crate::guarded(|| self.dispatch(tool, args));
        if result.is_err() {
            self.doc = before;
        }
        result
    }

    fn dispatch(&mut self, tool: &str, args: &Value) -> Result<Value> {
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
                export::write_atomic(&path, self.doc.to_json()?.as_bytes())?;
                self.path = Some(path.clone());
                Ok(json!({"path": path}))
            }
            "list_parts" => Ok(json!({"parts": self.doc.parts.iter().map(|p| self.summary(p, false)).collect::<Vec<_>>()})),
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
                        for p in self.doc.parts.iter().filter(|p| p.id != bolt && p.visible) {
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
                let driver = gear_spec(&g)?;
                let mut driven = driver.clone();
                driven.teeth = g.mate_teeth.ok_or_else(|| bad("argument `mate_teeth` is required"))?;
                // Parallel helical gears lean opposite ways.
                driven.kind = match driven.kind {
                    GearKind::Helical { helix_deg } => GearKind::Helical { helix_deg: -helix_deg },
                    GearKind::Herringbone { helix_deg } => GearKind::Herringbone { helix_deg: -helix_deg },
                    k => k,
                };
                let m = mesh_pair(&driver, &driven)?;
                driver.build()?;
                driven.build()?;
                let at = arg::<[f64; 3]>(args, "position")?.unwrap_or_default();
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
                let (wall, open_top, infill) = (arg::<f64>(args, "wall")?, arg::<bool>(args, "open_top")?, arg::<f64>(args, "infill")?);
                let fonts = self.fonts.as_ref();
                let part = self.doc.part_mut(id).ok_or(KernelError::Empty)?;
                if let Some(s) = shape {
                    part.shape = s;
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
                build(&part.shape, &part.fill, fonts)?;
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
                let id = self.doc.add_joint(part, kind, arg(args, "pivot")?.unwrap_or(pos), axis);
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
                }
                Ok(json!({"joint": id}))
            }
            "set_joint" => {
                let joint: Id = need(args, "joint")?;
                if !self.doc.joints.iter().any(|j| j.id == joint) {
                    return Err(bad(format!("there is no joint with id {joint}; call list_joints")));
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
                Ok(json!({"joints": self.doc.joints.len()}))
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
                        if let Some(l) = self.doc.links.iter().find(|l| l.driven == j.id) {
                            v["driven_by"] = json!({"joint": l.driver, "ratio": round(l.ratio)});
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
                Ok(json!({"parts": parts, "board": board, "accuracy": dev.accuracy, "source": dev.source, "layout": report}))
            }
            "fit_device" => {
                let dev = device(args)?;
                let options = enclosure_options(args)?;
                let (id, board, report) = self.doc.fit_device(need(args, "id")?, dev, &options, arg(args, "resize")?.unwrap_or(false), arg(args, "with_board")?.unwrap_or(true), self.fonts.as_ref())?;
                self.solid(self.part(id)?)?;
                Ok(json!({"id": id, "board": board, "accuracy": dev.accuracy, "source": dev.source, "layout": report}))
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
                let mut out = json!({"collisions": self.clashes(), "not_print_ready": not_ready});
                if let Some(joint) = arg::<Id>(args, "sweep_joint")? {
                    let j = self.doc.joints.iter().find(|j| j.id == joint).cloned().ok_or_else(|| bad(format!("there is no joint with id {joint}")))?;
                    let steps = arg::<u32>(args, "steps")?.unwrap_or(24).clamp(2, 360);
                    let (lo, hi) = if j.limited { (j.min.min(j.max), j.max.max(j.min)) } else if j.kind == JointKind::Hinge { (0.0, 360.0) } else { (0.0, 50.0) };
                    let saved = self.doc.clone();
                    let mut hits = Vec::new();
                    for i in 0..=steps {
                        let v = lo + (hi - lo) * f64::from(i) / f64::from(steps);
                        self.doc.drive(joint, v);
                        let c = self.clashes();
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
                check_export_path(&path)?;
                let ids = match arg::<Vec<Id>>(args, "ids")? {
                    Some(ids) => ids,
                    // Stand-in boards are for designing around, not for printing.
                    None => self.doc.parts.iter().filter(|p| p.visible && !matches!(p.shape, Shape::Device(_))).map(|p| p.id).collect(),
                };
                let mut meshes = Vec::new();
                for id in ids {
                    let part = self.part(id)?;
                    let mesh = self.solid(part)?.transformed(&self.doc.pose(part)).mesh();
                    if !mesh.report().is_printable() {
                        return Err(bad(format!("part {} ({}) is not a closed solid and was not exported", id, part.name)));
                    }
                    meshes.push((part.name.clone(), mesh));
                }
                if meshes.is_empty() {
                    return Err(KernelError::Empty);
                }
                let refs: Vec<(String, &crate::TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
                export::export(&path, &refs)?;
                let triangles: usize = meshes.iter().map(|m| m.1.tris.len()).sum();
                Ok(json!({"path": path, "parts": meshes.len(), "triangles": triangles, "units": "mm"}))
            }
            other => Err(bad(format!("unknown tool `{other}`"))),
        }
    }
}

fn check_export_path(path: &Path) -> Result<()> {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("3mf" | "stl") => Ok(()),
        _ => Err(bad("`path` must end in .3mf or .stl")),
    }
}

/// `args` without the placement fields, for strict parsing of the rest.
fn strip(args: &Value, drop: &[Field]) -> Value {
    Value::Object(args.as_object().cloned().unwrap_or_default().into_iter().filter(|(k, _)| !drop.iter().any(|f| f.0 == k)).collect())
}
