//! Writing meshes for slicers and other programs. 3MF is preferred for
//! printing: it records millimetres and keeps parts separate. STL is the
//! universal fallback. OBJ and PLY go to modelling programs, GLB to
//! viewers, game engines and the web. A pack is a ZIP with one file a part.

use std::fs::File;
use std::io::{BufWriter, Cursor, Write};
use std::path::Path;

use crate::mesh::TriMesh;
use crate::{KernelError, Result};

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
    for m in meshes {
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
    Ok(out)
}

pub fn threemf_bytes(parts: &[(String, &TriMesh)]) -> Result<Vec<u8>> {
    use threemf::model::{Item, Mesh, Model, Object, Triangle, Triangles, Vertex, Vertices};
    let mut model: Option<Model> = None;
    for (i, (name, m)) in parts.iter().enumerate() {
        let mesh = Mesh {
            vertices: Vertices {
                vertex: m.positions.iter().map(|p| Vertex { x: p[0], y: p[1], z: p[2] }).collect(),
            },
            triangles: Triangles {
                triangle: m
                    .tris
                    .iter()
                    .map(|t| Triangle { v1: t[0] as usize, v2: t[1] as usize, v3: t[2] as usize })
                    .collect(),
            },
        };
        match &mut model {
            None => {
                let mut md: Model = mesh.into();
                md.resources.object[0].name = Some(name.clone());
                model = Some(md);
            }
            Some(md) => {
                let id = i + 1;
                md.resources.object.push(Object {
                    id,
                    name: Some(name.clone()),
                    mesh: Some(mesh),
                    ..Default::default()
                });
                let item = Item { objectid: id, transform: None, partnumber: None };
                md.build.item.push(item);
            }
        }
    }
    let model = model.ok_or(KernelError::Empty)?;
    let mut buf = Cursor::new(Vec::new());
    threemf::write(&mut buf, model).map_err(io)?;
    Ok(buf.into_inner())
}

/// Wavefront OBJ: text, one named object a part, millimetres, Z up.
pub fn obj_bytes(parts: &[(String, &TriMesh)]) -> Result<Vec<u8>> {
    if parts.is_empty() {
        return Err(KernelError::Empty);
    }
    let mut out = String::from("# Mechwright Studio. Units: millimetres. Z is up.\n");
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

/// Stanford PLY, text form: every part in one mesh, millimetres, Z up.
pub fn ply_bytes(meshes: &[&TriMesh]) -> Result<Vec<u8>> {
    let points: usize = meshes.iter().map(|m| m.positions.len()).sum();
    let faces: usize = meshes.iter().map(|m| m.tris.len()).sum();
    if faces == 0 {
        return Err(KernelError::Empty);
    }
    let mut out = format!(
        "ply\nformat ascii 1.0\ncomment Mechwright Studio, millimetres, Z up\nelement vertex {points}\nproperty double x\nproperty double y\nproperty double z\nelement face {faces}\nproperty list uchar int vertex_indices\nend_header\n"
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

/// Binary glTF (GLB): one mesh a part, each in its colour. glTF is in
/// metres with Y up, so points are scaled and turned to match.
pub fn glb_bytes(parts: &[(String, &TriMesh)], colors: &[[u8; 3]]) -> Result<Vec<u8>> {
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
        let middle = bin.len();
        for t in &m.tris {
            for index in t {
                bin.extend_from_slice(&index.to_le_bytes());
            }
        }
        let view = views.len();
        views.push(json!({"buffer": 0, "byteOffset": start, "byteLength": middle - start, "target": 34962}));
        views.push(json!({"buffer": 0, "byteOffset": middle, "byteLength": bin.len() - middle, "target": 34963}));
        let accessor = accessors.len();
        accessors.push(json!({"bufferView": view, "componentType": 5126, "count": m.positions.len(), "type": "VEC3", "min": lo, "max": hi}));
        accessors.push(json!({"bufferView": view + 1, "componentType": 5125, "count": m.tris.len() * 3, "type": "SCALAR"}));
        let c = colors.get(i).copied().unwrap_or([185, 190, 198]);
        // Colours are stored linear, not as the screen shows them.
        let linear = c.map(|v| (f64::from(v) / 255.0).powf(2.2));
        let material = materials.len();
        materials.push(json!({"name": name, "pbrMetallicRoughness": {"baseColorFactor": [linear[0], linear[1], linear[2], 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.8}}));
        let mesh = meshes.len();
        meshes.push(json!({"name": name, "primitives": [{"attributes": {"POSITION": accessor}, "indices": accessor + 1, "material": material}]}));
        nodes.push(json!({"name": name, "mesh": mesh}));
    }
    if meshes.is_empty() {
        return Err(KernelError::Empty);
    }
    let scene: Vec<usize> = (0..nodes.len()).collect();
    let doc = json!({
        "asset": {"version": "2.0", "generator": "Mechwright Studio"},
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
}

/// Every mesh format, with its file extension and what it is for.
pub const FORMATS: [(Format, &str, &str); 5] = [
    (Format::ThreeMf, "3mf", "3MF: for slicers; keeps millimetres and separate parts"),
    (Format::Stl, "stl", "STL: read by everything; one merged mesh"),
    (Format::Obj, "obj", "OBJ: for modelling programs; keeps part names"),
    (Format::Glb, "glb", "GLB (binary glTF): for viewers, the web and game engines; keeps colours"),
    (Format::Ply, "ply", "PLY: for scanning and mesh tools; one merged mesh"),
];

impl Format {
    /// The format an extension names, without the dot, in any case.
    pub fn from_extension(ext: &str) -> Option<Format> {
        let ext = ext.to_ascii_lowercase();
        FORMATS.iter().find(|f| f.1 == ext).map(|f| f.0)
    }

    pub fn from_path(path: &Path) -> Format {
        path.extension().and_then(|e| e.to_str()).and_then(Format::from_extension).unwrap_or(Format::ThreeMf)
    }

    pub fn extension(self) -> &'static str {
        FORMATS.iter().find(|f| f.0 == self).map_or("3mf", |f| f.1)
    }
}

/// The parts as one file of the given format. `colors`, one a part, are
/// used by the formats that keep them; it may be shorter than `parts`.
pub fn bytes(format: Format, parts: &[(String, &TriMesh)], colors: &[[u8; 3]]) -> Result<Vec<u8>> {
    let merged = || parts.iter().map(|(_, m)| *m).collect::<Vec<_>>();
    match format {
        Format::Stl => stl_bytes(&merged()),
        Format::ThreeMf => threemf_bytes(parts),
        Format::Obj => obj_bytes(parts),
        Format::Glb => glb_bytes(parts, colors),
        Format::Ply => ply_bytes(&merged()),
    }
}

/// A file name that is safe everywhere, from a part's name.
pub fn safe_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if clean.is_empty() { "part".to_string() } else { clean }
}

/// One file a part, in the given format, as a ZIP pack.
pub fn pack(format: Format, parts: &[(String, &TriMesh)], colors: &[[u8; 3]]) -> Result<Vec<u8>> {
    let mut files = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let color = colors.get(i).copied().map(|c| vec![c]).unwrap_or_default();
        let data = bytes(format, std::slice::from_ref(part), &color)?;
        files.push((format!("{:02}_{}.{}", i + 1, safe_name(&part.0), format.extension()), data));
    }
    pack_bytes(&files)
}

pub fn export(path: &Path, parts: &[(String, &TriMesh)]) -> Result<()> {
    export_colored(path, parts, &[])
}

/// Write the parts to `path` in the format its extension names.
pub fn export_colored(path: &Path, parts: &[(String, &TriMesh)], colors: &[[u8; 3]]) -> Result<()> {
    write_atomic(path, &bytes(Format::from_path(path), parts, colors)?)
}
