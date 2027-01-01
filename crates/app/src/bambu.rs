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
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use gp_kernel::export::Finish;
use gp_kernel::scene::Plates;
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
pub fn write_project(exe: &Path, plain: &Path, filaments: &[Finish], plates: Option<&Plates>, out: &Path) -> Result<Written, String> {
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
        let bed = bed(&machine);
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
        let bytes = match plates {
            Some(plates) => on_plates(&bytes, plates, bed.ok_or_else(|| format!("the size of the plate of \"{printer}\" is not known"))?)?,
            None => bytes,
        };
        gp_kernel::export::write_atomic(out, &bytes).map_err(|e| e.to_string())?;
        Ok(Written { printer: printer.clone(), process: process.clone(), filaments: names })
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// The least corner and the size of the printer's plate.
fn bed(machine: &Preset) -> Option<[[f64; 2]; 2]> {
    let corners: Vec<[f64; 2]> = machine.get("printable_area")?.as_array()?.iter().filter_map(|c| {
        let (x, y) = c.as_str()?.split_once('x')?;
        Some([x.parse().ok()?, y.parse().ok()?])
    }).collect();
    let reach = |i: usize| corners.iter().fold((f64::MAX, f64::MIN), |(a, b), c| (a.min(c[i]), b.max(c[i])));
    let (x, y) = (reach(0), reach(1));
    (x.1 > x.0 && y.1 > y.0).then_some([[x.0, y.0], [x.1 - x.0, y.1 - y.0]])
}

/// The value of `key="…"` in a piece of XML.
fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let from = text.find(&format!(" {key}=\""))? + key.len() + 3;
    text[from..].split('"').next()
}

/// The value of a `<metadata key="…" value="…"/>`.
fn noted<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    value(&text[text.find(&format!("<metadata key=\"{key}\""))?..], "value")
}

/// Put each assembly on its plate. The command line of Bambu Studio lays
/// them all out anew, on as few plates as it can; the design said which part
/// prints with which.
///
/// Bambu Studio has its plates in rows from the top down, as many in a row as
/// make a square, and a fifth of a plate between them.
fn on_plates(project: &[u8], plates: &Plates, [least, size]: [[f64; 2]; 2]) -> Result<Vec<u8>, String> {
    const MODEL: &str = "3D/3dmodel.model";
    const SETTINGS: &str = "Metadata/model_settings.config";
    let odd = || "its project is not written as expected".to_string();
    let settings = gp_kernel::export::text_in_zip(project, SETTINGS).ok_or_else(odd)?;
    // Each assembly: its id, its plate, and how far the program has moved
    // the middle of it.
    let mut found: Vec<(String, usize, [f64; 3])> = Vec::new();
    for block in settings.split("<object ").skip(1).filter_map(|b| b.split("</object>").next()) {
        let id = value(&format!(" {block}"), "id").ok_or_else(odd)?.to_owned();
        let plate = noted(block, "name").and_then(|n| n.strip_prefix("Plate ")).and_then(|n| n.parse::<usize>().ok()).filter(|n| *n > 0).ok_or_else(odd)? - 1;
        let now: Vec<f64> = noted(block, "matrix").ok_or_else(odd)?.split(' ').filter_map(|n| n.parse().ok()).collect();
        let was = |axis: &str| noted(block, &format!("source_offset_{axis}")).and_then(|n| n.parse::<f64>().ok());
        let (Some(x), Some(y), Some(z), 16) = (was("x"), was("y"), was("z"), now.len()) else { return Err(odd()) };
        found.push((id, plate, [x - now[3], y - now[7], z - now[11]]));
    }
    found.sort_by_key(|f| f.1);
    if found.is_empty() || found.windows(2).any(|w| w[0].1 == w[1].1) {
        return Err(odd());
    }
    let row = (found.len() as f64).sqrt().ceil() as usize;
    let places: Vec<(String, String)> = found.iter().enumerate().map(|(k, (id, plate, off))| {
        let x = least[0] + size[0] / 2.0 + (k % row) as f64 * size[0] * 1.2 + off[0] - plates.middle(*plate);
        let y = least[1] + size[1] / 2.0 - (k / row) as f64 * size[1] * 1.2 + off[1];
        (id.clone(), format!("1 0 0 0 1 0 0 0 1 {x} {y} {}", off[2]))
    }).collect();
    let moved = |text: &str| -> Option<String> {
        let (head, build) = text.split_once("<build")?;
        let mut items = build.split("<item ");
        let mut out = format!("{head}<build{}", items.next()?);
        for item in items {
            let item = format!(" {item}");
            let to = &places.iter().find(|p| Some(p.0.as_str()) == value(&item, "objectid"))?.1;
            out.push_str("<item");
            out.push_str(&item.replacen(&format!(" transform=\"{}\"", value(&item, "transform")?), &format!(" transform=\"{to}\""), 1));
        }
        Some(out)
    };
    let sorted = |text: &str| -> Option<String> {
        let first = text.find("<plate>")?;
        let last = text.rfind("</plate>")? + "</plate>".len();
        let own = &text[first..last];
        let instances: Vec<&str> = own.split("<model_instance>").skip(1).filter_map(|i| i.split("</model_instance>").next()).collect();
        let mut out = text[..first].to_owned();
        for (k, (id, _, _)) in found.iter().enumerate() {
            let instance = instances.iter().find(|i| noted(i, "object_id") == Some(id))?;
            // No pictures: those there are show another layout.
            let _ = write!(out, "<plate>\n    <metadata key=\"plater_id\" value=\"{}\"/>\n    <metadata key=\"plater_name\" value=\"\"/>\n    <metadata key=\"locked\" value=\"false\"/>\n", k + 1);
            if let Some(mode) = noted(own, "filament_map_mode") {
                let _ = writeln!(out, "    <metadata key=\"filament_map_mode\" value=\"{mode}\"/>");
            }
            let _ = write!(out, "    <model_instance>{instance}</model_instance>\n  </plate>\n  ");
        }
        out.push_str(text[last..].trim_start());
        Some(out)
    };
    let change = |file: &[u8], name: &str, how: &dyn Fn(&str) -> Option<String>| {
        if gp_kernel::export::text_in_zip(file, name).and_then(|t| how(&t)).is_none() {
            return Err(odd());
        }
        gp_kernel::export::change_in_zip(file, name, how).map_err(|e| e.to_string())
    };
    change(&change(project, MODEL, &moved)?, SETTINGS, &sorted)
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

/// Write the parts as a Bambu Studio project at `out`, each on the plate it
/// stands on if there are several.
pub fn export(parts: &[(String, &gp_kernel::TriMesh)], finishes: &[Finish], plates: Option<&Plates>, out: &Path) -> Result<Written, String> {
    let exe = find_exe().ok_or("Bambu Studio was not found on this computer")?;
    let plain = std::env::temp_dir().join(format!("mechwright-plain-{}.3mf", std::process::id()));
    let on = plates.map(|p| gp_kernel::export::plates_of(parts, p)).unwrap_or_default();
    // All on one of them is like having one.
    let plates = plates.filter(|_| on.iter().any(|p| *p != on[0]));
    let bytes = gp_kernel::export::threemf_plates(parts, finishes, if plates.is_some() { &on } else { &[] }).map_err(|e| e.to_string())?;
    std::fs::write(&plain, bytes).map_err(|e| e.to_string())?;
    let result = write_project(&exe, &plain, &gp_kernel::export::filaments(parts, finishes), plates, out);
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

    #[test]
    fn every_plate_of_the_design_is_one_in_the_project() {
        let object = |id: u32, name: &str, matrix: &str, x: f64| format!("<object id=\"{id}\">\n<metadata key=\"name\" value=\"{name}\"/>\n<part id=\"1\" subtype=\"normal_part\">\n<metadata key=\"name\" value=\"Box\"/>\n<metadata key=\"matrix\" value=\"{matrix}\"/>\n<metadata key=\"source_offset_x\" value=\"{x}\"/>\n<metadata key=\"source_offset_y\" value=\"0\"/>\n<metadata key=\"source_offset_z\" value=\"5\"/>\n</part>\n</object>\n");
        // The second has been moved to the middle of its own, the third has not.
        let settings = format!(
            "<config>\n{}{}{}<plate>\n<metadata key=\"plater_id\" value=\"1\"/>\n<metadata key=\"thumbnail_file\" value=\"Metadata/plate_1.png\"/>\n{}</plate>\n<assemble>\n</assemble>\n</config>",
            object(3, "Plate 1", "1 0 0 0 0 1 0 0 0 0 1 5 0 0 0 1", 0.0), object(6, "Plate 2", "1 0 0 0 0 1 0 0 0 0 1 5 0 0 0 1", 120.0), object(9, "Plate 4", "1 0 0 360 0 1 0 0 0 0 1 5 0 0 0 1", 360.0),
            [3, 6, 9].map(|id| format!("<model_instance>\n<metadata key=\"object_id\" value=\"{id}\"/>\n<metadata key=\"identify_id\" value=\"{}\"/>\n</model_instance>\n", id * 10)).concat(),
        );
        let model = format!("<model><resources/><build>{}</build></model>", [9, 3, 6].map(|id| format!("<item objectid=\"{id}\" transform=\"0.7 0.7 0 -0.7 0.7 0 0 0 1 21 21 0\" printable=\"1\"/>")).concat());
        let zip = |model: &str| gp_kernel::export::pack_bytes(&[("3D/3dmodel.model".into(), model.as_bytes().to_vec()), ("Metadata/model_settings.config".into(), settings.as_bytes().to_vec())]).unwrap();
        let plates = Plates { count: 4, step: 120.0 };
        let made = on_plates(&zip(&model), &plates, [[0.0, 0.0], [200.0, 180.0]]).unwrap();
        let text = gp_kernel::export::text_in_zip(&made, "3D/3dmodel.model").unwrap();
        // Two in a row, the third below the first.
        for (id, to) in [(3, "100 90 0"), (6, "340 90 0"), (9, "-260 -126 0")] {
            assert!(text.contains(&format!("<item objectid=\"{id}\" transform=\"1 0 0 0 1 0 0 0 1 {to}\" printable=\"1\"/>")), "{id}: {text}");
        }
        let text = gp_kernel::export::text_in_zip(&made, "Metadata/model_settings.config").unwrap();
        let on: Vec<(&str, &str)> = text.split("<plate>").skip(1).map(|p| (noted(p, "plater_id").unwrap(), noted(p, "identify_id").unwrap())).collect();
        assert_eq!(on, [("1", "30"), ("2", "60"), ("3", "90")]);
        assert!(text.trim_end().ends_with("</assemble>\n</config>") && !text.contains("thumbnail"), "{text}");
        // A file that is not as expected is not written half changed.
        assert!(on_plates(&zip("<model/>"), &plates, [[0.0, 0.0], [200.0, 180.0]]).is_err());
    }
}
