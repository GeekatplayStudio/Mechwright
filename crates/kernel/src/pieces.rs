//! What a combined part is made of. Its pieces are kept as they were drawn,
//! with their own sizes and places, so each can still be changed, left out,
//! or taken out again, and the whole is built anew.
//!
//! A piece is named by its path: `[1]` is the second piece, `[0, 2]` the
//! third piece of the first, which is a combined part itself.

use glam::DMat4;

use crate::form::Form;
use crate::mesh::BoolOp;
use crate::scene::{Document, Id, to_transform};
use crate::shape::{Child, Shape};
use crate::{KernelError, Result};

/// What a piece does in the part it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The one the others are cut out of.
    Body,
    Joined,
    Cut,
    /// Only what all pieces share is kept.
    Shared,
}

pub struct Piece<'a> {
    pub path: Vec<usize>,
    pub role: Role,
    pub child: &'a Child,
    /// Where it is in the part.
    pub place: DMat4,
}

fn bad(text: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(text.into())
}

/// The pieces of a shape, and how they are combined. One that was bent or
/// stretched as a whole still has them.
fn inside(shape: &Shape) -> Option<(BoolOp, &[Child])> {
    match shape {
        Shape::Group { op, children } => Some((*op, children)),
        Shape::Formed { base, .. } => inside(base),
        _ => None,
    }
}

fn inside_mut(shape: &mut Shape) -> Option<(BoolOp, &mut Vec<Child>)> {
    match shape {
        Shape::Group { op, children } => Some((*op, children)),
        Shape::Formed { base, .. } => inside_mut(base),
        _ => None,
    }
}

/// Every piece with the pieces of those that are combined themselves, each
/// before its own.
pub fn list(shape: &Shape) -> Vec<Piece<'_>> {
    fn add<'a>(shape: &'a Shape, path: &[usize], place: DMat4, out: &mut Vec<Piece<'a>>) {
        let Some((op, children)) = inside(shape) else { return };
        for (i, child) in children.iter().enumerate() {
            let role = match op {
                BoolOp::Add => Role::Joined,
                BoolOp::Intersect => Role::Shared,
                BoolOp::Subtract if i == 0 => Role::Body,
                BoolOp::Subtract => Role::Cut,
            };
            let path: Vec<usize> = path.iter().copied().chain([i]).collect();
            let place = place * child.transform.matrix();
            out.push(Piece { path: path.clone(), role, child, place });
            add(&child.shape, &path, place, out);
        }
    }
    let mut out = Vec::new();
    add(shape, &[], DMat4::IDENTITY, &mut out);
    out
}

pub fn get<'a>(shape: &'a Shape, path: &[usize]) -> Option<&'a Child> {
    let (i, rest) = path.split_first()?;
    let child = inside(shape)?.1.get(*i)?;
    if rest.is_empty() { Some(child) } else { get(&child.shape, rest) }
}

pub fn get_mut<'a>(shape: &'a mut Shape, path: &[usize]) -> Option<&'a mut Child> {
    let (i, rest) = path.split_first()?;
    let child = inside_mut(shape)?.1.get_mut(*i)?;
    if rest.is_empty() { Some(child) } else { get_mut(&mut child.shape, rest) }
}

/// Where the part of the piece is that the piece is counted from, counted
/// from the zero point of the whole.
pub fn base_of(shape: &Shape, path: &[usize]) -> DMat4 {
    list(shape).into_iter().find(|p| Some(&p.path[..]) == path.split_last().map(|(_, up)| up)).map_or(DMat4::IDENTITY, |p| p.place)
}

/// The place of a piece in the whole part: from the zero point of the part
/// and along its axes.
pub fn place(shape: &Shape, path: &[usize]) -> Option<[f64; 3]> {
    let child = get(shape, path)?;
    Some(base_of(shape, path).transform_point3(child.transform.pos.into()).to_array())
}

pub fn move_to(shape: &mut Shape, path: &[usize], to: [f64; 3]) {
    let at = base_of(shape, path).inverse().transform_point3(to.into());
    if let Some(child) = get_mut(shape, path) {
        child.transform.pos = at.to_array();
    }
}

/// Put a copy of a piece behind it, doing the same and moved by `offset`
/// along the axes of the whole part. Gives the path of the copy.
pub fn copy(shape: &mut Shape, path: &[usize], offset: [f64; 3]) -> Result<Vec<usize>> {
    let by = base_of(shape, path).inverse().transform_vector3(offset.into());
    let (last, up) = path.split_last().ok_or_else(|| bad("there is no such piece"))?;
    let holder = if up.is_empty() { shape } else { &mut get_mut(shape, up).ok_or_else(|| bad("there is no such piece"))?.shape };
    let (op, children) = inside_mut(holder).ok_or_else(|| bad("there is no such piece"))?;
    if op == BoolOp::Subtract && *last == 0 {
        return Err(bad("the others are cut out of this piece: a copy of it would be cut out as well"));
    }
    let mut twin = children.get(*last).ok_or_else(|| bad("there is no such piece"))?.clone();
    for (at, by) in twin.transform.pos.iter_mut().zip(by.to_array()) {
        *at += by;
    }
    // A copy stands where it was put. Its sizes go on following.
    twin.formulas.retain(|f| !crate::sizes::Field::from_name(&f.field).is_some_and(|f| f.is_place()));
    children.insert(last + 1, twin);
    Ok(up.iter().copied().chain([last + 1]).collect())
}

/// Take a copy away again that `copy` has made.
pub fn uncopy(shape: &mut Shape, path: &[usize]) {
    let Some((last, up)) = path.split_last() else { return };
    let holder = if up.is_empty() { Some(shape) } else { get_mut(shape, up).map(|c| &mut c.shape) };
    if let Some((_, children)) = holder.and_then(inside_mut) && *last > 0 && *last < children.len() {
        children.remove(*last);
    }
}

/// Leave a piece out, or bring it back. It is kept either way.
pub fn leave_out(shape: &mut Shape, path: &[usize], out: bool) -> Result<()> {
    let (last, up) = path.split_last().ok_or_else(|| bad("there is no such piece"))?;
    let holder = if up.is_empty() { shape } else { &mut get_mut(shape, up).ok_or_else(|| bad("there is no such piece"))?.shape };
    let (op, children) = inside_mut(holder).ok_or_else(|| bad("there is no such piece"))?;
    if *last >= children.len() {
        return Err(bad("there is no such piece"));
    }
    if out && op == BoolOp::Subtract && *last == 0 {
        return Err(bad("the others are cut out of this piece: it cannot be left out"));
    }
    if out && children.iter().enumerate().all(|(i, c)| i == *last || c.off) {
        return Err(bad("one piece has to stay"));
    }
    children[*last].off = out;
    Ok(())
}

impl Document {
    /// Make a piece of a combined part a part of its own again, where it is.
    /// The others stay combined.
    pub fn take_out(&mut self, id: Id, path: &[usize]) -> Result<Id> {
        let gone = || bad("there is no such piece");
        let part = self.part(id).ok_or_else(gone)?;
        let world = part.transform.matrix() * list(&part.shape).into_iter().find(|p| p.path == path).ok_or_else(gone)?.place;
        let (last, up) = path.split_last().ok_or_else(gone)?;
        let mut shape = part.shape.clone();
        let holder = if up.is_empty() { &mut shape } else { &mut get_mut(&mut shape, up).ok_or_else(gone)?.shape };
        let (op, children) = inside_mut(holder).ok_or_else(gone)?;
        if op == BoolOp::Subtract && *last == 0 {
            return Err(bad("the others are cut out of this piece: take them out first"));
        }
        let mut taken = children.remove(*last);
        if children.iter().all(|c| c.off) {
            return Err(bad("one piece has to stay"));
        }
        let (group, parent) = (part.group, part.parent);
        // What is painted on this piece goes with it.
        let inside = Child { transform: to_transform(&(part.transform.matrix().inverse() * world)), ..taken.clone() };
        let (goes, stays) = crate::surfaces::taken_apart(&part.surfaces, std::slice::from_ref(&inside));
        taken.surfaces.extend(goes.into_iter().flatten());
        let new = self.add_piece(taken, world);
        // One that is left alone is no longer a combined part.
        let whole = self.part_mut(id).ok_or_else(gone)?;
        (whole.shape, whole.surfaces) = (shape, stays);
        // A form of the whole would bend it about another point.
        if whole.form.is_plain() && let Shape::Group { children, .. } = &mut whole.shape && children.len() == 1 {
            let one = children.remove(0);
            whole.transform = to_transform(&(whole.transform.matrix() * one.transform.matrix()));
            let back = one.transform.matrix().inverse();
            whole.surfaces = one.surfaces.iter().cloned().chain(whole.surfaces.iter().map(|s| s.mapped(&back))).collect();
            (whole.shape, whole.fill, whole.form) = match one.shape {
                Shape::Formed { base, fill, form } => (*base, fill, form),
                shape => (shape, one.fill, Form::default()),
            };
            (whole.fits, whole.made) = (one.fits, one.made);
            whole.formulas.extend(crate::variables::without_places(&one.formulas));
        }
        if let Some(p) = self.part_mut(new) {
            (p.group, p.parent) = (group, parent);
        }
        Ok(new)
    }

    /// A piece as a part, standing at `at`.
    pub(crate) fn add_piece(&mut self, c: Child, at: DMat4) -> Id {
        let (shape, fill, form) = match c.shape {
            Shape::Formed { base, fill, form } => (*base, fill, form),
            shape => (shape, c.fill, Form::default()),
        };
        let id = self.add(shape, fill, to_transform(&at));
        if let Some(p) = self.part_mut(id) {
            p.form = form;
            (p.fits, p.made) = (c.fits, c.made);
            p.formulas = crate::variables::without_places(&c.formulas);
            if !c.name.is_empty() {
                p.name = c.name;
            }
            p.color = c.color.unwrap_or(p.color);
            p.material = c.material.or(p.material.take());
            p.surfaces = c.surfaces;
        }
        id
    }
}
