//! Everything needed to show, give away or sell a model, in one folder: the
//! files to print, pictures, a drawing, and a text that is ready to paste.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Session, ToolSpec, arg, bad, more, need, r3, round, schema};
use crate::scene::{Id, JointKind};
use crate::snapshot::{View, png, render};
use crate::{KernelError, Result, TriMesh, drawing, export, licence};

/// Pictures in one round of a moving one.
const FRAMES: u32 = 36;
/// A drawing of more parts than this gives the sizes over all only.
const DRAWN_IN_FULL: usize = 4;

pub(super) fn tools() -> Vec<ToolSpec> {
    vec![ToolSpec {
        name: "export_package",
        description: "Write everything needed to publish or sell a model into one folder: the model as a coloured 3MF, one STL per part, a drawing with sizes (SVG), pictures from five sides, a moving picture of it turning round and, when it has joints, of it at work, and a listing text (title, summary, description, parts table, sizes, weight and time to print, what has to be bought, tags, licence) ready to paste into MakerWorld, Printables, Cults3D, Thingiverse or Gumroad.",
        input_schema: schema(&[
            ("folder", "string", "Absolute path of the folder to write. It is created if missing.", true),
            ("title", "string", "Name of the model as buyers see it.", false),
            ("summary", "string", "One sentence for the top of the listing.", false),
            ("description", "string", "The full description. Left out, the listing holds a prompt to fill in.", false),
            ("author", "string", "Designer or studio name.", false),
            ("license", "string", "Licence line. Default: personal use, no resale of the files.", false),
            ("price", "string", "Price for a shop listing, such as \"$6\". Left out for free models.", false),
            ("tags", "strings", "Search tags.", false),
            ("print_notes", "string", "Printer, material, layer height, supports and other advice for whoever prints it.", false),
            ("moving", "boolean", "Write the moving pictures (GIF). Default true.", false),
            ("drawing", "boolean", "Write the drawing with sizes. Default true.", false),
        ]),
        read_only: false,
    }]
}

/// How a joint is shown at work: the way it goes, and whether it comes back.
fn way(kind: JointKind, limits: Option<(f64, f64)>) -> Option<(f64, f64, bool)> {
    match limits {
        Some((min, max)) if max - min > 1e-6 => Some((min, max, max - min < 359.0 || kind == JointKind::Slider)),
        Some(_) => None,
        None => (kind == JointKind::Hinge).then_some((0.0, 360.0, false)),
    }
}

impl Session {
    /// Tools defined in this file; `None` when the name is not one of them.
    pub(super) fn dispatch_published(&mut self, tool: &str, args: &Value) -> Option<Result<Value>> {
        (tool == "export_package").then(|| self.export_package(args))
    }

    /// The joint that moves the most of the others, and its way.
    fn shown_at_work(&self) -> Option<(Id, f64, f64, bool)> {
        let leads = |id: Id| self.doc.links.iter().filter(|l| l.driver == id).count();
        self.doc
            .joints
            .iter()
            .filter(|j| !self.doc.links.iter().any(|l| l.driven == j.id) && self.doc.part(j.part).is_some_and(|p| p.visible))
            .filter_map(|j| way(j.kind, j.limited.then_some((j.min, j.max))).map(|w| (j.id, w)))
            .rev()
            .max_by_key(|(id, _)| leads(*id))
            .map(|(id, (from, to, back))| (id, from, to, back))
    }

    fn export_package(&mut self, args: &Value) -> Result<Value> {
        let folder: PathBuf = need::<String>(args, "folder")?.into();
        let text = |key: &str| arg::<String>(args, key).map(Option::unwrap_or_default);
        let title = arg::<String>(args, "title")?.unwrap_or_else(|| "Untitled model".to_string());
        let (summary, description, author, price, notes) = (text("summary")?, text("description")?, text("author")?, text("price")?, text("print_notes")?);
        let license = arg::<String>(args, "license")?.unwrap_or_else(|| "Personal use only. Do not share or resell the files.".to_string());
        let tags: Vec<String> = arg(args, "tags")?.unwrap_or_default();
        let (moving, drawn_up) = (arg::<bool>(args, "moving")?.unwrap_or(true), arg::<bool>(args, "drawing")?.unwrap_or(true));

        let (mut rows, mut meshes, mut colors, mut drawn, mut looks, mut solids) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut lo, mut hi, mut volume) = (glam::DVec3::splat(f64::MAX), glam::DVec3::splat(f64::MIN), 0.0);
        let mut shades = BTreeSet::new();
        for part in self.doc.parts.iter().filter(|p| p.visible && p.shape.is_printed()) {
            let world = self.solid(&part.at_rest())?.transformed(&self.doc.pose(part));
            let mesh = world.print_mesh();
            if !mesh.report().is_printable() {
                return Err(bad(format!("part {} ({}) is not a closed solid; run check_mesh and fix it before packaging", part.id, part.name)));
            }
            let (a, b) = world.bounds();
            lo = lo.min(a);
            hi = hi.max(b);
            volume += world.volume();
            let shade = format!("#{:02x}{:02x}{:02x}", part.color[0], part.color[1], part.color[2]);
            shades.insert(shade.clone());
            shades.extend(part.surfaces.iter().map(|s| format!("#{:02x}{:02x}{:02x}", s.color[0], s.color[1], s.color[2])));
            rows.push(json!({"id": part.id, "name": part.name, "size_mm": r3((b - a).to_array()), "color": shade, "material": part.material.clone().unwrap_or_default()}));
            let seen = world.mesh();
            looks.push(part.finish_on(&seen, &self.doc.pose(part)));
            drawn.push((seen, part.color));
            colors.push(part.finish_on(&mesh, &self.doc.pose(part)));
            meshes.push((part.name.clone(), mesh));
            solids.push(world);
        }
        if meshes.is_empty() {
            return Err(KernelError::Empty);
        }
        // What it weighs, and what has to be bought for it.
        let list = self.dispatch_plain("parts_list", &json!({}))?;
        for row in &mut rows {
            let of = list["parts"].as_array().into_iter().flatten().find(|p| p["id"] == row["id"]);
            row["weight_g"] = of.map_or(Value::Null, |p| p["weight_g"].clone());
            row.as_object_mut().map(|r| r.remove("id"));
        }
        let to_buy: Vec<Value> = list["to_buy"].as_array().into_iter().flatten().map(|b| json!({"name": b["name"], "size": b["size"], "count": b["count"]})).collect();

        let make = |p: &Path| std::fs::create_dir_all(p).map_err(|e| bad(format!("cannot make the folder {}: {e}", p.display())));
        let (pictures, files) = (folder.join("images"), folder.join("files"));
        make(&pictures)?;
        make(&files.join("parts"))?;
        let slug = export::safe_name(&title);
        let refs: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
        export::export_colored(&files.join(format!("{slug}.3mf")), &refs, &colors)?;
        for (i, part) in refs.iter().enumerate() {
            let file = files.join("parts").join(format!("{:02}_{}.stl", i + 1, export::safe_name(&part.0)));
            export::export_colored(&file, std::slice::from_ref(part), &colors[i..=i])?;
        }
        // One that cannot be drawn up is no reason to write nothing.
        let sheet = if drawn_up { drawing::sheet(&solids, &title, "", drawing::Options { russian: false, plain: solids.len() > DRAWN_IN_FULL }).ok() } else { None };
        if let Some(sheet) = &sheet {
            licence::write(&files.join("drawing.svg"), sheet.svg.as_bytes())?;
        }

        // The parts pushed apart, to show how it goes together.
        let apart = (drawn.len() > 1).then(|| {
            let mut apart = drawn.clone();
            more::explode(&mut apart, 0.6);
            more::in_colours(apart, &looks)
        });
        let drawn = more::in_colours(drawn, &looks);
        let mut images = Vec::new();
        for (i, name) in ["iso", "front", "right", "back", "top"].iter().enumerate() {
            let (az, el) = View::named(name).unwrap_or((35.0, 25.0));
            let view = View { azimuth_deg: az, elevation_deg: el, width: 1024, height: 768, ..View::default() };
            let file = pictures.join(format!("{:02}_{name}.png", i + 1));
            export::write_atomic(&file, &png(&render(&drawn, &view), view.width, view.height))?;
            images.push(file);
        }
        if let Some(apart) = apart {
            let view = View { width: 1024, height: 768, ..View::default() };
            let file = pictures.join("06_exploded.png");
            export::write_atomic(&file, &png(&render(&apart, &view), view.width, view.height))?;
            images.push(file);
        }
        let mut moves = Vec::new();
        if moving {
            let size = json!({"width": 640, "height": 480, "frames": FRAMES});
            let with = |more: Value| {
                let mut all = size.clone();
                if let (Some(all), Some(more)) = (all.as_object_mut(), more.as_object()) {
                    all.extend(more.clone());
                }
                all
            };
            let round = pictures.join("turntable.gif");
            self.dispatch_plain("animate", &with(json!({"path": round})))?;
            moves.push(round);
            if let Some((joint, from, to, back)) = self.shown_at_work() {
                let work = pictures.join("at_work.gif");
                self.dispatch_plain("animate", &with(json!({"path": work, "joint": joint, "from": from, "to": to, "there_and_back": back})))?;
                moves.push(work);
            }
        }

        let size = hi - lo;
        let (grams, hours) = (list["total_weight_g"].as_f64().unwrap_or(0.0), list["print_time_hours"].as_f64().unwrap_or(0.0));
        let mut md = format!("# {title}\n\n");
        if !summary.is_empty() {
            md += &format!("{summary}\n\n");
        }
        if !author.is_empty() {
            md += &format!("By {author}\n\n");
        }
        md += "## Description\n\n";
        md += if description.is_empty() { "(Say what it is, who it is for, and what makes it worth printing.)" } else { description.as_str() };
        md += &format!("\n\n## At a glance\n\n- Size: {:.0} x {:.0} x {:.0} mm\n- Parts to print: {}\n- Colours: {}\n- Filament: about {grams:.0} g\n- Time to print: about {hours:.1} hours\n", size.x, size.y, size.z, rows.len(), shades.len());
        if !price.is_empty() {
            md += &format!("- Price: {price}\n");
        }
        if !to_buy.is_empty() {
            md += "\n## You also need\n\n";
            for b in &to_buy {
                let (name, size) = (b["name"].as_str().unwrap_or(""), b["size"].as_str().unwrap_or(""));
                // Many names say the size already.
                let size = if size.is_empty() || name.contains(&size.replace('×', "x")) { String::new() } else { format!(" ({size} mm)") };
                md += &format!("- {} x {name}{size}\n", b["count"]);
            }
        }
        md += "\n## Printing\n\n";
        md += if notes.is_empty() { "(Printer, material, layer height, supports, anything to watch for.)" } else { notes.as_str() };
        md += "\n\n## Parts\n\n| Part | Size, mm | Colour | Material | Weight, g |\n| --- | --- | --- | --- | --- |\n";
        // A bar in a name would begin another column.
        let cell = |v: &Value| v.as_str().map_or_else(|| v.to_string(), |s| s.replace('|', "/"));
        for r in &rows {
            let s = [0, 1, 2].map(|i| r["size_mm"][i].as_f64().unwrap_or(0.0));
            md += &format!("| {} | {:.1} x {:.1} x {:.1} | {} | {} | {} |\n", cell(&r["name"]), s[0], s[1], s[2], cell(&r["color"]), cell(&r["material"]), cell(&r["weight_g"]));
        }
        md += "\nWeight and time are worked out from the shapes with 15 % infill. Put in the figures of your slicer.\n";
        md += &format!("\n## In this package\n\n- `files/{slug}.3mf`: the whole model with colours, for slicers\n- `files/parts/`: one STL per part{}\n", if looks.iter().any(|l| l.painted.is_some()) { ", without the colours of single surfaces" } else { "" });
        if sheet.is_some() {
            md += "- `files/drawing.svg`: a drawing with sizes, to open in a browser and print\n";
        }
        md += "- `images/`: pictures from five sides, and the parts pushed apart when there are several; use `01_iso.png` as the cover\n";
        for (file, what) in moves.iter().zip(["the model turning all the way round", "the model at work"]) {
            md += &format!("- `images/{}`: {what}\n", file.file_name().unwrap_or_default().to_string_lossy());
        }
        if !tags.is_empty() {
            md += &format!("\n## Tags\n\n{}\n", tags.join(", "));
        }
        md += &format!("\n## Licence\n\n{license}\n");
        md += "\n## Posting it\n\n- MakerWorld, Printables, Thingiverse, Cults3D: paste the title, summary and description, upload the 3MF and the pictures, add the tags.\n- Gumroad or another shop: zip the `files` folder as the product, use the pictures as cover and gallery, and paste the description.\n- Add at least one photo of a real print before you publish: buyers trust photos more than renders.\n";
        export::write_atomic(&folder.join("LISTING.md"), md.as_bytes())?;
        let data = json!({"title": title, "summary": summary, "description": description, "author": author, "license": license, "price": price, "tags": tags, "print_notes": notes,
            "size_mm": r3(size.to_array()), "volume_cm3": round(volume / 1000.0), "weight_g": list["total_weight_g"], "print_time_hours": list["print_time_hours"], "colors": shades, "parts": rows, "to_buy": to_buy});
        export::write_atomic(&folder.join("listing.json"), serde_json::to_string_pretty(&data).unwrap_or_default().as_bytes())?;
        images.extend(moves);
        Ok(json!({"folder": folder, "model": files.join(format!("{slug}.3mf")), "parts": rows.len(), "images": images, "drawing": sheet.map(|_| files.join("drawing.svg")), "listing": folder.join("LISTING.md")}))
    }
}
