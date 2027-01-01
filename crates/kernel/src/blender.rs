//! A design as a Python script for Blender: run there, it builds the same
//! parts again, step by step where a part was made in steps, with their
//! names, places, colours, groups and joints.
//!
//! The script stands on its own. Its tools are in `blender_tools.py`; what
//! is written here is the design: one function a part, then what is known
//! about each part, so that the script can check what it built.

use std::fmt::Write;

use crate::mesh::{BoolOp, TriMesh};
use crate::profile::{Profile, signed_area};
use crate::scene::{Document, Id, Joint, JointKind, Link, Part};
use crate::shape::{Child, Fill, Shape, Transform, build};
use crate::text::FontProvider;
use crate::{KernelError, Result};

const TOOLS: &str = include_str!("blender_tools.py");

/// Surfaces with more triangles than this are packed instead of listed.
const LISTED: usize = 60;

/// A finished script and what is in it.
#[derive(Clone, Debug, Default)]
pub struct Written {
    pub text: String,
    pub parts: usize,
    /// Parts the script makes from their measurements and steps.
    pub from_steps: usize,
    /// Parts it carries as a finished surface.
    pub as_surface: usize,
    pub joints: usize,
    /// Parts that cannot be built here either, by name.
    pub left_out: Vec<String>,
}

/// How a mesh is made again.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Box([f64; 3]),
    Cylinder { radius: f64, top: f64, height: f64, sides: u32 },
    Pyramid { sides: u32, radius: f64, top: f64, height: f64 },
    Ellipsoid { radii: [f64; 3], sides: u32 },
    Extrude { outlines: Vec<Vec<[f64; 2]>>, height: f64, top: f64, twist: f64 },
    Surface(TriMesh),
    Placed(Transform, Box<Step>),
    Combined(BoolOp, Vec<Step>),
}

impl Step {
    fn at(self, transform: Transform) -> Step {
        if transform == Transform::default() { self } else { Step::Placed(transform, Box::new(self)) }
    }

    /// Made of several solids: Blender cuts and joins them its own way.
    fn is_combined(&self) -> bool {
        match self {
            Step::Combined(..) => true,
            Step::Placed(_, of) => of.is_combined(),
            _ => false,
        }
    }

    fn triangles(&self) -> usize {
        match self {
            Step::Surface(mesh) => mesh.tris.len(),
            Step::Placed(_, of) => of.triangles(),
            Step::Combined(_, all) => all.iter().map(Step::triangles).sum(),
            _ => 0,
        }
    }
}

/// A mesh that is an outline pulled straight up, as that outline: the
/// outlines, where its bottom is and how high it is. Told from the mesh
/// alone, so it also finds gears, plain letters, washers and ribs.
pub fn as_extrusion(mesh: &TriMesh) -> Option<(Vec<Vec<[f64; 2]>>, f64, f64)> {
    let zs = || mesh.positions.iter().map(|p| p[2]);
    let (low, high) = (zs().fold(f64::MAX, f64::min), zs().fold(f64::MIN, f64::max));
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    if high - low < 1e-6 || !zs().all(|z| near(z, low) || near(z, high)) {
        return None;
    }
    // The bottom is seen from below: its edges, turned round, run
    // counter-clockwise from above.
    let mut edges = std::collections::HashMap::new();
    let mut inner = std::collections::HashSet::new();
    for t in &mesh.tris {
        if t.iter().all(|i| near(mesh.positions[*i as usize][2], low)) {
            for k in 0..3 {
                inner.insert((t[k], t[(k + 1) % 3]));
            }
        } else if !t.iter().all(|i| near(mesh.positions[*i as usize][2], high)) {
            // A wall must stand upright.
            let (a, b, c) = (mesh.p(t[0]), mesh.p(t[1]), mesh.p(t[2]));
            let n = (b - a).cross(c - a);
            if n.z.abs() > 1e-7 * n.length().max(1e-6) {
                return None;
            }
        }
    }
    for &(a, b) in &inner {
        if !inner.contains(&(b, a)) && edges.insert(b, a).is_some() {
            // Two outlines meet in a point.
            return None;
        }
    }
    let mut outlines = Vec::new();
    let mut starts: Vec<u32> = edges.keys().copied().collect();
    starts.sort_unstable();
    for start in starts {
        let mut line = Vec::new();
        let mut at = start;
        while let Some(next) = edges.remove(&at) {
            let p = mesh.positions[at as usize];
            line.push([p[0], p[1]]);
            at = next;
        }
        if line.is_empty() {
            continue;
        }
        if at != start || line.len() < 3 {
            return None;
        }
        outlines.push(line);
    }
    // Outer lines first, the largest at the front: easier to read.
    outlines.sort_by(|a, b| area(b).total_cmp(&area(a)));
    let whole: f64 = outlines.iter().map(|l| area(l)).sum::<f64>() * (high - low);
    let volume = mesh.report().volume;
    ((whole - volume).abs() <= 1e-7 * volume.abs() && clear_apart(&outlines)).then_some((outlines, low, high - low))
}

fn area(line: &[[f64; 2]]) -> f64 {
    signed_area(&line.iter().map(|p| manifold_rust::linalg::Vec2::new(p[0], p[1])).collect::<Vec<_>>())
}

/// No point is there twice: a place where two outlines touch cannot be
/// filled from outlines alone.
fn clear_apart(outlines: &[Vec<[f64; 2]>]) -> bool {
    let mut seen = std::collections::HashSet::new();
    outlines.iter().flatten().all(|p| seen.insert(p.map(|v| (v * 1e5).round() as i64)))
}

/// An outline pulled up, as a box where it is one.
fn pulled(outlines: Vec<Vec<[f64; 2]>>, height: f64, top: f64, twist: f64) -> Step {
    if let ([line], true) = (&outlines[..], top == 1.0 && twist == 0.0) {
        let side = |axis: usize| {
            let all = || line.iter().map(|p| p[axis]);
            (all().fold(f64::MAX, f64::min), all().fold(f64::MIN, f64::max))
        };
        let (x, y) = (side(0), side(1));
        if line.len() == 4 && line.iter().all(|p| (p[0] == x.0 || p[0] == x.1) && (p[1] == y.0 || p[1] == y.1)) {
            return Step::Box([x.1 - x.0, y.1 - y.0, height]).at(Transform::at([(x.0 + x.1) / 2.0, (y.0 + y.1) / 2.0, 0.0]));
        }
    }
    Step::Extrude { outlines, height, top, twist }
}

/// A finished solid: pulled up from an outline if it is that, or else its
/// surface.
fn plain(mesh: TriMesh) -> Step {
    match as_extrusion(&mesh) {
        Some((outlines, low, height)) => match (pulled(outlines, height, 1.0, 0.0), low) {
            (step, 0.0) => step,
            (Step::Placed(mut t, of), low) => {
                t.pos[2] += low;
                Step::Placed(t, of)
            }
            (step, low) => step.at(Transform::at([0.0, 0.0, low])),
        },
        None => Step::Surface(mesh),
    }
}

/// The steps of a shape that is not hollow.
fn outside(shape: &Shape, fonts: &dyn FontProvider) -> Result<Step> {
    let round = |r: f64, top: f64, height: f64, segments: u32| Step::Cylinder { radius: r, top, height, sides: segments.clamp(3, 720) };
    Ok(match shape {
        Shape::Box { size } => Step::Box(*size),
        Shape::Cylinder { radius, top_radius, height, segments } => round(*radius, *top_radius, *height, *segments),
        Shape::Extrude { profile: Profile::Ellipse { rx, ry }, height, top_scale, twist_deg, segments } if rx == ry && *twist_deg == 0.0 => {
            round(*rx, rx * top_scale.clamp(0.0, 4.0), *height, *segments)
        }
        Shape::Pyramid { sides, radius, top_scale, height } => Step::Pyramid { sides: (*sides).clamp(3, 720), radius: *radius, top: top_scale.clamp(0.0, 4.0), height: *height },
        Shape::Sphere { radius, segments } => Step::Ellipsoid { radii: [*radius; 3], sides: (*segments).clamp(4, 360) },
        Shape::Ellipsoid { radii, segments } => Step::Ellipsoid { radii: *radii, sides: (*segments).clamp(4, 360) },
        Shape::Extrude { profile, height, top_scale, twist_deg, segments } => {
            let outlines = profile.outline(*segments);
            if !clear_apart(&outlines) {
                return Ok(plain(build(shape, &Fill::Solid, fonts)?.mesh()));
            }
            pulled(outlines, *height, top_scale.clamp(0.0, 4.0), *twist_deg)
        }
        Shape::Group { op, children } => {
            let steps = children.iter().filter(|c| !c.off).map(|c| child(c, fonts)).collect::<Result<Vec<_>>>()?;
            Step::Combined(*op, steps)
        }
        _ => plain(build(shape, &Fill::Solid, fonts)?.mesh()),
    })
}

fn child(c: &Child, fonts: &dyn FontProvider) -> Result<Step> {
    Ok(steps(&c.shape, &c.fill, fonts)?.at(c.transform))
}

/// How a shape with its fill is made.
pub fn steps(shape: &Shape, fill: &Fill, fonts: &dyn FontProvider) -> Result<Step> {
    let body = outside(shape, fonts)?;
    let Some((cavity, ribs)) = shape.hollow(fill)? else { return Ok(body) };
    let inside = match (shape, fill) {
        (Shape::Sphere { radius, .. }, Fill::Shell { wall, .. }) => rounded_inside(&body, [radius - wall; 3], *wall),
        (Shape::Ellipsoid { radii, .. }, Fill::Shell { wall, .. }) => rounded_inside(&body, radii.map(|r| r - wall), *wall),
        _ => plain(cavity.mesh()),
    };
    // Ribs are what is left standing of the room inside: cut out of it, they
    // share no face with the walls that would have to be joined.
    let inside = match ribs {
        Some(ribs) => Step::Combined(BoolOp::Subtract, vec![inside, plain(ribs.mesh())]),
        None => inside,
    };
    Ok(Step::Combined(BoolOp::Subtract, vec![body, inside]))
}

fn rounded_inside(body: &Step, radii: [f64; 3], wall: f64) -> Step {
    let sides = match body {
        Step::Ellipsoid { sides, .. } => *sides,
        _ => 64,
    };
    Step::Ellipsoid { radii, sides }.at(Transform::at([0.0, 0.0, wall]))
}

// ---- writing -------------------------------------------------------------

/// A length in the script: whole millionths of a millimetre.
fn mm(v: f64) -> String {
    let r = (v * 1e6).round() / 1e6;
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

/// A number whose size is not known: an axis, an angle, a ratio.
fn exact(v: f64) -> String {
    let r = (v * 1e12).round() / 1e12;
    if r == 0.0 { "0".into() } else { format!("{r}") }
}

fn tuple(v: &[f64], how: fn(f64) -> String) -> String {
    format!("({})", v.iter().map(|x| how(*x)).collect::<Vec<_>>().join(", "))
}

/// Text as Python reads it. JSON escapes the same way.
fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into()).replace('\u{7f}', "\\u007f").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

/// A name inside a comment: one line of it.
fn comment(text: &str) -> String {
    text.chars().map(|c| if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') { ' ' } else { c }).collect()
}

/// A list broken into lines that can be read.
fn listed(items: impl Iterator<Item = String>, pad: &str) -> String {
    let mut out = String::from("[");
    let mut width = usize::MAX;
    for item in items {
        if width > 96 {
            let _ = write!(out, "\n{pad}    ");
            width = pad.len() + 4;
        } else {
            out.push(' ');
            width += 1;
        }
        width += item.len() + 1;
        out.push_str(&item);
        out.push(',');
    }
    let _ = write!(out, "\n{pad}]");
    out
}

/// Bytes as text: base 85 in the letters Python's `b85decode` reads.
fn base85(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 85] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz!#$%&()*+-;<=>?@^_`{|}~";
    let mut out = String::with_capacity(bytes.len() * 5 / 4 + 8);
    for chunk in bytes.chunks(4) {
        let mut four = [0u8; 4];
        four[..chunk.len()].copy_from_slice(chunk);
        let mut n = u32::from_be_bytes(four);
        let mut five = [0u8; 5];
        for digit in five.iter_mut().rev() {
            *digit = LETTERS[(n % 85) as usize];
            n /= 85;
        }
        out.extend(five[..chunk.len() + 1].iter().map(|b| *b as char));
    }
    out
}

/// A surface as `packed` in the script reads it.
fn pack(mesh: &TriMesh) -> Result<String> {
    let mut data = Vec::with_capacity(8 + mesh.positions.len() * 12 + mesh.tris.len() * 12);
    data.extend((mesh.positions.len() as u32).to_le_bytes());
    data.extend((mesh.tris.len() as u32).to_le_bytes());
    data.extend(mesh.positions.iter().flatten().flat_map(|v| (*v as f32).to_le_bytes()));
    data.extend(mesh.tris.iter().flatten().flat_map(|v| v.to_le_bytes()));
    let mut packer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    std::io::Write::write_all(&mut packer, &data).and_then(|()| packer.finish()).map(|b| base85(&b)).map_err(|e| KernelError::Io(e.to_string()))
}

/// A part worked out: the slow half, done for several at a time.
struct Made {
    whole: TriMesh,
    /// The whole as it goes to other files, for parts made of several.
    tidy: Option<TriMesh>,
    step: Step,
}

fn work_out(part: &Part, fonts: &dyn FontProvider) -> Result<Made> {
    let solid = part.solid(fonts)?;
    let whole = solid.mesh();
    let step = if part.form.is_plain() && is_built_up(&part.shape) { steps(&part.shape, &part.fill, fonts)? } else { plain(whole.clone()) };
    // Steps that take more room than what they make are no help.
    let step = if step.is_combined() && step.triangles() > 4 * whole.tris.len() + 1000 { Step::Surface(TriMesh::default()) } else { step };
    // A surface is written as it goes to other files: tidy.
    if matches!(step, Step::Surface(_)) {
        return Ok(Made { step: Step::Surface(solid.print_mesh()), tidy: None, whole });
    }
    let tidy = step.is_combined().then(|| solid.print_mesh());
    Ok(Made { whole, tidy, step })
}

/// All of them, in their order, on as many threads as there are cores.
fn work_out_all(parts: &[&Part], fonts: &(dyn FontProvider + Sync)) -> Vec<Result<Made>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: Vec<_> = parts.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let workers = std::thread::available_parallelism().map_or(1, usize::from).min(8).min(parts.len());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(part) = parts.get(i) else { break };
                    let made = crate::guarded(|| work_out(part, fonts));
                    *done[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(made);
                }
            });
        }
    });
    done.into_iter().map(|d| d.into_inner().unwrap_or_else(|e| e.into_inner()).unwrap_or(Err(KernelError::Empty))).collect()
}

/// Shapes whose steps are known from their measurements; all others are
/// told from their finished mesh.
fn is_built_up(shape: &Shape) -> bool {
    matches!(shape, Shape::Box { .. } | Shape::Cylinder { .. } | Shape::Pyramid { .. } | Shape::Sphere { .. } | Shape::Ellipsoid { .. } | Shape::Extrude { .. } | Shape::Group { .. })
}

/// The script while it is written.
struct Script {
    design: String,
    table: String,
    surfaces: String,
}

impl Script {
    fn keep_surface(&mut self, name: &str, mesh: &TriMesh) -> Result<()> {
        let text = pack(mesh)?;
        let _ = writeln!(self.surfaces, "    \"{name}\": \"\"\"");
        let mut rest = text.as_str();
        while !rest.is_empty() {
            let (line, more) = rest.split_at(rest.len().min(120));
            let _ = writeln!(self.surfaces, "{line}");
            rest = more;
        }
        self.surfaces.push_str("\"\"\",\n");
        Ok(())
    }

    /// One step as a call. `name` is for surfaces that are packed.
    fn call(&mut self, step: &Step, pad: &str, name: &str, count: &mut usize) -> Result<String> {
        Ok(match step {
            Step::Box([w, d, h]) => format!("box({}, {}, {})", mm(*w), mm(*d), mm(*h)),
            Step::Cylinder { radius, top, height, sides } if radius == top => format!("cylinder({}, {}, {sides})", mm(*radius), mm(*height)),
            Step::Cylinder { radius, top, height, sides } => format!("cone({}, {}, {}, {sides})", mm(*radius), mm(*top), mm(*height)),
            Step::Pyramid { sides, radius, top, height } => {
                let top = if *top == 0.0 { String::new() } else { format!(", top={}", exact(*top)) };
                format!("pyramid({sides}, {}, {}{top})", mm(*radius), mm(*height))
            }
            Step::Ellipsoid { radii: [x, y, z], sides } if x == y && y == z => format!("sphere({}, {sides})", mm(*x)),
            Step::Ellipsoid { radii: [x, y, z], sides } => format!("ellipsoid({}, {}, {}, {sides})", mm(*x), mm(*y), mm(*z)),
            Step::Extrude { outlines, height, top, twist } => {
                let mut out = String::from("extrude([");
                for line in outlines {
                    let _ = write!(out, "\n{pad}    {},", listed(line.iter().map(|p| tuple(p, mm)), &format!("{pad}    ")));
                }
                let _ = write!(out, "\n{pad}], {}", mm(*height));
                if *top != 1.0 {
                    let _ = write!(out, ", top={}", exact(*top));
                }
                if *twist != 0.0 {
                    let _ = write!(out, ", twist={}", exact(*twist));
                }
                out.push(')');
                out
            }
            Step::Surface(mesh) if mesh.tris.len() <= LISTED => {
                let points = listed(mesh.positions.iter().map(|p| tuple(p, mm)), pad);
                let faces = listed(mesh.tris.iter().map(|t| format!("({}, {}, {})", t[0], t[1], t[2])), pad);
                format!("surface({points}, {faces})")
            }
            Step::Surface(mesh) => {
                *count += 1;
                let name = format!("{name}_{count}");
                self.keep_surface(&name, mesh)?;
                format!("packed(\"{name}\")")
            }
            Step::Placed(t, of) => {
                let inner = self.call(of, pad, name, count)?;
                let at = if t.pos == [0.0; 3] { String::new() } else { format!(", at={}", tuple(&t.pos, mm)) };
                let turn = if t.rot_deg == [0.0; 3] { String::new() } else { format!(", turn={}", tuple(&t.rot_deg, exact)) };
                format!("place({inner}{at}{turn})")
            }
            Step::Combined(op, all) => {
                let word = match op {
                    BoolOp::Add => "join",
                    BoolOp::Subtract => "cut",
                    BoolOp::Intersect => "keep",
                };
                let deeper = format!("{pad}    ");
                let mut out = format!("{word}(");
                for one in all {
                    let _ = write!(out, "\n{deeper}{},", self.call(one, &deeper, name, count)?);
                }
                let _ = write!(out, "\n{pad})");
                out
            }
        })
    }

    fn part(&mut self, doc: &Document, part: &Part, made: &Made) -> Result<bool> {
        let Made { whole, tidy, step } = made;
        let id = part.id;
        let is_surface = matches!(step, Step::Surface(_));
        // Blender cuts its own way: the surface as it is here goes along,
        // tidy, as it goes to other files, and the part is compared with it.
        let mesh = match (step, tidy) {
            (Step::Surface(mesh), _) => mesh,
            (_, Some(mesh)) => {
                self.keep_surface(&format!("part_{id}"), mesh)?;
                mesh
            }
            (_, None) => whole,
        };
        let call = self.call(step, "    ", &format!("part_{id}_shape"), &mut 0)?;
        let _ = write!(self.design, "\n\n# {}\ndef part_{id}():\n    return {call}\n", comment(&part.name));

        let sizes = if is_surface { mesh } else { whole };
        let (low, high) = sizes.positions.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), p| (std::array::from_fn(|i| l[i].min(p[i])), std::array::from_fn(|i| h[i].max(p[i]))));
        let area: f64 = mesh.tris.iter().map(|t| (mesh.p(t[1]) - mesh.p(t[0])).cross(mesh.p(t[2]) - mesh.p(t[0])).length() / 2.0).sum();
        let [r, g, b] = part.color;
        let t = &mut self.table;
        let _ = write!(t, "    {id}: {{\n        \"name\": {}, \"make\": part_{id},\n        \"at\": {}, \"turn\": {},\n        \"color\": \"#{r:02x}{g:02x}{b:02x}\"", quoted(&part.name), tuple(&part.transform.pos, mm), tuple(&part.transform.rot_deg, exact));
        if let Some(m) = &part.material {
            let _ = write!(t, ", \"material\": {}", quoted(m));
        }
        if let Some(group) = part.group.and_then(|g| doc.groups.iter().find(|x| x.id == g)) {
            let _ = write!(t, ", \"group\": {}", quoted(&group.name));
        }
        if let Some(j) = carrier(doc, part.id) {
            let _ = write!(t, ", \"moves_with\": {j}");
        }
        // Blender finds the faces again by a point on each: its own are
        // others where it cuts and joins the steps anew.
        let spots: Vec<String> = crate::surfaces::marks(part, whole).into_iter().zip(&part.surfaces).filter_map(|(mark, s)| {
            let (tri, at) = mark?;
            let [r, g, b] = s.color;
            let material = s.material.as_ref().map(|m| format!(", \"material\": {}", quoted(m))).unwrap_or_default();
            Some(format!("            {{\"on\": {}, \"looks\": {}, \"color\": \"#{r:02x}{g:02x}{b:02x}\"{material}}},\n", tuple(&at.to_array(), exact), tuple(&whole.face_normal(whole.tris[tri]).to_array(), exact)))
        }).collect();
        if !spots.is_empty() {
            let _ = write!(t, ",\n        \"painted\": [\n{}        ]", spots.concat());
        }
        for (on, word) in [(!part.visible, "hidden"), (part.see_through, "see_through"), (is_surface, "is_surface")] {
            if on {
                let _ = write!(t, ", \"{word}\": True");
            }
        }
        let _ = write!(t, ",\n        \"volume\": {}, \"area\": {}, \"low\": {}, \"high\": {},\n    }},\n", mm(sizes.report().volume), mm(area), tuple(&low, mm), tuple(&high, mm));
        Ok(is_surface)
    }
}

/// The joint that moves a part last: its own first one, which all others
/// carry along, or that of the nearest part it is attached to.
fn carrier(doc: &Document, part: Id) -> Option<Id> {
    let mut at = doc.part(part);
    // No more steps than the kernel itself follows.
    for _ in 0..64 {
        let p = at?;
        if let Some(j) = doc.joint_of(p.id) {
            return Some(j.id);
        }
        at = p.parent.and_then(|id| doc.part(id));
    }
    None
}

/// What carries a joint: the next joint of the same part, or whatever
/// carries the part that one is attached to.
fn carried_by(doc: &Document, joint: &Joint) -> Option<Id> {
    let mut own = doc.joints_of(joint.part).skip_while(|j| j.id != joint.id).skip(1);
    own.next().map(|j| j.id).or_else(|| doc.part(joint.part)?.parent.and_then(|p| carrier(doc, p)))
}

/// The links that have an effect: the last one to each joint, without
/// those that would close a circle.
fn working_links(doc: &Document) -> Vec<&Link> {
    let there = |id: Id| doc.joints.iter().any(|j| j.id == id);
    let mut out: Vec<&Link> = Vec::new();
    for (i, link) in doc.links.iter().enumerate() {
        if !there(link.driver) || !there(link.driven) || doc.links[i + 1..].iter().any(|l| l.driven == link.driven && there(l.driver)) {
            continue;
        }
        let mut at = link.driver;
        while at != link.driven {
            match out.iter().find(|l| l.driven == at) {
                Some(l) => at = l.driver,
                None => break,
            }
        }
        if at != link.driven {
            out.push(link);
        }
    }
    out
}

/// The joints the chosen parts need: those that move them, and those that
/// drive these.
fn needed(doc: &Document, parts: &[&Part], links: &[&Link]) -> Vec<Id> {
    let mut all: Vec<Id> = parts.iter().filter_map(|p| carrier(doc, p.id)).collect();
    let mut i = 0;
    while let Some(id) = all.get(i).copied() {
        i += 1;
        let next = doc.joints.iter().find(|j| j.id == id).and_then(|j| carried_by(doc, j));
        for id in next.into_iter().chain(links.iter().filter(|l| l.driven == id).map(|l| l.driver)) {
            if !all.contains(&id) {
                all.push(id);
            }
        }
    }
    all
}

/// Write the design, or the parts in `only`, as a script for Blender.
pub fn script(doc: &Document, title: &str, only: Option<&[Id]>, fonts: &(dyn FontProvider + Sync)) -> Result<Written> {
    let title = if title.trim().is_empty() { "Mechwright design" } else { title.trim() };
    let mut written = Written::default();
    let mut s = Script { design: String::new(), table: String::new(), surfaces: String::new() };
    let chosen: Vec<&Part> = doc.parts.iter().filter(|p| only.is_none_or(|ids| ids.contains(&p.id))).collect();
    let mut parts = Vec::new();
    for (&part, made) in chosen.iter().zip(work_out_all(&chosen, fonts)) {
        let Ok(made) = made else {
            written.left_out.push(part.name.clone());
            continue;
        };
        if s.part(doc, part, &made)? {
            written.as_surface += 1;
        } else {
            written.from_steps += 1;
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return Err(KernelError::Empty);
    }
    written.parts = parts.len();

    let links = working_links(doc);
    let used = needed(doc, &parts, &links);
    let joints: Vec<&Joint> = doc.joints.iter().filter(|j| used.contains(&j.id)).collect();
    let links: Vec<&Link> = links.into_iter().filter(|l| used.contains(&l.driven)).collect();
    written.joints = joints.len();
    let mut motion = String::new();
    for j in &joints {
        let axis = glam::DVec3::from_array(j.axis).normalize_or(glam::DVec3::Z).to_array();
        let kind = if j.kind == JointKind::Hinge { "hinge" } else { "slider" };
        let owner = doc.part(j.part).map_or_else(|| j.name.clone(), |p| if doc.joints_of(p.id).count() > 1 { format!("{}: {}", p.name, j.name) } else { format!("{}: {kind}", p.name) });
        let _ = write!(motion, "    {}: {{\n        \"name\": {}, \"kind\": \"{kind}\", \"at\": {}, \"axis\": {}, \"value\": {}", j.id, quoted(&owner), tuple(&j.origin, mm), tuple(&axis, exact), exact(j.value));
        if j.limited {
            let _ = write!(motion, ", \"limits\": {}", tuple(&[j.min.min(j.max), j.max.max(j.min)], exact));
        }
        if let Some(by) = carried_by(doc, j) {
            let _ = write!(motion, ", \"carried_by\": {by}");
        }
        motion.push_str(",\n    },\n");
    }
    let mut follow = String::new();
    for l in &links {
        let _ = write!(follow, "    {{\"driver\": {}, \"driven\": {}, \"ratio\": {}", l.driver, l.driven, exact(l.ratio));
        if l.offset != 0.0 {
            let _ = write!(follow, ", \"offset\": {}", exact(l.offset));
        }
        if l.swing != 0.0 {
            let _ = write!(follow, ", \"swing\": {}, \"cycles\": {}, \"phase\": {}", exact(l.swing), exact(l.cycles), exact(l.phase));
        }
        if !l.curve.is_empty() {
            let _ = write!(follow, ", \"curve\": {}", listed(l.curve.iter().map(|v| exact(*v)), "    "));
        }
        follow.push_str("},\n");
    }
    // Turned by hand: a joint that leads others and follows none.
    let drives = links.iter().map(|l| l.driver).find(|id| !links.iter().any(|l| l.driven == *id)).or_else(|| joints.first().map(|j| j.id));

    let clean = comment(title).replace(['"', '\\'], "'");
    let how_many = format!("{} parts, {} joints. Rebuilt from their measurements: {}. Kept as a surface: {}.", written.parts, written.joints, written.from_steps, written.as_surface);
    let missing: String = written.left_out.iter().map(|n| format!("\n# Not in this script, because Mechwright Studio could not build it: {}", comment(n))).collect();
    let made = crate::licence::line();
    let mut t = String::with_capacity(s.design.len() + s.table.len() + s.surfaces.len() + TOOLS.len() + 4096);
    let _ = write!(
        t,
        r#"# {clean}: a design from Mechwright Studio, rebuilt in Blender.
# {made}
#
# To run it: open the Scripting tab in Blender, press Open, choose this file
# and press Run Script (the triangle). Or, from a command line:
#     blender --python this_file.py
#
# {how_many}{missing}
#
# Made for Blender 3.6 and later, tested on 5.0 to 5.3. Needs no add-on. All sizes are in
# millimetres. Run it again and what it made before is replaced; everything
# else in the scene is left alone.
#
# To change the design: change numbers in the parts below, set CHECK to False
# (it would find that the part is no longer the original) and run it again.
#
# To move it by hand: choose an arrow in the collection Joints and turn it
# about its own Z (keys R Z Z) or slide it along that (G Z Z), or type the
# number under Rotation Z or Location Z in the side bar (N). What is driven
# follows. The empty with the name of the design moves everything.

import base64
import itertools
import math
import struct
import time
import zlib

import bpy
from mathutils import Euler, Matrix, Vector
from mathutils.bvhtree import BVHTree
from mathutils.geometry import delaunay_2d_cdt

# ---- Settings -------------------------------------------------------------

# False: a 20 mm cube is 20 mm in the units of the scene. True: one Blender
# unit is one millimetre, whatever the units of the scene say.
ONE_UNIT_IS_MM = False
# "steps": cut and joined parts are cut and joined again in Blender.
# "surface": they are brought in with their exact finished surface.
BUILD = "steps"
# Compare every part with its volume, surface and size in Mechwright Studio,
# and use the exact surface where the steps gave something else.
CHECK = True
# Let the joint that drives the others run, one turn in so many frames.
ANIMATE = False
ANIMATE_FRAMES = 120

TITLE = {name}

# ---- The parts, each standing at its own origin ---------------------------
{design}

# ---- Where they stand, how they look, and what they must come to ----------

PARTS = {{
{table}}}

# ---- What moves: axes as they are before anything has moved ---------------

JOINTS = {{
{motion}}}

# value of the driven joint = offset + ratio * driver
#     + swing * sin(cycles * driver + phase) + curve over one turn
LINKS = [
{follow}]

# The joint ANIMATE turns.
DRIVES = {drives}


{TOOLS}

# ---- Large surfaces, packed ------------------------------------------------

SURFACES = {{
{surfaces}}}


build()
"#,
        name = quoted(title),
        design = s.design,
        table = s.table,
        surfaces = s.surfaces,
        drives = drives.map_or_else(|| "None".into(), |d| d.to_string()),
    );
    written.text = t;
    Ok(written)
}
