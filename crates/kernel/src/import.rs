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

/// The loops of open edges, each the way round that a patch goes. Where two
/// of them touch in a point they are told apart there.
fn open_loops(mesh: &TriMesh) -> Vec<Vec<u32>> {
    let mut directed = std::collections::HashSet::new();
    for t in &mesh.tris {
        for k in 0..3 {
            directed.insert((t[k], t[(k + 1) % 3]));
        }
    }
    // The patch runs along the open edge the other way.
    let mut next: std::collections::BTreeMap<u32, Vec<u32>> = Default::default();
    for &(a, b) in &directed {
        if !directed.contains(&(b, a)) {
            next.entry(b).or_default().push(a);
        }
    }
    next.values_mut().for_each(|to| to.sort_unstable());
    let mut loops = Vec::new();
    while let Some((&start, _)) = next.first_key_value() {
        let mut way = vec![start];
        let mut at = start;
        loop {
            let Some(to) = next.get_mut(&at).and_then(Vec::pop) else { break };
            if next.get(&at).is_some_and(Vec::is_empty) {
                next.remove(&at);
            }
            // Back at a point on the way: what lies between is a loop.
            if let Some(i) = way.iter().rposition(|v| *v == to) {
                let ring = way.split_off(i);
                if ring.len() >= 3 {
                    loops.push(ring);
                }
                if way.is_empty() && !next.contains_key(&to) {
                    break;
                }
            }
            way.push(to);
            at = to;
        }
        // A way that ends nowhere closes nothing.
        next.remove(&at);
    }
    loops
}

/// An open loop that lies flat: its middle, the direction its patch looks,
/// twice its area.
struct Flat {
    middle: DVec3,
    up: DVec3,
    area: f64,
}

fn flat(ring: &[DVec3]) -> Option<Flat> {
    let middle = ring.iter().sum::<DVec3>() / ring.len() as f64;
    let sum: DVec3 = (0..ring.len()).map(|i| (ring[i] - middle).cross(ring[(i + 1) % ring.len()] - middle)).sum();
    let up = sum.try_normalize()?;
    let size = ring.iter().map(|p| p.distance(middle)).fold(0.0, f64::max);
    ring.iter().all(|p| (*p - middle).dot(up).abs() < 1e-4 * size).then_some(Flat { middle, up, area: sum.length() })
}

/// Triangles that fill flat loops: the first is the outer one, the others
/// are left open. `None` when they cannot be filled without covering a place
/// twice.
fn flat_patch(at: &dyn Fn(u32) -> DVec3, loops: &[&[u32]], f: &Flat) -> Option<Vec<[u32; 3]>> {
    use manifold_rust::{linalg::Vec2, types::PolyVert};
    let x = f.up.any_orthonormal_vector();
    let y = f.up.cross(x);
    let seen = |v: u32| [(at(v) - f.middle).dot(x), (at(v) - f.middle).dot(y)];
    let named: Vec<Vec<PolyVert>> = loops.iter().map(|l| l.iter().map(|v| PolyVert { pos: Vec2::new(seen(*v)[0], seen(*v)[1]), idx: *v as i32 }).collect()).collect();
    let twice = |t: &[u32; 3]| {
        let [a, b, c] = t.map(seen);
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let tris: Vec<[u32; 3]> = manifold_rust::polygon::triangulate_idx(&named, 1e-7 * f.area.sqrt(), false).into_iter().map(|t| [t.x as u32, t.y as u32, t.z as u32]).collect();
    let want: f64 = loops.iter().map(|l| (1..l.len() - 1).map(|k| twice(&[l[0], l[k], l[k + 1]])).sum::<f64>()).sum();
    let have: f64 = tris.iter().map(|t| twice(t).abs()).sum();
    let count = loops.iter().map(|l| l.len()).sum::<usize>() + 2 * (loops.len() - 1) - 2;
    (tris.len() == count && (have - want).abs() < 1e-6 * f.area).then_some(tris)
}

/// Fill a loop that does not lie flat with as little surface as possible;
/// with a fan when it is too long for that.
fn tight_patch(at: &dyn Fn(u32) -> DVec3, ring: &[u32]) -> Vec<[u32; 3]> {
    let n = ring.len();
    if n > 160 {
        return (1..n - 1).map(|k| [ring[0], ring[k], ring[k + 1]]).collect();
    }
    let p: Vec<DVec3> = ring.iter().map(|v| at(*v)).collect();
    let mut least = vec![vec![(0.0_f64, 0_usize); n]; n];
    for wide in 2..n {
        for i in 0..n - wide {
            let j = i + wide;
            least[i][j] = (i + 1..j).map(|k| (least[i][k].0 + least[k][j].0 + (p[k] - p[i]).cross(p[j] - p[i]).length(), k)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, i + 1));
        }
    }
    let (mut out, mut ahead) = (Vec::new(), vec![(0, n - 1)]);
    while let Some((i, j)) = ahead.pop() {
        if j - i >= 2 {
            let k = least[i][j].1;
            out.push([ring[i], ring[k], ring[j]]);
            ahead.extend([(i, k), (k, j)]);
        }
    }
    out
}

/// Close the loops of open edges. A flat one gets a flat patch of its own
/// form, one that lies in another is left open in the patch of that, as the
/// bore in the end of a tube.
fn fill_holes(mesh: &mut TriMesh) {
    let loops = open_loops(mesh);
    let positions = mesh.positions.clone();
    let at = |v: u32| DVec3::from_array(positions[v as usize]);
    let flats: Vec<Option<Flat>> = loops.iter().map(|l| flat(&l.iter().map(|v| at(*v)).collect::<Vec<_>>())).collect();
    // For each the smallest flat loop around it that looks the other way.
    let around = |i: usize| -> Option<usize> {
        let f = flats[i].as_ref()?;
        let p = at(loops[i][0]);
        let all = (0..loops.len()).filter(|o| *o != i && flats[*o].as_ref().is_some_and(|g| {
            let size = g.area.sqrt();
            g.area > f.area && g.up.dot(f.up).abs() > 1.0 - 1e-6 && (p - g.middle).dot(g.up).abs() < 1e-4 * size && {
                let x = g.up.any_orthonormal_vector();
                let y = g.up.cross(x);
                let see = |q: DVec3| ((q - g.middle).dot(x), (q - g.middle).dot(y));
                let (px, py) = see(p);
                let l = &loops[*o];
                (0..l.len()).filter(|k| {
                    let ((ax, ay), (bx, by)) = (see(at(l[*k])), see(at(l[(k + 1) % l.len()])));
                    (ay > py) != (by > py) && px < ax + (py - ay) / (by - ay) * (bx - ax)
                }).count() % 2 == 1
            }
        }));
        let area = |o: &usize| flats[*o].as_ref().map_or(0.0, |g| g.area);
        let o = all.min_by(|a, b| area(a).total_cmp(&area(b)))?;
        (flats[o].as_ref()?.up.dot(f.up) < 0.0).then_some(o)
    };
    let holder: Vec<Option<usize>> = (0..loops.len()).map(around).collect();
    let mut done = vec![false; loops.len()];
    // The outer ones first, with what is left open in them.
    for i in (0..loops.len()).filter(|i| holder[*i].is_none()) {
        let inner: Vec<usize> = (0..loops.len()).filter(|o| holder[*o] == Some(i)).collect();
        if let Some(f) = &flats[i] {
            let all: Vec<&[u32]> = [i].iter().chain(&inner).map(|o| &loops[*o][..]).collect();
            if let Some(tris) = flat_patch(&at, &all, f) {
                mesh.tris.extend(tris);
                done[i] = true;
                inner.iter().for_each(|o| done[*o] = true);
            }
        }
    }
    for i in (0..loops.len()).filter(|i| !done[*i]) {
        let alone = flats[i].as_ref().and_then(|f| flat_patch(&at, &[&loops[i]], f));
        mesh.tris.extend(alone.unwrap_or_else(|| tight_patch(&at, &loops[i])));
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

    /// What is pulled up from rings, without the faces that look down.
    fn without_floor(rings: &[Vec<[f64; 2]>], height: f64) -> (TriMesh, f64) {
        use manifold_rust::{cross_section::CrossSection, linalg::Vec2, manifold::Manifold};
        let polys = rings.iter().map(|r| r.iter().map(|p| Vec2::new(p[0], p[1])).collect()).collect::<Vec<Vec<Vec2>>>();
        let solid = crate::mesh::Solid::checked(Manifold::extrude(&CrossSection::new(polys).to_polygons(), height, 0, 0.0, Vec2::new(1.0, 1.0))).unwrap();
        let mut mesh = solid.mesh().welded(1e-9);
        let volume = mesh.report().volume;
        let low = |t: &[u32; 3]| t.iter().all(|v| mesh.positions[*v as usize][2] < 1e-9);
        let tris = mesh.tris.iter().filter(|t| !low(t)).copied().collect();
        mesh.tris = tris;
        (mesh, volume)
    }

    fn patched(mesh: &TriMesh) -> TriMesh {
        let out = repair(mesh);
        // No patch covers a place twice: the surface is no larger than it was.
        assert!(crate::mesh::Solid::from_mesh(&out).is_ok());
        out
    }

    fn area(mesh: &TriMesh) -> f64 {
        mesh.tris.iter().map(|t| {
            let [a, b, c] = t.map(|v| DVec3::from_array(mesh.positions[v as usize]));
            (b - a).cross(c - a).length() / 2.0
        }).sum()
    }

    #[test]
    fn holes_of_any_form_are_closed_without_covering_a_place_twice() {
        let l = vec![[0.0, 0.0], [40.0, 0.0], [40.0, 8.0], [8.0, 8.0], [8.0, 30.0], [0.0, 30.0]];
        let round = |r: f64, n: usize, back: bool| -> Vec<[f64; 2]> {
            let at = |i: usize| std::f64::consts::TAU * i as f64 / n as f64 * if back { -1.0 } else { 1.0 };
            (0..n).map(|i| [r * at(i).cos(), r * at(i).sin()]).collect()
        };
        let star: Vec<[f64; 2]> = round(1.0, 400, false).iter().enumerate().map(|(i, p)| p.map(|v| v * if i % 2 == 0 { 30.0 } else { 18.0 })).collect();
        for (rings, floor) in [(vec![l], 496.0), (vec![star], 0.0), (vec![round(20.0, 64, false), round(12.0, 48, true)], 0.0)] {
            let (broken, volume) = without_floor(&rings, 10.0);
            let mended = patched(&broken);
            assert!((mended.report().volume - volume).abs() < 1e-6 * volume, "{} is not {volume}", mended.report().volume);
            let patch = area(&mended) - area(&broken);
            assert!((patch - volume / 10.0).abs() < 1e-6 * patch, "{patch} is not {}", volume / 10.0);
            assert!(floor == 0.0 || (patch - floor).abs() < 1e-6);
        }
    }

    #[test]
    fn holes_that_touch_in_a_point_and_bent_ones_are_closed() {
        // Two triangles of the top that share its middle are gone.
        let p = |x: f64, y: f64, z: f64| [x, y, z];
        let mut mesh = cube();
        mesh.positions.push(p(0.5, 0.5, 1.0));
        mesh.tris.retain(|t| !t.iter().all(|v| *v >= 4));
        mesh.tris.extend([[4, 5, 8], [6, 7, 8]]);
        assert_eq!(open_loops(&mesh).len(), 2);
        let mended = patched(&mesh);
        assert!((mended.report().volume - 1.0).abs() < 1e-9 && (area(&mended) - 6.0).abs() < 1e-9);
        // A whole corner of the cube is gone: the loop does not lie flat.
        let mut mesh = cube();
        mesh.tris.retain(|t| !t.contains(&6));
        let mended = patched(&mesh);
        assert!(mended.report().is_printable() && mended.report().volume > 0.5, "{:?}", mended.report());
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
