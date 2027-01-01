//! The part of the command API for single surfaces with a filament of their
//! own.

use glam::{DMat4, DVec3};
use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, parse_color, r3, round, schema};
use crate::export::Format;
use crate::fea;
use crate::mesh::TriMesh;
use crate::scene::{Id, Part};
use crate::shape::Shape;
use crate::{Result, materials, surfaces};

/// A point may be this far from the surface it is meant for, mm, or this
/// part of the size of the whole: a round one is made of flats.
const NEAR: f64 = 0.1;
const NEAR_SHARE: f64 = 0.005;
/// What looks this way or nearly so: the cosine of 20 degrees.
const THIS_WAY: f64 = 0.94;

const POINT: Field = ("point", "vec3", "A point on the surface, [x, y, z] in mm, where the part stands now.", false);
const SIDE: Field = ("side", "string", "Instead of `point`: the outermost surface on this side of the part as it stands now: top, bottom, left, right, front or back.", false);
const NORMAL: Field = ("normal", "vec3", "With `point`: the way the surface looks, outward. Needed where two surfaces meet.", false);

pub(super) fn tools() -> Vec<ToolSpec> {
    let id = ("id", "integer", "Part id.", true);
    vec![
        ToolSpec {
            name: "paint_surface",
            description: "Give one surface of a part a filament of its own: another colour, another material, or both. A surface is everything around a point up to the edges that are drawn. 3MF files and slicer projects keep it, so that a printer with several filaments prints it; GLB and Blender show it. It stays on the part when that is moved, copied or gets another size. What was painted there before is replaced; what is left out of colour and material stays as it was, and is else that of the part.",
            input_schema: schema(&[
                id, POINT, SIDE, NORMAL,
                ("color", "string", "Colour of the filament as #rrggbb.", false),
                ("material", "string", "Material id from list_materials, for example petg. An empty text: that of the part.", false),
            ]),
            read_only: false,
        },
        ToolSpec {
            name: "clear_surfaces",
            description: "Take the filament of its own off a surface, so that it is printed like its part again. Without a place, off all surfaces of the part.",
            input_schema: schema(&[id, POINT, SIDE, NORMAL, ("gone", "boolean", "Only forget painted surfaces that the part no longer has. Default false.", false)]),
            read_only: false,
        },
    ]
}

pub(super) fn choices(tool: &str, field: &str) -> &'static str {
    match (tool, field) {
        ("paint_surface" | "clear_surfaces", "side") => "top bottom left right front back",
        _ => "",
    }
}

/// Where a surface is: a point on it and its normal, in the part's own axes.
type Place = ([f64; 3], [f64; 3]);

/// The outermost surface that looks this way.
fn on_side(mesh: &TriMesh, way: DVec3) -> Option<Place> {
    let mut best: Option<(f64, f64, Place)> = None;
    for t in &mesh.tris {
        let (n, [a, b, c]) = (mesh.face_normal(*t), t.map(|i| mesh.p(i)));
        if n.dot(way) < THIS_WAY {
            continue;
        }
        let (at, size) = ((a + b + c) / 3.0, (b - a).cross(c - a).length());
        let far = at.dot(way);
        // Of those equally far out the largest triangle: it is the surest.
        if best.is_none_or(|x| far > x.0 + 1e-3 || far > x.0 - 1e-3 && size > x.1) {
            best = Some((far, size, (at.to_array(), n.to_array())));
        }
    }
    best.map(|b| b.2)
}

/// The surface at a point, or why it is not known.
fn at_point(mesh: &TriMesh, point: DVec3, normal: Option<DVec3>) -> Result<Place> {
    let far: Vec<(f64, usize)> = mesh.tris.iter().enumerate().filter(|(_, t)| mesh.face_normal(**t) != DVec3::ZERO && normal.is_none_or(|n| n.dot(mesh.face_normal(**t)) >= THIS_WAY)).map(|(i, t)| (fea::distance(point, t.map(|v| mesh.p(v))), i)).collect();
    let Some(&(least, first)) = far.iter().min_by(|a, b| a.0.total_cmp(&b.0)) else {
        return Err(bad("the part has no surface that looks this way"));
    };
    let (lo, hi) = mesh.positions.iter().map(|p| DVec3::from_array(*p)).fold((DVec3::MAX, DVec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
    if least > NEAR.max(NEAR_SHARE * (hi - lo).length()) {
        return Err(bad(format!("no surface of the part is at this point: the nearest one is {} mm away", round(least))));
    }
    if normal.is_none() {
        let face = fea::face_of(mesh, first);
        if far.iter().any(|(d, i)| *d < least + 1e-6 && !face.contains(i)) {
            return Err(bad("two surfaces meet at this point: say with `normal` which way the one you mean looks"));
        }
    }
    let t = mesh.tris[first];
    let n = mesh.face_normal(t);
    // Onto the triangle itself, from wherever beside it the point was.
    let flat = point - n * (point - mesh.p(t[0])).dot(n);
    let corners = t.map(|v| mesh.p(v));
    let at = if fea::distance(flat, corners) < 1e-3 { flat } else { (corners[0] + corners[1] + corners[2]) / 3.0 };
    Ok((at.to_array(), n.to_array()))
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

impl Session {
    pub(super) fn dispatch_surfaces(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "paint_surface" => self.paint_surface(args),
            "clear_surfaces" => self.clear_surfaces(args),
            _ => return None,
        })
    }

    /// The surface that a call names, or none when it names none.
    fn surface_place(&self, part: &Part, mesh: &TriMesh, args: &Value) -> Result<Option<Place>> {
        let back = self.doc.pose(part).inverse();
        let normal = arg::<[f64; 3]>(args, "normal")?.map(|n| DVec3::from_array(n).try_normalize().ok_or_else(|| bad("`normal` has no length"))).transpose()?;
        let (point, side) = (arg::<[f64; 3]>(args, "point")?, arg::<String>(args, "side")?.filter(|s| !s.trim().is_empty()));
        if normal.is_some() && point.is_none() {
            return Err(bad("`normal` goes with `point`"));
        }
        Ok(match (point, side) {
            (Some(_), Some(_)) => return Err(bad("give `point` or `side`, not both")),
            (None, None) => None,
            (Some(p), None) => Some(at_point(mesh, back.transform_point3(p.into()), normal.map(|n| back.transform_vector3(n)))?),
            (None, Some(side)) => {
                let way = match side.trim() {
                    "top" => DVec3::Z,
                    "bottom" => DVec3::NEG_Z,
                    "right" => DVec3::X,
                    "left" => DVec3::NEG_X,
                    "back" => DVec3::Y,
                    "front" => DVec3::NEG_Y,
                    other => return Err(bad(format!("`{other}` is not a side; use top, bottom, left, right, front or back"))),
                };
                Some(on_side(mesh, back.transform_vector3(way)).ok_or_else(|| bad("no surface of the part looks to this side: give a `point` on it"))?)
            }
        })
    }

    fn paint_surface(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "id")?;
        let part = self.part(id)?;
        if part.shape.is_line() {
            return Err(bad("this path is only a line: give it a shape first"));
        }
        if matches!(part.shape, Shape::Device(_)) || !part.shape.is_printed() {
            return Err(bad("this is a bought part: its surfaces cannot be painted"));
        }
        let color = arg::<String>(args, "color")?.filter(|c| !c.trim().is_empty()).map(|c| parse_color(c.trim())).transpose()?;
        let material = match arg::<String>(args, "material")? {
            Some(m) if m.trim().is_empty() => Some(None),
            Some(m) => Some(Some(materials::require(m.trim())?.id.clone())),
            None => None,
        };
        if color.is_none() && material.is_none() {
            return Err(bad("give a `color`, a `material`, or both"));
        }
        let mesh = self.solid(part)?.mesh();
        let (at, normal) = self.surface_place(part, &mesh, args)?.ok_or_else(|| bad("say which surface: give a `point` on it, or a `side`"))?;
        let was = surfaces::under(part, &mesh, at, normal).map(|i| &part.surfaces[i]);
        let color = color.or(was.map(|s| s.color)).unwrap_or(part.color);
        let material = material.unwrap_or_else(|| was.and_then(|s| s.material.clone()));
        let part = self.doc.part_mut(id).ok_or_else(|| bad("there is no such part"))?;
        if !surfaces::paint(part, &mesh, at, normal, color, material.as_deref()) {
            return Err(bad("no surface of the part looks to this side: give a `point` on it"));
        }
        let part = self.part(id)?;
        let told = self.told_surfaces(part, &mesh);
        let i = surfaces::under(part, &mesh, at, normal).unwrap_or(0);
        let mut out = json!({"id": id, "surface": told[i], "painted_surfaces": told.len()});
        if told.iter().any(|s| s["gone"] == true) {
            out["note"] = json!("Some painted surfaces are no longer on the part: clear_surfaces with `gone` forgets them.");
        }
        Ok(out)
    }

    fn clear_surfaces(&mut self, args: &Value) -> Result<Value> {
        let id: Id = need(args, "id")?;
        let gone = arg::<bool>(args, "gone")?.unwrap_or(false);
        let part = self.part(id)?;
        if part.surfaces.is_empty() {
            return Err(bad("no surface of this part is painted"));
        }
        let place = |s: &Self| -> Result<_> {
            let mesh = s.solid(part)?.mesh();
            Ok((s.surface_place(part, &mesh, args)?, mesh))
        };
        let named = ["point", "side", "normal"].iter().any(|k| args.get(*k).is_some_and(|v| !v.is_null() && v != ""));
        let asked = if named || gone { Some(place(self)?) } else { None };
        if named && gone {
            return Err(bad("`gone` is for the whole part: leave the place out"));
        }
        let part = self.doc.part_mut(id).ok_or_else(|| bad("there is no such part"))?;
        let before = part.surfaces.len();
        match asked {
            Some((Some((at, normal)), mesh)) => {
                if !surfaces::unpaint(part, &mesh, at, normal) {
                    return Err(bad("this surface is not painted"));
                }
            }
            Some((None, mesh)) => {
                surfaces::forget_gone(part, &mesh);
            }
            None => part.surfaces.clear(),
        }
        Ok(json!({"id": id, "cleared": before - part.surfaces.len(), "painted_surfaces": part.surfaces.len()}))
    }

    /// The painted surfaces of a part, where they are now.
    pub(super) fn told_surfaces(&self, part: &Part, mesh: &TriMesh) -> Vec<Value> {
        let pose = self.doc.pose(part);
        surfaces::found(part, mesh).into_iter().zip(&part.surfaces).map(|(tris, s)| {
            let mut v = json!({"color": hex(s.color), "material": s.material.as_ref().or(part.material.as_ref())});
            let Some(tris) = tris else {
                v["gone"] = json!(true);
                return v;
            };
            let t = |i: usize| mesh.tris[i].map(|v| mesh.p(v));
            let area: f64 = tris.iter().map(|i| t(*i)).map(|[a, b, c]| (b - a).cross(c - a).length() / 2.0).sum();
            let [a, b, c] = t(tris[0]);
            v["point"] = json!(r3(pose.transform_point3((a + b + c) / 3.0).to_array()));
            v["normal"] = json!(r3(pose.transform_vector3(mesh.face_normal(mesh.tris[tris[0]])).to_array()));
            v["triangles"] = json!(tris.len());
            v["area_mm2"] = json!(round(area));
            v
        }).collect()
    }

    /// What of the painted surfaces does not reach a file, in words.
    pub(super) fn paint_lost(&self, ids: &[Id], format: Format) -> Option<String> {
        let painted: Vec<&Part> = ids.iter().filter_map(|id| self.doc.part(*id)).filter(|p| !p.surfaces.is_empty()).collect();
        if painted.is_empty() {
            return None;
        }
        if !format.keeps_paint() {
            return Some(format!("Painted surfaces are left out: {} files have no place for them. 3MF and GLB keep them.", format.extension().to_uppercase()));
        }
        let gone: usize = painted.iter().filter_map(|p| Some(surfaces::gone(p, &self.solid(p).ok()?.mesh()))).sum();
        (gone > 0).then(|| format!("{gone} painted surface(s) are no longer on their part and were left out: clear_surfaces with `gone` forgets them."))
    }
}

/// A mirror through a point, square to a direction.
pub(super) fn mirror(point: DVec3, normal: DVec3) -> DMat4 {
    let n = normal.normalize_or(DVec3::X);
    let turned = glam::DMat3::from_cols_array(&std::array::from_fn(|i| f64::from(u8::from(i % 3 == i / 3)) - 2.0 * n[i / 3] * n[i % 3]));
    DMat4::from_translation(point) * DMat4::from_mat3(turned) * DMat4::from_translation(-point)
}
