//! Outlines that go along with those of other parts, as a lid does with its
//! box: what they follow is looked up here, and followed after a change.

use glam::{DMat4, DVec3};

use crate::follow::{Did, Followed, Why};
use crate::pieces;
use crate::profile::{Profile, Pt};
use crate::scene::{Document, Id, Part};
use crate::shape::{Shape, build};
use crate::sketch::{self, Other, Sketch, seen_through};
use crate::text::FontProvider;
use crate::{KernelError, Result};

fn bad(text: impl Into<String>) -> KernelError {
    KernelError::InvalidDimension(text.into())
}

/// The outline of whatever goes straight up from one: also that of a box or
/// a cylinder, which has none to edit.
pub fn outline_of(shape: &Shape) -> Option<Sketch> {
    let round = |r: f64| Sketch {
        points: vec![[r, 0.0], [0.0, r], [-r, 0.0], [0.0, -r]],
        closed: true,
        bends: (0..4).map(|l| (l, 90.0)).collect(),
        ..Sketch::default()
    };
    match shape {
        Shape::Box { size } => sketch::of(&Shape::Extrude { profile: Profile::rect(size[0], size[1]), height: size[2], top_scale: 1.0, twist_deg: 0.0, segments: 4 }).map(|s| s.0),
        Shape::Cylinder { radius, top_radius, .. } if radius == top_radius => Some(round(*radius)),
        Shape::Extrude { top_scale, twist_deg, .. } if *top_scale != 1.0 || *twist_deg != 0.0 => None,
        Shape::Extrude { profile: Profile::Ellipse { rx, ry }, .. } if rx == ry => Some(round(*rx)),
        // A closed wall has an outside. One with two ends is followed along
        // its middle line.
        _ => match sketch::of(shape)? {
            (s, width) if width > 0.0 && s.closed => s.outside_of_wall(width),
            (s, _) => Some(s),
        },
    }
}

/// A part, or a piece of it, that stands on an outline.
struct Node<'a> {
    path: Vec<usize>,
    shape: &'a Shape,
    /// Where it is in the part.
    place: DMat4,
}

fn nodes(part: &Part) -> Vec<Node<'_>> {
    let whole = Node { path: Vec::new(), shape: &part.shape, place: DMat4::IDENTITY };
    [whole].into_iter().chain(pieces::list(&part.shape).into_iter().map(|p| Node { path: p.path, shape: &p.child.shape, place: p.place })).collect()
}

fn shape_at<'a>(doc: &'a Document, id: Id, path: &[usize]) -> Option<&'a Shape> {
    let part = doc.part(id)?;
    if path.is_empty() { Some(&part.shape) } else { pieces::get(&part.shape, path).map(|c| &c.shape) }
}

fn ties(shape: &Shape) -> &[Other] {
    match shape {
        Shape::Extrude { profile: Profile::Sketch { sketch, .. }, .. } => &sketch.others,
        _ => &[],
    }
}

/// The piece of a part whose outline is meant when none is named: the part
/// itself, or the first piece that is not cut out.
pub fn main_piece(part: &Part) -> Option<Vec<usize>> {
    if outline_of(&part.shape).is_some() {
        return Some(Vec::new());
    }
    pieces::list(&part.shape).into_iter().find(|p| matches!(p.role, pieces::Role::Body | pieces::Role::Joined) && !p.child.off && outline_of(&p.child.shape).is_some()).map(|p| p.path)
}

/// Where a part or a piece of it stands, when it has an outline.
pub fn stands(part: &Part, piece: &[usize]) -> Option<DMat4> {
    nodes(part).into_iter().find(|n| n.path == piece).map(|n| part.transform.matrix() * n.place)
}

/// The outline of one part as another one sees it, from where both stand
/// now.
pub fn look(doc: &Document, id: Id, piece: &[usize], of: Id, of_piece: Option<&[usize]>) -> Result<Other> {
    let missing = || bad("there is no such part");
    let (own, other) = (doc.part(id).ok_or_else(missing)?, doc.part(of).ok_or_else(missing)?);
    let no_outline = || bad(format!("\"{}\" has no outline to follow: it must go straight up from one", other.name));
    let at = match of_piece {
        Some(p) => p.to_vec(),
        None => main_piece(other).ok_or_else(no_outline)?,
    };
    let seen = shape_at(doc, of, &at).and_then(outline_of).ok_or_else(no_outline)?;
    if (id, piece) == (of, &at[..]) {
        return Err(bad("an outline cannot follow itself"));
    }
    if !own.form.is_plain() || !other.form.is_plain() {
        return Err(bad("one of the parts was scaled or bent as a whole: its outline is no longer what is seen"));
    }
    // Whether the other one goes along with this one already.
    let mut ahead = vec![(of, at.clone())];
    let mut met: Vec<(Id, Vec<usize>)> = Vec::new();
    while let Some(next) = ahead.pop() {
        if next.0 == id && next.1 == piece {
            return Err(bad("the other outline follows this one already"));
        }
        if !met.contains(&next) {
            ahead.extend(shape_at(doc, next.0, &next.1).into_iter().flat_map(ties).map(|o| (o.part, o.piece.clone())));
            met.push(next);
        }
    }
    let (Some(mine), Some(its)) = (stands(own, piece), stands(other, &at)) else { return Err(no_outline()) };
    let m = mine.inverse() * its;
    if m.z_axis.z.abs() < 1.0 - 1e-6 {
        return Err(bad("the two parts do not lie in the same direction: their outlines cannot be compared"));
    }
    // Quarter turns are exact.
    let clean = |v: f64| if (v - v.round()).abs() < 1e-12 { v.round() + 0.0 } else { v };
    let map: [Pt; 3] = [m.x_axis, m.y_axis, m.w_axis].map(|a| [clean(a.x), clean(a.y)]);
    Ok(Other { part: of, piece: at, map, seen: seen_through(&seen, &map), whole: None })
}

/// What has become of an outline that is followed.
enum Now {
    Same,
    Is(Sketch),
    /// The same outline is in another place: its part was combined, or the
    /// pieces are in another order.
    Went(Id, Vec<usize>, Sketch),
    Gone,
}

fn now(before: &Document, doc: &Document, o: &Other) -> Now {
    let is = shape_at(doc, o.part, &o.piece).and_then(outline_of);
    let was = shape_at(before, o.part, &o.piece).and_then(outline_of);
    if is.as_ref().is_some_and(|s| seen_through(s, &o.map).is_at(&o.seen)) {
        return Now::Same;
    }
    // Nothing new: it could not be followed the last time.
    if is.is_some() && is == was {
        return Now::Same;
    }
    if let Some(was) = was {
        for part in &doc.parts {
            for node in nodes(part) {
                let here = (part.id, &node.path[..]) != (o.part, &o.piece[..]) && outline_of(node.shape).as_ref() == Some(&was);
                if here && shape_at(before, part.id, &node.path).and_then(outline_of).as_ref() != Some(&was) {
                    return Now::Went(part.id, node.path, was);
                }
            }
        }
    }
    is.map_or(Now::Gone, Now::Is)
}

/// How far the middle of a part went while its outline was changed, as when
/// one side of it was pulled: along X and Y of the outline that follows.
fn slid(before: &Document, doc: &Document, o: &Other) -> Option<Pt> {
    let (a, b) = (before.part(o.part)?.transform, doc.part(o.part)?.transform);
    if !o.piece.is_empty() || a.rot_deg != b.rot_deg || a.pos == b.pos {
        return None;
    }
    let by = b.matrix().inverse().transform_vector3(DVec3::from_array(b.pos) - DVec3::from_array(a.pos));
    Some([0, 1].map(|k| o.map[0][k] * by.x + o.map[1][k] * by.y))
}

/// After a change from `before`: every outline that follows another one does
/// so. What cannot stays as it was, and says why.
pub fn follow(before: &Document, doc: &mut Document, fonts: &dyn FontProvider) -> Vec<Followed> {
    let mut out: Vec<Followed> = Vec::new();
    // One may follow one that follows another.
    for _ in 0..=doc.parts.len() {
        let mut met = Vec::new();
        let jobs: Vec<(Id, Vec<usize>)> = doc
            .parts
            .iter()
            .filter(|p| {
                // Linked copies have one outline: that of the first counts.
                let first = p.alike.is_none_or(|set| !met.contains(&set));
                met.extend(p.alike);
                first
            })
            .flat_map(|p| nodes(p).into_iter().filter(|n| !ties(n.shape).is_empty()).map(|n| (p.id, n.path)))
            .collect();
        let mut any = false;
        for (id, path) in jobs {
            let Some((old, width)) = shape_at(doc, id, &path).and_then(sketch::of) else { continue };
            let mut next = old.clone();
            let mut slide = None;
            let mut did = None;
            for o in &old.others {
                let (at, is) = match now(before, doc, o) {
                    Now::Same => continue,
                    Now::Gone => {
                        next = next.untied(Some(o.part));
                        did = Some(Did::Not { of: o.part, why: Why::Gone });
                        continue;
                    }
                    Now::Is(s) => (o.part, s),
                    Now::Went(part, piece, s) => {
                        // Two outlines of one part cannot be told apart.
                        if part != o.part && next.others.iter().any(|x| x.part == part) {
                            next = next.untied(Some(o.part));
                            did = Some(Did::Not { of: o.part, why: Why::Gone });
                            continue;
                        }
                        next.rename_other(o.part, part, piece);
                        (part, s)
                    }
                };
                let Some(k) = next.others.iter().position(|x| x.part == at) else { continue };
                let seen = seen_through(&is, &o.map);
                if seen.is_at(&o.seen) {
                    continue;
                }
                match next.renewed(k, seen) {
                    Ok(s) => {
                        next = s;
                        slide = slide.or_else(|| slid(before, doc, o));
                        did = Some(Did::Outline { of: at });
                    }
                    Err(e) => did = Some(Did::Not { of: at, why: Why::Outline(e.to_string()) }),
                }
            }
            if next != old && let Some(part) = doc.part(id) {
                let mut part = part.clone();
                let shape = if path.is_empty() { Some(&mut part.shape) } else { pieces::get_mut(&mut part.shape, &path).map(|c| &mut c.shape) };
                if let Some(shape) = shape {
                    sketch::put(shape, next, width);
                }
                if let (Some(by), true) = (slide, path.is_empty()) {
                    let to = part.transform.matrix().transform_vector3(DVec3::new(by[0], by[1], 0.0));
                    part.transform.pos = (DVec3::from_array(part.transform.pos) + to).to_array();
                }
                match build(&part.shape, &part.fill, fonts) {
                    Ok(_) => {
                        any = true;
                        if let Some(p) = doc.part_mut(id) {
                            *p = part;
                        }
                    }
                    Err(e) => did = did.map(|d| match d {
                        Did::Outline { of } | Did::Not { of, .. } => Did::Not { of, why: Why::Outline(e.to_string()) },
                        d => d,
                    }),
                }
            }
            if let Some(did) = did.filter(|d| !out.iter().any(|f| f.part == id && f.did == *d)) {
                out.push(Followed { part: id, did });
            }
        }
        if !any {
            break;
        }
    }
    out
}

/// Copies follow the copies of what the originals follow. What was not
/// copied with them is let go; linked copies keep what they share.
pub fn copied(part: &mut Part, twin: impl Fn(Id) -> Option<Id>) {
    let paths: Vec<Vec<usize>> = nodes(part).into_iter().filter(|n| !ties(n.shape).is_empty()).map(|n| n.path).collect();
    for path in paths {
        let shape = if path.is_empty() { Some(&mut part.shape) } else { pieces::get_mut(&mut part.shape, &path).map(|c| &mut c.shape) };
        let Some(shape) = shape else { continue };
        let Some((mut s, width)) = sketch::of(shape) else { continue };
        for o in s.others.clone() {
            match twin(o.part) {
                Some(to) => s.rename_other(o.part, to, o.piece),
                None if part.alike.is_some() => {}
                None => s = s.untied(Some(o.part)),
            }
        }
        sketch::put(shape, s, width);
    }
}

/// The parts whose outline follows that of this one, and those it follows.
pub fn tied_with(doc: &Document, id: Id) -> (Vec<Id>, Vec<Id>) {
    let all = |p: &Part| nodes(p).iter().flat_map(|n| ties(n.shape)).map(|o| o.part).collect::<Vec<_>>();
    let behind = doc.parts.iter().filter(|p| p.id != id && all(p).contains(&id)).map(|p| p.id).collect();
    let mut ahead = doc.part(id).map(all).unwrap_or_default();
    ahead.retain(|o| *o != id);
    ahead.dedup();
    (behind, ahead)
}
