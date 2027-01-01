//! Single surfaces of a part with a filament of their own: another colour,
//! another material, or both.
//!
//! What is kept is a point on the surface and the way it looks, in the
//! part's own axes, and the box around the part at that time. The triangles
//! are found anew whenever they are needed, so a surface stays painted when
//! the part gets another size. One that is not there any more is said to be
//! gone: nothing else is painted in its place.

use std::sync::Arc;

use glam::{DMat4, DVec3};
use serde::{Deserialize, Serialize};

use crate::export::{Finish, Paint};
use crate::fea::{self, Faces};
use crate::materials;
use crate::mesh::TriMesh;
use crate::scene::{Document, Part};
use crate::shape::{Child, Shape, build};
use crate::text::FontProvider;

/// A surface with a filament of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Surface {
    /// A point on it, before the part is put in its place.
    pub at: [f64; 3],
    /// The way it looks there, outward.
    pub normal: [f64; 3],
    /// The box around the part when it was painted.
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    pub color: [u8; 3],
    /// Id of its material; without one it is that of the part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
}

/// A surface may look this far another way and still be the same one: the
/// cosine of 20 degrees.
const SAME_WAY: f64 = 0.939_692_6;
/// A point this near to a surface is on it, mm.
const ON_IT: f64 = 0.01;
/// The same for a curved surface, whose flats lie elsewhere after a change:
/// a part of the size of the whole.
const ON_CURVE: f64 = 0.005;
/// So many triangles of a face are asked whether they were painted before.
const ASKED: usize = 8;
/// And so many questions are asked in all.
const QUESTIONS: usize = 50_000_000;

/// A mesh with its faces and the box around it.
struct Ground<'a> {
    faces: Faces<'a>,
    lo: DVec3,
    hi: DVec3,
}

impl<'a> Ground<'a> {
    fn new(mesh: &'a TriMesh) -> Self {
        let (lo, hi) = mesh.positions.iter().map(|p| DVec3::from_array(*p)).fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        Self { faces: Faces::new(mesh), lo, hi }
    }

    /// The triangle that this point lies on and that looks this way.
    fn on(&self, at: DVec3, normal: DVec3) -> Option<usize> {
        self.faces.nearest(at, normal, SAME_WAY, ON_IT).map(|n| n.0)
    }

    /// The filament of `s` on the surface at this point.
    fn surface(&self, s: &Surface, tri: usize, at: DVec3) -> Surface {
        Surface { at: at.to_array(), normal: self.faces.normals[tri].to_array(), lo: self.lo.to_array(), hi: self.hi.to_array(), ..s.clone() }
    }
}

impl Surface {
    /// A triangle of the surface on the part as it is now, and the point on
    /// it that stands for it.
    fn find(&self, now: &Ground) -> Option<(usize, DVec3)> {
        let (at, normal) = (DVec3::from_array(self.at), DVec3::from_array(self.normal));
        if let Some(tri) = now.on(at, normal) {
            return Some((tri, at));
        }
        let (lo, hi) = (DVec3::from_array(self.lo), DVec3::from_array(self.hi));
        // A part that has grown carries its surfaces along: those outside
        // at the same share of it, those of a wall as far from its side.
        let share = now.lo + (at - lo) / (hi - lo).max(DVec3::splat(1e-9)) * (now.hi - now.lo);
        let beside = DVec3::select((at - lo).cmple(hi - at), now.lo + (at - lo), now.hi - (hi - at));
        if let Some(found) = [share, beside].into_iter().find_map(|p| Some((now.on(p, normal)?, p))) {
            return Some(found);
        }
        let (tri, _) = now.faces.nearest(share, normal, SAME_WAY, ON_CURVE * (now.hi - now.lo).length())?;
        // Near a flat surface is not on it: that is another one.
        let one = now.faces.normals[tri];
        let curved = now.faces.of(tri).iter().any(|i| now.faces.normals[*i] != DVec3::ZERO && now.faces.normals[*i].dot(one) < 1.0 - 1e-6);
        let t = now.faces.mesh.tris[tri].map(|v| now.faces.mesh.p(v));
        curved.then(|| (tri, (t[0] + t[1] + t[2]) / 3.0))
    }

    /// The same on a part whose own axes lie otherwise: `map` turns places
    /// of the old ones into places of the new ones.
    pub(crate) fn mapped(&self, map: &DMat4) -> Surface {
        let (lo, hi) = (DVec3::from_array(self.lo), DVec3::from_array(self.hi));
        let corners = (0..8).map(|i| map.transform_point3(DVec3::select(glam::BVec3::new(i & 1 == 0, i & 2 == 0, i & 4 == 0), lo, hi)));
        let (lo, hi) = corners.fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
        Surface {
            at: map.transform_point3(self.at.into()).to_array(),
            normal: map.transform_vector3(self.normal.into()).normalize_or_zero().to_array(),
            lo: lo.to_array(),
            hi: hi.to_array(),
            ..self.clone()
        }
    }

    fn finish(&self, part: &Part) -> Finish {
        Finish::new(self.color, materials::name_of(self.material.as_ref().or(part.material.as_ref())).as_deref())
    }
}

/// The triangles of each painted surface, in the order they were painted;
/// `None` for one that the part no longer has. `mesh` is the part in its own
/// axes, as in all of these.
pub fn found(part: &Part, mesh: &TriMesh) -> Vec<Option<Vec<usize>>> {
    if part.surfaces.is_empty() {
        return Vec::new();
    }
    let now = Ground::new(mesh);
    part.surfaces.iter().map(|s| s.find(&now).map(|f| now.faces.of(f.0))).collect()
}

/// The same, by one triangle of each and a point on it.
pub(crate) fn marks(part: &Part, mesh: &TriMesh) -> Vec<Option<(usize, DVec3)>> {
    if part.surfaces.is_empty() {
        return Vec::new();
    }
    let now = Ground::new(mesh);
    part.surfaces.iter().map(|s| s.find(&now)).collect()
}

/// How many painted surfaces the part no longer has.
pub fn gone(part: &Part, mesh: &TriMesh) -> usize {
    found(part, mesh).iter().filter(|f| f.is_none()).count()
}

/// Forget the painted surfaces that the part no longer has. Says how many
/// they were.
pub fn forget_gone(part: &mut Part, mesh: &TriMesh) -> usize {
    let there = found(part, mesh);
    let before = part.surfaces.len();
    let mut i = 0;
    part.surfaces.retain(|_| {
        i += 1;
        there[i - 1].is_some()
    });
    before - part.surfaces.len()
}

/// Which of the painted surfaces is at a point, by its place in the list:
/// the one painted last, if there are several.
pub fn under(part: &Part, mesh: &TriMesh, at: [f64; 3], normal: [f64; 3]) -> Option<usize> {
    if part.surfaces.is_empty() {
        return None;
    }
    let now = Ground::new(mesh);
    on_face(part, &now, &now.faces.of(now.on(at.into(), normal.into())?)).pop()
}

/// The painted surfaces that are this face.
fn on_face(part: &Part, now: &Ground, face: &[usize]) -> Vec<usize> {
    let mut inside = vec![false; now.faces.mesh.tris.len()];
    face.iter().for_each(|i| inside[*i] = true);
    (0..part.surfaces.len()).filter(|i| part.surfaces[*i].find(now).is_some_and(|f| inside[f.0])).collect()
}

/// Give the surface at a point a filament of its own, in place of what was
/// painted there before. Without a material it has that of the part. False
/// when the part has no surface there that looks this way.
pub fn paint(part: &mut Part, mesh: &TriMesh, at: [f64; 3], normal: [f64; 3], color: [u8; 3], material: Option<&str>) -> bool {
    let now = Ground::new(mesh);
    let Some(tri) = now.on(at.into(), normal.into()) else { return false };
    let mut before = on_face(part, &now, &now.faces.of(tri));
    // Painted the same again: nothing has changed.
    if let [one] = before[..] && part.surfaces[one].color == color && part.surfaces[one].material.as_deref() == material {
        return true;
    }
    while let Some(i) = before.pop() {
        part.surfaces.remove(i);
    }
    let plain = Surface { at, normal, lo: at, hi: at, color, material: material.map(str::to_string) };
    part.surfaces.push(now.surface(&plain, tri, at.into()));
    true
}

/// Let the surface at a point be as the part again. False when nothing is
/// painted there.
pub fn unpaint(part: &mut Part, mesh: &TriMesh, at: [f64; 3], normal: [f64; 3]) -> bool {
    let now = Ground::new(mesh);
    let Some(tri) = now.on(at.into(), normal.into()) else { return false };
    let mut before = on_face(part, &now, &now.faces.of(tri));
    let any = !before.is_empty();
    while let Some(i) = before.pop() {
        part.surfaces.remove(i);
    }
    any
}

/// The filaments of a part: first its own, then each other one that is on a
/// surface. Two surfaces of one filament have one entry.
pub fn finishes(part: &Part) -> Vec<Finish> {
    let mut all = vec![Finish { painted: None, ..part.finish() }];
    for s in &part.surfaces {
        let finish = s.finish(part);
        if !all.contains(&finish) {
            all.push(finish);
        }
    }
    all
}

/// For each triangle which of the [`finishes`] it has. Nothing when no
/// surface is painted, or none is left. What was painted later lies on top.
pub fn per_triangle(part: &Part, mesh: &TriMesh) -> Option<Vec<usize>> {
    let all = finishes(part);
    let mut of = vec![0; mesh.tris.len()];
    let mut any = false;
    for (s, tris) in part.surfaces.iter().zip(found(part, mesh)) {
        let (Some(tris), Some(n)) = (tris, all.iter().position(|f| *f == s.finish(part))) else { continue };
        any = true;
        tris.into_iter().for_each(|t| of[t] = n);
    }
    any.then_some(of)
}

impl Part {
    /// How the part is printed, with what is painted on `mesh`. That is the
    /// part as it is written to a file, standing at `pose`.
    pub fn finish_on(&self, mesh: &TriMesh, pose: &DMat4) -> Finish {
        let plain = self.finish();
        if self.surfaces.is_empty() {
            return plain;
        }
        let back = pose.inverse();
        let own = TriMesh { positions: mesh.positions.iter().map(|p| back.transform_point3((*p).into()).to_array()).collect(), tris: mesh.tris.clone() };
        let painted = per_triangle(self, &own).map(|of| Arc::new(Paint { with: finishes(self).split_off(1), of }));
        Finish { painted, ..plain }
    }
}

/// The faces of `new` that are, or are a piece of, the painted one on `old`.
/// For each a triangle and a point on it.
fn kept(s: &Surface, old: &Ground, new: &Ground, asked: &[Vec<usize>], map: &DMat4) -> Vec<(usize, DVec3)> {
    let Some((first, _)) = s.find(old) else { return Vec::new() };
    let was: Vec<(DVec3, [DVec3; 3])> = old.faces.of(first).into_iter().filter(|i| old.faces.normals[*i] != DVec3::ZERO).map(|i| {
        let t = old.faces.mesh.tris[i].map(|v| map.transform_point3(old.faces.mesh.p(v)));
        (map.transform_vector3(old.faces.normals[i]).normalize_or_zero(), t)
    }).collect();
    let (lo, hi) = was.iter().flat_map(|w| w.1).fold((DVec3::MAX, DVec3::MIN), |(a, b), p| (a.min(p), b.max(p)));
    let (lo, hi) = (lo - ON_IT, hi + ON_IT);
    let mut left = QUESTIONS / was.len().max(1);
    let mut out = Vec::new();
    for tris in asked {
        for tri in tris {
            let t = new.faces.mesh.tris[*tri].map(|v| new.faces.mesh.p(v));
            let (at, normal) = ((t[0] + t[1] + t[2]) / 3.0, new.faces.normals[*tri]);
            if at.cmplt(lo).any() || at.cmpgt(hi).any() {
                continue;
            }
            if left == 0 {
                return out;
            }
            left -= 1;
            if was.iter().any(|(n, t)| n.dot(normal) >= SAME_WAY && (at - t[0]).dot(*n).abs() <= ON_IT && fea::distance(at, *t) <= ON_IT) {
                out.push((*tri, at));
                break;
            }
        }
    }
    out
}

/// The faces of a mesh, the largest first, each with its largest triangles.
fn to_ask(now: &Ground) -> Vec<Vec<usize>> {
    let area = |i: usize| {
        let [a, b, c] = now.faces.mesh.tris[i].map(|v| now.faces.mesh.p(v));
        (b - a).cross(c - a).length()
    };
    let mut all: Vec<(f64, Vec<usize>)> = now.faces.all().into_iter().map(|mut face| {
        let whole: f64 = face.iter().map(|i| area(*i)).sum();
        face.retain(|i| now.faces.normals[*i] != DVec3::ZERO);
        face.sort_by(|a, b| area(*b).total_cmp(&area(*a)));
        face.truncate(ASKED);
        (whole, face)
    }).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().map(|a| a.1).collect()
}

/// What is painted on a part, for a piece of it or a part made from it:
/// those surfaces that are still there, each piece of one for itself. `map`
/// turns places on `from` into places on `to`.
pub fn carry_over(surfaces: &[Surface], from: &TriMesh, to: &TriMesh, map: &DMat4) -> Vec<Surface> {
    if surfaces.is_empty() {
        return Vec::new();
    }
    let (old, new) = (Ground::new(from), Ground::new(to));
    let asked = to_ask(&new);
    surfaces.iter().flat_map(|s| kept(s, &old, &new, &asked, map).into_iter().map(|(tri, at)| new.surface(s, tri, at)).collect::<Vec<_>>()).collect()
}

/// What is painted on a whole that is taken apart: for each of its pieces
/// what is on that one, in its own axes, and what is on none of them.
pub(crate) fn taken_apart(surfaces: &[Surface], pieces: &[Child]) -> (Vec<Vec<Surface>>, Vec<Surface>) {
    let (mut out, mut rest) = (vec![Vec::new(); pieces.len()], Vec::new());
    if surfaces.is_empty() {
        return (out, rest);
    }
    let meshes: Vec<Option<TriMesh>> = pieces.iter().map(|c| build(&c.shape, &c.fill, &crate::text::NoFonts).ok().map(|s| s.mesh())).collect();
    let grounds: Vec<Option<Ground>> = meshes.iter().map(|m| m.as_ref().map(Ground::new)).collect();
    for s in surfaces {
        let on = grounds.iter().zip(pieces).enumerate().find_map(|(i, (ground, c))| {
            let (ground, own) = (ground.as_ref()?, s.mapped(&c.transform.matrix().inverse()));
            let at = own.at.into();
            Some((i, ground.surface(&own, ground.on(at, own.normal.into())?, at)))
        });
        match on {
            Some((i, own)) => out[i].push(own),
            None => rest.push(s.clone()),
        }
    }
    (out, rest)
}

/// After a change from `before`: what is painted is held to the parts as
/// they are now. A surface that was cut in pieces stays painted on each, and
/// one that lost the point it was known by gets another.
pub fn settle(before: &Document, doc: &mut Document, fonts: &dyn FontProvider) {
    let joined = before.parts.iter().any(|p| doc.part(p.id).is_none());
    for part in doc.parts.iter_mut().filter(|p| !p.surfaces.is_empty()) {
        let old = match (before.part(part.id), &part.shape) {
            (Some(old), _) if old.shape == part.shape && old.fill == part.fill && old.form == part.form => continue,
            (Some(old), _) => old.solid(fonts),
            // Several have become one: it was painted on the first of them.
            (None, Shape::Group { children, .. }) if joined && part.form.is_plain() && !children.is_empty() => {
                build(&children[0].shape, &children[0].fill, fonts).map(|s| s.transformed(&children[0].transform.matrix()))
            }
            _ => continue,
        };
        let (Ok(old), Ok(new)) = (old, part.solid(fonts)) else { continue };
        let (old, new) = (old.mesh(), new.mesh());
        let (old, new) = (Ground::new(&old), Ground::new(&new));
        let asked = to_ask(&new);
        let mut all = Vec::new();
        for s in &part.surfaces {
            let here = s.find(&new);
            let mut is = vec![false; new.faces.mesh.tris.len()];
            let mut hits: Vec<(usize, DVec3)> = Vec::new();
            for (tri, at) in here.into_iter().chain(kept(s, &old, &new, &asked, &DMat4::IDENTITY)) {
                if !is[tri] {
                    new.faces.of(tri).into_iter().for_each(|i| is[i] = true);
                    hits.push((tri, at));
                }
            }
            if hits.is_empty() {
                all.push(s.clone());
            }
            all.extend(hits.into_iter().map(|(tri, at)| new.surface(s, tri, at)));
        }
        part.surfaces = all;
    }
}

/// Whether nothing was painted from one to the other. What a change of the
/// shape does to painted surfaces is not painting.
pub fn same_paint(a: &Part, b: &Part) -> bool {
    if a.shape == b.shape && a.fill == b.fill && a.form == b.form {
        return a.surfaces == b.surfaces;
    }
    let of = |p: &Part| p.surfaces.iter().map(|s| (s.color, s.material.clone())).collect::<std::collections::BTreeSet<_>>();
    of(a) == of(b)
}
