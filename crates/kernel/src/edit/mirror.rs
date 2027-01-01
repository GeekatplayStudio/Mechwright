//! Working on both halves of a part at once.

use super::*;

impl EditMesh {
    /// The plane in the middle of the part, square to an axis (0 to 2), as
    /// its place on that axis.
    pub fn middle(&self, axis: usize) -> f64 {
        let (lo, hi) = self.verts.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[axis]), hi.max(p[axis])));
        (lo + hi) / 2.0
    }

    fn across(&self, axis: usize) -> impl Fn(DVec3) -> DVec3 + use<> {
        let middle = self.middle(axis);
        move |mut p| {
            p[axis] = 2.0 * middle - p[axis];
            p
        }
    }

    /// The same element on the other side of the middle. It is the element
    /// itself when it lies across the middle; `None` when the two halves
    /// differ there.
    pub fn twin(&self, element: Element, axis: usize) -> Option<Element> {
        let over = self.across(axis);
        let near = 1e-6 * self.extent();
        match element {
            Element::Vertex(v) => {
                let p = over(*self.verts.get(v as usize)?);
                self.verts.iter().position(|q| q.distance(p) <= near).map(|i| Element::Vertex(i as u32))
            }
            Element::Edge(e) => {
                let [a, b] = self.edge_points(e)?.map(&over);
                (0..self.edges.len() as u32).find(|&i| {
                    self.edge_points(i).is_some_and(|[p, q]| p.distance(a).max(q.distance(b)) <= near || p.distance(b).max(q.distance(a)) <= near)
                }).map(Element::Edge)
            }
            Element::Face(f) => {
                let f = self.faces.get(f as usize)?;
                let (centre, mut normal) = (over(f.centroid), f.normal);
                normal[axis] = -normal[axis];
                self.faces
                    .iter()
                    .position(|g| g.centroid.distance(centre) <= near && g.normal.dot(normal) > 1.0 - 1e-6 && (g.area - f.area).abs() <= 1e-6 * f.area)
                    .map(|i| Element::Face(i as u32))
            }
        }
    }

    /// The element of `other` at the place where `element` is in this mesh,
    /// for going on after a step that numbered everything anew.
    pub fn same_in(&self, element: Element, other: &EditMesh) -> Option<Element> {
        let near = 1e-6 * self.extent();
        match element {
            Element::Vertex(v) => other.verts.iter().position(|q| q.distance(self.p(v)) <= near).map(|i| Element::Vertex(i as u32)),
            Element::Edge(e) => {
                let [a, b] = self.edge_points(e)?;
                (0..other.edges.len() as u32).find(|&i| other.edge_points(i).is_some_and(|[p, q]| p.distance(a).max(q.distance(b)) <= near || p.distance(b).max(q.distance(a)) <= near)).map(Element::Edge)
            }
            Element::Face(f) => {
                let f = self.faces.get(f as usize)?;
                other.faces.iter().position(|g| g.centroid.distance(f.centroid) <= near && g.normal.dot(f.normal) > 1.0 - 1e-6 && (g.area - f.area).abs() <= 1e-6 * f.area).map(|i| Element::Face(i as u32))
            }
        }
    }

    /// Like [`Self::reshape`], and the other half of the part does the same
    /// in the mirror. What lies in the middle, or is selected on both
    /// sides, moves only as far as both halves can agree on.
    pub fn reshape_both(&self, elements: &[Element], axis: usize, map: &dyn Fn(DVec3) -> DVec3) -> Result<EditMesh> {
        let ids = self.element_vertices(elements)?;
        let over = self.across(axis);
        let mut to = Vec::with_capacity(ids.len() * 2);
        for &v in &ids {
            let p = self.p(v);
            let Some(Element::Vertex(w)) = self.twin(Element::Vertex(v), axis) else {
                return say("the two halves of the part are not the same here; switch Mirror off, or choose another axis");
            };
            if ids.contains(&w) {
                to.push((v, (map(p) + over(map(over(p)))) / 2.0));
            } else {
                to.push((v, map(p)));
                to.push((w, over(map(p))));
            }
        }
        self.relocate(&to)
    }
}
