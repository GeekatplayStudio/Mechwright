//! Slicers installed on this computer, and handing a model to one.

use std::path::{Path, PathBuf};

use crate::slicing::Kind;

/// A slicing program that was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Slicer {
    pub name: &'static str,
    pub exe: PathBuf,
    /// How a full project (printer, filaments, colours) is written for it,
    /// where it is more than a coloured 3MF.
    pub project: Option<Kind>,
}

/// (name, folder under Program Files whose name starts with this, path
/// of the program inside it; a `*` folder matches any one folder).
const KNOWN: [(&str, &str, &str); 9] = [
    ("OrcaSlicer", "OrcaSlicer", "orca-slicer.exe"),
    ("PrusaSlicer", "Prusa3D", "PrusaSlicer/prusa-slicer.exe"),
    ("Creality Print", "Creality", "*/CrealityPrint.exe"),
    ("UltiMaker Cura", "UltiMaker Cura", "UltiMaker-Cura.exe"),
    ("QIDI Studio", "QIDIStudio", "qidi-studio.exe"),
    ("Elegoo Slicer", "ElegooSlicer", "elegoo-slicer.exe"),
    ("Anycubic Slicer Next", "AnycubicSlicerNext", "AnycubicSlicerNext.exe"),
    ("SuperSlicer", "SuperSlicer", "superslicer.exe"),
    ("Snapmaker Orca", "Snapmaker_Orca", "snapmaker-orca.exe"),
];

fn folders(base: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && (prefix == "*" || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with(&prefix.to_lowercase()))))
        .collect();
    // The newest version last in name order comes first.
    found.sort();
    found.reverse();
    found
}

fn find_in(base: &Path, prefix: &str, inside: &str) -> Option<PathBuf> {
    for folder in folders(base, prefix) {
        let candidates = match inside.strip_prefix("*/") {
            Some(rest) => folders(&folder, "*").into_iter().map(|f| f.join(rest)).collect(),
            None => vec![folder.join(inside)],
        };
        if let Some(exe) = candidates.into_iter().find(|c| c.is_file()) {
            return Some(exe);
        }
    }
    None
}

/// Every slicer found, Bambu Studio first.
pub fn installed() -> Vec<Slicer> {
    let mut out = Vec::new();
    if let Some(exe) = crate::bambu::find_exe() {
        out.push(Slicer { name: Kind::Bambu.program(), exe, project: Some(Kind::Bambu) });
    }
    let mut bases: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].iter().filter_map(|v| std::env::var_os(v)).map(PathBuf::from).collect();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        bases.push(PathBuf::from(local).join("Programs"));
    }
    bases.push(PathBuf::from("/Applications"));
    for (name, prefix, inside) in KNOWN {
        if let Some(exe) = bases.iter().find_map(|b| find_in(b, prefix, inside)) {
            if !out.iter().any(|s: &Slicer| s.exe == exe) {
                out.push(Slicer { name, exe, project: Kind::of(name) });
            }
        }
    }
    out
}

/// Start a slicer with a file, without waiting for it.
pub fn open(slicer: &Slicer, file: &Path) -> Result<(), String> {
    std::process::Command::new(&slicer.exe)
        .arg(file)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slicer_is_found_in_a_versioned_folder() {
        let base = std::env::temp_dir().join(format!("mechwright-slicers-{}", std::process::id()));
        let inner = base.join("Creality").join("Creality Print 7.3");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(inner.join("CrealityPrint.exe"), b"").unwrap();
        assert_eq!(find_in(&base, "Creality", "*/CrealityPrint.exe"), Some(inner.join("CrealityPrint.exe")));
        assert_eq!(find_in(&base, "OrcaSlicer", "orca-slicer.exe"), None);
        let _ = std::fs::remove_dir_all(&base);
    }
}
