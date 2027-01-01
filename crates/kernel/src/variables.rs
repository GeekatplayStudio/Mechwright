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
use crate::pieces;
use crate::scene::{Document, Id, Part};
use crate::shape::Shape;
use crate::sizes::Field;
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

/// The part itself and its pieces, as far as they follow something.
fn places(part: &Part) -> Vec<Vec<usize>> {
    let own = (!part.formulas.is_empty()).then(Vec::new);
    let inner = matches!(part.shape, Shape::Group { .. } | Shape::Formed { .. });
    let pieces = if inner { pieces::list(&part.shape) } else { Vec::new() };
    own.into_iter().chain(pieces.into_iter().filter(|p| !p.child.formulas.is_empty()).map(|p| p.path)).collect()
}

/// The formula a number follows.
pub fn formula<'a>(part: &'a Part, path: &[usize], field: Field) -> Option<&'a Formula> {
    formulas_of(part, path)?.iter().find(|f| f.field == field.name())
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
                forget(part, &path, field.name());
                continue;
            }
            let want = match values.value(&f.text, field.is_length()) {
                Ok(v) => v,
                Err(_) => {
                    gone.push(told(f.text));
                    forget(part, &path, field.name());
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
    }
    Ok(changed)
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
        // Another one may divide by it.
        let all = next.values();
        if let Some(v) = next.variables.iter().find(|v| all.get(&v.name).is_none()) {
            return Err(Why::Text(format!("{} = {}", v.name, v.text)));
        }
        let ids = next.carry_out(fonts)?;
        *self = next;
        Ok(ids)
    }

    /// As `settle`, when only the variables have changed: nothing was changed
    /// by hand, and what cannot follow is said.
    fn carry_out(&mut self, fonts: &dyn FontProvider) -> Answer<Vec<Id>> {
        let values = self.values();
        for u in self.followers() {
            values.value(&u.text, u.field.is_length())?;
        }
        let mut ids = Vec::new();
        for part in &mut self.parts {
            let (shape, fill) = (part.shape.clone(), part.fill);
            if settle_part(part, &values, &mut Vec::new())? {
                if part.shape != shape || part.fill != fill {
                    build(part, fonts)?;
                }
                ids.push(part.id);
            }
        }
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
                for f in formulas_mut(p, &path).into_iter().flatten() {
                    f.text = formula::replace(&f.text, name, by);
                }
            }
        }
    }

    /// Take a variable away. What used it keeps the value it has now.
    /// Returns how many sizes no longer follow anything.
    pub fn remove_variable(&mut self, name: &str) -> Answer<usize> {
        let v = self.variable(name).cloned().ok_or_else(|| Why::Unknown(name.trim().to_owned()))?;
        let value = self.values().get(&v.name).unwrap_or_default();
        self.reword(&v.name, &digits(value));
        self.variables.retain(|x| x.id != v.id);
        // A formula without a name in it is only a number.
        let mut count = 0;
        for p in &mut self.parts {
            for path in places(p) {
                if let Some(all) = formulas_mut(p, &path) {
                    let before = all.len();
                    all.retain(|f| formula::has_names(&f.text));
                    count += before - all.len();
                }
            }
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
        forget(&mut next, path, field.name());
        if formula::has_names(text) {
            formulas_mut(&mut next, path).ok_or(Why::NoField)?.push(Formula { field: field.name().to_owned(), text: text.to_owned(), value });
        }
        *part = next;
        Ok(())
    }

    /// Let go of a formula; the number stays. False when there was none.
    pub fn stop_following(&mut self, id: Id, path: &[usize], field: Field) -> bool {
        let Some(part) = self.part_mut(id) else { return false };
        let had = formula(part, path, field).is_some();
        forget(part, path, field.name());
        had
    }
}
