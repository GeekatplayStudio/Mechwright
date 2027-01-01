//! The part of the command API for outlines that go along with the outline
//! of another part.

use glam::{DMat4, DVec3};
use serde_json::{Value, json};

use super::made_of::{PIECE, no_piece};
use super::{Session, ToolSpec, arg, bad, need, round, schema};
use crate::outlines::{self, look};
use crate::profile::Profile;
use crate::scene::{Id, to_transform};
use crate::shape::{Fill, Shape, Transform};
use crate::sketch::{self, Rule, Sketch, Whole};
use crate::{Result, pieces, positive};

const OFFSET: &str = "How far outside that outline this one runs all round, mm; less than 0 is inside, as for a rim that goes into a box. For a wall or a rim this is its outer edge. Default 0.";
const HOLES: &str = "Its round holes come along too, in place and diameter. Default true.";
const CUTOUTS: &str = "Its cutouts come along too. Default false.";

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema| ToolSpec { name, description, input_schema, read_only: false };
    vec![
        t("add_following_plate", "Add a plate whose outline follows that of another part: a lid, a bottom, a gasket, or the rim of a lid that goes into the box. When that outline is changed later, whatever its corners, arcs and holes, the plate goes along with the same gap all round. Either can be moved away without breaking this. The other part must go straight up from an outline: a box, a cylinder, or anything drawn as an outline or wall; of a combined part its first such piece counts.", schema(&[
            ("of", "integer", "Id of the part whose outline is followed.", true),
            ("of_piece", "ids", "For a combined part: the piece whose outline is meant, by its path from `list_pieces`.", false),
            ("height", "number", "How thick the plate is, mm.", true),
            ("offset", "number", OFFSET, false),
            ("at", "string", "on_top: it lies on that part (default). inside: its top is level with the top of that part. below: it lies under it. same: both stand on the same height.", false),
            ("gap", "number", "Space between both, mm: up for on_top and same, down for the others. Default 0.", false),
            ("holes", "boolean", HOLES, false),
            ("cutouts", "boolean", CUTOUTS, false),
            ("width", "number", "Makes a rim of this width along the outline instead of a filled plate, mm: a gasket, or the lip of a lid. It has no holes.", false),
            ("name", "string", "Name of the new part.", false),
        ])),
        t("follow_outline", "Let the outline of a part follow that of another one all round, or let it go again. The outside of the part becomes that of the other one, `offset` mm larger; holes and cutouts of its own stay. Afterwards it goes along with every change of the other. For single corners and lines use the rules `over` and `along` of `change_sketch`.", schema(&[
            ("id", "integer", "Id of the part that follows.", true),
            PIECE,
            ("of", "integer", "Id of the part whose outline is followed. Not needed to let go of all.", false),
            ("of_piece", "ids", "For a combined part: the piece whose outline is meant, by its path from `list_pieces`.", false),
            ("offset", "number", OFFSET, false),
            ("holes", "boolean", HOLES, false),
            ("cutouts", "boolean", CUTOUTS, false),
            ("on", "boolean", "false lets go: the outline stays as it is and no longer follows, also with single corners and lines. Default true.", false),
        ])),
    ]
}

/// What an outline follows, for `sketch_info`.
pub(super) fn followed(s: &Sketch, width: f64) -> Value {
    s.others.iter().map(|o| {
        let mut v = json!({"part": o.part, "all_round": o.whole.is_some()});
        if !o.piece.is_empty() {
            v["piece"] = json!(o.piece);
        }
        if let Some(w) = o.whole {
            (v["offset"], v["holes"], v["cutouts"]) = (json!(round(w.mm + width / 2.0)), json!(w.holes), json!(w.cutouts));
        }
        v
    }).collect()
}

impl Session {
    pub(super) fn dispatch_outlines(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "add_following_plate" => self.add_following_plate(args),
            "follow_outline" => self.follow_outline(args),
            _ => return None,
        })
    }

    /// The outline with one more rule, which may be about another part.
    pub(super) fn ruled(&self, s: &Sketch, rule: Rule, id: Id, piece: &[usize]) -> Result<Sketch> {
        match rule {
            Rule::Over { part, .. } | Rule::Along { part, .. } if !s.others.iter().any(|o| o.part == part) => s.with_other(look(&self.doc, id, piece, part, None)?)?.with(rule),
            _ => s.with(rule),
        }
    }

    fn whole(args: &Value, width: f64) -> Result<Whole> {
        let filled = width <= 0.0;
        Ok(Whole { mm: arg(args, "offset")?.unwrap_or(0.0) - width / 2.0, holes: filled && arg(args, "holes")?.unwrap_or(true), cutouts: filled && arg(args, "cutouts")?.unwrap_or(false) })
    }

    fn add_following_plate(&mut self, args: &Value) -> Result<Value> {
        let of: Id = need(args, "of")?;
        let height = positive("height", need(args, "height")?)?;
        let gap = arg::<f64>(args, "gap")?.unwrap_or(0.0);
        let width = arg::<f64>(args, "width")?.map(|w| positive("width", w)).transpose()?.unwrap_or(0.0);
        let of_piece = arg::<Vec<usize>>(args, "of_piece")?;
        let source = self.part(of)?.clone();
        let piece = of_piece.or_else(|| outlines::main_piece(&source)).unwrap_or_default();
        let place = outlines::stands(&source, &piece).ok_or_else(no_piece)?;
        // How high the whole part reaches along the outline's own axis.
        let (lo, hi) = source.solid(self.fonts.as_ref())?.transformed(&(place.inverse() * source.transform.matrix())).bounds();
        let z = match arg::<String>(args, "at")?.as_deref().unwrap_or("on_top") {
            "on_top" => hi.z + gap,
            "inside" => hi.z - height - gap,
            "below" => lo.z - height - gap,
            "same" => gap,
            _ => return Err(bad("`at` is on_top, inside, below or same")),
        };
        let name = arg::<String>(args, "name")?.unwrap_or_else(|| format!("Plate for {}", source.name));
        // Any outline will do to begin with: the other one takes its place.
        let start = Shape::Extrude { profile: Profile::rect(1.0, 1.0), height, top_scale: 1.0, twist_deg: 0.0, segments: 48 };
        let id = self.doc.add(start, Fill::Solid, Transform::default());
        let transform = to_transform(&(place * DMat4::from_translation(DVec3::new(0.0, 0.0, z))));
        if let Some(part) = self.doc.part_mut(id) {
            (part.name, part.transform) = (name, transform);
        }
        let seen = look(&self.doc, id, &[], of, Some(&piece))?;
        let (s, _) = self.sketch(id, &[])?;
        let s = Sketch { rules: Vec::new(), ..s }.with_other(seen)?.following_all(of, Self::whole(args, width)?)?;
        self.give_outline(id, &[], s, width)
    }

    fn follow_outline(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "id")?;
        let piece = arg::<Vec<usize>>(args, "piece")?.unwrap_or_default();
        let (s, width) = self.sketch(id, &piece)?;
        let of = arg::<Id>(args, "of")?;
        if !arg(args, "on")?.unwrap_or(true) {
            if !s.others.iter().any(|o| of.is_none_or(|p| p == o.part)) {
                return Err(bad("this outline follows no other one"));
            }
            return self.give_outline(id, &piece, s.untied(of), width);
        }
        let of = of.ok_or_else(|| bad("say with `of` which part's outline is followed"))?;
        let of_piece = arg::<Vec<usize>>(args, "of_piece")?;
        let s = if s.others.iter().any(|o| o.part == of) && of_piece.is_none() { s } else { s.with_other(look(&self.doc, id, &piece, of, of_piece.as_deref())?)? };
        let s = s.following_all(of, Self::whole(args, width)?)?;
        self.give_outline(id, &piece, s, width)
    }

    /// Put an outline into a part, or refuse what cannot be built.
    pub(super) fn give_outline(&mut self, id: Id, piece: &[usize], s: Sketch, width: f64) -> Result<Value> {
        let report = super::drawn::sketch_report(&s, width);
        let mut next = self.part(id)?.clone();
        let shape = if piece.is_empty() { &mut next.shape } else { &mut pieces::get_mut(&mut next.shape, piece).ok_or_else(no_piece)?.shape };
        sketch::put(shape, s, width);
        // Refused when nothing can be built of it, as when a hollow closes.
        next.solid(self.fonts.as_ref())?;
        let mut out = self.summary(&next, true);
        if let Some(part) = self.doc.part_mut(id) {
            *part = next;
        }
        out["sketch"] = report;
        Ok(out)
    }
}
