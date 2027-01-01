//! The part of the command API for drawn outlines that keep to rules.

use serde_json::{Value, json};

use super::made_of::{PIECE, no_piece};
use super::{Session, ToolSpec, arg, bad, need, round, schema, with_place};
use crate::Result;
use crate::profile::Pt;
use crate::scene::Id;
use crate::shape::Shape;
use crate::sketch::{self, Measure, Rule, Sketch};
use crate::pieces;

const RULES: &str = "Rules, each an object with `rule` and what it is about; lines and corners count from 0, and line i goes from corner i to the next. {\"rule\": \"level\", \"line\": 0} along X; {\"rule\": \"upright\", \"line\": 1} along Y; {\"rule\": \"parallel\" | \"square\" | \"equal\", \"line\": 0, \"to\": 2}; {\"rule\": \"length\", \"line\": 0, \"mm\": 40}; {\"rule\": \"angle\", \"line\": 0, \"to\": 1, \"degrees\": 60}, for neighbours the corner they make; {\"rule\": \"place\", \"corner\": 0, \"at\": [0, 0]} keeps a corner there; {\"rule\": \"distance\", \"corner\": 0, \"to\": 2, \"mm\": 50}; {\"rule\": \"offset\", \"corner\": 2, \"line\": 0, \"mm\": 30} from a corner to a line; {\"rule\": \"radius\", \"line\": 1, \"mm\": 12} makes the line an arc, or sets the radius of one; {\"rule\": \"smooth\", \"line\": 0, \"to\": 1} neighbours run into each other without a corner, one of them bent; {\"rule\": \"mirror\", \"corner\": 0, \"to\": 1, \"across\": \"y\"} the two are mirror images left and right (\"x\": above and below), all pairs at the same middle line; with `to` the same corner it stands on that line. Only in `change_sketch`, to go along with the outline of another part: {\"rule\": \"over\", \"corner\": 0, \"part\": 7, \"of\": 2, \"mm\": 0} keeps the corner over corner 2 of part 7, or with `mm` so far outside it that the lines run that far apart; {\"rule\": \"along\", \"line\": 0, \"part\": 7, \"of\": 1, \"mm\": 2} keeps the line 2 mm outside line 1 of part 7, less than 0 inside; of a wall its middle line counts.";
const BENDS: &str = "Lines to bend into arcs as [[line, degrees], ...]: by how much the line turns from one end to the other, 180 for a half circle. More than 0 turns to the left, which is outward when the corners go round counter-clockwise; 0 makes it straight again.";

const HOLES: &str = "Round holes as [[x, y, diameter], ...]. The middle of each counts as a corner after all corners, so that rules can hold it at a distance from lines and corners, or mirror it; `sketch_info` gives its number.";
const CUTOUTS: &str = "Openings of any shape, each a list of corners [[x, y], ...]. Their corners and lines count on after those of the outline and take the same rules, bends and rounding.";

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    vec![
        t("add_sketch", "Pull a drawn outline up into a solid whose corners keep to rules: lines that are level, square or equal, lengths, angles, distances, rounded corners, arcs, mirrored sides. Rough corners are enough: they are moved as little as it takes for all rules to hold. Later changes with `change_sketch` keep the rules.", with_place(&[
            ("points", "points", "The corners in order as [[x, y], ...] relative to `position`, mm.", true),
            ("height", "number", "Height, mm.", true),
            ("bends", "points", BENDS, false),
            ("rules", "array", RULES, false),
            ("rounds", "points", "Rounded corners as [[corner, radius in mm], ...].", false),
            ("holes", "points3", HOLES, false),
            ("cutouts", "loops", CUTOUTS, false),
            ("closed", "boolean", "Whether the last corner is joined to the first. Default true. An open line needs `width`.", false),
            ("width", "number", "Makes a wall of this thickness along the line instead of a filled outline, mm.", false),
            ("segments", "integer", "Pieces of a full circle for rounded corners. Default 48.", false),
        ]), false),
        t("change_sketch", "Change the outline of a part made with `add_sketch`, or of any part drawn as an outline or wall: bend lines into arcs, add rules, give them other numbers, move corners. The rest gives way as little as it can, and every rule still holds afterwards; what cannot be is refused and changes nothing. The steps are done in the order of this list.", schema(&[
            ("id", "integer", "Id of the part.", true),
            PIECE,
            ("remove_rules", "ids", "Rules to take away, by their number in `sketch_info`.", false),
            ("split_line", "integer", "Put a new corner in the middle of this line. Lines and corners after it count one more.", false),
            ("remove_corner", "integer", "Take this corner away, with the rules about it and its two lines.", false),
            ("remove_hole", "integer", "Close this round hole. Holes count from 0.", false),
            ("remove_cutout", "integer", "Close this cutout. Cutouts count from 0.", false),
            ("cutouts", "loops", CUTOUTS, false),
            ("holes", "points3", HOLES, false),
            ("bores", "points", "Other diameters for round holes as [[hole, diameter], ...], mm.", false),
            ("bends", "points", BENDS, false),
            ("rules", "array", RULES, false),
            ("move", "array", "Corners to move: [{\"corner\": 2, \"to\": [40, 30]}, ...], in mm. They go as far as the rules let them.", false),
            ("rounds", "points", "Corners to round as [[corner, radius in mm], ...]; radius 0 makes it sharp again.", false),
            ("width", "number", "For a wall: its thickness, mm.", false),
        ]), false),
        t("sketch_info", "The outline of a part drawn as an outline, a wall or a sketch: its corners, its lines with length and direction, the angle at each corner, the rules with their numbers, what it follows of other parts, and how many sizes are still free (0: the outline is fully set).", schema(&[("id", "integer", "Id of the part.", true), PIECE]), true),
    ]
}

/// What can be said about an outline.
pub fn sketch_report(s: &Sketch, width: f64) -> Value {
    let corners: Vec<Value> = (0..s.corners()).map(|c| {
        let mut v = json!({"corner": c, "at": [round(s.points[c][0]), round(s.points[c][1])]});
        if s.closed || c > 0 && c + 1 < s.corners() {
            v["angle"] = json!(round(s.angle(s.before(c), c)));
        }
        if s.radius(c) > 0.0 {
            v["radius"] = json!(round(s.radius(c)));
            if let Some(text) = s.formula(&Measure::Round { corner: c, radius: s.radius(c) }) {
                v["radius_formula"] = json!(text);
            }
        }
        if let Some(i) = s.cutout(c) {
            v["cutout"] = json!(i);
        }
        v
    }).collect();
    let lines: Vec<Value> = (0..s.lines()).map(|l| {
        let mut v = json!({"line": l, "length": round(s.length(l)), "direction": round(s.direction(l)) % 360.0});
        if let Some(r) = s.bow(l) {
            (v["bend"], v["radius"]) = (json!(round(s.bend(l))), json!(round(r)));
        }
        v
    }).collect();
    // Those that only say that another outline is followed are told at once.
    let rules: Vec<Value> = s.rules.iter().enumerate().filter(|(_, r)| !s.is_of_whole(r)).map(|(i, r)| {
        let mut v = json!(r);
        v["number"] = json!(i);
        if let Some(text) = r.number().and_then(|_| s.formula(&Measure::Rule(*r))) {
            v["formula"] = json!(text);
        }
        v
    }).collect();
    let mut out = json!({"closed": s.closed, "corners": corners, "lines": lines, "rules": rules, "sizes_still_free": s.free()});
    if width > 0.0 {
        out["width"] = json!(width);
    }
    if !s.others.is_empty() {
        out["follows"] = super::outline_tools::followed(s, width);
    }
    if !s.holes.is_empty() {
        out["holes"] = s.holes.iter().enumerate().map(|(i, wide)| {
            let c = s.corners() + i;
            let mut v = json!({"hole": i, "corner": c, "at": s.points[c].map(round), "diameter": round(*wide)});
            if let Some(text) = s.formula(&Measure::Hole { corner: c, wide: *wide }) {
                v["formula"] = json!(text);
            }
            v
        }).collect();
    }
    out
}

/// With the holes and cutouts that are asked for.
fn opened(mut s: Sketch, args: &Value) -> Result<Sketch> {
    for points in arg::<Vec<Vec<Pt>>>(args, "cutouts")?.unwrap_or_default() {
        s = s.with_cutout(&points)?;
    }
    for [x, y, wide] in arg::<Vec<[f64; 3]>>(args, "holes")?.unwrap_or_default() {
        s = s.with_hole([x, y], wide)?;
    }
    Ok(s)
}

impl Session {
    pub(super) fn sketch(&self, id: Id, piece: &[usize]) -> Result<(Sketch, f64)> {
        let part = self.part(id)?;
        let shape = if piece.is_empty() { &part.shape } else { &pieces::get(&part.shape, piece).ok_or_else(no_piece)?.shape };
        sketch::of(shape).ok_or_else(|| bad(format!("\"{}\" was not drawn as an outline or a wall", part.name)))
    }

    pub(super) fn dispatch_sketch(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "add_sketch" => self.add_sketch(args),
            "change_sketch" => self.change_sketch(args),
            "sketch_info" => (|| {
                let (s, width) = self.sketch(need(args, "id")?, &arg::<Vec<usize>>(args, "piece")?.unwrap_or_default())?;
                Ok(sketch_report(&s, width))
            })(),
            _ => return None,
        })
    }

    fn add_sketch(&mut self, args: &Value) -> Result<Value> {
        let width = arg::<f64>(args, "width")?.unwrap_or(0.0);
        let closed = arg::<bool>(args, "closed")?.unwrap_or(true);
        if !closed && width <= 0.0 {
            return Err(bad("an open line needs a `width`"));
        }
        let mut s = opened(Sketch { points: need(args, "points")?, closed, ..Sketch::default() }, args)?;
        for (line, degrees) in arg::<Vec<(usize, f64)>>(args, "bends")?.unwrap_or_default() {
            s = s.bent(line, degrees)?;
        }
        for rule in arg::<Vec<Rule>>(args, "rules")?.unwrap_or_default() {
            s = s.with(rule)?;
        }
        s = s.solved()?;
        for (corner, radius) in arg::<Vec<(usize, f64)>>(args, "rounds")?.unwrap_or_default() {
            s = s.rounded(corner, radius)?;
        }
        let report = sketch_report(&s, width);
        let shape = Shape::Extrude {
            profile: sketch::profile(s, width),
            height: need(args, "height")?,
            top_scale: 1.0,
            twist_deg: 0.0,
            segments: arg::<u32>(args, "segments")?.unwrap_or(48).clamp(8, 360),
        };
        let mut out = self.place(shape, args)?;
        out["sketch"] = report;
        Ok(out)
    }

    fn change_sketch(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "id")?;
        let piece = arg::<Vec<usize>>(args, "piece")?.unwrap_or_default();
        let (mut s, mut width) = self.sketch(id, &piece)?;
        if let Some(mut gone) = arg::<Vec<usize>>(args, "remove_rules")? {
            gone.sort_unstable();
            gone.dedup();
            for i in gone.into_iter().rev() {
                if i >= s.rules.len() {
                    return Err(bad(format!("there is no rule {i}")));
                }
                if s.is_of_whole(&s.rules[i]) {
                    return Err(bad("this rule belongs to the outline that is followed: use `follow_outline` with `on` false"));
                }
                s.rules.remove(i);
            }
        }
        if let Some(line) = arg(args, "split_line")? {
            s = s.split(line)?;
        }
        if let Some(corner) = arg(args, "remove_corner")? {
            s = s.without(corner)?;
        }
        if let Some(hole) = arg(args, "remove_hole")? {
            s = s.without_hole(hole)?;
        }
        if let Some(cutout) = arg(args, "remove_cutout")? {
            s = s.without_cutout(cutout)?;
        }
        s = opened(s, args)?;
        for (hole, wide) in arg::<Vec<(usize, f64)>>(args, "bores")?.unwrap_or_default() {
            s = s.bored(hole, wide)?;
        }
        for (line, degrees) in arg::<Vec<(usize, f64)>>(args, "bends")?.unwrap_or_default() {
            s = s.bent(line, degrees)?;
        }
        for rule in arg::<Vec<Rule>>(args, "rules")?.unwrap_or_default() {
            s = self.ruled(&s, rule, id, &piece)?;
        }
        #[derive(serde::Deserialize)]
        struct Move {
            corner: usize,
            to: Pt,
        }
        if let Some(moves) = arg::<Vec<Move>>(args, "move")? {
            s = s.moved(&moves.into_iter().map(|m| (m.corner, m.to)).collect::<Vec<_>>())?;
        }
        for (corner, radius) in arg::<Vec<(usize, f64)>>(args, "rounds")?.unwrap_or_default() {
            s = s.rounded(corner, radius)?;
        }
        if let Some(w) = arg::<f64>(args, "width")? {
            if width <= 0.0 {
                return Err(bad("this outline is filled; only a wall has a `width`"));
            }
            width = crate::positive("width", w)?;
        }
        self.give_outline(id, &piece, s, width)
    }
}
