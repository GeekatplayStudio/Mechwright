//! Recipes: with which tool and which numbers a set of parts was made. With
//! its recipe a set can be made again with other numbers, in its place: the
//! parts stay the same parts, with their names, colours, joints and what is
//! linked to them.

use std::collections::HashMap;

use glam::{DMat4, DVec3};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::fits::{self, Conditions, How, measure};
use crate::scene::{Document, Home, Id, Joint, Link, Part, to_transform};
use crate::shape::{Fill, Shape, Transform, build};
use crate::text::{FontProvider, NoFonts};
use crate::variables::{Formula, Values};
use crate::{KernelError, Result, formula};

/// The tools whose parts can be made again. What has sizes of its own (a
/// box, a gear, a bolt) needs no recipe, and what is made from other parts
/// has none that would hold.
pub const TOOLS: [&str; 67] = [
    "add_planetary_gears", "add_compound_gear", "add_boss", "add_pin_hinge", "add_dovetail", "add_cam", "add_curve_cam", "add_ratchet", "add_geneva", "add_escapement", "add_four_bar", "add_crank_slider",
    "add_path_bar", "add_gusset", "add_rock", "add_box_with_lid", "add_belt_drive", "add_chain_drive", "add_cycloidal_drive", "add_strain_wave_drive", "add_gearbox", "add_planetary_gearbox", "design_spring", "add_coil_spring",
    "add_pull_spring", "add_torsion_spring", "add_clock_spring", "add_leaf_spring", "add_disc_spring", "add_wave_spring", "add_zigzag_spring", "add_snap_hook", "add_snap_clip", "add_living_hinge", "add_fit_test", "add_join_test",
    "add_test_print", "add_pulley", "add_knob", "add_shaft_collar", "add_coupler", "add_printed_shaft", "add_crank", "add_hub", "add_foot", "add_handle", "add_cable_clip", "add_beam",
    "add_corner_bracket", "add_truss_plate", "add_container", "add_case", "add_traced_tray", "add_drawer_bins", "add_nozzle", "add_hose_branch", "add_hose_coupling", "add_hose_barb", "add_hose_test", "add_holder",
    "add_pipe_clamp", "add_light_channel", "add_grid_board", "add_grid_snap", "add_drawer_base", "add_grid_bin", "add_component",
];

/// What in the numbers of a tool names other parts.
const OTHERS: [&str; 9] = ["follow", "outline", "shafts", "body", "part", "ids", "wheels", "joint", "parent"];

/// What belongs to the parts and not to how they are made.
const PLACED: [&str; 2] = ["position", "color"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub id: Id,
    pub tool: String,
    /// The numbers it was told, with the place where it was made first.
    pub args: Value,
    /// The form of the window it was set up in, when it was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// The printer its gaps were worked out for.
    pub printer: Conditions,
    /// The parts in the order in which the tool makes them.
    pub pieces: Vec<Piece>,
    /// How their joints were coupled.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    /// Which of its numbers follow variables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formulas: Vec<Formula>,
}

/// One part of a set, as the tool made it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    /// 0 when this set never had it: a copy of some of the parts only.
    pub part: Id,
    /// The way to it, when it was combined with others since.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<usize>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// What it measured. Another measure means that it was changed by hand.
    pub was: Vec<f64>,
    pub at: Transform,
    /// Its second place, when it has one, and which of the two it was at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<(Transform, bool)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joints: Vec<Joint>,
}

/// What came of making a set again.
#[derive(Clone, Debug, Default)]
pub struct Changed {
    /// The parts that were there and have another shape or place now.
    pub parts: Vec<Id>,
    pub added: Vec<Id>,
    pub removed: Vec<Id>,
    /// What the tool said.
    pub answer: Value,
}

fn bad<T>(s: impl Into<String>) -> Result<T> {
    Err(KernelError::InvalidDimension(s.into()))
}

/// A spring that a joint bends is the same spring.
fn free(shape: &Shape) -> Shape {
    let mut s = shape.clone();
    match &mut s {
        Shape::Spring(s) => s.moved = 0.0,
        Shape::FlexCup(c) => c.wave_deg = 0.0,
        Shape::Device(id) => {
            if let Some(belt) = crate::drives::Strand::from_id(id) {
                *id = crate::drives::Strand { moved: 0.0, ..belt }.id();
            }
        }
        _ => {}
    }
    s
}

fn size_of(shape: &Shape) -> Result<Vec<f64>> {
    Ok(measure(&build(&free(shape), &Fill::Solid, &NoFonts)?))
}

/// Finer than for a gap: also a small corner that was cut off counts.
fn unchanged(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1e-7 * a.abs().max(1.0))
}

/// A part, or the piece of a combined part, that a recipe made.
struct Found<'a> {
    shape: &'a Shape,
    made: Option<&'a fits::Made>,
    /// Where it stands in the world, and what it is in.
    at: DMat4,
    inside: DMat4,
}

fn find<'a>(doc: &'a Document, p: &Piece) -> Option<Found<'a>> {
    let part = doc.part(p.part)?;
    let mut out = Found { shape: &part.shape, made: part.made.as_ref(), at: part.transform.matrix(), inside: DMat4::IDENTITY };
    for i in &p.path {
        let Shape::Group { children, .. } = out.shape else { return None };
        let c = children.get(*i)?;
        out = Found { shape: &c.shape, made: c.made.as_ref(), inside: out.at, at: out.at * c.transform.matrix() };
    }
    Some(out)
}

impl Found<'_> {
    /// Whether it is still as the tool made it, apart from pockets and
    /// openings that can be cut again.
    fn intact(&self, was: &[f64]) -> bool {
        let is = |s: &Shape| size_of(s).is_ok_and(|m| unchanged(&m, was));
        match self.made {
            Some(made @ fits::Made { how: How::Cuts { body, .. }, .. }) if is(&body.shape) => build(self.shape, &Fill::Solid, &NoFonts).is_ok_and(|s| fits::measured(&s, made)),
            _ => is(self.shape),
        }
    }
}

/// How a set was moved since it was made.
#[derive(Clone, Copy)]
struct Moved {
    /// Of the place it was made at, and of its second place.
    at: DMat4,
    other: DMat4,
    /// It is at its second place now.
    flipped: bool,
}

impl Moved {
    fn of(piece: &Piece, part: &Part, stands: DMat4) -> Moved {
        let home = part.home.filter(|_| piece.path.is_empty());
        let (Some(h), Some((other, together))) = (home, piece.other) else {
            let by = stands * piece.at.matrix().inverse();
            return Moved { at: by, other: by, flipped: false };
        };
        let flipped = h.together != together;
        let (at, second) = if flipped { (h.place.matrix(), stands) } else { (stands, h.place.matrix()) };
        Moved { at: at * piece.at.matrix().inverse(), other: second * other.matrix().inverse(), flipped }
    }

    /// Where a part that was made anew stands now, and its other place.
    fn place(&self, new: &Part) -> (Transform, Option<Home>) {
        let by = |m: DMat4, t: Transform| if m.abs_diff_eq(DMat4::IDENTITY, 1e-9) { t } else { to_transform(&(m * t.matrix())) };
        let at = by(self.at, new.transform);
        let Some(h) = new.home else { return (at, None) };
        let other = by(self.other, h.place);
        let (is, place, together) = if self.flipped { (other, at, !h.together) } else { (at, other, h.together) };
        (is, Some(Home { place, together, from: Some(is) }))
    }

    fn joint(&self, j: &Joint) -> Joint {
        let mut j = j.clone();
        if !self.at.abs_diff_eq(DMat4::IDENTITY, 1e-9) {
            j.origin = self.at.transform_point3(DVec3::from_array(j.origin)).to_array();
            j.axis = self.at.transform_vector3(DVec3::from_array(j.axis)).to_array();
        }
        j
    }
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    DVec3::from_array(a).distance(DVec3::from_array(b)) < 1e-4
}

/// The values of formulas as numbers for a tool: whole ones as such, since
/// a count is no count with a point in it.
fn plain(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e9 { json!(v as i64) } else { json!(v) }
}

/// The value of a formula; whether it is a length is for the tool to know.
fn worth(values: &Values, text: &str) -> std::result::Result<f64, crate::variables::Why> {
    values.value(text, true).or_else(|why| values.value(text, false).map_err(|_| why))
}

fn piece_of(doc: &Document, part: &Part) -> Result<Piece> {
    Ok(Piece {
        part: part.id,
        path: Vec::new(),
        name: part.name.clone(),
        material: part.material.clone(),
        was: size_of(&part.shape)?,
        at: part.transform,
        other: part.home.map(|h| (h.place, h.together)),
        joints: doc.joints_of(part.id).cloned().collect(),
    })
}

/// For a gap that followed from a kind of fit: the number it became.
fn with_gap(tool: &str, args: &mut Map<String, Value>, parts: &[Part]) {
    let Some((_, name, ..)) = fits::PIECE_TOOLS.iter().find(|t| t.0 == tool) else { return };
    let made = parts.iter().find_map(|p| match p.made.as_ref().map(|m| &m.how) {
        Some(How::Piece { args, .. }) => args.get(*name).cloned(),
        _ => None,
    });
    if let Some(gap) = made {
        args.insert((*name).into(), gap);
    }
}

impl Document {
    /// A tool has made parts: keep how.
    pub(crate) fn keep_recipe(&mut self, before: &Document, tool: &str, args: &Value, printer: &Conditions) {
        if !TOOLS.contains(&tool) || !args.is_object() && !args.is_null() {
            return;
        }
        let empty = |v: &Value| v.is_null() || v.as_array().is_some_and(Vec::is_empty);
        if OTHERS.iter().any(|n| args.get(*n).is_some_and(|v| !empty(v))) || !before.parts.iter().all(|p| self.part(p.id) == Some(p)) {
            return;
        }
        let new: Vec<Part> = self.parts.iter().filter(|p| before.part(p.id).is_none()).cloned().collect();
        let Ok(pieces) = new.iter().map(|p| piece_of(self, p)).collect::<Result<Vec<_>>>() else { return };
        if pieces.is_empty() {
            return;
        }
        let mut args = args.as_object().cloned().unwrap_or_default();
        args.retain(|k, v| k != "color" && !v.is_null());
        with_gap(tool, &mut args, &new);
        let own = |id: Id| pieces.iter().flat_map(|p| &p.joints).any(|j| j.id == id);
        let links = self.links.iter().filter(|l| own(l.driver) && own(l.driven)).cloned().collect();
        let id = self.fresh_id();
        self.recipes.push(Recipe { id, tool: tool.to_owned(), args: Value::Object(args), form: None, printer: printer.clone(), pieces, links, formulas: Vec::new() });
    }

    /// The recipe a part was made with. A linked copy has that of the part
    /// it is a copy of.
    pub fn recipe_of(&self, part: Id) -> Option<&Recipe> {
        let own = |id: Id| self.recipes.iter().find(|r| r.pieces.iter().any(|p| p.part == id && find(self, p).is_some()));
        own(part).or_else(|| self.linked_with(part).into_iter().find_map(own))
    }

    /// The parts of a set that are there.
    pub fn made_by(&self, r: &Recipe) -> Vec<Id> {
        let mut out: Vec<Id> = r.pieces.iter().filter(|p| find(self, p).is_some()).map(|p| p.part).collect();
        out.dedup();
        out
    }

    /// The parts of a set whose shape was changed since it was made. Made
    /// again, they would lose that.
    pub fn changed_since(&self, r: &Recipe) -> Vec<Id> {
        r.pieces.iter().filter(|p| find(self, p).is_some_and(|f| !f.intact(&p.was))).map(|p| p.part).collect()
    }

    /// Forget the recipes of parts that are all gone.
    pub(crate) fn tidy_recipes(&mut self) {
        let there: Vec<Id> = self.recipes.iter().filter(|r| !self.made_by(r).is_empty()).map(|r| r.id).collect();
        self.recipes.retain(|r| there.contains(&r.id));
    }

    /// Parts were combined: the pieces are in the new part now.
    pub(crate) fn recipes_into(&mut self, members: &[Id], whole: Id) {
        for p in self.recipes.iter_mut().flat_map(|r| &mut r.pieces) {
            if let Some(i) = members.iter().position(|m| *m == p.part) {
                p.part = whole;
                p.path.insert(0, i);
            }
        }
    }

    /// Copies have recipes of their own. A linked copy has none: it takes
    /// what happens to the others.
    pub(crate) fn copy_recipes(&mut self, from: &[Id], to: &[Id]) {
        let twin = |id: Id| from.iter().position(|f| *f == id).and_then(|i| to.get(i).copied());
        let mut new: Vec<Recipe> = Vec::new();
        for r in &self.recipes {
            let own = |p: &Piece| twin(p.part).filter(|_| self.part(p.part).is_some_and(|q| q.alike.is_none()));
            if !r.pieces.iter().any(|p| own(p).is_some()) {
                continue;
            }
            // A copy has no joints, so it gets none later either.
            let lost = |j: &Joint| Joint { id: 0, ..j.clone() };
            let pieces = r.pieces.iter().map(|p| Piece { part: own(p).unwrap_or(0), joints: p.joints.iter().map(lost).collect(), ..p.clone() }).collect();
            new.push(Recipe { pieces, links: Vec::new(), ..r.clone() });
        }
        for mut r in new {
            r.id = self.fresh_id();
            self.recipes.push(r);
        }
    }

    /// A linked copy goes its own way: it takes a copy of the recipe along.
    pub(crate) fn recipe_for(&mut self, part: Id) {
        if self.recipes.iter().any(|r| r.pieces.iter().any(|p| p.part == part)) {
            return;
        }
        let Some(mut r) = self.recipe_of(part).cloned() else { return };
        let mates = self.linked_with(part);
        for p in &mut r.pieces {
            p.part = if mates.contains(&p.part) && p.path.is_empty() { part } else { 0 };
            p.joints.iter_mut().for_each(|j| j.id = 0);
        }
        r.links.clear();
        if r.pieces.iter().any(|p| p.part == part) {
            r.id = self.fresh_id();
            self.recipes.push(r);
        }
    }

    /// A gap of a set was changed from `old` to `new`, as the tool makes it
    /// at its own place: the recipe has the new one too.
    pub(crate) fn gap_changed(&mut self, tool: &str, parts: &[Id], (old, new): (&Document, &Document), args: &Map<String, Value>) {
        let sizes: Vec<Option<Vec<f64>>> = new.parts.iter().map(|p| size_of(&p.shape).ok()).collect();
        for r in self.recipes.iter_mut().filter(|r| r.tool == tool && r.pieces.len() == new.parts.len() && r.pieces.iter().any(|p| parts.contains(&p.part))) {
            for (k, v) in args {
                r.args[k.as_str()] = v.clone();
            }
            for (i, p) in r.pieces.iter_mut().enumerate() {
                let (Some(a), Some(b), Some(Some(was))) = (old.parts.get(i), new.parts.get(i), sizes.get(i)) else { continue };
                let by = p.at.matrix() * a.transform.matrix().inverse();
                p.at = to_transform(&(by * b.transform.matrix()));
                p.was = was.clone();
                for (j, fresh) in p.joints.iter_mut().zip(new.joints_of(b.id)) {
                    j.origin = by.transform_point3(DVec3::from_array(fresh.origin)).to_array();
                }
            }
        }
    }

    /// Make a set again with other numbers. `args`: those that change; null
    /// leaves one to the tool. `formulas`: numbers that follow variables
    /// from now on, or no longer without a text. Parts that were changed by
    /// hand are refused unless `anyway`. Nothing changes when it fails.
    pub fn change_recipe(&mut self, id: Id, args: &Map<String, Value>, formulas: &[(String, Option<String>)], printer: Option<&Conditions>, anyway: bool, fonts: &dyn FontProvider) -> Result<Changed> {
        let Some(recipe) = self.recipes.iter().find(|r| r.id == id).cloned() else { return bad("these parts cannot be made again: how they were made was not kept") };
        if let Some(name) = PLACED.iter().find(|n| args.contains_key(**n)) {
            return bad(format!("`{name}` belongs to the parts: change it there"));
        }
        if !anyway && let Some(part) = self.changed_since(&recipe).first().and_then(|id| self.part(*id)) {
            return bad(format!("\"{}\" was changed since it was made; give `anyway` to make it again without those changes", part.name));
        }
        let mut told = recipe.args.as_object().cloned().unwrap_or_default();
        let mut follow = recipe.formulas.clone();
        // A kind of fit and its number go together: the one given counts.
        if let Some((_, gap, ..)) = fits::PIECE_TOOLS.iter().find(|t| t.0 == recipe.tool) {
            match (args.get("fit").is_some_and(|f| !f.is_null()), args.contains_key(*gap)) {
                (true, false) => drop(told.remove(*gap)),
                (false, true) => drop(told.remove("fit")),
                _ => {}
            }
        }
        for (k, v) in args {
            follow.retain(|f| f.field != *k);
            if v.is_null() { drop(told.remove(k)) } else { drop(told.insert(k.clone(), v.clone())) }
        }
        let values = self.values();
        for (k, text) in formulas {
            follow.retain(|f| f.field != *k);
            let Some(text) = text.as_deref().map(str::trim).filter(|t| !t.is_empty()) else { continue };
            let value = worth(&values, text)?;
            told.insert(k.clone(), plain(value));
            if formula::has_names(text) {
                follow.push(Formula { field: k.clone(), text: text.to_owned(), value });
            }
        }
        for f in &mut follow {
            f.value = worth(&values, &f.text)?;
            told.insert(f.field.clone(), plain(f.value));
        }
        let printer = printer.unwrap_or(&recipe.printer).clone();
        let (fresh, answer) = crate::api::make_fresh(&recipe.tool, &Value::Object(told.clone()), &printer)?;
        with_gap(&recipe.tool, &mut told, &fresh.parts);
        let mut next = self.clone();
        let mut out = next.put_in_place(&recipe, &fresh, fonts)?;
        let Some(r) = next.recipes.iter_mut().find(|r| r.id == id) else { return bad("these parts cannot be made again") };
        (r.args, r.printer, r.formulas) = (Value::Object(told), printer, follow);
        next.tidy_recipes();
        next.tidy_springs();
        next.carry();
        for id in out.parts.iter().chain(&out.added) {
            if let Some(p) = next.part(*id) {
                crate::guarded(|| p.solid(fonts))?;
            }
        }
        *self = next;
        out.answer = answer;
        Ok(out)
    }

    /// Which of the new parts stands for which of the old ones: the one of
    /// the same name, else the next one that is left.
    fn put_in_place(&mut self, recipe: &Recipe, fresh: &Document, fonts: &dyn FontProvider) -> Result<Changed> {
        let mut out = Changed::default();
        let mut left: Vec<&Piece> = recipe.pieces.iter().collect();
        let mut pairs: Vec<Option<&Piece>> = fresh.parts.iter().map(|n| left.iter().position(|p| p.name == n.name).map(|i| left.remove(i))).collect();
        for pair in pairs.iter_mut().filter(|p| p.is_none()) {
            *pair = (!left.is_empty()).then(|| left.remove(0));
        }
        // The first that is there shows where the set is now.
        let moved_of = |doc: &Document, p: &Piece| Some(Moved::of(p, doc.part(p.part)?, find(doc, p)?.at));
        let lead = recipe.pieces.iter().find_map(|p| Some((moved_of(self, p)?, self.part(p.part)?.clone())));
        let Some((lead, first)) = lead else { return bad("none of these parts is there any more") };
        let there: Vec<&Part> = recipe.pieces.iter().filter_map(|p| self.part(p.part)).collect();
        let one_colour = there.iter().all(|p| p.color == first.color).then_some(first.color);
        // A mate of a set that lies there in part has never had the rest.
        let partial = recipe.pieces.iter().any(|p| p.part == 0);

        let mut ids: HashMap<Id, Id> = HashMap::new();
        for (n, pair) in fresh.parts.iter().zip(&pairs) {
            match pair {
                Some(p) if find(self, p).is_some() => drop(ids.insert(n.id, p.part)),
                // Deleted by hand, and stays so.
                Some(_) => {}
                None if partial => {}
                None => {
                    let id = self.fresh_id();
                    ids.insert(n.id, id);
                    out.added.push(id);
                }
            }
        }
        let set = recipe.pieces.iter().filter_map(|p| match &find(self, p)?.made?.how {
            How::Piece { set, .. } => Some(*set),
            _ => None,
        }).next();
        let known = |made: &Option<fits::Made>| {
            let mut made = made.clone();
            if let Some(How::Piece { set: s, .. }) = made.as_mut().map(|m| &mut m.how) {
                *s = set.or(ids.get(s).copied()).or(ids.values().min().copied()).unwrap_or(*s);
            }
            made
        };
        let mut joints: HashMap<Id, Id> = HashMap::new();
        let mut pieces = Vec::new();
        for (n, pair) in fresh.parts.iter().zip(&pairs) {
            let mut piece = piece_of(fresh, n)?;
            let made_joints = std::mem::take(&mut piece.joints);
            let moved = pair.and_then(|p| moved_of(self, p));
            (piece.part, piece.path) = pair.map_or((0, Vec::new()), |p| (p.part, p.path.clone()));
            let Some(id) = ids.get(&n.id).copied() else {
                piece.joints = made_joints.into_iter().map(|j| Joint { id: 0, ..j }).collect();
                pieces.push(piece);
                continue;
            };
            let parent = n.parent.and_then(|p| ids.get(&p).copied());
            let mut belt = n.belt.clone();
            if let Some(b) = &mut belt {
                b.printed = b.printed.and_then(|p| ids.get(&p).copied());
                b.wheels.iter_mut().for_each(|w| w.part = ids.get(&w.part).copied().unwrap_or(0));
                if b.wheels.iter().any(|w| w.part == 0) {
                    belt = None;
                }
            }
            let was: &[Joint] = pair.map_or(&[], |p| &p.joints);
            let by = match (pair, moved) {
                (Some(p), Some(moved)) => {
                    let found = find(self, p).map(|f| (f.inside, f.made.cloned()));
                    let (inside, before) = found.unwrap_or((DMat4::IDENTITY, None));
                    let (shape, made) = match before {
                        // Its pockets and openings are cut again.
                        Some(fits::Made { how: How::Cuts { mut body, cuts }, .. }) if size_of(&body.shape).is_ok_and(|m| unchanged(&m, &p.was)) => {
                            body.shape = n.shape.clone();
                            let solid = fits::build_cuts(&body, &cuts, fonts)?;
                            (Shape::from_solid(&solid), Some(fits::Made { was: measure(&solid), how: How::Cuts { body, cuts } }))
                        }
                        _ => (n.shape.clone(), known(&n.made)),
                    };
                    let cut = matches!(made.as_ref().map(|m| &m.how), Some(How::Cuts { .. }));
                    let Some(part) = self.part_mut(id) else { continue };
                    if p.path.is_empty() {
                        let (mut at, mut home) = moved.place(n);
                        // Where nothing moved nothing is worked out, so that
                        // no dust gathers.
                        if n.transform == p.at && n.home.map(|h| (h.place, h.together)) == p.other {
                            (at, home) = (part.transform, None);
                        }
                        // What was moved since it was last turned over stays moved.
                        let from = part.home.and_then(|h| h.from).map(|f| {
                            let (old, new) = match (moved.flipped, p.other, n.home) {
                                (true, Some((o, _)), Some(h)) => (o, h.place),
                                _ => (p.at, n.transform),
                            };
                            to_transform(&(f.matrix() * old.matrix().inverse() * new.matrix()))
                        });
                        if let Some(h) = home {
                            part.home = Some(Home { from: from.or(h.from), ..h });
                        }
                        (part.shape, part.transform, part.made, part.needs) = (shape, at, made, n.needs.clone());
                        if !cut {
                            part.fits = n.fits.clone();
                        }
                        if n.fill != Fill::Solid {
                            part.fill = n.fill;
                        }
                        if part.material == p.material {
                            part.material = n.material.clone();
                        }
                        // A name with a size in it has the new one.
                        if part.name == p.name && !n.name.starts_with(n.shape.kind()) {
                            part.name = n.name.clone();
                        }
                        if part.parent.is_some_and(|x| recipe.pieces.iter().any(|q| q.part == x)) {
                            part.parent = parent;
                        }
                        if let Some(old) = &part.belt {
                            part.belt = belt.map(|b| crate::follow::OnWheels { loose: old.loose, ..b });
                        }
                    } else if let Some(c) = crate::pieces::get_mut(&mut part.shape, &p.path) {
                        c.transform = to_transform(&(inside.inverse() * moved.at * n.transform.matrix()));
                        (c.shape, c.fill, c.made) = (shape, n.fill, made);
                        if !cut {
                            c.fits = n.fits.clone();
                        }
                    }
                    out.parts.push(id);
                    moved
                }
                _ => {
                    (piece.part, piece.path) = (id, Vec::new());
                    let (at, home) = lead.place(n);
                    self.parts.push(Part { id, transform: at, home, parent: parent.or(first.parent.filter(|x| n.parent.is_none() && !recipe.pieces.iter().any(|q| q.part == *x))), group: first.group, belt, made: known(&n.made), color: one_colour.unwrap_or(n.color), alike: None, ..n.clone() });
                    lead
                }
            };
            for (k, j) in made_joints.iter().enumerate() {
                let new = by.joint(j);
                let Some(w) = was.get(k) else {
                    let id = self.fresh_id();
                    let name = if j.name.ends_with(&format!(" {}", j.id)) { j.name.replace(&j.id.to_string(), &id.to_string()) } else { j.name.clone() };
                    self.joints.push(Joint { id, name, part: piece.part, ..new });
                    joints.insert(j.id, id);
                    piece.joints.push(Joint { id, ..j.clone() });
                    continue;
                };
                piece.joints.push(Joint { id: w.id, ..j.clone() });
                let stood = by.joint(w);
                let still = (j.origin, j.axis) == (w.origin, w.axis);
                let Some(now) = self.joints.iter_mut().find(|x| x.id == w.id) else { continue };
                joints.insert(j.id, w.id);
                // What was set by hand stays.
                if !still && near(now.origin, stood.origin) && near(now.axis, stood.axis) {
                    (now.origin, now.axis) = (new.origin, new.axis);
                }
                if (now.limited, now.min, now.max, now.opens) == (w.limited, w.min, w.max, w.opens) {
                    (now.limited, now.min, now.max, now.opens) = (new.limited, new.min, new.max, new.opens);
                }
                let v = if now.value == w.value { j.value } else { now.value };
                now.set(v);
            }
            // Joints it has no more.
            let gone: Vec<Id> = was.iter().skip(made_joints.len()).map(|j| j.id).filter(|id| *id != 0).collect();
            self.joints.retain(|j| !gone.contains(&j.id));
            self.links.retain(|l| !gone.contains(&l.driver) && !gone.contains(&l.driven));
            pieces.push(piece);
        }
        // A part that is in another one now cannot be taken out of it.
        out.removed = left.iter().filter(|p| p.path.is_empty() && self.part(p.part).is_some()).map(|p| p.part).collect();
        let links = self.couple(recipe, fresh, &joints);
        if let Some(r) = self.recipes.iter_mut().find(|r| r.id == recipe.id) {
            (r.pieces, r.links) = (pieces, links);
        }
        let removed = out.removed.clone();
        self.remove(&removed);
        Ok(out)
    }

    /// The links between the joints of the set as they are to be now. One
    /// that was taken away or changed by hand stays so.
    fn couple(&mut self, recipe: &Recipe, fresh: &Document, joints: &HashMap<Id, Id>) -> Vec<Link> {
        let new: Vec<Link> = fresh.links.iter().filter_map(|l| Some(Link { driver: *joints.get(&l.driver)?, driven: *joints.get(&l.driven)?, ..l.clone() })).collect();
        let same = |a: &Link, b: &Link| a.driver == b.driver && a.driven == b.driven;
        self.links.retain(|l| new.iter().any(|n| same(n, l)) || !recipe.links.contains(l));
        for n in &new {
            let was = recipe.links.iter().find(|w| same(w, n));
            match (was, self.links.iter_mut().find(|l| same(l, n))) {
                (Some(was), Some(now)) if now == was => *now = n.clone(),
                (None, None) => self.links.push(n.clone()),
                _ => {}
            }
        }
        new
    }

    /// The numbers of recipes that follow variables: a part of the set, the
    /// name of the number, and the formula.
    pub fn recipe_followers(&self) -> Vec<(Id, &Formula)> {
        self.recipes.iter().filter_map(|r| Some((self.made_by(r).first().copied()?, r))).flat_map(|(id, r)| r.formulas.iter().map(move |f| (id, f))).collect()
    }

    /// The variables have changed: sets whose numbers follow them are made
    /// again. One that was changed by hand follows no more. Gives the parts.
    pub(crate) fn remake_followers(&mut self, fonts: &dyn FontProvider) -> std::result::Result<Vec<Id>, crate::variables::Why> {
        let values = self.values();
        let mut out = Vec::new();
        for r in self.recipes.clone() {
            let mut new = false;
            for f in &r.formulas {
                new |= (worth(&values, &f.text)? - f.value).abs() > 1e-9;
            }
            if !new {
                continue;
            }
            if !self.changed_since(&r).is_empty() {
                self.recipes.iter_mut().filter(|x| x.id == r.id).for_each(|x| x.formulas.clear());
                continue;
            }
            let name = self.made_by(&r).first().and_then(|id| self.part(*id)).map_or_else(String::new, |p| p.name.clone());
            let done = self.change_recipe(r.id, &Map::new(), &[], None, false, fonts).map_err(|e| crate::variables::Why::Unbuilt { part: name, why: e.to_string() })?;
            out.extend(done.parts.into_iter().chain(done.added));
        }
        Ok(out)
    }
}
