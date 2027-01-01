//! What is different between two states of a design, in words: one line
//! for each thing that happened. The terminal shows them after every step,
//! and after Undo and Redo.

use gp_kernel::glam::DVec3;
use gp_kernel::mesh::BoolOp;
use gp_kernel::pieces;
use gp_kernel::shape::Shape;
use gp_kernel::scene::{Document, Id, Joint, JointKind, Part};
use gp_kernel::sizes::Field;
use gp_kernel::variables::Formula;

use crate::i18n::{tr, trf};

/// So many parts are named one by one; of more, the first few.
const NAMED: usize = 4;

/// A number as it is written everywhere: no more decimals than it has.
pub fn number(v: f64) -> String {
    let text = format!("{v:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.to_owned() }
}

pub fn unit(joint: &Joint) -> &'static str {
    if joint.kind == JointKind::Hinge { "°" } else { " mm" }
}

/// Where a joint stands: "285.5°" or "12 mm".
pub fn stands(joint: &Joint, value: f64) -> String {
    crate::measure!("{}{}", number((value * 10.0).round() / 10.0), unit(joint))
}

/// The names of parts, or how many when they are too many to read.
pub fn names<'a>(list: impl ExactSizeIterator<Item = &'a str>) -> String {
    let count = list.len();
    let some: Vec<&str> = list.take(if count > NAMED { NAMED - 1 } else { NAMED }).collect();
    if count > NAMED { trf("change-many", &[&count, &some.join(", ")]) } else { some.join(", ") }
}

fn triple(v: [f64; 3]) -> String {
    v.map(number).join(", ")
}

/// The sizes of a shape that are others now.
fn sizes(old: &Shape, new: &Shape) -> Option<String> {
    let before = crate::panels::numbers(old);
    let after = crate::panels::numbers(new);
    let sizes: Vec<String> = after
        .iter()
        .filter_map(|(key, now)| before.iter().find(|b| b.0 == *key).filter(|b| (b.1 - now).abs() > 1e-9).map(|b| format!("{} {} → {}", tr(key), number(b.1), number(*now))))
        .collect();
    (!sizes.is_empty()).then(|| sizes.join(", "))
}

/// What follows a variable now, and what does no longer.
fn follows(old: &[Formula], new: &[Formula]) -> Option<String> {
    let name = |f: &Formula| Field::from_name(&f.field).map_or_else(String::new, crate::variables::called);
    let on = new.iter().filter(|f| !old.iter().any(|o| o.field == f.field && o.text == f.text)).map(|f| trf("change-follows", &[&name(f), &f.text]));
    let off = old.iter().filter(|o| !new.iter().any(|f| f.field == o.field)).map(|o| trf("change-free", &[&name(o), &o.text]));
    let all: Vec<String> = on.chain(off).collect();
    (!all.is_empty()).then(|| all.join(", "))
}

/// What happened to the pieces of a combined part, when they are the same
/// ones still.
fn in_pieces(old: &Shape, new: &Shape) -> Option<String> {
    let (was, is) = (pieces::list(old), pieces::list(new));
    if was.iter().map(|p| &p.path).ne(is.iter().map(|p| &p.path)) {
        return None;
    }
    let mut out = Vec::new();
    for (i, (a, b)) in was.iter().zip(&is).enumerate() {
        let (a, b) = (a.child, b.child);
        // One that has pieces itself is told by them.
        let holds = is.iter().any(|p| p.path.len() > is[i].path.len() && p.path.starts_with(&is[i].path));
        let what = if a.off != b.off {
            tr(if b.off { "change-left-out" } else { "change-back-in" })
        } else if a.shape != b.shape && !holds {
            sizes(&a.shape, &b.shape).unwrap_or_else(|| tr("change-shape"))
        } else if a.transform.rot_deg != b.transform.rot_deg {
            trf("change-turned", &[&triple(b.transform.rot_deg)])
        } else if a.transform != b.transform {
            trf("change-moved", &[&triple((DVec3::from_array(b.transform.pos) - DVec3::from_array(a.transform.pos)).to_array())])
        } else if let Some(what) = follows(&a.formulas, &b.formulas) {
            what
        } else {
            continue;
        };
        out.push(if b.name.is_empty() { what } else { format!("{}: {what}", b.name) });
    }
    (!out.is_empty()).then(|| out.join(", "))
}

/// Parts that have become one: said as what was done, not as parts that
/// went and came.
fn combined(old: &Document, new: &Document) -> Option<String> {
    let mut added = new.parts.iter().filter(|p| old.part(p.id).is_none());
    let (Some(one), None) = (added.next(), added.next()) else { return None };
    let Shape::Group { op, children } = &one.shape else { return None };
    let mut gone = old.parts.iter().filter(|p| new.part(p.id).is_none()).map(|p| p.name.as_str()).collect::<Vec<_>>();
    let mut made: Vec<&str> = children.iter().map(|c| c.name.as_str()).collect();
    let all = made.clone();
    gone.sort_unstable();
    made.sort_unstable();
    if gone != made {
        return None;
    }
    let (body, rest) = all.split_first()?;
    Some(match op {
        BoolOp::Subtract => trf("change-cut", &[&names(rest.iter().copied()), body]),
        BoolOp::Add => trf("change-joined", &[&names(rest.iter().copied()), body]),
        BoolOp::Intersect => trf("change-overlap", &[&names(all.iter().copied())]),
    })
}

/// What happened to one part.
fn part(old: &Part, new: &Part, out: &mut Vec<String>) {
    if old.name != new.name {
        out.push(trf("change-renamed", &[&new.name]));
    }
    if old.shape != new.shape {
        let what = sizes(&old.shape, &new.shape).or_else(|| in_pieces(&old.shape, &new.shape));
        out.push(what.unwrap_or_else(|| tr("change-shape")));
    }
    out.extend(follows(&old.formulas, &new.formulas));
    if old.fill != new.fill {
        out.push(tr("change-fill"));
    }
    if old.form != new.form {
        out.push(tr("change-form"));
    }
    let by = DVec3::from_array(new.transform.pos) - DVec3::from_array(old.transform.pos);
    if by.length() > 1e-9 {
        out.push(trf("change-moved", &[&triple(by.to_array())]));
    }
    if old.transform.rot_deg != new.transform.rot_deg {
        out.push(trf("change-turned", &[&triple(new.transform.rot_deg)]));
    }
    if old.color != new.color {
        out.push(trf("change-colour", &[&format!("#{:02x}{:02x}{:02x}", new.color[0], new.color[1], new.color[2])]));
    }
    if old.material != new.material {
        out.push(trf("change-material", &[&new.material.as_deref().and_then(gp_kernel::materials::find).map_or_else(|| tr("material-none"), |m| m.name.clone())]));
    }
    if !gp_kernel::surfaces::same_paint(old, new) {
        out.push(tr(if new.surfaces.len() < old.surfaces.len() { "change-surface-plain" } else { "change-surface" }));
    }
    for (was, is, on, off) in [(old.visible, new.visible, "change-shown", "change-hidden"), (old.locked, new.locked, "change-locked", "change-unlocked"), (old.see_through, new.see_through, "change-see-through", "change-not-see-through")] {
        if was != is {
            out.push(tr(if is { on } else { off }));
        }
    }
    if old.group != new.group {
        out.push(tr("change-group"));
    }
    if old.alike != new.alike {
        out.push(tr(if new.alike.is_some() { "change-linked" } else { "change-unlinked" }));
    }
    if old.parent != new.parent {
        out.push(tr("change-parent"));
    }
    if old.fits != new.fits || old.made != new.made {
        out.push(tr("change-fits"));
    }
}

/// Everything that is different in `new`. `size` says how large a part is,
/// when it has been built.
pub fn between(old: &Document, new: &Document, size: &dyn Fn(Id) -> Option<[f64; 3]>) -> Vec<String> {
    let mut out = Vec::new();
    for v in &new.variables {
        match old.variables.iter().find(|o| o.id == v.id) {
            Some(o) if o.name != v.name => out.push(trf("change-variable-name", &[&o.name, &v.name])),
            Some(o) if o.text == v.text => {}
            _ => out.push(trf("change-variable", &[&v.name, &v.text])),
        }
    }
    out.extend(old.variables.iter().filter(|o| new.variables.iter().all(|v| v.id != o.id)).map(|o| trf("change-variable-gone", &[&o.name])));
    for v in &new.variants {
        match old.variants.iter().find(|o| o.id == v.id) {
            Some(o) if o.name != v.name && o.values == v.values => out.push(trf("change-variant-name", &[&o.name, &v.name])),
            Some(o) if o.values == v.values || new.variables != old.variables => {}
            _ => out.push(trf("change-variant", &[&v.name])),
        }
    }
    out.extend(old.variants.iter().filter(|o| new.variants.iter().all(|v| v.id != o.id)).map(|o| trf("change-variant-gone", &[&o.name])));
    let combined = combined(old, new);
    let told = combined.is_some();
    out.extend(combined);
    let added: Vec<&Part> = new.parts.iter().filter(|p| old.part(p.id).is_none() && !told).collect();
    match &added[..] {
        [] => {}
        [one] => out.push(match size(one.id) {
            Some(s) => trf("change-added-one", &[&one.name, &s.map(number).join(" × ")]),
            None => trf("change-added", &[&one.name]),
        }),
        many => out.push(trf("change-added", &[&names(many.iter().map(|p| p.name.as_str()))])),
    }
    let gone: Vec<&str> = old.parts.iter().filter(|p| new.part(p.id).is_none() && !told).map(|p| p.name.as_str()).collect();
    if !gone.is_empty() {
        out.push(trf("change-removed", &[&names(gone.into_iter())]));
    }
    // What happened to several parts alike is one line.
    let mut happened: Vec<(Vec<String>, Vec<&str>)> = Vec::new();
    for p in &new.parts {
        let Some(before) = old.part(p.id).filter(|b| !b.same_made(p)) else { continue };
        let mut what = Vec::new();
        part(before, p, &mut what);
        match happened.iter_mut().find(|h| h.0 == what) {
            _ if what.is_empty() => {}
            Some(h) => h.1.push(&before.name),
            None => happened.push((what, vec![&before.name])),
        }
    }
    out.extend(happened.into_iter().map(|(what, who)| format!("{}: {}", names(who.into_iter()), what.join("; "))));

    let whose = |doc: &Document, j: &Joint| doc.part(j.part).map_or_else(String::new, |p| p.name.clone());
    for j in &new.joints {
        match old.joints.iter().find(|o| o.id == j.id) {
            None => out.push(trf(if j.kind == JointKind::Hinge { "change-hinge" } else { "change-slider" }, &[&whose(new, j)])),
            Some(o) => {
                let same = Joint { value: j.value, ..o.clone() };
                if same != *j {
                    let limits = if j.limited { trf("change-joint-limits", &[&stands(j, j.min), &stands(j, j.max)]) } else { tr("change-joint-free") };
                    out.push(trf("change-joint", &[&whose(new, j), &limits]));
                }
            }
        }
    }
    let gone: Vec<String> = old.joints.iter().filter(|o| new.joints.iter().all(|j| j.id != o.id)).map(|o| whose(old, o)).collect();
    if !gone.is_empty() {
        out.push(trf("change-joint-gone", &[&names(gone.iter().map(String::as_str))]));
    }
    for (key, was, is, same) in [
        ("change-links", old.links.len(), new.links.len(), old.links == new.links),
        ("change-springs", old.springs.len(), new.springs.len(), old.springs == new.springs),
        ("change-groups", old.groups.len(), new.groups.len(), old.groups == new.groups),
    ] {
        if !same {
            out.push(trf(key, &[&was, &is]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp_kernel::shape::{Fill, Transform};

    fn boxed(doc: &mut Document, name: &str) -> Id {
        let id = doc.add(Shape::Box { size: [40.0, 30.0, 20.0] }, Fill::Solid, Transform::default());
        doc.part_mut(id).unwrap().name = name.into();
        id
    }

    fn said(old: &Document, new: &Document) -> Vec<String> {
        between(old, new, &|_| Some([40.0, 30.0, 20.5]))
    }

    #[test]
    fn every_change_is_said_once_and_alike_changes_together() {
        crate::i18n::set_language("en");
        let empty = Document::default();
        let mut doc = empty.clone();
        let a = boxed(&mut doc, "tray");
        assert_eq!(said(&empty, &doc), ["Added tray, 40 × 30 × 20.5 mm"]);
        let ids: Vec<Id> = (0..5).map(|i| boxed(&mut doc, &format!("foot {i}"))).collect();
        let old = doc.clone();
        assert!(said(&old, &doc).is_empty());
        if let Shape::Box { size } = &mut doc.part_mut(a).unwrap().shape {
            size[2] = 24.5;
        }
        for id in &ids {
            doc.part_mut(*id).unwrap().transform.pos[0] = 12.0;
        }
        assert_eq!(said(&old, &doc), ["tray: Height 20 → 24.5", "5 parts (foot 0, foot 1, foot 2 …): moved by 12, 0, 0 mm"]);
        // The other way round, as after Undo.
        assert_eq!(said(&doc, &old)[0], "tray: Height 24.5 → 20");
        let old = doc.clone();
        doc.add_joint(a, JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]);
        assert_eq!(said(&old, &doc), ["tray: got a hinge"]);
        let turned = { let mut d = doc.clone(); d.joints[0].value = 30.0; d };
        assert!(said(&doc, &turned).is_empty(), "moving a joint does not change the design");
        assert_eq!(said(&doc, &old), ["Joint removed from tray"]);
        doc.remove(&ids);
        assert_eq!(said(&old, &doc)[0], "Removed 5 parts (foot 0, foot 1, foot 2 …)");
    }

    #[test]
    fn combining_is_said_as_what_was_done_and_a_piece_by_its_name() {
        crate::i18n::set_language("en");
        let mut doc = Document::default();
        let (a, b, c) = (boxed(&mut doc, "plate"), boxed(&mut doc, "slot"), boxed(&mut doc, "rib"));
        let old = doc.clone();
        let cut = doc.combine(&[a, b], BoolOp::Subtract).unwrap();
        assert_eq!(said(&old, &doc), ["slot cut out of plate"]);
        let old = doc.clone();
        let id = doc.combine(&[cut, c], BoolOp::Add).unwrap();
        assert_eq!(said(&old, &doc), ["rib joined to plate"]);
        let old = doc.clone();
        let slot = |d: &mut Document, f: &dyn Fn(&mut gp_kernel::shape::Child)| f(pieces::get_mut(&mut d.part_mut(id).unwrap().shape, &[0, 1]).unwrap());
        slot(&mut doc, &|c| c.shape = Shape::Box { size: [40.0, 12.0, 20.0] });
        assert_eq!(said(&old, &doc), ["plate: slot: Depth 30 → 12"]);
        let old = doc.clone();
        slot(&mut doc, &|c| c.transform.pos[0] = 3.0);
        assert_eq!(said(&old, &doc), ["plate: slot: moved by 3, 0, 0 mm"]);
        let old = doc.clone();
        slot(&mut doc, &|c| c.off = true);
        assert_eq!(said(&old, &doc), ["plate: slot: left out"]);
    }

    #[test]
    fn a_painted_surface_is_said() {
        crate::i18n::set_language("en");
        let mut doc = Document::default();
        let a = boxed(&mut doc, "tray");
        let plain = doc.clone();
        let mesh = doc.part(a).unwrap().solid(&gp_kernel::text::NoFonts).unwrap().mesh();
        let (at, down) = ([0.0; 3], [0.0, 0.0, -1.0]);
        assert!(gp_kernel::surfaces::paint(doc.part_mut(a).unwrap(), &mesh, at, down, [255, 0, 0], None));
        assert_eq!(said(&plain, &doc), ["tray: surface painted"]);
        assert_eq!(said(&doc, &plain), ["tray: surface as the part again"]);
    }

    #[test]
    fn numbers_have_no_empty_decimals() {
        assert_eq!([1.0, 2.5, -0.001, 0.126, 1200.0].map(number), ["1", "2.5", "0", "0.13", "1200"]);
    }
}
