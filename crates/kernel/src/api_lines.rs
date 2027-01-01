//! The part of the command API for reshaping a part further: lines drawn
//! on it, taking away, merging, bridging and smoothing.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, need, schema};
use crate::Result;
use crate::edit::{EditMesh, Element};
use crate::scene::Id;

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema| ToolSpec { name, description, input_schema, read_only: false };
    let id = ("id", "integer", "Part id.", true);
    let any = [
        id,
        ("vertices", "ids", "Vertex ids from list_elements.", false),
        ("edges", "ids", "Edge ids.", false),
        ("faces", "ids", "Face ids.", false),
    ];
    vec![
        t("cut_around", "Draw lines all around a part, so that its middle can be moved, turned or stretched. The shape does not change yet. Between four-sided faces a line goes from side to side; elsewhere it is where a cut square to the edge would leave the part. Returns the new edges; `line` in list_elements marks them. The part becomes an editable mesh and element ids change.", schema(&[
            id,
            ("edge", "integer", "The edge the lines cross.", true),
            ("count", "integer", "How many, 1-50, evenly along the edge. Default 1.", false),
            ("at", "number", "Where a single line crosses the edge, 0-1. Default 0.5.", false),
        ])),
        t("draw_inner_outline", "Draw the outline of a face once more inside it, so that its middle is a face of its own: to be pulled, moved, stretched or bridged. The shape does not change yet. Returns the faces in the middle. The part becomes an editable mesh and element ids change.", schema(&[
            id,
            ("face", "integer", "Face id from list_elements.", true),
            ("margin", "number", "Distance between the two outlines, mm.", true),
        ])),
        t("remove_elements", "Take elements away and close the part again. Faces: all faces of a hole fill it, all faces of a boss take it off. Points: the corner is cut off. Edges: only lines that were drawn. The part becomes an editable mesh and element ids change.", schema(&any)),
        t("merge_points", "Bring points, the ends of edges or the corners of faces together in one point at their middle: a top face becomes a tip, an edge a corner. Returns the vertex id. The part becomes an editable mesh and element ids change.", schema(&any)),
        t("bridge_faces", "Take two faces away and join their outlines by walls: a tunnel when they lie on two sides of a part, an arm when they face each other. Use draw_inner_outline first for a part of a face. The part becomes an editable mesh and element ids change.", schema(&[
            id,
            ("faces", "ids", "The two faces.", true),
        ])),
        t("smooth_part", "Make a part round and smooth from its rough shape by dividing its faces. Corners are drawn in, so it gets a little smaller; lines drawn close to an edge keep the surface near it. The part becomes an editable mesh and element ids change.", schema(&[
            id,
            ("steps", "integer", "1-5; each makes four faces of one. Default 2.", false),
            ("sharp", "ids", "Edges that stay sharp, such as the rim it stands on: it stays flat and gets round. Where three meet, the corner stays.", false),
        ])),
    ]
}

/// The elements that are named in the arguments.
pub(super) fn elements(args: &Value) -> Result<Vec<Element>> {
    let mut out: Vec<Element> = Vec::new();
    out.extend(arg::<Vec<u32>>(args, "vertices")?.unwrap_or_default().into_iter().map(Element::Vertex));
    out.extend(arg::<Vec<u32>>(args, "edges")?.unwrap_or_default().into_iter().map(Element::Edge));
    out.extend(arg::<Vec<u32>>(args, "faces")?.unwrap_or_default().into_iter().map(Element::Face));
    if out.is_empty() {
        return Err(bad("give at least one of `vertices`, `edges` or `faces`"));
    }
    Ok(out)
}

impl Session {
    pub(super) fn dispatch_lines(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        if !matches!(tool, "cut_around" | "draw_inner_outline" | "remove_elements" | "merge_points" | "bridge_faces" | "smooth_part") {
            return None;
        }
        Some(self.draw_and_take(tool, args))
    }

    fn draw_and_take(&mut self, tool: &str, args: &Value) -> Result<Value> {
        let id: Id = need(args, "id")?;
        let mesh = self.edit_mesh(id)?;
        let (mesh, new): (EditMesh, Value) = match tool {
            "cut_around" => {
                let (m, lines) = mesh.cut_around(need(args, "edge")?, arg(args, "count")?.unwrap_or(1), arg(args, "at")?.unwrap_or(0.5))?;
                (m, json!({"edges": lines}))
            }
            "draw_inner_outline" => {
                let (m, faces) = mesh.inner_outline(need(args, "face")?, need(args, "margin")?)?;
                (m, json!({"faces": faces}))
            }
            "remove_elements" => (mesh.remove(&elements(args)?)?, json!({})),
            "merge_points" => {
                let (m, point) = mesh.merge(&elements(args)?)?;
                (m, json!({"vertex": point}))
            }
            "bridge_faces" => {
                let [a, b] = need::<Vec<u32>>(args, "faces")?[..] else { return Err(bad("`faces` takes two face ids")) };
                (mesh.bridge(a, b)?, json!({}))
            }
            _ => (mesh.smoothed(arg(args, "steps")?.unwrap_or(2), &arg::<Vec<u32>>(args, "sharp")?.unwrap_or_default())?, json!({})),
        };
        self.doc.set_mesh(id, mesh)?;
        let mut out = self.summary(self.part(id)?, true);
        new.as_object().into_iter().flatten().for_each(|(k, v)| out[k] = v.clone());
        Ok(out)
    }
}
