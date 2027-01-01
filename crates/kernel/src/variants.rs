//! Variants: one design in several sizes. Each keeps what was typed for the
//! variables under a name, such as small, medium and large; switching to one
//! gives the variables those values, and everything that follows them
//! changes along.

use serde::{Deserialize, Serialize};

use crate::formula;
use crate::scene::{Document, Id};
use crate::text::FontProvider;
use crate::variables::Why;

type Answer<T> = std::result::Result<T, Why>;

/// More would only be a mistake in a script.
const MOST: usize = 200;
const LONGEST: usize = 60;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Variant {
    pub id: Id,
    pub name: String,
    /// The name of a variable and what was typed for it.
    pub values: Vec<(String, String)>,
}

impl Variant {
    pub fn value(&self, variable: &str) -> Option<&str> {
        self.values.iter().find(|v| formula::same(&v.0, variable)).map(|v| v.1.as_str())
    }
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

impl Document {
    pub fn variant(&self, name: &str) -> Option<&Variant> {
        self.variants.iter().find(|v| same(&v.name, name))
    }

    /// The variant whose values the variables have now. What was made after
    /// it does not count.
    pub fn variant_in_use(&self) -> Option<&Variant> {
        self.variants.iter().find(|v| !v.values.is_empty() && v.values.iter().all(|(name, text)| self.variable(name).is_none_or(|x| x.text == *text)))
    }

    /// Keep the values of all variables under a name. `own` are values that
    /// differ from those of now. A variant of that name gets the new values.
    /// The sizes of now stay as they are.
    pub fn save_variant(&mut self, name: &str, own: &[(String, String)], fonts: &dyn FontProvider) -> Answer<Id> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > LONGEST || name.chars().any(char::is_control) {
            return Err(Why::VariantName(name.to_owned()));
        }
        if self.variables.is_empty() {
            return Err(Why::NoVariables);
        }
        if let Some((missing, _)) = own.iter().find(|o| self.variable(&o.0).is_none()) {
            return Err(Why::Unknown(missing.trim().to_owned()));
        }
        let typed = |name: &str| own.iter().find(|o| formula::same(&o.0, name.trim())).map(|o| o.1.trim().to_owned());
        let values: Vec<(String, String)> = self.variables.iter().map(|v| (v.name.clone(), typed(&v.name).unwrap_or_else(|| v.text.clone()))).collect();
        if !own.is_empty() {
            // It has to work before it is kept.
            self.clone().set_variables(&values, fonts)?;
        }
        if let Some(v) = self.variants.iter_mut().find(|v| same(&v.name, name)) {
            v.name = name.to_owned();
            v.values = values;
            return Ok(v.id);
        }
        if self.variants.len() >= MOST {
            return Err(Why::Many);
        }
        let id = self.fresh_id();
        self.variants.push(Variant { id, name: name.to_owned(), values });
        Ok(id)
    }

    /// Give the variables the values of a variant. Variables it does not
    /// know stay as they are. When one part cannot, nothing changes.
    pub fn use_variant(&mut self, name: &str, fonts: &dyn FontProvider) -> Answer<Vec<Id>> {
        let values = self.variant(name).ok_or_else(|| Why::NoVariant(name.trim().to_owned()))?.values.clone();
        let values: Vec<(String, String)> = values.into_iter().filter(|v| self.variable(&v.0).is_some()).collect();
        self.set_variables(&values, fonts)
    }

    pub fn rename_variant(&mut self, name: &str, to: &str) -> Answer<()> {
        let to = to.trim();
        let id = self.variant(name).ok_or_else(|| Why::NoVariant(name.trim().to_owned()))?.id;
        if to.is_empty() || to.chars().count() > LONGEST || to.chars().any(char::is_control) {
            return Err(Why::VariantName(to.to_owned()));
        }
        if self.variant(to).is_some_and(|v| v.id != id) {
            return Err(Why::TakenVariant(to.to_owned()));
        }
        if let Some(v) = self.variants.iter_mut().find(|v| v.id == id) {
            v.name = to.to_owned();
        }
        Ok(())
    }

    pub fn remove_variant(&mut self, name: &str) -> Answer<()> {
        let id = self.variant(name).ok_or_else(|| Why::NoVariant(name.trim().to_owned()))?.id;
        self.variants.retain(|v| v.id != id);
        Ok(())
    }

    /// Variables are called something else now, or are a number.
    pub(crate) fn reword_variants(&mut self, name: &str, by: &str) {
        for (known, text) in self.variants.iter_mut().flat_map(|v| &mut v.values) {
            *text = formula::replace(text, name, by);
            if formula::same(known, name) && formula::is_name(by) {
                *known = by.to_owned();
            }
        }
    }

    /// A variable is gone.
    pub(crate) fn forget_in_variants(&mut self, name: &str) {
        for v in &mut self.variants {
            v.values.retain(|x| !formula::same(&x.0, name));
        }
        self.variants.retain(|v| !v.values.is_empty());
    }
}
