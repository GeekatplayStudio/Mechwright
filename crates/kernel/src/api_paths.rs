//! The part of the command API for paths: a line of corners and curves, the
//! shape that goes along it, and the slices where that shape changes.

use glam::{DMat4, DVec3};
use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, parse_color, r3, round, schema};
use crate::Result;
use crate::paths::{self, Knot, PathShape, Section, Slice};
use crate::scene::{Id, to_transform};
use crate::shape::{Fill, Shape, Transform};

const SHAPE: Field = ("shape", "string", "line: only the path, which is not printed. round: a bar or, with `wall`, a pipe. rectangle, polygon and star: the same with corners. wall: a wall standing on the path. filled: what a closed path runs around, pulled up. outline: the outline of a drawn part, see `outline_of`.", false);
const CORNERS: Field = ("corners", "integer", "For a polygon its corners, 3 to 64; for a star its points, 3 to 32. Default 6 and 5.", false);
const INNER: Field = ("inner", "number", "For a star: how far out its inner corners are, percent of its points, 10 to 95. Default 50.", false);
const OUTLINE: Field = ("outline_of", "integer", "For `outline`: id of a part that was drawn and pulled up; its outline is what goes along the path.", false);
const WIDTH: Field = ("width", "number", "Across, mm: the diameter of a round one, of the circle through the corners of a polygon or star, the thickness of a wall. Default 10; 2 for a wall.", false);
const HEIGHT: Field = ("height", "number", "Up, mm: as `width` when left out, 20 for a wall or what is filled.", false);
const TURN: Field = ("turn", "number", "Degrees the shape is turned about the path.", false);
const SMOOTH: Field = ("smooth_points", "boolean", "Curve the path through its points instead of giving it corners there. Default false.", false);
const HANDLES: Field = ("handles", "points3", "For curves of your own: for each point where its handle ahead ends, seen from the point, [x, y, z] in mm. The handle behind is its mirror. [0, 0, 0] is a corner.", false);
const BACK: Field = ("handles_back", "points3", "For points whose handles differ: the handles behind, like `handles`.", false);

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    let shaped: [Field; 11] = [
        SHAPE, CORNERS, INNER, OUTLINE, WIDTH, HEIGHT, TURN,
        ("round_corners", "number", "Radius of the corners of the shape, mm. Default 0.", false),
        ("wall", "number", "Makes it hollow with a wall this thick, mm: a pipe of any of the shapes. 0 makes it solid.", false),
        ("open_ends", "boolean", "With `wall`: the ends are open; for a filled one the top. Default true.", false),
        ("soft", "boolean", "Between slices the size changes softly (default) and not in straight lines.", false),
    ];
    let mut add = vec![
        ("points", "points3", "The points of the path, [x, y, z] in mm.", true),
        SMOOTH, HANDLES, BACK,
        ("closed", "boolean", "It goes on from the last point to the first. Default false.", false),
    ];
    add.extend(shaped);
    add.extend([("name", "string", "Name shown in the parts list.", false), ("color", "string", "Display colour as #rrggbb.", false)]);
    let mut give = vec![("id", "integer", "Id of the path.", true)];
    give.extend(shaped);
    let slice: [Field; 8] = [
        WIDTH, HEIGHT, ("turn", "number", "Degrees more than the whole shape is turned.", false),
        ("shift", "vec2", "How far the shape is beside the path, mm: to the left and up, looking along it. Default [0, 0].", false),
        ("shape", "string", "A shape of its own at this place: round, rectangle, polygon, star or outline; same: that of the whole path. In between one goes over into the other.", false),
        CORNERS, INNER, OUTLINE,
    ];
    let mut more = vec![("id", "integer", "Id of the path.", true), ("at", "number", "Where on the way, percent of its length: 0 is the beginning, 100 the end.", true)];
    more.extend(slice);
    let mut change = vec![
        ("id", "integer", "Id of the path.", true),
        ("slice", "integer", "Which slice, counted from the beginning of the path, the first being 1.", true),
        ("at", "number", "Where on the way, percent of its length. It does not pass its neighbours.", false),
    ];
    change.extend(slice);
    change.push(("remove", "boolean", "Take the slice away.", false));
    vec![
        t("add_path", "Draw a path through points, with corners or curves, and give it a shape: a pipe, a bar with any number of corners, a star, a wall, or what it runs around. Everything can be changed later: points, curves, shape, size, and the shape at single places on the way (`add_path_slice`).", schema(&add), false),
        t("shape_path", "Give a path another shape or other sizes: round, rectangle, polygon, star, wall, filled, an outline of your own, or back to only a line; solid or hollow. What is left out stays.", schema(&give), false),
        t("change_path", "Change where a path goes: its points and curves, closed or open, or the other way round.", schema(&[
            ("id", "integer", "Id of the path.", true),
            ("points", "points3", "All points anew, [x, y, z] in mm.", false),
            SMOOTH, HANDLES, BACK,
            ("closed", "boolean", "Whether it goes on from the last point to the first.", false),
            ("reverse", "boolean", "Let it run the other way round.", false),
        ]), false),
        t("add_path_slice", "Put a slice on a path: a place where the shape has its own size, turn, position or form. Between slices it goes over from one to the next. What is left out is as the shape is there now.", schema(&more), false),
        t("change_path_slice", "Change a slice of a path, move it along, or take it away.", schema(&change), false),
        t("path_from_outline", "Make a path along the outline of a part that was drawn and pulled up, or along the line of a wall. The part stays. Give the path a shape with `shape_path`.", schema(&[
            ("id", "integer", "Id of the drawn part.", true),
            ("raise", "number", "How high above its base the path runs, mm. Default 0.", false),
        ]), false),
        t("path_info", "A path in numbers: its points and handles in the world, its length, its shape and its slices.", schema(&[("id", "integer", "Id of the path.", true)]), true),
    ]
}

/// A path from points and handles that are all seen from `middle`.
fn knots(args: &Value, closed: bool) -> Result<Option<Vec<Knot>>> {
    let Some(points) = arg::<Vec<[f64; 3]>>(args, "points")? else { return Ok(None) };
    let list = |name: &str| -> Result<Option<Vec<[f64; 3]>>> {
        let all = arg::<Vec<[f64; 3]>>(args, name)?;
        if all.as_ref().is_some_and(|l| l.len() != points.len()) {
            return Err(bad(format!("`{name}` needs one entry for each point")));
        }
        Ok(all)
    };
    let (ahead, back) = (list("handles")?, list("handles_back")?);
    let mut path = PathShape::new(points.iter().enumerate().map(|(i, p)| {
        let ahead = ahead.as_ref().map_or([0.0; 3], |a| a[i]);
        let behind = back.as_ref().map_or(ahead.map(|v| -v), |b| b[i]);
        Knot { at: *p, ahead, back: behind, free: back.is_some() }
    }).collect(), closed);
    if arg(args, "smooth_points")?.unwrap_or(false) && ahead.is_none() {
        let n = path.knots.len();
        // All of them see their neighbours, and not what was made of them.
        let bent: Vec<Knot> = (0..n).map(|i| { let mut p = path.clone(); if closed || i > 0 && i + 1 < n { p.bend_or_sharpen(i) } p.knots[i] }).collect();
        path.knots = bent;
    }
    Ok(Some(path.knots))
}

impl Session {
    pub(super) fn dispatch_paths(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "add_path" => self.add_path(args),
            "shape_path" => self.shape_path(args),
            "change_path" => self.change_path(args),
            "add_path_slice" => self.add_path_slice(args),
            "change_path_slice" => self.change_path_slice(args),
            "path_from_outline" => self.path_from_outline(args),
            "path_info" => self.path_info(args),
            _ => return None,
        })
    }

    fn path_of(&self, args: &Value) -> Result<(Id, PathShape)> {
        let id: Id = need(args, "id")?;
        match &self.part(id)?.shape {
            Shape::Path(path) => Ok((id, path.clone())),
            _ => Err(bad("this part is not a path: draw one with the pen, or use `path_from_outline`")),
        }
    }

    /// The shape that is told, with the sizes it has of itself.
    fn section(&self, args: &Value, now: &Section) -> Result<(Section, Option<[f64; 2]>)> {
        let corners = arg::<u32>(args, "corners")?;
        let inner = arg::<f64>(args, "inner")?.map(|v| v / 100.0);
        let name = arg::<String>(args, "shape")?;
        Ok((match name.as_deref().unwrap_or(now.key()) {
            "line" => Section::Line,
            "round" => Section::Round,
            "rectangle" => Section::Rectangle,
            "polygon" => Section::Polygon { corners: corners.unwrap_or(if let Section::Polygon { corners } = now { *corners } else { 6 }) },
            "star" => {
                let (p, i) = if let Section::Star { points, inner } = now { (*points, *inner) } else { (5, 0.5) };
                Section::Star { points: corners.unwrap_or(p), inner: inner.unwrap_or(i) }
            }
            "wall" => Section::Wall,
            "filled" => Section::Filled,
            "outline" => match (arg::<Id>(args, "outline_of")?, now) {
                (Some(of), _) => {
                    let (own, size) = paths::outline_of(&self.part(of)?.shape)?;
                    return Ok((own, Some(size)));
                }
                (None, Section::Own { .. }) => now.clone(),
                _ => return Err(bad("say with `outline_of` which drawn part's outline it is")),
            },
            _ => return Err(bad("`shape` is line, round, rectangle, polygon, star, wall, filled or outline")),
        }, None))
    }

    /// The shape and the sizes that are told, on a path.
    fn dressed(&self, args: &Value, mut path: PathShape, fill: Fill) -> Result<(PathShape, Fill)> {
        let (section, size) = self.section(args, &path.section)?;
        path.give(section);
        if let Some([w, h]) = size {
            (path.width, path.height) = (w, h);
        }
        if let Some(w) = arg::<f64>(args, "width")? {
            // What is as high as it is wide stays so.
            if path.height == path.width {
                path.height = w;
            }
            path.width = w;
        }
        path.height = arg(args, "height")?.unwrap_or(path.height);
        path.turn = arg(args, "turn")?.unwrap_or(path.turn);
        path.round = arg(args, "round_corners")?.unwrap_or(path.round);
        path.smooth = arg(args, "soft")?.unwrap_or(path.smooth);
        let open = arg::<bool>(args, "open_ends")?;
        let (was, ends, infill) = if let Fill::Shell { wall, open_top, infill } = fill { (wall, open_top, infill) } else { (0.0, true, 0.0) };
        let wall = arg::<f64>(args, "wall")?.unwrap_or(was);
        let fill = if wall > 0.0 && !path.is_line() { Fill::Shell { wall, open_top: open.unwrap_or(ends), infill } } else { Fill::Solid };
        Ok((path, fill))
    }

    fn store_path(&mut self, id: Id, path: PathShape, fill: Option<Fill>) -> Result<Value> {
        let part = self.part(id)?;
        let next = paths::changed(part, path, fill.unwrap_or(part.fill), self.fonts.as_ref())?;
        if let Some(part) = self.doc.part_mut(id) {
            *part = next;
        }
        self.path_info(&json!({"id": id}))
    }

    fn add_path(&mut self, args: &Value) -> Result<Value> {
        let closed = arg(args, "closed")?.unwrap_or(false);
        need::<Vec<[f64; 3]>>(args, "points")?;
        let knots = knots(args, closed)?.unwrap_or_default();
        let path = PathShape::new(knots, closed);
        path.check()?;
        let color = arg::<String>(args, "color")?.as_deref().map(parse_color).transpose()?;
        let middle = path.middle();
        let (path, fill) = self.dressed(args, path.moved(-middle), Fill::Solid)?;
        // Refuse what cannot be built, rather than adding a broken part.
        crate::shape::build(&Shape::Path(path.clone()), &fill, self.fonts.as_ref())?;
        let id = self.doc.add(Shape::Path(path), fill, Transform::at(middle.to_array()));
        if let Some(part) = self.doc.part_mut(id) {
            if let Some(name) = arg(args, "name")? {
                part.name = name;
            }
            part.color = color.unwrap_or(part.color);
        }
        self.path_info(&json!({"id": id}))
    }

    fn shape_path(&mut self, args: &Value) -> Result<Value> {
        let (id, path) = self.path_of(args)?;
        let (path, fill) = self.dressed(args, path, self.part(id)?.fill)?;
        self.store_path(id, path, Some(fill))
    }

    fn change_path(&mut self, args: &Value) -> Result<Value> {
        let (id, mut path) = self.path_of(args)?;
        path.closed = arg(args, "closed")?.unwrap_or(path.closed);
        if let Some(points) = knots(args, path.closed)? {
            let to_own = self.doc.pose(self.part(id)?).inverse();
            path.knots = points.into_iter().map(|k| Knot {
                at: to_own.transform_point3(k.place()).to_array(),
                ahead: to_own.transform_vector3(DVec3::from_array(k.ahead)).to_array(),
                back: to_own.transform_vector3(DVec3::from_array(k.back)).to_array(),
                free: k.free,
            }).collect();
        }
        if arg(args, "reverse")?.unwrap_or(false) {
            path.reverse();
        }
        self.store_path(id, path, None)
    }

    fn told_slice(&self, args: &Value, whole: &Section, mut slice: Slice) -> Result<Slice> {
        if let Some(w) = arg::<f64>(args, "width")? {
            if slice.height == slice.width {
                slice.height = w;
            }
            slice.width = w;
        }
        slice.height = arg(args, "height")?.unwrap_or(slice.height);
        slice.turn = arg(args, "turn")?.unwrap_or(slice.turn);
        slice.shift = arg(args, "shift")?.unwrap_or(slice.shift);
        let sized = ["width", "height"].iter().any(|n| args.get(n).is_some_and(|v| !v.is_null()));
        let corners = args.get("corners").or(args.get("inner")).is_some_and(|v| !v.is_null());
        match arg::<String>(args, "shape")?.as_deref() {
            Some("same") => slice.section = None,
            None if !corners => {}
            _ => {
                let (own, size) = self.section(args, slice.section.as_ref().unwrap_or(whole))?;
                if let Some([w, h]) = size.filter(|_| !sized) {
                    (slice.width, slice.height) = (w, h);
                }
                slice.section = Some(own);
            }
        }
        Ok(slice)
    }

    fn add_path_slice(&mut self, args: &Value) -> Result<Value> {
        let (id, mut path) = self.path_of(args)?;
        path.takes_slices()?;
        let at = need::<f64>(args, "at")? / 100.0;
        if !(0.0..=1.0).contains(&at) {
            return Err(bad("`at` is 0 to 100 percent of the way"));
        }
        let slice = self.told_slice(args, &path.section, path.slice_at(at))?;
        let n = path.add_slice(slice) + 1;
        let mut out = self.store_path(id, path, None)?;
        out["slice"] = json!(n);
        Ok(out)
    }

    fn change_path_slice(&mut self, args: &Value) -> Result<Value> {
        let (id, mut path) = self.path_of(args)?;
        let n: usize = need(args, "slice")?;
        let i = n.checked_sub(1).filter(|i| *i < path.slices.len()).ok_or_else(|| bad(format!("this path has {} slices, counted from 1", path.slices.len())))?;
        if arg(args, "remove")?.unwrap_or(false) {
            path.slices.remove(i);
            return self.store_path(id, path, None);
        }
        path.slices[i] = self.told_slice(args, &path.section, path.slices[i].clone())?;
        if let Some(at) = arg::<f64>(args, "at")? {
            path.slide(i, at / 100.0);
        }
        self.store_path(id, path, None)
    }

    fn path_from_outline(&mut self, args: &Value) -> Result<Value> {
        let part = self.part(need(args, "id")?)?;
        let (name, color, pose) = (format!("Path of {}", part.name), part.color, self.doc.pose(part));
        let own = part.form.is_plain().then(|| crate::sweep::drawn(&part.shape, DMat4::IDENTITY)).flatten().ok_or_else(|| bad("`id` is a part that was drawn and pulled up, and is not scaled or bent"))?;
        let line = own.path(arg::<f64>(args, "raise")?.unwrap_or(0.0))?;
        let path = PathShape::new(line.points.into_iter().map(Knot::corner).collect(), line.closed);
        path.check()?;
        let middle = path.middle();
        let id = self.doc.add(Shape::Path(path.moved(-middle)), Fill::Solid, to_transform(&(pose * DMat4::from_translation(middle))));
        if let Some(part) = self.doc.part_mut(id) {
            (part.name, part.color) = (name, color);
        }
        self.path_info(&json!({"id": id}))
    }

    fn path_info(&mut self, args: &Value) -> Result<Value> {
        let (id, path) = self.path_of(args)?;
        let part = self.part(id)?;
        let pose = self.doc.pose(part);
        let mut out = self.summary(part, false);
        let way = |v: [f64; 3]| r3(pose.transform_vector3(DVec3::from_array(v)).to_array());
        let named = |v: &mut Value, s: &Section| {
            v["shape"] = json!(s.key());
            match s {
                Section::Polygon { corners } => v["corners"] = json!(corners),
                Section::Star { points, inner } => (v["corners"], v["inner"]) = (json!(points), json!(round(inner * 100.0))),
                _ => {}
            }
        };
        out["length"] = json!(round(path.length()));
        out["closed"] = json!(path.closed);
        out["points"] = path.knots.iter().map(|k| {
            let mut v = json!({"at": r3(pose.transform_point3(k.place()).to_array())});
            if !k.is_corner() {
                (v["ahead"], v["back"]) = (json!(way(k.ahead)), json!(way(k.back)));
            }
            v
        }).collect();
        named(&mut out, &path.section);
        if path.is_line() {
            out["printed"] = json!(false);
        } else {
            (out["width"], out["height"]) = (json!(round(path.width)), json!(round(path.height)));
            if path.turn != 0.0 {
                out["turn"] = json!(round(path.turn));
            }
            if let Fill::Shell { wall, open_top, .. } = part.fill {
                (out["wall"], out["open_ends"]) = (json!(round(wall)), json!(open_top));
            }
        }
        if !path.slices.is_empty() {
            out["slices"] = path.slices.iter().enumerate().map(|(i, s)| {
                let mut v = json!({"slice": i + 1, "at": round(s.at * 100.0), "width": round(s.width), "height": round(s.height), "turn": round(s.turn), "shift": s.shift.map(round)});
                if let Some(own) = &s.section {
                    named(&mut v, own);
                }
                v
            }).collect();
        }
        Ok(out)
    }
}
