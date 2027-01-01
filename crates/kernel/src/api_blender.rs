//! The design as a script for Blender in the command API.

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, need, schema};
use crate::scene::Id;
use crate::{Result, blender};

pub(super) fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "export_blender_script",
        description: "Write the design as a Python script that builds the same parts again in Blender (tested on 5.0 to 5.3, no add-on): parts from their measurements and steps where they were made that way, all others as their exact surface, with names, places, colours (of painted surfaces too), groups, joints and links. The script compares what it built with the volume, surface and size here. The user runs it in Blender's Scripting tab. To look at the design in Blender at once, a .glb from `export` is quicker.",
        input_schema: schema(&[
            ("path", "string", "Absolute path ending in .py.", true),
            ("parts", "ids", "Only these parts. Default: all, hidden and bought ones included.", false),
            ("title", "string", "Name of the design in Blender; running a script again replaces what one with the same title made before. Default: the project's name.", false),
        ]),
        read_only: false,
    }]
}

impl Session {
    pub(super) fn dispatch_blender(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        (tool == "export_blender_script").then(|| self.export_blender_script(args))
    }

    fn export_blender_script(&mut self, args: &Value) -> Result<Value> {
        let path: std::path::PathBuf = need::<String>(args, "path")?.into();
        if !path.is_absolute() || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("py")) {
            return Err(bad("`path` must be a full path ending in .py"));
        }
        let ids = arg::<Vec<Id>>(args, "parts")?;
        for id in ids.iter().flatten() {
            self.part(*id)?;
        }
        let title = arg::<String>(args, "title")?.or_else(|| self.path.as_ref()?.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_default();
        let made = blender::script(&self.doc, &title, ids.as_deref(), self.fonts.as_ref())?;
        crate::licence::write(&path, made.text.as_bytes())?;
        let mut out = json!({"path": path, "parts": made.parts, "from_steps": made.from_steps, "as_surface": made.as_surface, "joints": made.joints});
        // Like GLB, it keeps what is painted: only what is gone is missing.
        let all: Vec<Id> = ids.unwrap_or_else(|| self.doc.parts.iter().map(|p| p.id).collect());
        if let Some(note) = self.paint_lost(&all, crate::export::Format::Glb) {
            out["note"] = json!(note);
        }
        if !made.left_out.is_empty() {
            out["left_out"] = json!(made.left_out);
        }
        Ok(out)
    }
}
