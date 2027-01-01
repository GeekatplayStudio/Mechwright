//! Writing meshes for slicers and other programs. 3MF is preferred for
//! printing: it records millimetres and keeps parts separate. STL is the
//! universal fallback. OBJ and PLY go to modelling programs, GLB to
//! viewers, game engines and the web. STEP is in `step`. A pack is a ZIP with one file a part.

use std::fs::File;
use std::io::{BufWriter, Cursor, Write};
use std::path::Path;
use std::sync::Arc;

use crate::mesh::{Solid, TriMesh};
use crate::step::Exact;
use crate::{KernelError, Result, licence};

fn io(e: impl std::fmt::Display) -> KernelError {
    KernelError::Io(e.to_string())
}

/// Write to a temporary file beside the target and rename it into place, so
/// a failure never leaves a half-written file where a good one was.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("out")
    ));
    {
        let mut f = BufWriter::new(File::create(&tmp).map_err(io)?);
        f.write_all(bytes).map_err(io)?;
        f.flush().map_err(io)?;
        f.get_ref().sync_all().map_err(io)?;
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(e)
    })
}

pub fn stl_bytes(meshes: &[&TriMesh]) -> Result<Vec<u8>> {
    let mut tris = Vec::new();
    // The format has no point numbers: whatever is at one place becomes one
    // point. Parts that touch are kept apart by a hair.
    let mut all = TriMesh::default();
    for m in meshes {
        all.append(m);
    }
    let all = if meshes.len() > 1 { all.pinches_apart(Solid::PRINT_DETAIL * 2.0) } else { all };
    for m in [&all] {
        for t in &m.tris {
            let n = m.face_normal(*t);
            let v = |i: u32| stl_io::Vertex::new(m.positions[i as usize].map(|c| c as f32));
            tris.push(stl_io::Triangle {
                normal: stl_io::Normal::new([n.x as f32, n.y as f32, n.z as f32]),
                vertices: [v(t[0]), v(t[1]), v(t[2])],
            });
        }
    }
    let mut out = Vec::new();
    stl_io::write_stl(&mut out, tris.iter()).map_err(io)?;
    // The first 80 bytes are free for a note.
    let note = licence::line();
    let n = note.len().min(80);
    out[..n].copy_from_slice(&note.as_bytes()[..n]);
    Ok(out)
}

/// How a part is to be printed: its colour and, when one is set, the name
/// of its material ("PLA", "PETG").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finish {
    pub color: [u8; 3],
    pub material: Option<String>,
    /// Single surfaces that are printed otherwise.
    pub painted: Option<Arc<Paint>>,
}

/// What is painted on the surfaces of one mesh (see `surfaces`).
#[derive(Debug, PartialEq, Eq)]
pub struct Paint {
    /// The filaments that are painted with.
    pub with: Vec<Finish>,
    /// For each triangle 0 where it is as the part, or which of them it has,
    /// counted from 1.
    pub of: Vec<usize>,
}

impl Finish {
    /// The colour of a part with no colour of its own.
    pub const GREY: [u8; 3] = [185, 190, 198];

    pub fn new(color: [u8; 3], material: Option<&str>) -> Self {
        Finish { color, material: material.map(str::to_string), painted: None }
    }

    /// Only the filament of the part itself.
    fn plain(&self) -> Finish {
        Finish { painted: None, ..self.clone() }
    }
}

/// Text as it may stand in XML.
pub fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// The filaments a file is written with and what each is used for, all
/// counted from 0.
#[derive(Debug, Default)]
pub struct Slots {
    pub filaments: Vec<Finish>,
    /// The filament of each part.
    pub of: Vec<usize>,
    /// For a part with painted surfaces the filament of each triangle.
    pub painted: Vec<Option<Vec<usize>>>,
}

impl Slots {
    fn add(&mut self, finish: &Finish) -> usize {
        self.filaments.iter().position(|f| f == finish).unwrap_or_else(|| {
            self.filaments.push(finish.clone());
            self.filaments.len() - 1
        })
    }

    /// The filament of a triangle that has another than its part.
    pub fn of_triangle(&self, part: usize, triangle: usize) -> Option<usize> {
        self.painted[part].as_ref().map(|p| p[triangle]).filter(|slot| *slot != self.of[part])
    }
}

/// One filament for each colour and material in use, in order of first
/// use: that of a part before those painted on it.
fn slots(parts: &[(usize, &(String, &TriMesh))], finishes: &[Finish]) -> Slots {
    let grey = Finish::new(Finish::GREY, None);
    let mut out = Slots::default();
    for (i, (_, mesh)) in parts {
        let finish = finishes.get(*i).unwrap_or(&grey);
        let own = out.add(&finish.plain());
        // Paint is for the triangles of one mesh and no other.
        let paint = finish.painted.as_ref().filter(|p| p.of.len() == mesh.tris.len());
        let painted = paint.map(|p| {
            let with: Vec<Option<usize>> = (0..p.with.len()).map(|k| p.of.contains(&(k + 1)).then(|| out.add(&p.with[k]))).collect();
            p.of.iter().map(|n| n.checked_sub(1).and_then(|k| *with.get(k)?).unwrap_or(own)).collect()
        });
        out.of.push(own);
        out.painted.push(painted);
    }
    out
}

/// What the slicers write for a whole triangle that is painted with filament
/// `n`, counted from 1. Two bits of a hex digit say that the triangle is not
/// divided, the other two the filament; from the third on they are both set
/// and another digit follows, with 15 for "and so many more". The digits
/// stand in reverse. More than 32 filaments no slicer has.
pub fn paint_code(n: usize) -> Option<String> {
    match n {
        1 | 2 => Some((n * 4).to_string()),
        3..=17 => Some(format!("{:X}C", n - 3)),
        18..=32 => Some(format!("{:X}FC", n - 18)),
        _ => None,
    }
}

/// The filaments a 3MF of these parts is written with, in the file's order:
/// filament 1 first.
pub fn filaments(parts: &[(String, &TriMesh)], finishes: &[Finish]) -> Vec<Finish> {
    let parts: Vec<(usize, &(String, &TriMesh))> = parts.iter().enumerate().filter(|(_, p)| !p.1.tris.is_empty()).collect();
    slots(&parts, finishes).filaments
}

/// The same with what each is used for. For parts that all have something to
/// them.
pub fn slots_of(parts: &[(String, &TriMesh)], finishes: &[Finish]) -> Slots {
    slots(&parts.iter().enumerate().collect::<Vec<_>>(), finishes)
}

/// 3MF without colours: every part grey, no material named.
pub fn threemf_bytes(parts: &[(String, &TriMesh)]) -> Result<Vec<u8>> {
    threemf_finished(parts, &[])
}

/// 3MF with each part's colour and material. Parts stay separate bodies of
/// one assembly, so a slicer keeps them where the design put them.
///
/// Colours are written twice: as the standard's base materials, which every
/// reader of colour understands, and as a filament number a part in
/// `Metadata/model_settings.config`, which is what Bambu Studio and Orca
/// Slicer go by. Parts of one colour and material share a filament; the
/// material's name is in the base material's name ("PETG #1E88E5").
/// A painted surface has both on each of its triangles, the second as
/// `paint_color`.
pub fn threemf_finished(parts: &[(String, &TriMesh)], finishes: &[Finish]) -> Result<Vec<u8>> {
    threemf_plates(parts, finishes, &[])
}

/// The same with an assembly for each plate, named "Plate 2". `plates` says
/// which plate each part is on, from 0; without it there is one assembly.
pub fn threemf_plates(parts: &[(String, &TriMesh)], finishes: &[Finish], plates: &[usize]) -> Result<Vec<u8>> {
    threemf(parts, finishes, plates, None)
}

/// What makes a 3MF a project of OrcaSlicer or one of its relatives.
pub struct Project<'a> {
    /// The program and version it is written for, as that program says it.
    pub application: &'a str,
    /// The printer, the print settings and the filaments, as JSON.
    pub settings: &'a str,
    /// The least corner and the size of the printer's plate.
    pub bed: [[f64; 2]; 2],
    /// Where the middle of each plate is in the design.
    pub middle: &'a dyn Fn(usize) -> [f64; 2],
}

/// A project: the same with the settings, and with each assembly on a plate
/// of its own.
pub fn threemf_project(parts: &[(String, &TriMesh)], finishes: &[Finish], plates: &[usize], project: &Project) -> Result<Vec<u8>> {
    threemf(parts, finishes, plates, Some(project))
}

fn threemf(parts: &[(String, &TriMesh)], finishes: &[Finish], plates: &[usize], project: Option<&Project>) -> Result<Vec<u8>> {
    use std::fmt::Write as _;
    let parts: Vec<(usize, &(String, &TriMesh))> = parts.iter().enumerate().filter(|(_, p)| !p.1.tris.is_empty()).collect();
    if parts.is_empty() {
        return Err(KernelError::Empty);
    }
    let slots = slots(&parts, finishes);
    let (filaments, slot_of) = (&slots.filaments, &slots.of);
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for (k, (i, _)) in parts.iter().enumerate() {
        let plate = plates.get(*i).copied().unwrap_or(0);
        match groups.iter_mut().find(|g| g.0 == plate) {
            Some(g) => g.1.push(k),
            None => groups.push((plate, vec![k])),
        }
    }
    groups.sort_by_key(|g| g.0);
    let assembly = |g: usize| parts.len() + 1 + g;
    let materials = assembly(groups.len());

    let (space, application, format) = match project {
        Some(p) => (" xmlns:BambuStudio=\"http://schemas.bambulab.com/package/2021\"", xml(p.application), "<metadata name=\"BambuStudio:3mfVersion\">1</metadata>\n"),
        None => ("", "Mechwright Studio".into(), ""),
    };
    let mut model = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"{space}>\n<metadata name=\"Application\">{application}</metadata>\n{format}",
    );
    let _ = writeln!(model, "<metadata name=\"Description\">{}</metadata>\n<resources>", xml(&licence::line()));
    let _ = writeln!(model, "<basematerials id=\"{materials}\">");
    for f in filaments.iter() {
        let hex = format!("#{:02X}{:02X}{:02X}", f.color[0], f.color[1], f.color[2]);
        let name = match &f.material {
            Some(material) => format!("{material} {hex}"),
            None => hex.clone(),
        };
        let _ = writeln!(model, "<base name=\"{}\" displaycolor=\"{hex}FF\"/>", xml(&name));
    }
    model.push_str("</basematerials>\n");
    let mut own = Vec::with_capacity(parts.len());
    for (k, (_, (name, mesh))) in parts.iter().enumerate() {
        let (id, name) = (k + 1, xml(name));
        let _ = writeln!(model, "<object id=\"{id}\" type=\"model\" name=\"{name}\" pid=\"{materials}\" pindex=\"{}\"><mesh><vertices>", slot_of[k]);
        for p in &mesh.positions {
            let _ = writeln!(model, "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", p[0], p[1], p[2]);
        }
        model.push_str("</vertices><triangles>\n");
        for (i, t) in mesh.tris.iter().enumerate() {
            let _ = write!(model, "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"", t[0], t[1], t[2]);
            if let Some(slot) = slots.of_triangle(k, i) {
                let _ = write!(model, " pid=\"{materials}\" p1=\"{slot}\"");
                if let Some(code) = paint_code(slot + 1) {
                    let _ = write!(model, " paint_color=\"{code}\"");
                }
            }
            model.push_str("/>\n");
        }
        model.push_str("</triangles></mesh></object>\n");
        own.push(format!(
            "<part id=\"{id}\" subtype=\"normal_part\">\n<metadata key=\"name\" value=\"{name}\"/>\n<metadata key=\"extruder\" value=\"{}\"/>\n</part>\n",
            slot_of[k] + 1
        ));
    }
    let mut settings = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    let (mut build, mut laid) = (String::new(), String::new());
    for (g, (plate, members)) in groups.iter().enumerate() {
        let id = assembly(g);
        // A single assembly has no name, so a slicer shows the file's.
        let (name, key) = if groups.len() > 1 { (format!(" name=\"Plate {}\"", plate + 1), format!("<metadata key=\"name\" value=\"Plate {}\"/>\n", plate + 1)) } else { Default::default() };
        let _ = writeln!(model, "<object id=\"{id}\" type=\"model\"{name}><components>");
        let _ = write!(settings, "<object id=\"{id}\">\n{key}<metadata key=\"extruder\" value=\"{}\"/>\n", slot_of[members[0]] + 1);
        for k in members {
            let _ = writeln!(model, "<component objectid=\"{}\"/>", k + 1);
            settings.push_str(&own[*k]);
        }
        model.push_str("</components></object>\n");
        settings.push_str("</object>\n");
        let Some(p) = project else {
            let _ = write!(build, "<item objectid=\"{id}\"/>");
            continue;
        };
        // These programs have their plates in rows from the top down, as many
        // in a row as make a square, and a fifth of a plate between them.
        let row = (groups.len() as f64).sqrt().ceil() as usize;
        let reach = members.iter().flat_map(|k| &parts[*k].1.1.positions).fold([[f64::MAX; 3], [f64::MIN; 3]], |[a, b], v| [[a[0].min(v[0]), a[1].min(v[1]), a[2].min(v[2])], [b[0].max(v[0]), b[1].max(v[1]), b[2].max(v[2])]]);
        let from = (p.middle)(*plate);
        let x = p.bed[0][0] + p.bed[1][0] * (0.5 + 1.2 * (g % row) as f64) - from[0];
        let y = p.bed[0][1] + p.bed[1][1] * (0.5 - 1.2 * (g / row) as f64) - from[1];
        let _ = write!(build, "<item objectid=\"{id}\" transform=\"1 0 0 0 1 0 0 0 1 {x} {y} {}\" printable=\"1\"/>", -reach[0][2]);
        let _ = write!(
            laid,
            "<plate>\n<metadata key=\"plater_id\" value=\"{0}\"/>\n<metadata key=\"plater_name\" value=\"\"/>\n<metadata key=\"locked\" value=\"false\"/>\n<model_instance>\n<metadata key=\"object_id\" value=\"{id}\"/>\n<metadata key=\"instance_id\" value=\"0\"/>\n<metadata key=\"identify_id\" value=\"{1}\"/>\n</model_instance>\n</plate>\n",
            g + 1,
            100 + g
        );
    }
    settings.push_str(&laid);
    settings.push_str("</config>\n");
    let _ = writeln!(model, "</resources>\n<build>{build}</build>\n</model>");

    let own = project.map(|p| ("Metadata/project_settings.config", p.settings));
    archive(&[("3D/3dmodel.model", model.as_str()), ("Metadata/model_settings.config", &settings)].into_iter().chain(own).collect::<Vec<_>>())
}

/// A 3MF package of these files, the first of them the model.
pub fn archive(files: &[(&str, &str)]) -> Result<Vec<u8>> {
    const TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/><Default Extension=\"config\" ContentType=\"application/xml\"/></Types>\n";
    const RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>\n";
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in [("[Content_Types].xml", TYPES), ("_rels/.rels", RELS)].iter().chain(files) {
        zip.start_file(*name, options).map_err(io)?;
        zip.write_all(text.as_bytes()).map_err(io)?;
    }
    Ok(zip.finish().map_err(io)?.into_inner())
}

/// Wavefront OBJ: text, one named object a part, millimetres, Z up.
pub fn obj_bytes(parts: &[(String, &TriMesh)]) -> Result<Vec<u8>> {
    if parts.is_empty() {
        return Err(KernelError::Empty);
    }
    let mut out = format!("# Mechwright Studio. Units: millimetres. Z is up.\n# {}\n", licence::line());
    // OBJ counts points from 1, across the whole file.
    let mut base = 1usize;
    for (name, m) in parts {
        let clean: String = name.chars().map(|c| if c.is_whitespace() { '_' } else { c }).collect();
        out.push_str(&format!("o {clean}\n"));
        for p in &m.positions {
            out.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
        }
        for t in &m.tris {
            out.push_str(&format!("f {} {} {}\n", base + t[0] as usize, base + t[1] as usize, base + t[2] as usize));
        }
        base += m.positions.len();
    }
    Ok(out.into_bytes())
}

/// Wavefront OBJ with flat neighbouring triangles paired into four-sided
/// faces. Returns the file and the number of quads in it.
pub fn obj_quads_bytes(parts: &[(String, &TriMesh)]) -> Result<(Vec<u8>, usize)> {
    if parts.is_empty() {
        return Err(KernelError::Empty);
    }
    let mut out = format!("# Mechwright Studio. Units: millimetres. Z is up.\n# {}\n", licence::line());
    let (mut base, mut count) = (1usize, 0usize);
    for (name, m) in parts {
        let clean: String = name.chars().map(|c| if c.is_whitespace() { '_' } else { c }).collect();
        out.push_str(&format!("o {clean}\n"));
        for p in &m.positions {
            out.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
        }
        let (four, three) = crate::printcheck::quads(m);
        count += four.len();
        for q in &four {
            out.push_str(&format!("f {} {} {} {}\n", base + q[0] as usize, base + q[1] as usize, base + q[2] as usize, base + q[3] as usize));
        }
        for t in &three {
            out.push_str(&format!("f {} {} {}\n", base + t[0] as usize, base + t[1] as usize, base + t[2] as usize));
        }
        base += m.positions.len();
    }
    Ok((out.into_bytes(), count))
}

/// Stanford PLY, text form: every part in one mesh, millimetres, Z up.
pub fn ply_bytes(meshes: &[&TriMesh]) -> Result<Vec<u8>> {
    let points: usize = meshes.iter().map(|m| m.positions.len()).sum();
    let faces: usize = meshes.iter().map(|m| m.tris.len()).sum();
    if faces == 0 {
        return Err(KernelError::Empty);
    }
    let mut out = format!(
        "ply\nformat ascii 1.0\ncomment Mechwright Studio, millimetres, Z up\ncomment {}\nelement vertex {points}\nproperty double x\nproperty double y\nproperty double z\nelement face {faces}\nproperty list uchar int vertex_indices\nend_header\n",
        licence::line()
    );
    for m in meshes {
        for p in &m.positions {
            out.push_str(&format!("{} {} {}\n", p[0], p[1], p[2]));
        }
    }
    let mut base = 0usize;
    for m in meshes {
        for t in &m.tris {
            out.push_str(&format!("3 {} {} {}\n", base + t[0] as usize, base + t[1] as usize, base + t[2] as usize));
        }
        base += m.positions.len();
    }
    Ok(out.into_bytes())
}

/// Binary glTF (GLB): one mesh a part, each in its colour, with one more
/// piece for each colour painted on it. glTF is in metres with Y up, so
/// points are scaled and turned to match.
pub fn glb_bytes(parts: &[(String, &TriMesh)], finishes: &[Finish]) -> Result<Vec<u8>> {
    use serde_json::json;
    if parts.is_empty() {
        return Err(KernelError::Empty);
    }
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut meshes, mut nodes, mut materials) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, (name, m)) in parts.iter().enumerate() {
        if m.positions.is_empty() || m.tris.is_empty() {
            continue;
        }
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        let start = bin.len();
        for p in &m.positions {
            // Millimetres, Z up  ->  metres, Y up.
            let q = [(p[0] * 0.001) as f32, (p[2] * 0.001) as f32, (-p[1] * 0.001) as f32];
            for k in 0..3 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
                bin.extend_from_slice(&q[k].to_le_bytes());
            }
        }
        let points = accessors.len();
        accessors.push(json!({"bufferView": views.len(), "componentType": 5126, "count": m.positions.len(), "type": "VEC3", "min": lo, "max": hi}));
        views.push(json!({"buffer": 0, "byteOffset": start, "byteLength": bin.len() - start, "target": 34962}));
        let used = slots(&[(i, &parts[i])], finishes);
        let mut primitives = Vec::new();
        for (slot, filament) in used.filaments.iter().enumerate() {
            let from = bin.len();
            for (_, t) in m.tris.iter().enumerate().filter(|(k, _)| used.of_triangle(0, *k).unwrap_or(0) == slot) {
                t.iter().for_each(|index| bin.extend_from_slice(&index.to_le_bytes()));
            }
            // All of the part is painted over.
            if bin.len() == from {
                continue;
            }
            // Colours are stored linear, not as the screen shows them.
            let linear = filament.color.map(|v| (f64::from(v) / 255.0).powf(2.2));
            let called = if slot == 0 { name.clone() } else { format!("{name} #{:02X}{:02X}{:02X}", filament.color[0], filament.color[1], filament.color[2]) };
            primitives.push(json!({"attributes": {"POSITION": points}, "indices": accessors.len(), "material": materials.len()}));
            materials.push(json!({"name": called, "pbrMetallicRoughness": {"baseColorFactor": [linear[0], linear[1], linear[2], 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.8}}));
            accessors.push(json!({"bufferView": views.len(), "componentType": 5125, "count": (bin.len() - from) / 4, "type": "SCALAR"}));
            views.push(json!({"buffer": 0, "byteOffset": from, "byteLength": bin.len() - from, "target": 34963}));
        }
        let mesh = meshes.len();
        meshes.push(json!({"name": name, "primitives": primitives}));
        nodes.push(json!({"name": name, "mesh": mesh}));
    }
    if meshes.is_empty() {
        return Err(KernelError::Empty);
    }
    let scene: Vec<usize> = (0..nodes.len()).collect();
    let doc = json!({
        "asset": {"version": "2.0", "generator": "Mechwright Studio", "extras": {"made": licence::line()}},
        "scene": 0,
        "scenes": [{"nodes": scene}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials,
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}],
    });
    // Both chunks are padded to four bytes: text with spaces, data with zeros.
    let mut text = doc.to_string().into_bytes();
    while text.len() % 4 != 0 {
        text.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + text.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&text);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    Ok(out)
}

/// A ZIP archive of the given files, stored without compression so that
/// every unpacker reads it.
pub fn pack_bytes(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    if files.is_empty() {
        return Err(KernelError::Empty);
    }
    let mut out: Vec<u8> = Vec::new();
    let mut directory: Vec<u8> = Vec::new();
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crate::snapshot::crc32(data);
        let size = u32::try_from(data.len()).map_err(|_| KernelError::Io(format!("{name} is too large for a pack")))?;
        // What both records share: version 2.0, names in UTF-8, stored,
        // dated 1 January 1980 (the format has no "unknown").
        let mut common: Vec<u8> = Vec::new();
        common.extend_from_slice(&20u16.to_le_bytes());
        common.extend_from_slice(&0x0800u16.to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());
        common.extend_from_slice(&33u16.to_le_bytes());
        common.extend_from_slice(&crc.to_le_bytes());
        common.extend_from_slice(&size.to_le_bytes());
        common.extend_from_slice(&size.to_le_bytes());
        common.extend_from_slice(&(name.len() as u16).to_le_bytes());
        common.extend_from_slice(&0u16.to_le_bytes());

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&common);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);

        directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        directory.extend_from_slice(&20u16.to_le_bytes());
        directory.extend_from_slice(&common);
        // No comment, first disk, no attributes.
        directory.extend_from_slice(&[0u8; 2 + 2 + 2 + 4]);
        directory.extend_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend_from_slice(&directory);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    ThreeMf,
    Stl,
    Obj,
    Glb,
    Ply,
    Step,
}

/// Every mesh format, with its file extension and what it is for.
pub const FORMATS: [(Format, &str, &str); 6] = [
    (Format::ThreeMf, "3mf", "3MF: for slicers; keeps millimetres, separate parts, and each part's colour and material"),
    (Format::Stl, "stl", "STL: read by everything; one merged mesh"),
    (Format::Obj, "obj", "OBJ: for modelling programs; keeps part names"),
    (Format::Glb, "glb", "GLB (binary glTF): for viewers, the web and game engines; keeps colours"),
    (Format::Ply, "ply", "PLY: for scanning and mesh tools; one merged mesh"),
    (Format::Step, "step", "STEP (AP214): for other CAD programs; solids with part names and colours. Flat faces are exact; holes, shafts, cones, balls and rounded edges are truly round; threads, tooth flanks and free shapes are written as narrow flat faces"),
];

impl Format {
    /// The format an extension names, without the dot, in any case.
    pub fn from_extension(ext: &str) -> Option<Format> {
        let ext = ext.to_ascii_lowercase();
        let ext = if ext == "stp" { "step" } else { &ext };
        FORMATS.iter().find(|f| f.1 == ext).map(|f| f.0)
    }

    pub fn from_path(path: &Path) -> Format {
        path.extension().and_then(|e| e.to_str()).and_then(Format::from_extension).unwrap_or(Format::ThreeMf)
    }

    /// Whether a surface can have another colour than its part in it.
    pub fn keeps_paint(self) -> bool {
        matches!(self, Format::ThreeMf | Format::Glb)
    }

    pub fn extension(self) -> &'static str {
        FORMATS.iter().find(|f| f.0 == self).map_or("3mf", |f| f.1)
    }
}

/// The parts as one file of the given format. `finishes`, one a part, are
/// used by the formats that keep them; it may be shorter than `parts`.
pub fn bytes(format: Format, parts: &[(String, &TriMesh)], finishes: &[Finish]) -> Result<Vec<u8>> {
    bytes_exact(format, parts, finishes, &[])
}

/// The same for parts of which some are plain round shapes: STEP writes
/// those with true round faces. `exacts` has one entry a part, or none.
pub fn bytes_exact(format: Format, parts: &[(String, &TriMesh)], finishes: &[Finish], exacts: &[Option<Exact>]) -> Result<Vec<u8>> {
    let merged = || parts.iter().map(|(_, m)| *m).collect::<Vec<_>>();
    let file = match format {
        Format::Stl => stl_bytes(&merged()),
        Format::ThreeMf => threemf_finished(parts, finishes),
        Format::Obj => obj_bytes(parts),
        Format::Glb => glb_bytes(parts, finishes),
        Format::Ply => ply_bytes(&merged()),
        Format::Step => crate::step::bytes(parts, finishes, exacts),
    }?;
    if matches!(format, Format::Stl | Format::ThreeMf | Format::Obj) {
        read_back(format, &file, parts)?;
    }
    Ok(file)
}

/// Read a finished file as a slicer would, in 32-bit numbers with points
/// merged by place, and make sure it still holds the same closed bodies.
fn read_back(format: Format, file: &[u8], parts: &[(String, &TriMesh)]) -> Result<()> {
    // An open surface, such as a mesh that is being repaired, is not made
    // worse by writing it.
    if parts.iter().any(|p| !p.1.report().is_printable()) {
        return Ok(());
    }
    let wrong = |what: &str| KernelError::Internal(format!("the {} file did not read back as it was written ({what}); it was not saved", format.extension().to_uppercase()));
    let back = crate::import::read_bytes(format.extension(), file, "file".into())?;
    if format != Format::Stl && back.len() != parts.len() {
        return Err(wrong("parts are missing"));
    }
    let (mut volume, mut area) = (0.0, 0.0);
    for (_, mesh) in parts {
        let size = mesh.report();
        volume += size.volume;
        area += mesh.tris.iter().map(|t| (mesh.p(t[1]) - mesh.p(t[0])).cross(mesh.p(t[2]) - mesh.p(t[0])).length() / 2.0).sum::<f64>();
    }
    let mut read = 0.0;
    for (name, mesh) in &back {
        let report = mesh.merged().without_films().separated().report();
        if !report.is_printable() {
            return Err(wrong(&format!("{name} is not closed")));
        }
        read += report.volume;
    }
    if (read - volume).abs() > area * Solid::PRINT_DETAIL * 4.0 + volume * 1e-4 {
        return Err(wrong("the volume is different"));
    }
    Ok(())
}

/// A ZIP with the text of one of its files changed. `change` gives the new
/// text, or nothing to leave the whole ZIP as it is.
pub fn change_in_zip(file: &[u8], name: &str, change: &dyn Fn(&str) -> Option<String>) -> Result<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(file)).map_err(io)?;
    let mut text = String::new();
    match archive.by_name(name) {
        Ok(mut entry) => std::io::Read::read_to_string(&mut entry, &mut text).map_err(io)?,
        Err(_) => return Ok(file.to_vec()),
    };
    let Some(new) = change(&text) else { return Ok(file.to_vec()) };
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).map_err(io)?;
        if entry.name().map_err(io)? == name {
            out.start_file(name, options).map_err(io)?;
            out.write_all(new.as_bytes()).map_err(io)?;
        } else {
            out.raw_copy_file(entry).map_err(io)?;
        }
    }
    Ok(out.finish().map_err(io)?.into_inner())
}

/// A file name that is safe everywhere, from a part's name.
pub fn safe_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if clean.is_empty() { "part".to_string() } else { clean }
}

/// A file that is not written yet: its name and what is in it.
pub type NamedFile = (String, Vec<u8>);

/// One file a part, in the given format.
pub fn part_files(format: Format, parts: &[(String, &TriMesh)], finishes: &[Finish], exacts: &[Option<Exact>]) -> Result<Vec<NamedFile>> {
    let mut files = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let finish = finishes.get(i).map(std::slice::from_ref).unwrap_or_default();
        let exact = exacts.get(i).map(std::slice::from_ref).unwrap_or_default();
        let data = bytes_exact(format, std::slice::from_ref(part), finish, exact)?;
        files.push((format!("{:02}_{}.{}", i + 1, safe_name(&part.0), format.extension()), data));
    }
    Ok(files)
}

/// Which plate each part stands on, from 0.
pub fn plates_of(parts: &[(String, &TriMesh)], plates: &crate::scene::Plates) -> Vec<usize> {
    parts.iter().map(|(_, m)| {
        let (lo, hi) = m.positions.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
        plates.at((lo + hi) / 2.0)
    }).collect()
}

/// A text file out of a ZIP archive.
pub fn text_in_zip(file: &[u8], name: &str) -> Option<String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(file)).ok()?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut archive.by_name(name).ok()?, &mut text).ok()?;
    Some(text)
}

/// One file for each plate, with the middle of that plate at the origin.
pub fn plate_files(format: Format, parts: &[(String, &TriMesh)], finishes: &[Finish], exacts: &[Option<Exact>], plates: &crate::scene::Plates) -> Result<Vec<NamedFile>> {
    let on = plates_of(parts, plates);
    let mut files = Vec::new();
    for plate in 0..plates.count as usize {
        let members: Vec<usize> = (0..parts.len()).filter(|i| on[*i] == plate).collect();
        if members.is_empty() {
            continue;
        }
        let back = plates.middle(plate);
        let meshes: Vec<(String, TriMesh)> = members.iter().map(|i| {
            let mut mesh = parts[*i].1.clone();
            mesh.positions.iter_mut().for_each(|p| p[0] -= back);
            (parts[*i].0.clone(), mesh)
        }).collect();
        let own: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
        let finishes: Vec<Finish> = members.iter().filter_map(|i| finishes.get(*i).cloned()).collect();
        let shift = glam::DMat4::from_translation(glam::DVec3::new(-back, 0.0, 0.0));
        let exacts: Vec<Option<Exact>> = members.iter().map(|i| exacts.get(*i).copied().flatten().map(|e| Exact { pose: shift * e.pose, ..e })).collect();
        files.push((format!("plate_{}.{}", plate + 1, format.extension()), bytes_exact(format, &own, &finishes, &exacts)?));
    }
    Ok(files)
}

/// One file a part, in the given format, as a ZIP pack.
pub fn pack(format: Format, parts: &[(String, &TriMesh)], finishes: &[Finish]) -> Result<Vec<u8>> {
    pack_bytes(&part_files(format, parts, finishes, &[])?)
}

/// The parts of one colour and material. Painted surfaces stay with the part
/// they are on.
pub struct ColourGroup {
    pub finish: Finish,
    /// Which of the parts, by their place in the list.
    pub members: Vec<usize>,
    /// The heights between which the colour is used.
    pub from_z: f64,
    pub to_z: f64,
}

pub fn colour_groups(parts: &[(String, &TriMesh)], finishes: &[Finish]) -> Vec<ColourGroup> {
    let mut groups: Vec<ColourGroup> = Vec::new();
    for (i, ((_, mesh), finish)) in parts.iter().zip(finishes).enumerate() {
        let (low, high) = mesh.positions.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p[2]), h.max(p[2])));
        match groups.iter_mut().find(|g| g.finish == finish.plain()) {
            Some(g) => {
                g.members.push(i);
                g.from_z = g.from_z.min(low);
                g.to_z = g.to_z.max(high);
            }
            None => groups.push(ColourGroup { finish: finish.plain(), members: vec![i], from_z: low, to_z: high }),
        }
    }
    groups
}

/// One file a colour, all in the same position so that they line up in the
/// slicer, and last a text that says which is which. The files are in the
/// order of `groups`.
pub fn colour_files(format: Format, parts: &[(String, &TriMesh)], finishes: &[Finish], groups: &[ColourGroup], exacts: &[Option<Exact>]) -> Result<Vec<NamedFile>> {
    let mut notes = format!("One {} per colour. Load them all into the slicer together, as one object with parts, so they keep their places.\n\n", format.extension().to_uppercase());
    let mut files = Vec::new();
    for (n, g) in groups.iter().enumerate() {
        let own: Vec<(String, &TriMesh)> = g.members.iter().map(|i| parts[*i].clone()).collect();
        let finishes: Vec<Finish> = g.members.iter().map(|i| finishes[*i].clone()).collect();
        let c = g.finish.color;
        let colour = format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        let material = g.finish.material.clone().unwrap_or_else(|| "no material set".into());
        let file = format!("{:02}_{}_{colour}.{}", n + 1, safe_name(&material), format.extension());
        let names: Vec<&str> = own.iter().map(|p| p.0.as_str()).collect();
        notes.push_str(&format!("{file}\n  colour #{colour}, {material}\n  used from Z {:.2} to {:.2} mm\n  parts: {}\n\n", g.from_z, g.to_z, names.join(", ")));
        let exacts: Vec<Option<Exact>> = g.members.iter().map(|i| exacts.get(*i).copied().flatten()).collect();
        files.push((file, bytes_exact(format, &own, &finishes, &exacts)?));
    }
    if !format.keeps_paint() && finishes.iter().any(|f| f.painted.is_some()) {
        notes.push_str("Some surfaces are painted in another colour. They are not in these files: each part is whole, in its own colour. A 3MF keeps them.\n\n");
    }
    notes.push_str("With one nozzle and no filament changer, colours can only be swapped by height: pause at the height where the next colour starts. Colours whose heights overlap need a changer or separate prints.\n");
    files.push(("colours.txt".into(), notes.into_bytes()));
    Ok(files)
}

pub fn export(path: &Path, parts: &[(String, &TriMesh)]) -> Result<()> {
    export_colored(path, parts, &[])
}

/// Write the parts to `path` in the format its extension names.
pub fn export_colored(path: &Path, parts: &[(String, &TriMesh)], finishes: &[Finish]) -> Result<()> {
    licence::write(path, &bytes(Format::from_path(path), parts, finishes)?)
}
