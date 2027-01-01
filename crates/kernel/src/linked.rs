//! Linked copies: parts that share one shape. What is done to the shape of
//! one is done to all; place, name, colour and material are each part's own.

use glam::DMat4;

use crate::fits::{CutShape, How};
use crate::scene::{Document, Id, Part, to_transform};
use crate::shape::{Shape, Transform};
use crate::variables::{only_places, without_places};

/// Everything that linked parts share is as it was.
fn same(a: &Part, b: &Part) -> bool {
    a.shape == b.shape && a.fill == b.fill && a.form == b.form && a.fits == b.fits && a.made == b.made && a.needs == b.needs && without_places(&a.formulas) == without_places(&b.formulas)
}

/// The bought parts that the seats of a part are cut for.
fn seats(p: &mut Part) -> Vec<&mut Option<Id>> {
    match p.made.as_mut().map(|m| &mut m.how) {
        Some(How::Cuts { cuts, .. }) => cuts.iter_mut().filter_map(|c| if let CutShape::Seat { from, .. } = &mut c.shape { Some(from) } else { None }).collect(),
        _ => Vec::new(),
    }
}

/// Give a part the shape of another, with its own bought parts in the seats.
fn take(to: &mut Part, from: &Part) {
    let own: Vec<Option<Id>> = seats(to).into_iter().map(|s| *s).collect();
    (to.shape, to.fill, to.form, to.fits, to.made, to.needs) = (from.shape.clone(), from.fill, from.form, from.fits.clone(), from.made.clone(), from.needs.clone());
    for (i, seat) in seats(to).into_iter().enumerate() {
        *seat = own.get(i).copied().flatten();
    }
    let places = only_places(&to.formulas);
    to.formulas = without_places(&from.formulas);
    to.formulas.extend(places);
}

/// After a change from `before`: what was done to one of several linked
/// parts is done to the others. Says for each such part how many went along.
pub fn follow(before: &Document, doc: &mut Document) -> Vec<(Id, usize)> {
    let mut sets: Vec<Id> = doc.parts.iter().filter_map(|p| p.alike).collect();
    sets.sort_unstable();
    sets.dedup();
    let mut out = Vec::new();
    for set in sets {
        let members: Vec<Id> = doc.parts.iter().filter(|p| p.alike == Some(set)).map(|p| p.id).collect();
        if let [one] = members[..] {
            doc.let_go(&[one]);
            continue;
        }
        let was: Vec<&Part> = before.parts.iter().filter(|p| p.alike == Some(set)).collect();
        // A part that was combined with others is a new one. It stands for
        // the one that went.
        let gone: Vec<&&Part> = was.iter().filter(|p| doc.part(p.id).is_none()).collect();
        let old = |id: Id| was.iter().find(|p| p.id == id).copied();
        let source = members.iter().find_map(|id| {
            let now = doc.part(*id)?;
            match old(*id) {
                Some(o) => (!same(o, now)).then_some((*id, o.transform)),
                None if gone.len() == 1 => (!same(gone[0], now)).then_some((*id, gone[0].transform)),
                None => None,
            }
        });
        let Some((id, stood)) = source else { continue };
        let Some(source) = doc.part(id).cloned() else { continue };
        // A side that was pulled moved the middle of the part: the others
        // grow to the same side. A gear moves only to stay in mesh.
        let step = (stood != source.transform && !matches!(source.shape, Shape::Gear(_))).then(|| stood.matrix().inverse() * source.transform.matrix());
        let mut n = 0;
        for other in members.iter().filter(|m| **m != id) {
            let at = old(*other).map(|o| o.transform);
            let Some(part) = doc.part_mut(*other) else { continue };
            // Changed in the same way in the same step: nothing is left to do.
            let mut would = part.clone();
            take(&mut would, &source);
            if same(part, &would) {
                continue;
            }
            *part = would;
            if let Some(step) = step {
                part.transform = moved(at.unwrap_or(part.transform), step);
            }
            n += 1;
        }
        if n > 0 {
            out.push((id, n));
        }
    }
    out
}

fn moved(at: Transform, step: DMat4) -> Transform {
    to_transform(&(at.matrix() * step))
}

impl Document {
    /// Link parts with the copies that are made of them from now on. Belts
    /// have the shape their wheels give them, so they are left out.
    pub fn link(&mut self, ids: &[Id]) {
        for id in ids {
            if self.part(*id).is_some_and(|p| p.alike.is_none() && p.belt.is_none()) {
                let set = self.fresh_id();
                if let Some(p) = self.part_mut(*id) {
                    p.alike = Some(set);
                }
            }
        }
    }

    /// Let parts go their own way. A part that is left alone in its set is
    /// no linked copy any more. Says how many were linked.
    pub fn let_go(&mut self, ids: &[Id]) -> usize {
        let mut n = 0;
        for id in ids {
            self.recipe_for(*id);
            let Some(set) = self.part_mut(*id).and_then(|p| p.alike.take()) else { continue };
            n += 1;
            let rest: Vec<Id> = self.parts.iter().filter(|p| p.alike == Some(set)).map(|p| p.id).collect();
            if let [last] = rest[..] && let Some(p) = self.part_mut(last) {
                p.alike = None;
            }
        }
        n
    }

    /// The parts linked with this one, without itself.
    pub fn linked_with(&self, id: Id) -> Vec<Id> {
        let Some(set) = self.part(id).and_then(|p| p.alike) else { return Vec::new() };
        self.parts.iter().filter(|p| p.alike == Some(set) && p.id != id).map(|p| p.id).collect()
    }
}
