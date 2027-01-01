//! Solids that a STEP file (AP242) holds as triangles instead of true faces.
//! Each face has a list of points of its own.

use std::collections::BTreeMap;

use glam::DVec3;

use super::text::{Arg, File};
use crate::TriMesh;

/// Solids and shells of triangles.
pub const KINDS: [&str; 2] = ["TESSELLATED_SOLID", "TESSELLATED_SHELL"];

pub fn is(file: &File, id: u64) -> bool {
    KINDS.iter().any(|k| file.get(id, k).is_some())
}

/// Its faces: what may have a colour of its own.
pub fn faces(file: &File, id: u64) -> Vec<u64> {
    KINDS.iter().find_map(|k| file.get(id, k)).and_then(|a| a.get(1)).map(Arg::ids).unwrap_or_default()
}

/// The solid of true faces that it shows.
pub fn stands_for(file: &File, id: u64) -> Option<u64> {
    KINDS.iter().find_map(|k| file.get(id, k))?.get(2)?.id()
}

/// A strip: each corner makes a triangle with the two before it, and every
/// other one is turned.
fn strip(all: &[usize], out: &mut Vec<[usize; 3]>) {
    out.extend(all.windows(3).enumerate().map(|(i, t)| if i % 2 == 0 { [t[0], t[1], t[2]] } else { [t[1], t[0], t[2]] }));
}

/// A fan round its first corner.
fn fan(all: &[usize], out: &mut Vec<[usize; 3]>) {
    if let Some((first, rest)) = all.split_first() {
        out.extend(rest.windows(2).map(|t| [*first, t[0], t[1]]));
    }
}

/// Rows of numbers that count from 1.
fn rows(arg: Option<&Arg>) -> Option<Vec<Vec<usize>>> {
    arg?.list()?.iter().map(|row| row.nums()?.into_iter().map(|n| (n >= 1.0).then_some(n as usize - 1)).collect()).collect()
}

/// The triangles of a face, added to the mesh.
fn face(file: &File, id: u64, length: f64, mesh: &mut TriMesh) -> Option<()> {
    let (kind, a) = file.kind(id);
    // A face names the true face it stands for, a set of surfaces does not.
    let (own, complex) = match kind {
        "TRIANGULATED_FACE" => (5, false),
        "COMPLEX_TRIANGULATED_FACE" => (5, true),
        "TRIANGULATED_SURFACE_SET" => (4, false),
        "COMPLEX_TRIANGULATED_SURFACE_SET" => (4, true),
        _ => return None,
    };
    let points: Vec<[f64; 3]> = file.get(a.get(1)?.id()?, "COORDINATES_LIST")?.get(2)?.list()?.iter().map(|p| {
        let p = p.nums()?;
        Some([*p.first()?, *p.get(1)?, *p.get(2)?].map(|c| c * length))
    }).collect::<Option<_>>()?;
    // Which of the points are its own; all of them when it does not say.
    let chosen = a.get(own).and_then(Arg::nums).unwrap_or_default();
    let mut tris = Vec::new();
    if complex {
        rows(a.get(own + 1))?.iter().for_each(|r| strip(r, &mut tris));
        rows(a.get(own + 2))?.iter().for_each(|r| fan(r, &mut tris));
    } else {
        for t in rows(a.get(own + 1))? {
            tris.push(<[usize; 3]>::try_from(t).ok()?);
        }
    }
    let first = mesh.positions.len();
    let at = |i: usize| {
        let i = if chosen.is_empty() { i } else { (*chosen.get(i)? as usize).checked_sub(1)? };
        (i < points.len()).then_some((first + i) as u32)
    };
    let tris = tris.into_iter().map(|[a, b, c]| Some([at(a)?, at(b)?, at(c)?])).collect::<Option<Vec<_>>>()?;
    mesh.positions.extend(points);
    // A strip turns a corner by naming a point twice.
    mesh.tris.extend(tris.into_iter().filter(|[a, b, c]| a != b && b != c && a != c));
    Some(())
}

/// The solid, and how many of its faces could not be read.
pub fn solid(file: &File, id: u64, length: f64) -> (TriMesh, usize) {
    let mut mesh = TriMesh::default();
    let lost = faces(file, id).into_iter().filter(|f| face(file, *f, length, &mut mesh).is_none()).count();
    // Faces beside each other have the same points, each in its own list.
    let mut mesh = mesh.welded(1e-5);
    // Some programs write each face as its surface lies, not as the solid
    // does, and a hollow as if it were full.
    if file.get(id, KINDS[0]).is_some() || mesh.report().non_manifold_edges > 0 {
        turn_out(&mut mesh);
    }
    (mesh, lost)
}

/// Turn the triangles so that the outside of every surface is outside, and
/// that of a hollow is in it.
fn turn_out(mesh: &mut TriMesh) {
    let owner = crate::import::orient(mesh);
    let mut surfaces: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    owner.iter().enumerate().for_each(|(i, s)| surfaces.entry(*s).or_default().push(i));
    let at = |t: usize| mesh.tris[t].map(|v| DVec3::from_array(mesh.positions[v as usize]));
    let few = surfaces.len() <= 64;
    let turned: Vec<usize> = surfaces.iter().filter(|(s, own)| {
        let volume: f64 = own.iter().map(|t| at(*t)).map(|[a, b, c]| a.dot(b.cross(c))).sum();
        // In how many others it lies.
        let [from, ..] = at(**s);
        let around = surfaces.iter().filter(|(o, all)| few && o != s && all.iter().filter(|t| crossed(from, at(**t))).count() % 2 == 1).count();
        (volume < 0.0) != (around % 2 == 1)
    }).flat_map(|(_, own)| own.iter().copied()).collect();
    turned.into_iter().for_each(|t| mesh.tris[t].swap(1, 2));
}

/// Whether a ray from here goes through the triangle. It goes askew, so that
/// it does not run along the faces of things that stand straight.
fn crossed(from: DVec3, [a, b, c]: [DVec3; 3]) -> bool {
    let way = DVec3::new(0.290_31, 0.410_73, 0.864_29);
    let side = |p: DVec3, q: DVec3| way.dot((p - from).cross(q - from)) > 0.0;
    let (x, y, z) = (side(a, b), side(b, c), side(c, a));
    let n = (b - a).cross(c - a);
    x == y && y == z && n.dot(way) != 0.0 && (a - from).dot(n) / n.dot(way) > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_and_fans_keep_their_side() {
        // A square of two triangles each way: both look up.
        let p = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        let up = |t: &[usize; 3]| {
            let [a, b, c] = t.map(|i| p[i]);
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        };
        let mut out = Vec::new();
        strip(&[0, 1, 2, 3], &mut out);
        fan(&[0, 1, 3, 2], &mut out);
        assert_eq!(out.len(), 4);
        assert!(out.iter().all(|t| up(t) > 0.0), "{out:?}");
        let mut none = Vec::new();
        strip(&[0, 1], &mut none);
        fan(&[], &mut none);
        assert!(none.is_empty());
    }

    #[test]
    fn a_hollow_is_turned_the_other_way() {
        // Blocks whose triangles look anywhere: one in another, one beside.
        let mut mesh = TriMesh::default();
        for (at, size) in [(0.0, 10.0), (4.0, 2.0), (20.0, 3.0)] {
            let first = mesh.positions.len() as u32;
            mesh.positions.extend((0..8).map(|i| [0, 1, 2].map(|k| at + if i >> k & 1 == 1 { size } else { 0.0 })));
            for (n, [a, b, c, d]) in [[0u32, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]].into_iter().enumerate() {
                let two = [[a, b, c], [a, c, d]].map(|t| t.map(|v| v + first));
                mesh.tris.extend(if n % 2 == 0 { two } else { two.map(|[a, b, c]| [a, c, b]) });
            }
        }
        turn_out(&mut mesh);
        let r = mesh.report();
        assert!(r.is_printable() && (r.volume - (1000.0 - 8.0 + 27.0)).abs() < 1e-9, "{r:?}");
    }
}
