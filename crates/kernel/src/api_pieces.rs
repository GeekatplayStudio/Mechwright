//! The part of the command API for the pieces a combined part is made of.

use serde_json::{Value, json};

use super::{Field, Session, ToolSpec, arg, bad, need, r3, schema};
use crate::pieces::{self, Role};
use crate::scene::Id;
use crate::shape::{Fill, Shape};
use crate::{KernelError, Result};

pub(super) const PIECE: Field = ("piece", "ids", "For a combined part: the piece that is meant, by its path from `list_pieces`, such as [1]. Leave it out for the part itself.", false);

pub(super) fn no_piece() -> KernelError {
    bad("there is no such piece; `list_pieces` gives the paths")
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let t = |name, description, input_schema, read_only| ToolSpec { name, description, input_schema, read_only };
    let id = ("id", "integer", "Id of the combined part.", true);
    let path = ("piece", "ids", "The path of the piece from `list_pieces`, such as [1], or [0, 2] for the third piece of the first.", true);
    vec![
        t("list_pieces", "The pieces a part made with `combine` (or by cutting holes) consists of: the path of each, its name, what it does (body, joined, cut, shared), its shape with all sizes, its place in the part, and whether it is left out for now.", schema(&[id]), true),
        t("change_piece", "Change one piece of a combined part without taking it apart: another size, another place, left out or back in. The part is built anew with the other pieces as they were. For a drawn outline use `change_sketch` with `piece`.", schema(&[
            id,
            path,
            ("shape", "object", "New shape parameters, in the form `list_pieces` returns.", false),
            ("position", "vec3", "Where the piece is in the part, [x, y, z] in mm from the part's own zero point along its axes.", false),
            ("rotation", "vec3", "How the piece is turned, [x, y, z] in degrees.", false),
            ("wall", "number", "Wall thickness, mm; 0 makes it solid.", false),
            ("left_out", "boolean", "true: build the part without this piece, but keep it. false: bring it back.", false),
            ("name", "string", "A name for the piece.", false),
        ]), false),
        t("copy_piece", "Copy one piece of a combined part: a second hole like the first, say. The copy does the same as the piece and has its sizes. The piece that others are cut out of cannot be copied.", schema(&[
            id,
            path,
            ("offset", "vec3", "How far from the piece the copy is, [x, y, z] in mm along the axes of the part.", true),
        ]), false),
        t("take_out_piece", "Make one piece of a combined part a part of its own again, where it is. The others stay combined. To take the whole apart use `separate`.", schema(&[id, path]), false),
    ]
}

/// What is said about the pieces of a shape.
pub fn report(shape: &Shape) -> Value {
    json!(pieces::list(shape).iter().map(|p| {
        let c = p.child;
        let role = match p.role {
            Role::Body => "body",
            Role::Joined => "joined",
            Role::Cut => "cut",
            Role::Shared => "shared",
        };
        // The pieces of one that is combined itself are in the list as well.
        let inner = matches!(c.shape, Shape::Group { .. });
        let mut v = json!({"piece": p.path, "kind": c.shape.kind(), "role": role, "position": r3(p.place.w_axis.truncate().to_array()), "rotation": r3(c.transform.rot_deg)});
        if !c.name.is_empty() {
            v["name"] = json!(c.name);
        }
        // Thousands of triangles are of no use to anybody here.
        if !inner && !matches!(c.shape, Shape::Mesh(_) | Shape::Fixed(_)) {
            v["shape"] = json!(c.shape);
        }
        if let Fill::Shell { wall, .. } = c.fill {
            v["wall"] = json!(wall);
        }
        if !c.formulas.is_empty() {
            v["formulas"] = super::named::told(&c.formulas);
        }
        if c.off {
            v["left_out"] = json!(true);
        }
        v
    }).collect::<Vec<_>>())
}

impl Session {
    pub(super) fn dispatch_pieces(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        Some(match tool {
            "list_pieces" => (|| {
                let part = self.part(need(args, "id")?)?;
                let all = report(&part.shape);
                if all.as_array().is_none_or(Vec::is_empty) {
                    return Err(bad(format!("\"{}\" is not made of pieces", part.name)));
                }
                Ok(json!({"id": part.id, "name": part.name, "pieces": all}))
            })(),
            "change_piece" => self.change_piece(args),
            "copy_piece" => (|| {
                let (id, path): (Id, Vec<usize>) = (need(args, "id")?, need(args, "piece")?);
                let offset: [f64; 3] = need(args, "offset")?;
                if !offset.iter().all(|v| v.is_finite()) {
                    return Err(bad("`offset` must be three numbers, in millimetres"));
                }
                let mut next = self.part(id)?.clone();
                let new = pieces::copy(&mut next.shape, &path, offset)?;
                self.solid(&next)?;
                let all = report(&next.shape);
                if let Some(part) = self.doc.part_mut(id) {
                    *part = next;
                }
                Ok(json!({"id": id, "copy": new, "pieces": all}))
            })(),
            "take_out_piece" => (|| {
                let (id, path): (Id, Vec<usize>) = (need(args, "id")?, need(args, "piece")?);
                self.part(id)?;
                let new = self.doc.take_out(id, &path)?;
                self.solid(self.part(id)?)?;
                Ok(json!({"id": id, "taken_out": self.summary(self.part(new)?, true), "pieces": report(&self.part(id)?.shape)}))
            })(),
            _ => return None,
        })
    }

    fn change_piece(&mut self, args: &Value) -> Result<Value> {
        let (id, path): (Id, Vec<usize>) = (need(args, "id")?, need(args, "piece")?);
        let mut next = self.part(id)?.clone();
        let piece = pieces::get_mut(&mut next.shape, &path).ok_or_else(no_piece)?;
        if let Some(shape) = arg::<Shape>(args, "shape")? {
            piece.shape = shape;
        }
        if let Some(wall) = arg::<f64>(args, "wall")? {
            if !(wall.is_finite() && wall >= 0.0) {
                return Err(bad("`wall` must be 0 (solid) or more, in millimetres"));
            }
            if wall > 0.0 && !piece.shape.supports_shell() {
                return Err(bad(format!("a {} cannot be hollow", piece.shape.kind())));
            }
            piece.fill = match piece.fill {
                _ if wall == 0.0 => Fill::Solid,
                Fill::Shell { open_top, infill, .. } => Fill::Shell { wall, open_top, infill },
                Fill::Solid => Fill::Shell { wall, open_top: true, infill: 0.0 },
            };
        }
        if let Some(turn) = arg(args, "rotation")? {
            piece.transform.rot_deg = turn;
        }
        if let Some(name) = arg(args, "name")? {
            piece.name = name;
        }
        if let Some(to) = arg(args, "position")? {
            pieces::move_to(&mut next.shape, &path, to);
        }
        if let Some(out) = arg(args, "left_out")? {
            pieces::leave_out(&mut next.shape, &path, out)?;
        }
        next.solid(self.fonts.as_ref())?;
        let mut out = self.summary(&next, true);
        out["pieces"] = report(&next.shape);
        if let Some(part) = self.doc.part_mut(id) {
            *part = next;
        }
        Ok(out)
    }
}
