//! Taking back one step of the work while what came after it stays.
//!
//! A step is known by the project before and after it. Whatever it changed
//! is set back where the project still has it as the step left it; where
//! later steps have changed the same thing, the step cannot be taken back
//! alone.

use serde_json::{Map, Value};

use crate::scene::{Document, Id};
use crate::KernelError;

/// Why one step cannot be taken back alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Something later has changed the same thing.
    Changed,
    /// Something later needs what the step made.
    Needed,
    /// The project cannot be built without it.
    Unbuilt,
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Why::Changed => "later steps have changed the same thing",
            Why::Needed => "later steps need what this step made",
            Why::Unbuilt => "a part could not be built without this step",
        })
    }
}

/// The number an entry of a list is known by.
fn key(v: &Value) -> Option<u64> {
    v.get("id")?.as_u64()
}

fn keyed(list: &[Value]) -> bool {
    list.iter().all(|v| key(v).is_some())
}

/// `now` without what changed from `before` to `after`. `None` inside says
/// the thing is not there; an error that it was changed again.
fn back(before: Option<&Value>, after: Option<&Value>, now: Option<&Value>) -> std::result::Result<Option<Value>, Why> {
    if before == after || now == before {
        return Ok(now.cloned());
    }
    if now == after {
        return Ok(before.cloned());
    }
    match (before, after, now) {
        (Some(Value::Object(b)), Some(Value::Object(a)), Some(Value::Object(n))) => {
            let mut out = Map::new();
            let mut names: Vec<&String> = n.keys().collect();
            names.extend(b.keys().filter(|k| !n.contains_key(*k)));
            for k in names {
                if let Some(v) = back(b.get(k), a.get(k), n.get(k))? {
                    out.insert(k.clone(), v);
                }
            }
            Ok(Some(Value::Object(out)))
        }
        (Some(Value::Array(b)), Some(Value::Array(a)), Some(Value::Array(n))) => {
            if keyed(b) && keyed(a) && keyed(n) {
                let find = |list: &[Value], k: u64| list.iter().find(|v| key(v) == Some(k)).cloned();
                // What the step made and a later one used up or deleted.
                if a.iter().filter_map(key).any(|k| find(b, k).is_none() && find(n, k).is_none()) {
                    return Err(Why::Changed);
                }
                let mut out = Vec::new();
                for v in n {
                    let k = key(v).unwrap_or_default();
                    out.extend(back(find(b, k).as_ref(), find(a, k).as_ref(), Some(v))?);
                }
                // What the step took away comes back where it was.
                for (i, v) in b.iter().enumerate() {
                    let k = key(v).unwrap_or_default();
                    if find(n, k).is_some() {
                        continue;
                    }
                    let Some(v) = back(Some(v), find(a, k).as_ref(), None)? else { continue };
                    let before_it = b[..i].iter().rev().find_map(|p| out.iter().position(|o| key(o) == key(p)));
                    out.insert(before_it.map_or(0, |p| p + 1), v);
                }
                return Ok(Some(Value::Array(out)));
            }
            if b.len() == a.len() && a.len() == n.len() {
                let all = (0..n.len()).map(|i| back(Some(&b[i]), Some(&a[i]), Some(&n[i])).map(|v| v.unwrap_or(Value::Null))).collect::<std::result::Result<Vec<_>, _>>()?;
                return Ok(Some(Value::Array(all)));
            }
            Err(Why::Changed)
        }
        _ => Err(Why::Changed),
    }
}

/// The project as it is now, without what one step did.
pub fn without(before: &Document, after: &Document, now: &Document, fonts: &dyn crate::text::FontProvider) -> std::result::Result<Document, Why> {
    let plain = |d: &Document| serde_json::to_value(d).map_err(|_| Why::Unbuilt);
    let (mut b, mut a, n) = (plain(before)?, plain(after)?, plain(now)?);
    // Numbers given out stay given out, and where the joints stand is no
    // step.
    for v in [&mut b, &mut a] {
        v["next_id"] = n["next_id"].clone();
        for j in v["joints"].as_array_mut().into_iter().flatten() {
            let id = key(j);
            if let Some(stands) = n["joints"].as_array().and_then(|l| l.iter().find(|x| key(x) == id)).and_then(|x| x.get("value")) {
                j["value"] = stands.clone();
            }
        }
    }
    let merged = back(Some(&b), Some(&a), Some(&n))?.ok_or(Why::Unbuilt)?;
    let mut out: Document = serde_json::from_value(merged).map_err(|_| Why::Unbuilt)?;
    // A size cannot follow what is no longer there, nor a variable another.
    let values = out.values();
    if out.variables.iter().any(|v| values.get(&v.name).is_none()) || out.followers().iter().any(|u| values.value(&u.text, u.field.is_length()).is_err()) || out.recipe_followers().iter().any(|(_, f)| values.value(&f.text, true).or(values.value(&f.text, false)).is_err()) {
        return Err(Why::Needed);
    }
    out.settle();
    // Nothing may be left that hangs on what is gone.
    let there = |id: Id| out.part(id).is_some();
    let joint = |id: Id| out.joints.iter().any(|j| j.id == id);
    let whole = out.parts.iter().all(|p| p.parent.is_none_or(there) && p.group.is_none_or(|g| out.groups.iter().any(|x| x.id == g)) && p.belt.iter().all(|b| b.wheels.iter().all(|w| there(w.part))))
        && out.joints.iter().all(|j| there(j.part))
        && out.links.iter().all(|l| joint(l.driver) && joint(l.driven));
    out.tidy_recipes();
    let mut tidy = out.clone();
    tidy.tidy_springs();
    if !whole || tidy.springs != out.springs {
        return Err(Why::Needed);
    }
    for p in &out.parts {
        if now.part(p.id).is_none_or(|q| q.shape != p.shape || q.fill != p.fill || q.form != p.form) {
            crate::guarded(|| p.solid(fonts)).map_err(|_| Why::Unbuilt)?;
        }
    }
    Ok(out)
}

impl From<Why> for KernelError {
    fn from(w: Why) -> Self {
        KernelError::InvalidDimension(w.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::BoolOp;
    use crate::Result;
    use crate::shape::{Fill, Shape, Transform};

    fn cube(d: &mut Document, x: f64) -> Id {
        d.add(Shape::Box { size: [10.0; 3] }, Fill::Solid, Transform::at([x, 0.0, 0.0]))
    }

    fn fonts() -> impl crate::text::FontProvider {
        crate::text::NoFonts
    }

    #[test]
    fn one_step_goes_and_the_later_ones_stay() -> Result<()> {
        let mut states = vec![Document::default()];
        let mut d = Document::default();
        let a = cube(&mut d, 0.0);
        states.push(d.clone());
        let b = cube(&mut d, 30.0);
        states.push(d.clone());
        d.part_mut(a).unwrap().transform.pos = [5.0, 0.0, 0.0];
        states.push(d.clone());
        if let Shape::Box { size } = &mut d.part_mut(a).unwrap().shape {
            size[2] = 40.0;
        }
        states.push(d.clone());
        d.part_mut(a).unwrap().transform.pos[1] = 7.0;
        states.push(d.clone());
        let undo = |i: usize| without(&states[i], &states[i + 1], &d, &fonts());
        // The move along X, not the later one along Y, nor the height.
        let out = undo(2)?;
        assert_eq!(out.part(a).unwrap().transform.pos, [0.0, 7.0, 0.0]);
        assert_eq!(out.part(a).unwrap().shape, d.part(a).unwrap().shape);
        // The second cube was never touched again, the first was.
        assert_eq!(undo(1)?.parts.len(), 1);
        assert_eq!(undo(0).unwrap_err(), Why::Changed);
        assert!(undo(1)?.part(b).is_none());
        // One step after another: everything but the first.
        assert_eq!(out.next_id, d.next_id);
        Ok(())
    }

    #[test]
    fn what_was_deleted_comes_back_in_its_place() {
        let mut d = Document::default();
        let ids: Vec<Id> = (0..3).map(|i| cube(&mut d, 20.0 * f64::from(i))).collect();
        let joint = d.add_joint(ids[1], crate::scene::JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]);
        let before = d.clone();
        d.remove(&[ids[1]]);
        let after = d.clone();
        d.part_mut(ids[2]).unwrap().name = "last".into();
        let out = without(&before, &after, &d, &fonts()).unwrap();
        assert_eq!(out.parts.iter().map(|p| p.id).collect::<Vec<_>>(), ids);
        assert!(out.joints.iter().any(|j| j.id == joint) && out.part(ids[2]).unwrap().name == "last");
    }

    #[test]
    fn what_later_steps_need_cannot_go() {
        let mut d = Document::default();
        let a = cube(&mut d, 0.0);
        let before = d.clone();
        let b = cube(&mut d, 5.0);
        let after = d.clone();
        let mut hung = d.clone();
        hung.part_mut(a).unwrap().parent = Some(b);
        assert_eq!(without(&before, &after, &hung, &fonts()).unwrap_err(), Why::Needed);
        let mut joined = d.clone();
        joined.combine(&[a, b], BoolOp::Add).unwrap();
        // Joining took it away: it was changed again.
        assert_eq!(without(&before, &after, &joined, &fonts()).unwrap_err(), Why::Changed);
        // A joint that has turned since is no change.
        let mut j = d.clone();
        j.add_joint(a, crate::scene::JointKind::Hinge, [0.0; 3], [0.0, 0.0, 1.0]);
        let with = j.clone();
        j.joints[0].value = 30.0;
        assert!(without(&d, &with, &j, &fonts()).unwrap().joints.is_empty());
    }
}
