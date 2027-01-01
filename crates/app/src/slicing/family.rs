//! Projects for OrcaSlicer and Creality Print. They grew from Bambu Studio
//! and read the same kind of file, but have no command line that could be
//! trusted to write one (that of Creality Print opens its window). So the
//! presets the user has chosen there are read and written into the project
//! here.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gp_kernel::export::{Project, threemf_project};
use serde_json::{Map, Value, json};

use super::presets::{Preset, Presets, Want, bed, filament_type, read_json, words};
use super::{Job, Written};

pub struct Family {
    /// The program, for what is said to the user.
    name: &'static str,
    /// Its folder among the settings of this user.
    folder: &'static str,
    /// The file with what was chosen last.
    chosen: &'static str,
    /// How the version in a project begins.
    application: &'static str,
    /// The names of filaments to prefer.
    order: &'static [&'static str],
}

pub const CREALITY: Family = Family {
    name: "Creality Print",
    folder: "Creality/Creality Print",
    chosen: "Creality.conf",
    application: "Creality_Print V",
    order: &["Generic {} @", "CR-{} @", "Hyper {} @"],
};

pub const ORCA: Family = Family { name: "OrcaSlicer", folder: "OrcaSlicer", chosen: "OrcaSlicer.conf", application: "OrcaSlicer-", order: &["Generic {} @", "Creality Generic {} @", "Bambu {} Basic @"] };

/// Filaments for every printer, beside those of its maker.
const LIBRARY: &str = "OrcaFilamentLibrary";

/// What is about a preset and not a setting.
const ABOUT: [&str; 20] = [
    "type", "name", "from", "inherits", "instantiation", "setting_id", "filament_id", "include", "description", "renamed_from", "version", "is_custom_defined", "url",
    "compatible_printers", "compatible_printers_condition", "compatible_prints", "compatible_prints_condition", "printer_settings_id", "print_settings_id", "filament_settings_id",
];

impl Family {
    /// The folder with the settings: that of the version at `exe` where
    /// each version has its own, else the newest.
    fn settings(&self, exe: &Path, base: &Path) -> Option<PathBuf> {
        let base = base.join(self.folder);
        let has = |p: &PathBuf| p.join(self.chosen).is_file();
        if has(&base) {
            return Some(base);
        }
        let number = |p: &Path| -> Vec<u32> { p.file_name().map(|n| n.to_string_lossy().split('.').map(|w| w.parse().unwrap_or(0)).collect()).unwrap_or_default() };
        let mut all: Vec<PathBuf> = std::fs::read_dir(base).ok()?.flatten().map(|e| e.path()).filter(has).collect();
        all.sort_by_key(|p| number(p));
        let program = exe.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let own = all.iter().position(|p| p.file_name().is_some_and(|n| program.ends_with(&format!(" {}", n.to_string_lossy()))));
        own.map(|i| all.swap_remove(i)).or_else(|| all.pop())
    }

    /// The presets of the maker of this printer, and the user's own.
    fn presets(&self, exe: &Path, settings: &Path, chosen: &Value, printer: &str) -> Option<Presets> {
        let roots: Vec<PathBuf> = [Some(settings.join("system")), exe.parent().map(|p| p.join("resources").join("profiles")), exe.parent().and_then(Path::parent).map(|p| p.join("Resources").join("profiles"))].into_iter().flatten().collect();
        let add = |to: &mut Presets, maker: &str| {
            for root in &roots {
                let packed = root.join(format!("{maker}.opc"));
                if root.join(maker).join("machine").is_dir() || root.join(maker).join("filament").is_dir() {
                    to.add_folder(&root.join(maker));
                    return;
                }
                if std::fs::read(packed).ok().and_then(|file| super::packed::add(&file, to)).is_some() {
                    return;
                }
            }
        };
        let mut users = Presets::default();
        users.add_users(&settings.join("user"));
        // The printer that comes with the program, under one of the user's own.
        let mut from = printer.to_string();
        for _ in 0..12 {
            let Some(up) = users.parent("machine", &from) else { break };
            from = up;
        }
        // The makers of the printers that were set up come first.
        let mut makers: Vec<String> = chosen["models"].as_array().into_iter().flatten().filter_map(|m| m["vendor"].as_str().map(str::to_string)).collect();
        let mut rest = BTreeSet::new();
        for root in &roots {
            rest.extend(std::fs::read_dir(root).into_iter().flatten().flatten().filter_map(|e| e.path().file_stem().map(|n| n.to_string_lossy().into_owned())));
        }
        makers.extend(rest);
        let mut seen = BTreeSet::new();
        makers.retain(|m| m != LIBRARY && seen.insert(m.clone()));
        let found = makers.iter().find(|maker| {
            let mut own = Presets::default();
            add(&mut own, maker);
            own.has("machine", &from)
        });
        if found.is_none() && !users.has("machine", printer) {
            return None;
        }
        let mut all = Presets::default();
        add(&mut all, LIBRARY);
        if let Some(maker) = found {
            add(&mut all, maker);
        }
        all.add_users(&settings.join("user"));
        Some(all)
    }

    /// Write the parts as a project at `out`, with the printer, the print
    /// settings and, where they fit, the filaments chosen in the program.
    pub fn write(&self, exe: &Path, base: &Path, job: &Job, out: &Path) -> Result<Written, String> {
        let name = self.name;
        let settings = self.settings(exe, base).ok_or_else(|| format!("{name} has not been set up on this computer: start it once and choose your printer"))?;
        let chosen = read_json(&settings.join(self.chosen)).ok_or_else(|| format!("the settings of {name} could not be read"))?;
        let word = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
        let printer = word(&chosen["presets"]["machine"]).ok_or_else(|| format!("no printer is chosen in {name}: start it and choose one"))?;
        let process = word(&chosen["presets"]["process"]).ok_or_else(|| format!("no print settings are chosen in {name}: start it and choose them"))?;
        let mut loaded = words(&chosen["presets"]["filaments"]);
        loaded.extend(word(&chosen["presets"]["filament"]));
        let mut presets = self.presets(exe, &settings, &chosen, &printer).ok_or_else(|| format!("the printer preset \"{printer}\" was not found in {name}"))?;
        let machine = presets.flat("machine", &printer).ok_or_else(|| format!("the printer preset \"{printer}\" was not found in {name}"))?;
        let print = presets.flat("process", &process).ok_or_else(|| format!("the print settings \"{process}\" were not found in {name}"))?;
        let bed = bed(&machine).ok_or_else(|| format!("the size of the plate of \"{printer}\" is not known"))?;

        let mut printers = vec![printer.clone()];
        while let Some(up) = presets.parent("machine", &printers[printers.len() - 1]).filter(|_| printers.len() < 12) {
            printers.push(up);
        }
        let want = Want { printers: &printers, loaded: &loaded, order: self.order, open: true };
        let wanted = job.filaments();
        let mut filaments = Vec::new();
        for filament in &wanted {
            let kind = match &filament.material {
                Some(material) => Some(filament_type(material).ok_or_else(|| format!("{material} is not a filament; {name} prints filament only"))?),
                None => None,
            };
            filaments.push(presets.filament_for(kind, &want).ok_or_else(|| format!("{name} has no {} filament for the printer \"{printer}\"", kind.unwrap_or("PLA")))?);
        }

        let mut all = Map::new();
        all.extend(machine.iter().chain(&print).filter(|(k, _)| !ABOUT.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())));
        all.extend(together(&filaments.iter().map(|f| &f.1).collect::<Vec<_>>()));
        let plate = plate(&chosen["app"]["curr_bed_type"]).or_else(|| plate(machine.get("default_bed_type")?)).unwrap_or("High Temp Plate");
        all.insert("curr_bed_type".into(), plate.into());
        let colours: Vec<String> = wanted.iter().map(|f| format!("#{:02X}{:02X}{:02X}", f.color[0], f.color[1], f.color[2])).collect();
        let names: Vec<String> = filaments.iter().map(|f| f.0.clone()).collect();
        all.insert("filament_colour".into(), json!(colours));
        all.insert("filament_settings_id".into(), json!(names));
        all.insert("filament_ids".into(), json!(filaments.iter().map(|f| f.1.get("filament_id").and_then(Value::as_str).unwrap_or("")).collect::<Vec<_>>()));
        all.insert("print_settings_id".into(), process.clone().into());
        all.insert("printer_settings_id".into(), printer.clone().into());
        // For each of the user's own presets, what it was made from and which
        // settings it changes: print settings, filaments, printer.
        let of = [("process", process.as_str())].into_iter().chain(names.iter().map(|n| ("filament", n.as_str()))).chain([("machine", printer.as_str())]);
        let (mut made_from, mut changed) = (Vec::new(), Vec::new());
        for (kind, name) in of {
            let own = presets.raw(kind, name).unwrap_or_default();
            let users = own.get("from").and_then(Value::as_str).is_some_and(|f| f.eq_ignore_ascii_case("user"));
            made_from.push(presets.parent(kind, name).filter(|_| users).unwrap_or_default());
            changed.push(if users { own.keys().filter(|k| !ABOUT.contains(&k.as_str())).cloned().collect::<Vec<_>>().join(";") } else { String::new() });
        }
        all.insert("inherits_group".into(), json!(made_from));
        all.insert("different_settings_to_system".into(), json!(changed));
        // How much is purged from each filament to each other. The program
        // works it out again from the colours when asked to.
        let n = filaments.len();
        all.insert("flush_volumes_vector".into(), json!(vec!["140"; 2 * n]));
        all.insert("flush_volumes_matrix".into(), json!((0..n * n).map(|i| if i / n == i % n { "0" } else { "280" }).collect::<Vec<_>>()));
        let on = job.on();
        if n > 1 {
            let wide = all.get("prime_tower_width").map(words).and_then(|w| w.first()?.parse().ok()).unwrap_or(60.0);
            let (x, y) = tower(job, &on, bed, wide);
            all.insert("wipe_tower_x".into(), json!(x));
            all.insert("wipe_tower_y".into(), json!(y));
        }
        let version = word(&chosen["app"]["version"]).unwrap_or_else(|| "2.0.0".into());
        all.insert("version".into(), version.clone().into());
        all.insert("name".into(), "project_settings".into());
        all.insert("from".into(), "project".into());

        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        let middle = |plate: usize| job.plates.map_or(0.0, |p| p.middle(plate));
        let project = Project { application: &format!("{}{version}", self.application), settings: &text, bed, middle: &middle };
        let bytes = threemf_project(job.parts, job.finishes, &on, &project).map_err(|e| e.to_string())?;
        gp_kernel::licence::write(out, &bytes).map_err(|e| e.to_string())?;
        Ok(Written { printer, process, filaments: names })
    }
}

/// The name of a plate, which some settings give as a number.
fn plate(v: &Value) -> Option<&str> {
    match v.as_str()?.trim() {
        "" | "0" => None,
        "1" => Some("Cool Plate"),
        "2" => Some("Engineering Plate"),
        "3" => Some("High Temp Plate"),
        "4" => Some("Textured PEI Plate"),
        name => name.parse::<u32>().is_err().then_some(name),
    }
}

/// The settings of all filaments, a list with a word for each. One that is
/// not in all of them is filled in where it is known what it means to leave
/// it out, and else left to the program for all.
fn together(filaments: &[&Preset]) -> Map<String, Value> {
    let keys: BTreeSet<&String> = filaments.iter().flat_map(|f| f.keys()).filter(|k| !ABOUT.contains(&k.as_str())).collect();
    let mut all = Map::new();
    for key in keys {
        let missing = || match key.as_str() {
            "filament_notes" => Some(""),
            k if k.starts_with("activate_") || k.starts_with("enable_") || k.contains("chamber_temperature") => Some("0"),
            "filament_is_support" | "filament_soluble" | "additional_cooling_fan_speed" => Some("0"),
            // These take the place of a setting of the printer.
            k if ["filament_retract", "filament_deretract", "filament_z_hop", "filament_wipe"].iter().any(|start| k.starts_with(start)) => Some("nil"),
            _ => None,
        };
        let each: Option<Vec<Vec<String>>> = filaments.iter().map(|f| match f.get(key).map(words) {
            Some(w) if !w.is_empty() => Some(w),
            _ => missing().map(|m| vec![m.to_string()]),
        }).collect();
        if let Some(each) = each {
            all.insert(key.clone(), json!(each.concat()));
        }
    }
    all
}

/// Where the purge tower goes on each plate: a corner no part reaches into,
/// and of those the furthest from the parts.
fn tower(job: &Job, on: &[usize], [least, size]: [[f64; 2]; 2], wide: f64) -> (Vec<String>, Vec<String>) {
    const EDGE: f64 = super::TOWER_EDGE;
    let mut plates: Vec<usize> = if on.is_empty() { vec![0] } else { on.to_vec() };
    plates.sort_unstable();
    plates.dedup();
    plates.iter().map(|plate| {
        let points = || job.parts.iter().enumerate().filter(|(i, _)| on.is_empty() || on[*i] == *plate).flat_map(|(_, p)| &p.1.positions);
        let reach = points().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, p| [r[0].min(p[0]), r[1].min(p[1]), r[2].max(p[0]), r[3].max(p[1])]);
        let middle = if on.is_empty() { [(reach[0] + reach[2]) / 2.0, (reach[1] + reach[3]) / 2.0] } else { [job.plates.map_or(0.0, |p| p.middle(*plate)), 0.0] };
        let most = |i: usize| (least[i] + size[i] - EDGE - wide).max(least[i]);
        let corners = [[least[0] + EDGE, most(1)], [most(0), most(1)], [least[0] + EDGE, least[1] + EDGE], [most(0), least[1] + EDGE]];
        let away = |c: &[f64; 2]| {
            let at = [c[0] + wide / 2.0 - least[0] - size[0] / 2.0 + middle[0], c[1] + wide / 2.0 - least[1] - size[1] / 2.0 + middle[1]];
            points().map(|p| (p[0] - at[0]).hypot(p[1] - at[1])).fold(f64::MAX, f64::min)
        };
        // A large flat part may have all its points far from a corner it covers.
        let taken = |c: &[f64; 2]| {
            let lo = [c[0] - least[0] - size[0] / 2.0 + middle[0], c[1] - least[1] - size[1] / 2.0 + middle[1]];
            job.parts.iter().enumerate().filter(|(i, _)| on.is_empty() || on[*i] == *plate).any(|(_, p)| {
                let r = p.1.positions.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, p| [r[0].min(p[0]), r[1].min(p[1]), r[2].max(p[0]), r[3].max(p[1])]);
                r[0] < lo[0] + wide && r[2] > lo[0] && r[1] < lo[1] + wide && r[3] > lo[1]
            })
        };
        let best = corners.iter().copied().reduce(|a, b| match (taken(&a), taken(&b)) {
            (true, false) => b,
            (false, true) => a,
            _ if away(&b) > away(&a) + 1e-6 => b,
            _ => a,
        }).unwrap_or(least);
        // Counted from the corner of the plate.
        (format!("{:.2}", best[0]), format!("{:.2}", best[1]))
    }).unzip()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slicing::tests::cube;
    use gp_kernel::export::{Finish, text_in_zip};
    use gp_kernel::scene::Plates;

    /// A program with presets of its own and settings in a folder for its
    /// version, as Creality Print has them.
    fn set_up(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("mechwright-family-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |path: &str, v: Value| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, v.to_string()).unwrap();
        };
        put("set/Creality/Creality Print/7.2/Creality.conf", json!({}));
        put("set/Creality/Creality Print/7.3/Creality.conf", json!({
            "app": {"version": "7.3.1", "curr_bed_type": "4"}, "models": [{"vendor": "Maker"}],
            "presets": {"machine": "Mine", "process": "0.2 @K", "filaments": ["Own PLA @K"]},
        }));
        put("set/Creality/Creality Print/7.3/user/1/machine/Mine.json", json!({"from": "User", "inherits": "K", "retract": "2"}));
        let maker = "prog/Creality Print 7.3/resources/profiles/Maker";
        // Another maker has a base of the same name, with another plate.
        put("prog/Creality Print 7.3/resources/profiles/Else/machine/base.json", json!({"printable_area": ["0x0", "9x9"]}));
        put(&format!("{maker}/machine/base.json"), json!({"printable_area": "0x0,200x0,200x180,0x180", "gcode": "G28\nM83"}));
        put(&format!("{maker}/machine/K.json"), json!({"inherits": "base", "retract": "1", "instantiation": "true"}));
        put(&format!("{maker}/process/0.2 @K.json"), json!({"layer_height": "0.2", "prime_tower_width": "35", "compatible_printers": ["K"]}));
        for (name, kind, more) in [("Own PLA @K", "PLA", json!({"temperature": ["215"], "filament_notes": "\"\""})), ("Generic PETG @K", "PETG", json!({"temperature": "240", "chamber_temperature": "30", "filament_z_hop": ["0.4"], "odd": ["1"]}))] {
            let mut preset = json!({"filament_type": [kind], "compatible_printers": ["K"], "instantiation": "true", "filament_id": kind});
            preset.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            put(&format!("{maker}/filament/{name}.json"), preset);
        }
        (root.clone(), root.join("prog/Creality Print 7.3/CrealityPrint.exe"))
    }

    #[test]
    fn a_project_has_the_chosen_printer_and_a_filament_for_each_material() {
        let (root, exe) = set_up("whole");
        let (a, b, c) = (cube(0.0), cube(20.0), cube(240.0));
        let parts = [("a".to_string(), &a), ("b".to_string(), &b), ("c".to_string(), &c)];
        let finishes = [Finish::new([200, 40, 40], Some("PLA")), Finish::new([40, 80, 200], Some("PETG")), Finish::new([200, 40, 40], Some("PLA"))];
        let plates = Plates { count: 2, step: 240.0 };
        let out = root.join("out.3mf");
        let written = CREALITY.write(&exe, &root.join("set"), &Job { parts: &parts, finishes: &finishes, plates: Some(&plates) }, &out).unwrap();
        assert_eq!(written, Written { printer: "Mine".into(), process: "0.2 @K".into(), filaments: vec!["Own PLA @K".into(), "Generic PETG @K".into()] });
        let file = std::fs::read(&out).unwrap();
        let all: Value = serde_json::from_str(&text_in_zip(&file, "Metadata/project_settings.config").unwrap()).unwrap();
        for (key, value) in [
            ("retract", json!("2")),
            ("gcode", json!("G28\nM83")),
            ("layer_height", json!("0.2")),
            ("curr_bed_type", json!("Textured PEI Plate")),
            ("temperature", json!(["215", "240"])),
            ("filament_notes", json!(["", ""])),
            ("chamber_temperature", json!(["0", "30"])),
            ("filament_z_hop", json!(["nil", "0.4"])),
            ("filament_colour", json!(["#C82828", "#2850C8"])),
            ("flush_volumes_matrix", json!(["0", "280", "280", "0"])),
            ("inherits_group", json!(["", "", "", "K"])),
            ("different_settings_to_system", json!(["", "", "", "retract"])),
            ("printer_settings_id", json!("Mine")),
        ] {
            assert_eq!(all[key], value, "{key}");
        }
        // One filament says nothing of it, so it is not made up for it.
        assert!(all.get("odd").is_none() && all.get("compatible_printers").is_none());
        assert_eq!(all["wipe_tower_x"].as_array().map(Vec::len), Some(2));
        let model = text_in_zip(&file, "3D/3dmodel.model").unwrap();
        assert!(model.contains(">Creality_Print V7.3.1<"), "{model}");
        // The second plate is 1.2 plates to the right of the first.
        for to in ["100 90 ", "100 90 "] {
            assert!(model.contains(&format!("transform=\"1 0 0 0 1 0 0 0 1 {to}")), "{model}");
        }
        let settings = text_in_zip(&file, "Metadata/model_settings.config").unwrap();
        assert_eq!(settings.matches("<plate>").count(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_is_missing_is_said() {
        let (root, exe) = set_up("missing");
        let a = cube(0.0);
        let parts = [("a".to_string(), &a)];
        let out = root.join("out.3mf");
        let ask = |base: &Path, material: &str| CREALITY.write(&exe, base, &Job { parts: &parts, finishes: &[Finish::new([1, 2, 3], Some(material))], plates: None }, &out).unwrap_err();
        assert!(ask(&root, "PLA").contains("has not been set up"));
        assert!(ask(&root.join("set"), "ABS").contains("no ABS filament"));
        assert!(ask(&root.join("set"), "Standard resin").contains("not a filament"));
        assert!(!out.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_purge_tower_keeps_away_from_the_parts() {
        let (a, b) = (cube(0.0), cube(60.0));
        let parts = [("a".to_string(), &a), ("b".to_string(), &b)];
        // Two parts that are both left of the middle of their plate.
        let plates = Plates { count: 2, step: 300.0 };
        let job = Job { parts: &parts, finishes: &[], plates: Some(&plates) };
        let (x, y) = tower(&job, &[], [[0.0, 0.0], [200.0, 200.0]], 35.0);
        assert_eq!((x.len(), y.len()), (1, 1));
        let (x, y): (f64, f64) = (x[0].parse().unwrap(), y[0].parse().unwrap());
        assert!((15.0..=150.0).contains(&x) && (15.0..=150.0).contains(&y));
        assert!(y + 35.0 < 90.0 || y > 110.0, "the tower stands in the parts: {x} {y}");
        // A part that leaves only a strip on the left.
        let mut wide = cube(0.0);
        for p in &mut wide.positions {
            *p = [if p[0] > 0.0 { 99.0 } else { -45.0 }, if p[1] > 0.0 { 99.0 } else { -99.0 }, p[2]];
        }
        let parts = [("wide".to_string(), &wide)];
        let plates = Plates { count: 1, step: 300.0 };
        let job = Job { parts: &parts, finishes: &[], plates: Some(&plates) };
        let (x, _) = tower(&job, &[0], [[0.0, 0.0], [200.0, 200.0]], 35.0);
        assert_eq!(x, ["15.00"], "only on the left is there room");
    }
}
