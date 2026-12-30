//! A project file for Bambu Studio, written by Bambu Studio itself.
//!
//! A plain 3MF opens in Bambu Studio with a notice that it is "not from
//! Bambu Lab", and with whatever filaments happen to be loaded. Only a
//! project file says which printer, which settings and which filament (PLA,
//! PETG, in which colour) each part is printed in, and only Bambu Studio
//! can be trusted to write one. So the plain 3MF is handed to its command
//! line together with the presets, and it writes the project.
//!
//! The printer and the print settings are the ones last chosen in Bambu
//! Studio. Each filament is the preset for that printer of the material the
//! part was given, in the part's colour.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gp_kernel::export::Finish;
use serde_json::{Map, Value};

type Preset = Map<String, Value>;

/// What was written, for telling the user.
pub struct Written {
    pub printer: String,
    pub process: String,
    /// One preset name for each filament, in filament order.
    pub filaments: Vec<String>,
}

pub fn find_exe() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("MECHWRIGHT_BAMBU").map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    let name = if cfg!(windows) { "bambu-studio.exe" } else { "bambu-studio" };
    ["PROGRAMFILES", "PROGRAMFILES(X86)"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|base| PathBuf::from(base).join("Bambu Studio").join(name))
        .find(|p| p.is_file())
}

fn settings_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) { std::env::var_os("APPDATA").map(PathBuf::from) } else { std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")) };
    base.map(|b| b.join("BambuStudio")).filter(|p| p.is_dir())
}

fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    // Bambu Studio's own settings file ends in a checksum line after the JSON.
    let end = text.rfind('}')?;
    serde_json::from_str(&text[..=end]).ok()
}

/// The bambu filament type ("PLA", "PETG") of one of our material names.
pub fn filament_type(material: &str) -> Option<&'static str> {
    let name = material.to_ascii_uppercase();
    if name.contains("RESIN") || name.contains("SLS") || name.contains("MJF") {
        return None;
    }
    const KINDS: [(&str, &str); 16] = [
        ("PLA-CF", "PLA-CF"),
        ("PETG-CF", "PETG-CF"),
        ("PA6-CF", "PA-CF"),
        ("PA-CF", "PA-CF"),
        ("PC-ABS", "PC"),
        ("TPU", "TPU"),
        ("PETG", "PETG"),
        ("PLA", "PLA"),
        ("ABS", "ABS"),
        ("ASA", "ASA"),
        ("HIPS", "HIPS"),
        ("NYLON", "PA"),
        ("POLYCARBONATE", "PC"),
        ("POLYPROPYLENE", "PP"),
        ("PVB", "PVB"),
        ("PA", "PA"),
    ];
    KINDS.iter().find(|(word, _)| name.contains(word)).map(|k| k.1)
}

/// Every preset Bambu Studio knows: its own and the user's, by kind and name.
struct Presets {
    files: HashMap<(&'static str, String), PathBuf>,
    read: HashMap<PathBuf, Option<Preset>>,
}

const KINDS: [&str; 3] = ["machine", "process", "filament"];

impl Presets {
    fn scan(exe: &Path) -> Presets {
        fn walk(dir: &Path, kind: &'static str, files: &mut HashMap<(&'static str, String), PathBuf>, depth: usize) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if depth < 4 {
                        walk(&path, kind, files, depth + 1);
                    }
                } else if path.extension().is_some_and(|e| e == "json")
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                {
                    files.insert((kind, stem.to_string()), path.clone());
                }
            }
        }
        let mut files = HashMap::new();
        let mut roots = Vec::new();
        if let Some(dir) = exe.parent() {
            roots.push(dir.join("resources").join("profiles").join("BBL"));
        }
        // The user's own presets come last, so that they win over a system
        // preset of the same name.
        if let Some(users) = settings_dir().map(|d| d.join("user"))
            && let Ok(entries) = std::fs::read_dir(users)
        {
            roots.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
        for root in roots {
            for kind in KINDS {
                walk(&root.join(kind), kind, &mut files, 0);
            }
        }
        Presets { files, read: HashMap::new() }
    }

    fn raw(&mut self, kind: &'static str, name: &str) -> Option<Preset> {
        let path = self.files.get(&(kind, name.to_string()))?.clone();
        self.read.entry(path.clone()).or_insert_with(|| read_json(&path).and_then(|v| v.as_object().cloned())).clone()
    }

    /// A preset with everything it inherits filled in.
    fn flat(&mut self, kind: &'static str, name: &str, depth: usize) -> Option<Preset> {
        let own = self.raw(kind, name)?;
        let mut out = match own.get("inherits").and_then(Value::as_str).filter(|s| !s.is_empty() && depth < 12) {
            Some(parent) => self.flat(kind, parent, depth + 1).unwrap_or_default(),
            None => Preset::new(),
        };
        for include in own.get("include").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if let Some(part) = self.raw(kind, include) {
                out.extend(part.into_iter().filter(|(k, _)| k != "name" && k != "type"));
            }
        }
        out.extend(own);
        Some(out)
    }

    /// The filament preset for a printer and a filament type: one the user
    /// has loaded now if there is one, else Bambu's basic one, else a
    /// generic one, else any.
    fn filament_for(&mut self, printer: &str, kind: Option<&str>, loaded: &[String]) -> Option<(String, Preset)> {
        for name in loaded {
            if let Some(preset) = presets_fit(self, name, printer, kind) {
                return Some((name.clone(), preset));
            }
        }
        let kind_name = kind.unwrap_or("PLA");
        let mut names: Vec<String> = self.files.keys().filter(|k| k.0 == "filament" && k.1.contains(" @")).map(|k| k.1.clone()).collect();
        let rank = |name: &str| {
            let order = [format!("Bambu {kind_name} Basic "), format!("Generic {kind_name} "), "Bambu ".to_string()];
            (order.iter().position(|start| name.starts_with(start.as_str())).unwrap_or(order.len()), name.len(), name.to_string())
        };
        names.sort_by_key(|n| rank(n));
        let wanted = Some(kind_name);
        names.into_iter().find_map(|name| {
            let preset = presets_fit(self, &name, printer, wanted)?;
            Some((name, preset))
        })
    }
}

fn presets_fit(presets: &mut Presets, name: &str, printer: &str, kind: Option<&str>) -> Option<Preset> {
    let preset = presets.flat("filament", name, 0)?;
    let first = preset.get("filament_type").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str);
    let usable = preset.get("instantiation").and_then(Value::as_str) != Some("false");
    let printers = preset.get("compatible_printers").and_then(Value::as_array)?;
    (usable && kind.is_none_or(|k| first == Some(k)) && printers.iter().any(|p| p.as_str() == Some(printer))).then_some(preset)
}

/// Turn the plain 3MF at `plain` into a Bambu Studio project at `out`.
/// `filaments` are the colours and materials of the file's filaments, in
/// order (see `gp_kernel::export::filaments`).
pub fn write_project(exe: &Path, plain: &Path, filaments: &[Finish], out: &Path) -> Result<Written, String> {
    let settings = settings_dir().and_then(|d| read_json(&d.join("BambuStudio.conf"))).ok_or("Bambu Studio has not been set up on this computer: start it once and choose your printer")?;
    let chosen = |key: &str| settings["presets"][key].as_str().map(str::to_string);
    let printer = chosen("machine").ok_or("no printer is chosen in Bambu Studio: start it and choose one")?;
    let process = chosen("process").ok_or("no print settings are chosen in Bambu Studio: start it and choose them")?;
    let loaded: Vec<String> = settings["presets"]["filaments"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();

    let mut presets = Presets::scan(exe);
    let work = std::env::temp_dir().join(format!("mechwright-bambu-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = (|| {
        let save = |name: &str, mut preset: Preset| -> Result<PathBuf, String> {
            preset.remove("inherits");
            let path = work.join(name);
            std::fs::write(&path, Value::Object(preset).to_string()).map_err(|e| e.to_string())?;
            Ok(path)
        };
        let machine = presets.flat("machine", &printer, 0).ok_or_else(|| format!("the printer preset \"{printer}\" was not found in Bambu Studio"))?;
        let settings_preset = presets.flat("process", &process, 0).ok_or_else(|| format!("the print settings \"{process}\" were not found in Bambu Studio"))?;
        // The plate in use decides which filaments are allowed: take the one
        // chosen in Bambu Studio, or else the printer's own.
        let plate = match settings["app"]["curr_bed_type"].as_str() {
            Some("1") => "Cool Plate".to_string(),
            Some("2") => "Engineering Plate".to_string(),
            Some("3") => "High Temp Plate".to_string(),
            Some("4") => "Textured PEI Plate".to_string(),
            _ => machine.get("default_bed_type").and_then(Value::as_str).unwrap_or("Textured PEI Plate").to_string(),
        };
        let mut settings_preset = settings_preset;
        settings_preset.insert("curr_bed_type".into(), Value::String(plate.clone()));
        let machine = save("machine.json", machine)?;
        let settings_preset = save("process.json", settings_preset)?;
        let (mut files, mut names) = (Vec::new(), Vec::new());
        for (i, filament) in filaments.iter().enumerate() {
            let kind = match &filament.material {
                Some(material) => Some(filament_type(material).ok_or_else(|| format!("{material} is not a filament; Bambu Studio prints filament only"))?),
                None => None,
            };
            let (name, mut preset) = presets
                .filament_for(&printer, kind, &loaded)
                .ok_or_else(|| format!("Bambu Studio has no {} filament for the printer \"{printer}\"", kind.unwrap_or("PLA")))?;
            let hex = Value::Array(vec![Value::String(format!("#{:02X}{:02X}{:02X}", filament.color[0], filament.color[1], filament.color[2]))]);
            preset.insert("filament_colour".into(), hex.clone());
            preset.insert("default_filament_colour".into(), hex);
            files.push(save(&format!("filament{}.json", i + 1), preset)?.to_string_lossy().into_owned());
            names.push(name);
        }
        // The model inside takes its name from the file, so the copy handed
        // over carries the name the project will have.
        let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "model".into());
        let input_dir = work.join("in");
        std::fs::create_dir_all(&input_dir).map_err(|e| e.to_string())?;
        let input = input_dir.join(format!("{stem}.3mf"));
        std::fs::copy(plain, &input).map_err(|e| e.to_string())?;
        let mut command = std::process::Command::new(exe);
        command
            .arg("--load-settings")
            .arg(format!("{};{}", machine.display(), settings_preset.display()))
            .arg("--load-filaments")
            .arg(files.join(";"))
            .args(["--allow-newer-file", "--curr-bed-type", &plate, "--export-3mf", "project.3mf", "--outputdir"])
            .arg(&work)
            .arg(&input)
            .current_dir(&work)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // no console window
        }
        let status = command.status().map_err(|e| format!("Bambu Studio could not be started: {e}"))?;
        let made = work.join("project.3mf");
        if !made.is_file() {
            let why = read_json(&work.join("result.json")).and_then(|r| r["error_string"].as_str().map(str::to_string)).unwrap_or_else(|| format!("it ended with {status}"));
            return Err(format!("Bambu Studio did not write the project: {why}"));
        }
        let bytes = std::fs::read(&made).map_err(|e| e.to_string())?;
        let bytes = gp_kernel::export::change_in_zip(&bytes, "Metadata/project_settings.config", &|text| with_nozzles(text, &settings)).map_err(|e| e.to_string())?;
        gp_kernel::export::write_atomic(out, &bytes).map_err(|e| e.to_string())?;
        Ok(Written { printer: printer.clone(), process: process.clone(), filaments: names })
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// A project for a printer with a nozzle changer, or two nozzles, must say which nozzles are
/// in it. Bambu Studio's window writes that down, its command line does not,
/// and then no plate of the project can be sliced.
fn with_nozzles(project: &str, settings: &Value) -> Option<String> {
    let mut all: Value = serde_json::from_str(project).ok()?;
    let words = |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect() };
    if !words(&all["extruder_nozzle_stats_new"]).is_empty() {
        return None;
    }
    let most: Vec<usize> = words(&all["extruder_max_nozzle_count"]).iter().map(|n| n.parse().unwrap_or(1)).collect();
    if most.len() < 2 && !most.iter().any(|n| *n > 1) {
        return None;
    }
    let kinds = words(&all["nozzle_volume_type"]);
    let size = words(&all["nozzle_diameter"]).first().cloned().unwrap_or_default();
    // What the user told Bambu Studio is in the changer: "0.4 Standard|…".
    let slots = settings["nozzle_slots"][all["printer_model"].as_str().unwrap_or("")].as_str().unwrap_or("");
    let own: Vec<&str> = slots.split('|').filter_map(|s| s.trim().strip_prefix(size.as_str())).map(str::trim).filter(|s| !s.is_empty()).collect();
    let stats: Vec<String> = most
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if most.len() == 1 && !own.is_empty() && !size.is_empty() {
                let mut kinds: Vec<&str> = own.clone();
                kinds.sort_unstable();
                return kinds.chunk_by(|a, b| a == b).map(|k| format!("{}#{}", k[0], k.len())).collect::<Vec<_>>().join("|");
            }
            format!("{}#{}", kinds.get(i).map_or("Standard", String::as_str), n.max(&1))
        })
        .collect();
    all["extruder_nozzle_stats_new"] = serde_json::json!(stats);
    all["extruder_nozzle_stats"] = serde_json::json!(stats);
    serde_json::to_string_pretty(&all).ok()
}

/// Write the parts as a Bambu Studio project at `out`.
pub fn export(parts: &[(String, &gp_kernel::TriMesh)], finishes: &[Finish], out: &Path) -> Result<Written, String> {
    let exe = find_exe().ok_or("Bambu Studio was not found on this computer")?;
    let plain = std::env::temp_dir().join(format!("mechwright-plain-{}.3mf", std::process::id()));
    let bytes = gp_kernel::export::threemf_finished(parts, finishes).map_err(|e| e.to_string())?;
    std::fs::write(&plain, bytes).map_err(|e| e.to_string())?;
    let result = write_project(&exe, &plain, &gp_kernel::export::filaments(parts, finishes), out);
    let _ = std::fs::remove_file(&plain);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_printer_with_a_nozzle_changer_gets_its_nozzles_listed() {
        let made = |project: Value, settings: Value| with_nozzles(&project.to_string(), &settings).map(|t| serde_json::from_str::<Value>(&t).unwrap()["extruder_nozzle_stats_new"].clone());
        let one = serde_json::json!({"printer_model": "Changer", "nozzle_diameter": ["0.4"], "extruder_max_nozzle_count": ["7"], "nozzle_volume_type": ["Standard"], "extruder_nozzle_stats": []});
        let none = serde_json::json!({});
        assert_eq!(made(one.clone(), none.clone()), Some(serde_json::json!(["Standard#7"])));
        // What is really in it, where Bambu Studio knows.
        let known = serde_json::json!({"nozzle_slots": {"Changer": "0.4 Standard|0.4 High Flow|0.4 Standard|0.6 Standard"}});
        assert_eq!(made(one.clone(), known), Some(serde_json::json!(["High Flow#1|Standard#2"])));
        let two = serde_json::json!({"printer_model": "Two", "nozzle_diameter": ["0.4", "0.4"], "extruder_max_nozzle_count": ["1", "6"], "nozzle_volume_type": ["Standard", "High Flow"]});
        assert_eq!(made(two, none.clone()), Some(serde_json::json!(["Standard#1", "High Flow#6"])));
        let pair = serde_json::json!({"nozzle_diameter": ["0.4", "0.4"], "extruder_max_nozzle_count": ["1", "1"], "nozzle_volume_type": ["Standard", "Standard"]});
        assert_eq!(made(pair, none.clone()), Some(serde_json::json!(["Standard#1", "Standard#1"])));
        // An ordinary printer, and a project that has it, are left alone.
        assert_eq!(made(serde_json::json!({"extruder_max_nozzle_count": ["1"]}), none.clone()), None);
        let mut done = one;
        done["extruder_nozzle_stats_new"] = serde_json::json!(["Standard#3"]);
        assert_eq!(made(done, none), None);
    }

    #[test]
    fn materials_map_to_bambu_filament_types() {
        for (name, kind) in [("PLA", "PLA"), ("PLA+ / tough PLA", "PLA"), ("PETG", "PETG"), ("PETG-CF (carbon fibre)", "PETG-CF"), ("Nylon PA6-CF (carbon fibre)", "PA-CF"), ("Nylon PA12", "PA"), ("TPU 95A", "TPU"), ("Polycarbonate (PC)", "PC"), ("PC-ABS", "PC"), ("ASA", "ASA")] {
            assert_eq!(filament_type(name), Some(kind), "{name}");
        }
        assert_eq!(filament_type("Standard resin"), None);
        assert_eq!(filament_type("SLS Nylon PA12"), None);
    }
}
