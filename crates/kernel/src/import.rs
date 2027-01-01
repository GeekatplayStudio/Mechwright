//! Reading models made elsewhere: meshes (STL, OBJ, 3MF) and, by way of
//! [`crate::step_in`], solids of CAD programs (STEP). Also mending meshes
//! that are not closed solids.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;

use glam::{DMat4, DVec3, DVec4};

use crate::step_in::Body;
use crate::{KernelError, Result, TriMesh};

fn io(e: impl std::fmt::Display) -> KernelError {
    KernelError::Io(e.to_string())
}

/// The file types [`read`] understands.
pub const EXTENSIONS: [&str; 5] = ["step", "stp", "stl", "obj", "3mf"];

/// Read every object in a file, in millimetres, each with its name. Only
/// STEP files say which colour a part has.
pub fn read(path: &Path) -> Result<Vec<Body>> {
    let bytes = std::fs::read(path).map_err(|e| KernelError::Io(format!("{}: {e}", path.display())))?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "mesh".into());
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if is_step(&ext) {
        return crate::step_in::read(&bytes, &stem);
    }
    Ok(read_bytes(&ext, &bytes, stem)?.into_iter().map(|(name, mesh)| Body { name, mesh, ..Body::default() }).collect())
}

/// Whether a file with this ending holds solids of a CAD program.
pub fn is_step(ext: &str) -> bool {
    ext == "step" || ext == "stp"
}

/// The same for a mesh file that is still in memory. `stem` names what has
/// no name of its own.
pub fn read_bytes(ext: &str, bytes: &[u8], stem: String) -> Result<Vec<(String, TriMesh)>> {
    let mut parts = match ext {
        "stl" => vec![(stem, stl(bytes)?)],
        "obj" => obj(&String::from_utf8_lossy(bytes), &stem),
        "3mf" => threemf(bytes, &stem)?,
        _ => return Err(KernelError::Io("a model to import must end in .step, .stp, .stl, .obj or .3mf".into())),
    };
    parts.retain(|p| !p.1.tris.is_empty());
    if parts.is_empty() {
        return Err(KernelError::Io("the file holds no triangles".into()));
    }
    Ok(parts)
}

fn stl(bytes: &[u8]) -> Result<TriMesh> {
    let mesh = stl_io::read_stl(&mut Cursor::new(bytes)).map_err(io)?;
    Ok(TriMesh {
        positions: mesh.vertices.iter().map(|v| [f64::from(v.0[0]), f64::from(v.0[1]), f64::from(v.0[2])]).collect(),
        tris: mesh.faces.iter().map(|f| [f.vertices[0] as u32, f.vertices[1] as u32, f.vertices[2] as u32]).collect(),
    })
}

/// Keep only the points a mesh uses.
fn compact(points: &[[f64; 3]], tris: &[[u32; 3]]) -> TriMesh {
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut out = TriMesh::default();
    for t in tris {
        let mut tri = [0u32; 3];
        for (k, &i) in t.iter().enumerate() {
            tri[k] = *map.entry(i).or_insert_with(|| {
                out.positions.push(points[i as usize]);
                out.positions.len() as u32 - 1
            });
        }
        out.tris.push(tri);
    }
    out
}

fn obj(text: &str, stem: &str) -> Vec<(String, TriMesh)> {
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut groups: Vec<(String, Vec<[u32; 3]>)> = vec![(stem.to_string(), Vec::new())];
    for line in text.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("v") => {
                let c: Vec<f64> = words.take(3).filter_map(|w| w.parse().ok()).collect();
                if c.len() == 3 {
                    points.push([c[0], c[1], c[2]]);
                }
            }
            Some("o" | "g") => {
                let name = words.collect::<Vec<_>>().join(" ");
                groups.push((if name.is_empty() { stem.to_string() } else { name }, Vec::new()));
            }
            Some("f") => {
                let corners: Vec<u32> = words
                    .filter_map(|w| w.split('/').next()?.parse::<i64>().ok())
                    .filter_map(|i| {
                        let at = if i < 0 { points.len() as i64 + i } else { i - 1 };
                        (at >= 0 && (at as usize) < points.len()).then_some(at as u32)
                    })
                    .collect();
                if let Some(last) = groups.last_mut() {
                    for k in 1..corners.len().saturating_sub(1) {
                        last.1.push([corners[0], corners[k], corners[k + 1]]);
                    }
                }
            }
            _ => {}
        }
    }
    groups.into_iter().filter(|g| !g.1.is_empty()).map(|(name, tris)| (name, compact(&points, &tris))).collect()
}

/// One `<tag attr="value">` of an XML text: its name and attributes.
struct Tag<'a> {
    name: &'a str,
    closing: bool,
    attrs: Vec<(&'a str, String)>,
}

impl Tag<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == key || a.0.rsplit(':').next() == Some(key)).map(|a| a.1.as_str())
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn tags(text: &str) -> impl Iterator<Item = Tag<'_>> {
    text.split('<').skip(1).filter_map(|chunk| {
        let body = chunk.split('>').next()?;
        if body.starts_with('?') || body.starts_with('!') {
            return None;
        }
        let closing = body.starts_with('/');
        let body = body.trim_start_matches('/').trim_end_matches('/');
        let name_end = body.find(char::is_whitespace).unwrap_or(body.len());
        let (name, mut rest) = (&body[..name_end], &body[name_end..]);
        let mut attrs = Vec::new();
        while let Some(eq) = rest.find('=') {
            let key = rest[..eq].trim();
            let after = rest[eq + 1..].trim_start();
            let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
            let Some(end) = after[1..].find(quote) else { break };
            attrs.push((key, unescape(&after[1..1 + end])));
            rest = &after[end + 2..];
        }
        Some(Tag { name, closing, attrs })
    })
}

/// A 3MF transform: twelve numbers, three per row, the last row the move.
fn matrix(text: Option<&str>) -> DMat4 {
    let n: Vec<f64> = text.unwrap_or("").split_whitespace().filter_map(|w| w.parse().ok()).collect();
    if n.len() != 12 {
        return DMat4::IDENTITY;
    }
    DMat4::from_cols(
        DVec4::new(n[0], n[1], n[2], 0.0),
        DVec4::new(n[3], n[4], n[5], 0.0),
        DVec4::new(n[6], n[7], n[8], 0.0),
        DVec4::new(n[9], n[10], n[11], 1.0),
    )
}

#[derive(Default)]
struct Object {
    name: String,
    mesh: TriMesh,
    /// (file, object id, transform)
    components: Vec<(String, String, DMat4)>,
}

fn threemf(bytes: &[u8], stem: &str) -> Result<Vec<(String, TriMesh)>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(io)?;
    let mut objects: HashMap<(String, String), Object> = HashMap::new();
    let mut build: Vec<(String, String, DMat4)> = Vec::new();
    let mut scale = 1.0;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(io)?;
        let name = format!("/{}", file.name().map_err(io)?.trim_start_matches('/'));
        if !name.to_lowercase().ends_with(".model") {
            continue;
        }
        let mut text = String::new();
        // A small file can unpack to more than the memory holds.
        const MOST: u64 = 1 << 30;
        std::io::Read::take(&mut file, MOST + 1).read_to_string(&mut text).map_err(io)?;
        if text.len() as u64 > MOST {
            return Err(KernelError::Io("the 3MF file holds more than 1 GB of model data".into()));
        }
        let mut current: Option<String> = None;
        for tag in tags(&text) {
            if tag.closing {
                if tag.name == "object" {
                    current = None;
                }
                continue;
            }
            match tag.name {
                "model" => {
                    if let Some(unit) = tag.get("unit") {
                        scale = match unit {
                            "micron" => 0.001,
                            "centimeter" => 10.0,
                            "inch" => 25.4,
                            "foot" => 304.8,
                            "meter" => 1000.0,
                            _ => 1.0,
                        };
                    }
                }
                "object" => {
                    let id = tag.get("id").unwrap_or("").to_string();
                    objects.insert((name.clone(), id.clone()), Object { name: tag.get("name").unwrap_or("").to_string(), ..Object::default() });
                    current = Some(id);
                }
                "vertex" | "triangle" | "component" => {
                    let Some(object) = current.as_ref().and_then(|id| objects.get_mut(&(name.clone(), id.clone()))) else { continue };
                    let number = |key: &str| tag.get(key).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                    match tag.name {
                        "vertex" => object.mesh.positions.push([number("x"), number("y"), number("z")]),
                        "triangle" => object.mesh.tris.push([number("v1") as u32, number("v2") as u32, number("v3") as u32]),
                        _ => {
                            let file = tag.get("path").map_or_else(|| name.clone(), str::to_string);
                            object.components.push((file, tag.get("objectid").unwrap_or("").to_string(), matrix(tag.get("transform"))));
                        }
                    }
                }
                "item" => {
                    let file = tag.get("path").map_or_else(|| name.clone(), str::to_string);
                    build.push((file, tag.get("objectid").unwrap_or("").to_string(), matrix(tag.get("transform"))));
                }
                _ => {}
            }
        }
    }
    fn gather(objects: &HashMap<(String, String), Object>, key: &(String, String), at: DMat4, label: &str, depth: usize, out: &mut Vec<(String, TriMesh)>) {
        let Some(object) = objects.get(key) else { return };
        let label = if object.name.is_empty() { label } else { object.name.as_str() };
        if !object.mesh.tris.is_empty() {
            let count = object.mesh.positions.len() as u32;
            let mesh = TriMesh {
                positions: object.mesh.positions.iter().map(|p| at.transform_point3(DVec3::from_array(*p)).to_array()).collect(),
                tris: object.mesh.tris.iter().copied().filter(|t| t.iter().all(|i| *i < count)).collect(),
            };
            out.push((label.to_string(), mesh));
        }
        if depth < 8 {
            for (file, id, m) in &object.components {
                gather(objects, &(file.clone(), id.clone()), at * *m, label, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    let unit = DMat4::from_scale(DVec3::splat(scale));
    if build.is_empty() {
        let mut keys: Vec<_> = objects.keys().cloned().collect();
        keys.sort();
        for key in keys {
            gather(&objects, &key, unit, stem, 8, &mut out);
        }
    }
    for (file, id, m) in build {
        gather(&objects, &(file, id), unit * m, stem, 0, &mut out);
    }
    Ok(out)
}

/// Mend a mesh as far as can be done without guessing at its shape: merge
/// points that coincide, drop faces without area and doubled faces, make
/// every face look the same way, close holes with flat patches and turn
/// the whole surface outward.
pub fn repair(mesh: &TriMesh) -> TriMesh {
    let size = {
        let (mut lo, mut hi) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
        for p in &mesh.positions {
            lo = lo.min(DVec3::from_array(*p));
            hi = hi.max(DVec3::from_array(*p));
        }
        (hi - lo).max_element().max(1e-9)
    };
    let mut out = mesh.welded((size * 1e-7).max(1e-6));
    // Bodies that touch along an edge are not damage.
    let apart = out.without_films().separated().without_crumbs();
    if apart.report().is_printable() {
        return apart;
    }
    // Doubled faces.
    let mut seen = std::collections::HashSet::new();
    out.tris.retain(|t| {
        let mut key = *t;
        key.sort_unstable();
        seen.insert(key)
    });
    orient(&mut out);
    fill_holes(&mut out);
    let mut out = out.separated();
    if out.report().volume < 0.0 {
        for t in &mut out.tris {
            t.swap(1, 2);
        }
    }
    out
}

fn edge_key(a: u32, b: u32) -> (u32, u32) {
    if a < b { (a, b) } else { (b, a) }
}

/// Flip faces until neighbours across every ordinary edge agree. Gives for
/// each triangle the first one of the surface it belongs to.
pub(crate) fn orient(mesh: &mut TriMesh) -> Vec<usize> {
    let mut by_edge: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, t) in mesh.tris.iter().enumerate() {
        for k in 0..3 {
            by_edge.entry(edge_key(t[k], t[(k + 1) % 3])).or_default().push(i);
        }
    }
    let mut done = vec![usize::MAX; mesh.tris.len()];
    for start in 0..mesh.tris.len() {
        if done[start] != usize::MAX {
            continue;
        }
        done[start] = start;
        let mut queue = vec![start];
        while let Some(i) = queue.pop() {
            let t = mesh.tris[i];
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let Some(pair) = by_edge.get(&edge_key(a, b)).filter(|v| v.len() == 2) else { continue };
                let other = if pair[0] == i { pair[1] } else { pair[0] };
                if done[other] != usize::MAX {
                    continue;
                }
                let o = mesh.tris[other];
                // A well-wound neighbour runs along the shared edge the other way.
                if (0..3).any(|j| o[j] == a && o[(j + 1) % 3] == b) {
                    mesh.tris[other].swap(1, 2);
                }
                done[other] = start;
                queue.push(other);
            }
        }
    }
    done
}

/// Close every simple loop of open edges with a fan of triangles.
fn fill_holes(mesh: &mut TriMesh) {
    let mut directed = std::collections::HashSet::new();
    for t in &mesh.tris {
        for k in 0..3 {
            directed.insert((t[k], t[(k + 1) % 3]));
        }
    }
    let mut next: HashMap<u32, u32> = HashMap::new();
    for &(a, b) in &directed {
        if !directed.contains(&(b, a)) {
            // The patch runs along the open edge the other way.
            next.insert(b, a);
        }
    }
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    for start in starts {
        let mut ring = vec![start];
        let mut at = start;
        let mut closed = false;
        while let Some(to) = next.remove(&at) {
            if to == start {
                closed = true;
                break;
            }
            ring.push(to);
            at = to;
            if ring.len() > 100_000 {
                break;
            }
        }
        if closed && ring.len() >= 3 {
            for k in 1..ring.len() - 1 {
                mesh.tris.push([ring[0], ring[k], ring[k + 1]]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> TriMesh {
        let p = |x: f64, y: f64, z: f64| [x, y, z];
        TriMesh {
            positions: vec![p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.), p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)],
            tris: vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7], [0, 1, 5], [0, 5, 4], [1, 2, 6], [1, 6, 5], [2, 3, 7], [2, 7, 6], [3, 0, 4], [3, 4, 7]],
        }
    }

    #[test]
    fn a_cube_with_a_missing_side_and_flipped_faces_is_mended() {
        let mut broken = cube();
        assert!(broken.report().is_printable());
        broken.tris.truncate(10); // one side gone
        broken.tris[3].swap(1, 2); // one face inside out
        assert!(!broken.report().is_printable());
        let mended = repair(&broken);
        let report = mended.report();
        assert!(report.is_printable(), "{report:?}");
        assert!((report.volume - 1.0).abs() < 1e-9);
    }

    #[test]
    fn obj_text_with_two_objects_and_a_square_face_is_read() {
        let text = "o first\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\no second\nv 0 0 1\nf 1/1 2/2 -1\n";
        let parts = obj(text, "file");
        assert_eq!(parts.len(), 2);
        assert_eq!((parts[0].0.as_str(), parts[0].1.tris.len()), ("first", 2));
        assert_eq!((parts[1].0.as_str(), parts[1].1.positions.len()), ("second", 3));
    }

    #[test]
    fn a_3mf_written_by_the_exporter_reads_back_with_names_and_sizes() {
        let c = cube();
        let bytes = crate::export::threemf_bytes(&[("Left".to_string(), &c), ("Right & co".to_string(), &c)]).unwrap();
        let parts = threemf(&bytes, "file").unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1].0, "Right & co");
        assert!(parts.iter().all(|p| (p.1.report().volume - 1.0).abs() < 1e-9));
    }
}
