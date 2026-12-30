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
    /// For each of them how far it reaches up, mm, before it joins something
    /// that began lower: a bump on a wavy underside joins at once, a leg
    /// that hangs down only at its top.
    pub hangs: Vec<f64>,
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
    // A wall that leans by t from the vertical faces down by sin t.
    let limit = -limit_deg.to_radians().sin();
    for t in &mesh.tris {
        let (a, b, c) = (mesh.p(t[0]), mesh.p(t[1]), mesh.p(t[2]));
        let cross = (b - a).cross(c - a);
        let area = cross.length() / 2.0;
        if area > 0.0 {
            let normal_z = cross.z / (2.0 * area);
            let high = a.z.max(b.z).max(c.z);
            if normal_z < -0.999 && high <= plate + tolerance {
                out.on_plate_area += area;
            } else if normal_z < limit && high > plate + tolerance {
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
    let hangs = hangs(mesh, plate, tolerance, &mut |i| find(&mut group, i));
    let mut seen = std::collections::HashSet::new();
    let mut starts = Vec::new();
    for i in 0..n as u32 {
        let root = find(&mut group, i);
        if !seen.insert(root) || has_lower.contains_key(&root) {
            continue;
        }
        // The floor of a cup is a lowest point too, but it faces up.
        if z(i) > plate + tolerance && facing.get(&root).copied().unwrap_or(0.0) < 0.0 {
            starts.push((mesh.positions[i as usize], hangs.get(&root).copied().unwrap_or(f64::MAX)));
        }
    }
    starts.sort_by(|a, b| a.0[2].total_cmp(&b.0[2]));
    (out.starts_in_air, out.hangs) = starts.into_iter().unzip();
    out
}

/// How far above its lowest place each region of the surface meets one that
/// began lower, by the group of that lowest place: the surface is filled
/// from below, and where two pools meet the one that began higher ends. One
/// that meets none is held up by nothing and reaches to the top.
fn hangs(mesh: &TriMesh, plate: f64, tolerance: f64, group: &mut dyn FnMut(u32) -> u32) -> HashMap<u32, f64> {
    let n = mesh.positions.len();
    let groups: Vec<u32> = (0..n as u32).map(&mut *group).collect();
    let mut height: HashMap<u32, f64> = HashMap::new();
    for (i, g) in groups.iter().enumerate() {
        let z = mesh.positions[i][2];
        height.entry(*g).and_modify(|h| *h = h.min(z)).or_insert(z);
    }
    let mut lower: HashMap<u32, Vec<u32>> = HashMap::new();
    for t in &mesh.tris {
        for k in 0..3 {
            let (a, b) = (groups[t[k] as usize], groups[t[(k + 1) % 3] as usize]);
            if a != b {
                let (up, down) = if (height[&a], a) > (height[&b], b) { (a, b) } else { (b, a) };
                lower.entry(up).or_default().push(down);
            }
        }
    }
    let mut order: Vec<u32> = height.keys().copied().collect();
    order.sort_by(|a, b| height[a].total_cmp(&height[b]).then(a.cmp(b)));
    // Each pool is known by the group it began with.
    let mut pool: HashMap<u32, u32> = HashMap::new();
    fn began(pool: &mut HashMap<u32, u32>, mut g: u32) -> u32 {
        while pool[&g] != g {
            let next = pool[&pool[&g]];
            pool.insert(g, next);
            g = next;
        }
        g
    }
    let top = mesh.positions.iter().fold(plate, |t, p| t.max(p[2]));
    let mut out = HashMap::new();
    for g in order {
        pool.insert(g, g);
        let mut mine = g;
        for down in lower.remove(&g).unwrap_or_default() {
            let other = began(&mut pool, down);
            if other == mine {
                continue;
            }
            let (old, young) = if (height[&other], other) < (height[&mine], mine) { (other, mine) } else { (mine, other) };
            if young != g {
                out.insert(young, height[&g] - height[&young]);
            }
            pool.insert(young, old);
            mine = old;
        }
    }
    let ends: Vec<u32> = pool.iter().filter(|(g, p)| g == p).map(|(g, _)| *g).collect();
    for g in ends {
        if height[&g] > plate + tolerance {
            out.insert(g, top - height[&g]);
        }
    }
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
