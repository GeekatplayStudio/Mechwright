//! Named numbers of a project, and the sizes and places that follow them.
//!
//! A variable has a name and a text: a number, or a sum that may name other
//! variables. A size follows a formula, which is a text of the same kind. The
//! part keeps the number that came out as well, so it can be built, drawn and
//! read by anything that knows nothing of variables. When that number is
//! changed by hand the size no longer follows.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::formula::{self, Sum};
use crate::gear_train;
use crate::pieces;
use crate::scene::{Document, Id, Part};
use crate::shape::Shape;
use crate::sketch::{Measure, Rule};
use crate::sizes::{self, Field};
use crate::text::FontProvider;
use crate::KernelError;

/// More would only be a mistake in a script.
const MOST: usize = 1000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Variable {
    pub id: Id,
    pub name: String,
    /// What was typed: `2`, `1in`, `wall*2`.
    pub text: String,
}

/// One number of a part, or of a piece in it, and what it follows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Formula {
    /// The name of a [`Field`].
    pub field: String,
    pub text: String,
    /// What came out last. Another number there now was set by hand.
    pub value: f64,
}

/// A size that follows, or followed, a formula.
#[derive(Clone, Debug, PartialEq)]
pub struct Use {
    pub part: Id,
    /// The piece of a combined part; empty for the part itself.
    pub path: Vec<usize>,
    pub field: Field,
    pub text: String,
}

/// Why something about variables is refused.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// It is no name.
    Name(String),
    /// There is one of that name already.
    Taken(String),
    /// It is no sum, or has no value.
    Text(String),
    Unknown(String),
    /// A variable would need itself.
    Circle(String),
    /// A size would come out so that it makes no sense: the part, the size,
    /// the value, and what it has to be between.
    Limits { part: String, field: Field, value: f64, low: f64, high: f64 },
    /// The part cannot be built with it.
    Unbuilt { part: String, why: String },
    NoField,
    Many,
    /// A variant cannot be called so.
    VariantName(String),
    TakenVariant(String),
    NoVariant(String),
    /// A variant keeps the values of variables, and there are none.
    NoVariables,
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Why::Name(n) => write!(f, "`{n}` cannot be a name: it starts with a letter, has only letters, digits and _, and is no unit"),
            Why::Taken(n) => write!(f, "there is a variable `{n}` already"),
            Why::Text(t) => write!(f, "`{t}` is no number or sum that has a value"),
            Why::Unknown(n) => write!(f, "there is no variable `{n}`"),
            Why::Circle(n) => write!(f, "`{n}` would need itself"),
            Why::Limits { part, field, value, low, high } => write!(f, "{} of \"{part}\" would be {value}; it has to be from {low} to {high}", field.name()),
            Why::Unbuilt { part, why } => write!(f, "\"{part}\" cannot be built with it: {why}"),
            Why::NoField => f.write_str("this part or piece has no such size"),
            Why::Many => write!(f, "there are {MOST} variables, which is the most"),
            Why::VariantName(n) => write!(f, "`{n}` cannot be the name of a variant: give 1 to 60 letters"),
            Why::TakenVariant(n) => write!(f, "there is a variant `{n}` already"),
            Why::NoVariant(n) => write!(f, "there is no variant `{n}`"),
            Why::NoVariables => f.write_str("a variant keeps the values of variables, and there are none yet"),
        }
    }
}

impl From<Why> for KernelError {
    fn from(w: Why) -> Self {
        KernelError::InvalidDimension(w.to_string())
    }
}

type Answer<T> = std::result::Result<T, Why>;

/// The values of all variables, to look names up in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values(BTreeMap<String, f64>);

impl Values {
    pub fn get(&self, name: &str) -> Option<f64> {
        self.0.get(&name.to_lowercase()).copied()
    }

    pub fn read(&self, text: &str, length: bool) -> Sum {
        formula::read(text, length, &|n| self.get(n))
    }

    /// The value of a text, or why it has none.
    pub fn value(&self, text: &str, length: bool) -> Answer<f64> {
        let sum = self.read(text, length);
        match (sum.value, sum.unknown) {
            (Some(v), _) => Ok(v),
            (None, Some(name)) => Err(Why::Unknown(name)),
            (None, None) => Err(Why::Text(text.trim().to_owned())),
        }
    }
}

/// A number with all its digits, to stand in a sum.
fn digits(v: f64) -> String {
    let v = (v * 1e9).round() / 1e9;
    if v < 0.0 { format!("({v})") } else { format!("{v}") }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * (1.0 + a.abs().max(b.abs()) * 1e-3)
}

fn formulas_of<'a>(part: &'a Part, path: &[usize]) -> Option<&'a Vec<Formula>> {
    if path.is_empty() { Some(&part.formulas) } else { Some(&pieces::get(&part.shape, path)?.formulas) }
}

fn formulas_mut<'a>(part: &'a mut Part, path: &[usize]) -> Option<&'a mut Vec<Formula>> {
    if path.is_empty() { Some(&mut part.formulas) } else { Some(&mut pieces::get_mut(&mut part.shape, path)?.formulas) }
}

/// Whether numbers of the outline follow something.
fn is_drawn_by(part: &Part, path: &[usize]) -> bool {
    sizes::sketch_of(part, path).is_some_and(|s| !s.follows.is_empty())
}

/// The part itself and its pieces, as far as they follow something.
fn places(part: &Part) -> Vec<Vec<usize>> {
    let own = (!part.formulas.is_empty() || is_drawn_by(part, &[])).then(Vec::new);
    let inner = matches!(part.shape, Shape::Group { .. } | Shape::Formed { .. });
    let pieces = if inner { pieces::list(&part.shape) } else { Vec::new() };
    own.into_iter().chain(pieces.into_iter().filter(|p| !p.child.formulas.is_empty() || is_drawn_by(part, &p.path)).map(|p| p.path)).collect()
}

/// The sum a number follows.
pub fn formula<'a>(part: &'a Part, path: &[usize], field: Field) -> Option<&'a str> {
    if field.is_drawn() {
        let s = sizes::sketch_of(part, path)?;
        return s.formula(&field.measure(s)?);
    }
    formulas_of(part, path)?.iter().find(|f| f.field == field.name()).map(|f| f.text.as_str())
}

/// Every sum in a part or a piece, those of its outline as well.
fn texts(part: &mut Part, path: &[usize], each: &mut dyn FnMut(&mut String)) {
    formulas_mut(part, path).into_iter().flatten().for_each(|f| each(&mut f.text));
    sizes::sketch_mut(part, path).into_iter().flat_map(|s| &mut s.follows).for_each(|f| each(&mut f.text));
}

/// The numbers of an outline that follow something get their values, all at
/// once.
fn settle_outline(part: &mut Part, path: &[usize], values: &Values, gone: &mut Vec<Use>) -> Answer<bool> {
    let Some(old) = sizes::sketch_of(part, path).filter(|s| !s.follows.is_empty()) else { return Ok(false) };
    let (mut next, mut new) = (old.clone(), Vec::new());
    for f in &old.follows {
        let Some(field) = Field::of_measure(old, &f.of) else {
            next.follows.retain(|x| x != f);
            continue;
        };
        let Ok(want) = values.value(&f.text, !matches!(f.of, Measure::Rule(Rule::Angle { .. }))) else {
            gone.push(Use { part: part.id, path: path.to_vec(), field, text: f.text.clone() });
            next.follows.retain(|x| x != f);
            continue;
        };
        let v = take(field, &f.of, want).map_err(|(low, high)| Why::Limits { part: part.name.clone(), field, value: want, low, high })?;
        if !close(v, f.of.number()) {
            new.push((f.of, v));
        }
    }
    let changed = !new.is_empty();
    if changed {
        next = next.with_numbers(&new).map_err(|e| Why::Unbuilt { part: part.name.clone(), why: e.to_string() })?;
    }
    if let Some(s) = sizes::sketch_mut(part, path) {
        *s = next;
    }
    Ok(changed)
}

/// An angle has other limits than a length.
fn take(field: Field, of: &Measure, v: f64) -> std::result::Result<f64, (f64, f64)> {
    if !matches!(of, Measure::Rule(Rule::Angle { .. })) {
        return field.take(v);
    }
    if (0.1..=179.9).contains(&v) { Ok(v) } else { Err((0.1, 179.9)) }
}

/// A place in one part is no place in another.
pub(crate) fn without_places(all: &[Formula]) -> Vec<Formula> {
    all.iter().filter(|f| Field::from_name(&f.field).is_some_and(|f| !f.is_place())).cloned().collect()
}

/// Only the places.
pub(crate) fn only_places(all: &[Formula]) -> Vec<Formula> {
    all.iter().filter(|f| Field::from_name(&f.field).is_some_and(|f| matches!(f, Field::Place(_)))).cloned().collect()
}

/// Every number of a part that follows something gets its value. Those that
/// were changed by hand, or can no longer follow, are let go of.
fn settle_part(part: &mut Part, values: &Values, gone: &mut Vec<Use>) -> Answer<bool> {
    let mut changed = false;
    for path in places(part) {
        for f in formulas_of(part, &path).cloned().unwrap_or_default() {
            let field = Field::from_name(&f.field);
            let now = field.and_then(|x| x.of(part, &path));
            let (Some(field), Some(now)) = (field, now) else {
                forget(part, &path, &f.field);
                continue;
            };
            let told = |text: String| Use { part: part.id, path: path.clone(), field, text };
            if !close(now, f.value) {
                gone.push(told(f.text));
                forget(part, &path, &field.name());
                continue;
            }
            let want = match values.value(&f.text, field.is_length()) {
                Ok(v) => v,
                Err(_) => {
                    gone.push(told(f.text));
                    forget(part, &path, &field.name());
                    continue;
                }
            };
            let v = field.take(want).map_err(|(low, high)| Why::Limits { part: part.name.clone(), field, value: want, low, high })?;
            if !close(v, now) {
                field.set(part, &path, v);
                let value = field.of(part, &path).unwrap_or(v);
                if let Some(x) = formulas_mut(part, &path).and_then(|l| l.iter_mut().find(|x| x.field == field.name())) {
                    x.value = value;
                }
                changed = true;
            }
        }
        changed |= settle_outline(part, &path, values, gone)?;
    }
    Ok(changed)
}

fn is_angle(part: &Part, path: &[usize], field: Field) -> bool {
    sizes::sketch_of(part, path).and_then(|s| field.measure(s)).is_some_and(|m| matches!(m, Measure::Rule(Rule::Angle { .. })))
}

fn forget(part: &mut Part, path: &[usize], field: &str) {
    if let Some(all) = formulas_mut(part, path) {
        all.retain(|f| f.field != field);
    }
}

fn build(part: &Part, fonts: &dyn FontProvider) -> Answer<()> {
    crate::guarded(|| part.solid(fonts)).map(drop).map_err(|e| Why::Unbuilt { part: part.name.clone(), why: e.to_string() })
}

impl Document {
    /// What every variable comes to. One that cannot be worked out, in a
    /// file somebody has edited, is left out.
    pub fn values(&self) -> Values {
        let mut out = Values::default();
        // Each round finds those that need only what is known already.
        let mut open: Vec<&Variable> = self.variables.iter().collect();
        loop {
            let before = open.len();
            open.retain(|v| match out.value(&v.text, true) {
                Ok(x) => {
                    out.0.insert(v.name.to_lowercase(), x);
                    false
                }
                Err(_) => true,
            });
            if open.is_empty() || open.len() == before {
                return out;
            }
        }
    }

    pub fn variable(&self, name: &str) -> Option<&Variable> {
        self.variables.iter().find(|v| formula::same(&v.name, name.trim()))
    }

    /// Everything that follows a formula.
    pub fn followers(&self) -> Vec<Use> {
        let mut out = Vec::new();
        for p in &self.parts {
            for path in places(p) {
                for f in formulas_of(p, &path).into_iter().flatten() {
                    if let Some(field) = Field::from_name(&f.field) {
                        out.push(Use { part: p.id, path: path.clone(), field, text: f.text.clone() });
                    }
                }
                if let Some(s) = sizes::sketch_of(p, &path) {
                    out.extend(s.follows.iter().filter_map(|f| Some(Use { part: p.id, path: path.clone(), field: Field::of_measure(s, &f.of)?, text: f.text.clone() })));
                }
            }
        }
        out
    }

    /// After a change of any kind: what follows a formula gets its value, and
    /// what was changed by hand is let go of. Tells what was let go.
    pub fn settle(&mut self) -> Vec<Use> {
        let mut gone = Vec::new();
        if self.parts.iter().all(|p| places(p).is_empty()) {
            return gone;
        }
        let values = self.values();
        for part in &mut self.parts {
            let before = part.clone();
            let at = gone.len();
            if settle_part(part, &values, &mut gone).is_err() {
                // It stays as it is rather than become nonsense.
                gone.truncate(at);
                *part = before;
            }
        }
        gone
    }

    /// Make a variable, or give one another value. Every size that follows
    /// it changes; when one of them cannot, nothing does.
    pub fn set_variable(&mut self, name: &str, text: &str, fonts: &dyn FontProvider) -> Answer<Vec<Id>> {
        let (name, text) = (name.trim(), text.trim());
        // By hand before, and not because of what is coming.
        let mut next = self.clone();
        next.settle();
        let known = next.values();
        let known = match next.variables.iter().position(|v| formula::same(&v.name, name)) {
            Some(i) => {
                next.variables[i].text = text.to_owned();
                // What needs this one has no value while it is looked at.
                let mut others = next.clone();
                others.variables.remove(i);
                let free = others.values();
                if known.read(text, true).names.iter().any(|n| free.get(n).is_none() && known.get(n).is_some()) {
                    return Err(Why::Circle(name.to_owned()));
                }
                free
            }
            None => {
                if !formula::is_name(name) || name.chars().count() > 40 {
                    return Err(Why::Name(name.to_owned()));
                }
                if next.variables.len() >= MOST {
                    return Err(Why::Many);
                }
                let id = next.fresh_id();
                next.variables.push(Variable { id, name: name.to_owned(), text: text.to_owned() });
                known
            }
        };
        known.value(text, true)?;
        next.take_over(self, fonts).map(|ids| {
            *self = next;
            ids
        })
    }

    /// Give several variables another value at once.
    pub fn set_variables(&mut self, values: &[(String, String)], fonts: &dyn FontProvider) -> Answer<Vec<Id>> {
        let mut next = self.clone();
        next.settle();
        for (name, text) in values {
            let v = next.variables.iter_mut().find(|v| formula::same(&v.name, name.trim())).ok_or_else(|| Why::Unknown(name.trim().to_owned()))?;
            v.text = text.trim().to_owned();
        }
        let ids = next.take_over(self, fonts)?;
        *self = next;
        Ok(ids)
    }

    /// Bring everything in line with the variables, which have changed since
    /// `before`. Gives the parts that changed.
    fn take_over(&mut self, before: &Document, fonts: &dyn FontProvider) -> Answer<Vec<Id>> {
        // One may divide by another, or need itself.
        let all = self.values();
        if let Some(v) = self.variables.iter().find(|v| all.get(&v.name).is_none()) {
            return Err(Why::Text(format!("{} = {}", v.name, v.text)));
        }
        let mut ids = self.carry_out(fonts)?;
        ids.extend(self.match_again(before));
        ids.sort_unstable();
        ids.dedup();
        Ok(ids)
    }

    /// Gears that ran together before some of them were changed are fitted to
    /// each other again: their places, turns and the links. Gears whose place
    /// follows a formula itself stay where it has put them. Gives the parts
    /// that were moved.
    fn match_again(&mut self, before: &Document) -> Vec<Id> {
        let shape = |doc: &Document, id: Id| doc.part(id).map(|p| p.shape.clone());
        if !self.parts.iter().any(|p| matches!(p.shape, Shape::Gear(_)) && before.part(p.id).is_some_and(|o| o.shape != p.shape)) {
            return Vec::new();
        }
        let broken: Vec<Id> = gear_train::pairs(before).into_iter().filter(|p| {
            [p.driver, p.driven].iter().any(|id| shape(before, *id) != shape(self, *id)) && gear_train::fits(before, p) && !gear_train::fits(self, p)
        }).map(|p| p.driver).collect();
        for id in broken {
            let train = gear_train::train_of(self, id);
            let mut next = self.clone();
            let options = gear_train::MatchOptions { as_linked: true, ..Default::default() };
            let fitted = next.match_gears(&train, &options).is_ok_and(|r| r.gears.iter().all(|g| g.status != "skipped"));
            if fitted && next.settle().is_empty() {
                *self = next;
            }
        }
        self.parts.iter().filter(|p| before.part(p.id).is_some_and(|o| o != *p)).map(|p| p.id).collect()
    }

    /// As `settle`, when only the variables have changed: nothing was changed
    /// by hand, and what cannot follow is said.
    fn carry_out(&mut self, fonts: &dyn FontProvider) -> Answer<Vec<Id>> {
        let values = self.values();
        for u in self.followers() {
            let length = u.field.is_length() && !self.part(u.part).is_some_and(|p| is_angle(p, &u.path, u.field));
            values.value(&u.text, length)?;
        }
        let mut ids = Vec::new();
        for part in &mut self.parts {
            let (shape, fill, form) = (part.shape.clone(), part.fill, part.form);
            if settle_part(part, &values, &mut Vec::new())? {
                if part.shape != shape || part.fill != fill || part.form != form {
                    build(part, fonts)?;
                }
                ids.push(part.id);
            }
        }
        ids.extend(self.remake_followers(fonts)?);
        Ok(ids)
    }

    /// Another name, everywhere it is used.
    pub fn rename_variable(&mut self, name: &str, to: &str) -> Answer<()> {
        let to = to.trim();
        let id = self.variable(name).ok_or_else(|| Why::Unknown(name.trim().to_owned()))?.id;
        if !formula::is_name(to) || to.chars().count() > 40 {
            return Err(Why::Name(to.to_owned()));
        }
        if self.variable(to).is_some_and(|v| v.id != id) {
            return Err(Why::Taken(to.to_owned()));
        }
        self.reword(name.trim(), to);
        if let Some(v) = self.variables.iter_mut().find(|v| v.id == id) {
            v.name = to.to_owned();
        }
        Ok(())
    }

    fn reword(&mut self, name: &str, by: &str) {
        for v in &mut self.variables {
            v.text = formula::replace(&v.text, name, by);
        }
        for p in &mut self.parts {
            for path in places(p) {
                texts(p, &path, &mut |text| *text = formula::replace(text, name, by));
            }
        }
        for f in self.recipes.iter_mut().flat_map(|r| &mut r.formulas) {
            f.text = formula::replace(&f.text, name, by);
        }
        self.reword_variants(name, by);
    }

    /// Take a variable away. What used it keeps the value it has now.
    /// Returns how many sizes no longer follow anything.
    pub fn remove_variable(&mut self, name: &str) -> Answer<usize> {
        let v = self.variable(name).cloned().ok_or_else(|| Why::Unknown(name.trim().to_owned()))?;
        let value = self.values().get(&v.name).unwrap_or_default();
        self.reword(&v.name, &digits(value));
        self.variables.retain(|x| x.id != v.id);
        self.forget_in_variants(&v.name);
        // A formula without a name in it is only a number.
        let mut count = 0;
        for p in &mut self.parts {
            for path in places(p) {
                if let Some(all) = formulas_mut(p, &path) {
                    let before = all.len();
                    all.retain(|f| formula::has_names(&f.text));
                    count += before - all.len();
                }
                if let Some(s) = sizes::sketch_mut(p, &path) {
                    let before = s.follows.len();
                    s.follows.retain(|f| formula::has_names(&f.text));
                    count += before - s.follows.len();
                }
            }
        }
        for r in &mut self.recipes {
            let before = r.formulas.len();
            r.formulas.retain(|f| formula::has_names(&f.text));
            count += before - r.formulas.len();
        }
        Ok(count)
    }

    /// Let a number of a part, or of a piece of it, follow a formula. One
    /// with no name in it only sets the number.
    pub fn follow_formula(&mut self, id: Id, path: &[usize], field: Field, text: &str, fonts: &dyn FontProvider) -> Answer<()> {
        let text = text.trim();
        let values = self.values();
        let part = self.part_mut(id).ok_or(Why::NoField)?;
        let now = field.of(part, path).ok_or(Why::NoField)?;
        if field.is_drawn() {
            let s = sizes::sketch_of(part, path).ok_or(Why::NoField)?;
            let of = field.measure(s).ok_or(Why::NoField)?;
            let want = values.value(text, !is_angle(part, path, field))?;
            let v = take(field, &of, want).map_err(|(low, high)| Why::Limits { part: part.name.clone(), field, value: want, low, high })?;
            let unbuilt = |e: KernelError| Why::Unbuilt { part: part.name.clone(), why: e.to_string() };
            let mut s = if close(now, v) { s.clone() } else { s.with_numbers(&[(of, v)]).map_err(unbuilt)? };
            let of = field.measure(&s).ok_or(Why::NoField)?;
            s.follows.retain(|f| f.of != of);
            if formula::has_names(text) {
                s = s.following(of, text);
            }
            let mut next = part.clone();
            if let Some(old) = sizes::sketch_mut(&mut next, path) {
                *old = s;
            }
            build(&next, fonts)?;
            *part = next;
            return Ok(());
        }
        let want = values.value(text, field.is_length())?;
        let v = field.take(want).map_err(|(low, high)| Why::Limits { part: part.name.clone(), field, value: want, low, high })?;
        let mut next = part.clone();
        if !close(now, v) {
            field.set(&mut next, path, v);
            if !(path.is_empty() && field.is_place()) {
                build(&next, fonts)?;
            }
        }
        let value = field.of(&next, path).unwrap_or(v);
        forget(&mut next, path, &field.name());
        if formula::has_names(text) {
            formulas_mut(&mut next, path).ok_or(Why::NoField)?.push(Formula { field: field.name().into_owned(), text: text.to_owned(), value });
        }
        let gear = part.shape != next.shape && matches!(next.shape, Shape::Gear(_));
        let before = gear.then(|| self.clone());
        if let Some(part) = self.part_mut(id) {
            *part = next;
        }
        if let Some(before) = before {
            self.match_again(&before);
        }
        Ok(())
    }

    /// Let go of a formula; the number stays. False when there was none.
    pub fn stop_following(&mut self, id: Id, path: &[usize], field: Field) -> bool {
        let Some(part) = self.part_mut(id) else { return false };
        let had = formula(part, path, field).is_some();
        match sizes::sketch_mut(part, path) {
            Some(s) if field.is_drawn() => {
                let of = field.measure(s);
                s.follows.retain(|f| Some(f.of) != of);
            }
            _ => forget(part, path, &field.name()),
        }
        had
    }
}
