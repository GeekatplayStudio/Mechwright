//! Writing meshes for slicers. 3MF is preferred: it records millimetres and
//! keeps parts separate. STL is the universal fallback.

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    ThreeMf,
    Stl,
}

impl Format {
    pub fn from_path(path: &Path) -> Format {
        match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("stl") => Format::Stl,
            _ => Format::ThreeMf,
        }
    }
}

pub fn export(path: &Path, parts: &[(String, &TriMesh)]) -> Result<()> {
    let bytes = match Format::from_path(path) {
        Format::Stl => stl_bytes(&parts.iter().map(|(_, m)| *m).collect::<Vec<_>>())?,
        Format::ThreeMf => threemf_bytes(parts)?,
    };
    write_atomic(path, &bytes)
}
