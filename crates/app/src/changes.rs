//! What is different between two states of a design, in words: one line
//! for each thing that happened. The terminal shows them after every step,
//! and after Undo and Redo.

use gp_kernel::glam::DVec3;
use gp_kernel::scene::{Document, Id, Joint, JointKind, Part};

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
    format!("{}{}", number((value * 10.0).round() / 10.0), unit(joint))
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

/// What happened to one part.
fn part(old: &Part, new: &Part, out: &mut Vec<String>) {
    if old.name != new.name {
        out.push(trf("change-renamed", &[&new.name]));
    }
    if old.shape != new.shape {
        let before = crate::panels::numbers(&old.shape);
        let after = crate::panels::numbers(&new.shape);
        let sizes: Vec<String> = after
            .iter()
            .filter_map(|(key, now)| before.iter().find(|b| b.0 == *key).filter(|b| (b.1 - now).abs() > 1e-9).map(|b| format!("{} {} → {}", tr(key), number(b.1), number(*now))))
            .collect();
        out.push(if sizes.is_empty() { tr("change-shape") } else { sizes.join(", ") });
    }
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
    for (was, is, on, off) in [(old.visible, new.visible, "change-shown", "change-hidden"), (old.locked, new.locked, "change-locked", "change-unlocked"), (old.see_through, new.see_through, "change-see-through", "change-not-see-through")] {
        if was != is {
            out.push(tr(if is { on } else { off }));
        }
    }
    if old.group != new.group {
        out.push(tr("change-group"));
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
    let added: Vec<&Part> = new.parts.iter().filter(|p| old.part(p.id).is_none()).collect();
    match &added[..] {
        [] => {}
        [one] => out.push(match size(one.id) {
            Some(s) => trf("change-added-one", &[&one.name, &s.map(number).join(" × ")]),
            None => trf("change-added", &[&one.name]),
        }),
        many => out.push(trf("change-added", &[&names(many.iter().map(|p| p.name.as_str()))])),
    }
    let gone: Vec<&str> = old.parts.iter().filter(|p| new.part(p.id).is_none()).map(|p| p.name.as_str()).collect();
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
    use gp_kernel::shape::{Fill, Shape, Transform};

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
    fn numbers_have_no_empty_decimals() {
        assert_eq!([1.0, 2.5, -0.001, 0.126, 1200.0].map(number), ["1", "2.5", "0", "0.13", "1200"]);
    }
}
