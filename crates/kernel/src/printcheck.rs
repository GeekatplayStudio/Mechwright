//! Checks a slicer would otherwise be the first to make: surfaces that
//! start in mid-air and overhangs too steep to print without supports.

use std::collections::HashMap;

use glam::DVec3;

use crate::TriMesh;

/// What printing a mesh upward along Z would run into.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overhangs {
    /// Lowest points of regions that begin above the plate with nothing of
    /// the same part under them.
    pub starts_in_air: Vec<[f64; 3]>,
    /// Area facing down more steeply than the limit, above the plate, mm².
    pub overhang_area: f64,
    /// Area of the mesh resting on the plate, mm².
    pub on_plate_area: f64,
}

/// Look at a mesh in world position. `plate` is the height of the build
/// plate; `limit_deg` is the steepest overhang printed without supports,
/// measured from the vertical (45 is usual).
pub fn overhangs(mesh: &TriMesh, plate: f64, limit_deg: f64, tolerance: f64) -> Overhangs {
    let mut out = Overhangs::default();
    let n = mesh.positions.len();
    let z = |i: u32| mesh.positions[i as usize][2];
    // Points joined by level edges form one group: a flat underside is one
    // start, not one for each of its corners.
    let mut group: Vec<u32> = (0..n as u32).collect();
    fn find(group: &mut [u32], mut i: u32) -> u32 {
        while group[i as usize] != i {
            group[i as usize] = group[group[i as usize] as usize];
            i = group[i as usize];
        }
        i
    }
    for t in &mesh.tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if (z(a) - z(b)).abs() <= tolerance {
                let (ra, rb) = (find(&mut group, a), find(&mut group, b));
                group[ra as usize] = rb;
            }
        }
    }
    // A group is a lowest point when no edge leaves it downward.
    let mut has_lower: HashMap<u32, bool> = HashMap::new();
    let mut facing: HashMap<u32, f64> = HashMap::new();
    let limit = -limit_deg.to_radians().cos();
    for t in &mesh.tris {
        let (a, b, c) = (mesh.p(t[0]), mesh.p(t[1]), mesh.p(t[2]));
        let cross = (b - a).cross(c - a);
        let area = cross.length() / 2.0;
        if area > 0.0 {
            let normal_z = cross.z / (2.0 * area);
            let low = a.z.min(b.z).min(c.z);
            let high = a.z.max(b.z).max(c.z);
            if normal_z < -0.999 && high <= plate + tolerance {
                out.on_plate_area += area;
            } else if normal_z < limit && low > plate + tolerance {
                out.overhang_area += area;
            }
            for &i in t {
                *facing.entry(find(&mut group, i)).or_default() += cross.z;
            }
        }
        for k in 0..3 {
            let (i, j) = (t[k], t[(k + 1) % 3]);
            if z(j) < z(i) - tolerance {
                has_lower.insert(find(&mut group, i), true);
            } else if z(i) < z(j) - tolerance {
                has_lower.insert(find(&mut group, j), true);
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    for i in 0..n as u32 {
        let root = find(&mut group, i);
        if !seen.insert(root) || has_lower.contains_key(&root) {
            continue;
        }
        // The floor of a cup is a lowest point too, but it faces up.
        if z(i) > plate + tolerance && facing.get(&root).copied().unwrap_or(0.0) < 0.0 {
            out.starts_in_air.push(mesh.positions[i as usize]);
        }
    }
    out.starts_in_air.sort_by(|a, b| a[2].total_cmp(&b[2]));
    out
}

/// Pair up neighbouring triangles that lie in one plane into four-sided
/// faces, for programs that model with quads. Returns the quads and the
/// triangles left over.
pub fn quads(mesh: &TriMesh) -> (Vec<[u32; 4]>, Vec<[u32; 3]>) {
    let normals: Vec<DVec3> = mesh.tris.iter().map(|t| mesh.face_normal(*t)).collect();
    let mut by_edge: HashMap<(u32, u32), usize> = HashMap::new();
    for (i, t) in mesh.tris.iter().enumerate() {
        for k in 0..3 {
            by_edge.insert((t[k], t[(k + 1) % 3]), i);
        }
    }
    let mut used = vec![false; mesh.tris.len()];
    let (mut four, mut three) = (Vec::new(), Vec::new());
    for (i, t) in mesh.tris.iter().enumerate() {
        if used[i] {
            continue;
        }
        // Prefer joining across the longest side: that is the diagonal.
        let mut best: Option<(f64, usize, usize)> = None;
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let Some(&j) = by_edge.get(&(b, a)) else { continue };
            if j == i || used[j] || normals[i].dot(normals[j]) < 1.0 - 1e-9 {
                continue;
            }
            let o = mesh.tris[j];
            let Some(far) = o.iter().copied().find(|v| *v != a && *v != b) else { continue };
            let quad = [t[(k + 2) % 3], a, far, b];
            // Only convex quads: every corner must turn the same way.
            let convex = (0..4).all(|c| {
                let (p, q, r) = (mesh.p(quad[c]), mesh.p(quad[(c + 1) % 4]), mesh.p(quad[(c + 2) % 4]));
                (q - p).cross(r - q).dot(normals[i]) > 1e-12
            });
            let length = (mesh.p(a) - mesh.p(b)).length();
            if convex && best.is_none_or(|x| length > x.0) {
                best = Some((length, j, k));
            }
        }
        used[i] = true;
        match best {
            Some((_, j, k)) => {
                used[j] = true;
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let far = mesh.tris[j].iter().copied().find(|v| *v != a && *v != b).unwrap_or(a);
                four.push([t[(k + 2) % 3], a, far, b]);
            }
            None => three.push(*t),
        }
    }
    (four, three)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::{Fill, Shape, build};
    use crate::text::NoFonts;

    fn block(size: [f64; 3], at: [f64; 3]) -> crate::Solid {
        build(&Shape::Box { size }, &Fill::Solid, &NoFonts).unwrap().translated(DVec3::from_array(at))
    }

    #[test]
    fn a_table_prints_but_a_shelf_on_a_post_starts_in_the_air() {
        let standing = block([10.0, 10.0, 10.0], [0.0; 3]).mesh();
        let found = overhangs(&standing, 0.0, 45.0, 1e-6);
        assert!(found.starts_in_air.is_empty() && found.overhang_area < 1e-9);
        assert!((found.on_plate_area - 100.0).abs() < 1e-6);
        // A post with an arm that reaches out and then hangs down.
        let post = block([10.0, 10.0, 30.0], [0.0; 3]);
        let arm = block([30.0, 10.0, 5.0], [10.0, 0.0, 25.0]);
        let drop = block([5.0, 10.0, 10.0], [40.0, 0.0, 15.0]);
        let shape = post.boolean(&arm, crate::mesh::BoolOp::Add).unwrap().boolean(&drop, crate::mesh::BoolOp::Add).unwrap().mesh();
        let found = overhangs(&shape, 0.0, 45.0, 1e-6);
        assert_eq!(found.starts_in_air.len(), 1, "{:?}", found.starts_in_air);
        assert!((found.starts_in_air[0][2] - 15.0).abs() < 1e-6);
        assert!(found.overhang_area > 200.0, "{found:?}");
    }

    #[test]
    fn a_box_becomes_six_quads() {
        let (four, three) = quads(&block([10.0, 20.0, 30.0], [0.0; 3]).mesh());
        assert_eq!((four.len(), three.len()), (6, 0));
    }
}
