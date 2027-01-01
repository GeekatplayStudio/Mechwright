//! Projects for PrusaSlicer. Its command line says which filaments go with a
//! printer and writes out the full settings of presets, but it leaves them
//! out of the 3MF it makes; so the project is put together here.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use gp_kernel::TriMesh;
use gp_kernel::export::{Finish, Slots, archive, paint_code, slots_of, xml};
use serde_json::Value;

use super::presets::filament_type;
use super::tower::{self, Places, Tower};
use super::{Job, Written};

/// It has nine plates and no more.
const PLATES: usize = 9;

/// Values by name. A list has `;` between its texts and `,` between numbers.
type Settings = BTreeMap<String, String>;

fn read(text: &str) -> Settings {
    text.lines().filter_map(|l| l.split_once('=')).filter(|(k, _)| !k.starts_with(['#', '['])).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect()
}

/// The section `[presets]` of its settings: what was chosen last.
fn chosen(text: &str) -> Settings {
    let inside = text.split("\n[presets]").nth(1).and_then(|t| t.split("\n[").next()).unwrap_or("");
    read(inside)
}

/// The filaments loaded, one for each extruder.
fn loaded(chosen: &Settings) -> Vec<String> {
    let more = (1..32).map_while(|i| chosen.get(&format!("filament_{i}")));
    chosen.get("filament").into_iter().chain(more).cloned().collect()
}

/// Where each plate lies from the first, in plates: they fill a square that
/// grows to the right and up.
fn place(index: usize) -> (usize, usize) {
    let side = (0..).find(|a| (a + 1) * (a + 1) > index).unwrap_or(0);
    let rest = index - side * side;
    if rest < side { (side, rest) } else { (rest - side, side) }
}

/// The filament of this type among the names, one that is loaded if it can
/// be. PrusaSlicer calls TPU and its like FLEX.
fn filament(kind: &str, loaded: &[String], all: &[String]) -> Option<String> {
    let words: &[&str] = match kind {
        "TPU" => &["FLEX", "TPU"],
        "PA" => &["PA", "NYLON"],
        "PA-CF" => &["PA-CF", "PA11-CF", "PA6-CF", "NYLON-CF"],
        "PLA-CF" => &["PLA-CF"],
        "PETG-CF" => &["PETG-CF"],
        kind => &[kind],
    };
    let is = |name: &str| {
        let name = name.split(" @").next().unwrap_or(name).to_uppercase();
        let plain = !kind.contains('-');
        name.split([' ', '(', ')', '/']).any(|w| words.contains(&w)) && !(plain && name.contains("CF"))
    };
    let begins = |start: &str| all.iter().find(|n| n.starts_with(start) && is(n));
    loaded.iter().find(|n| all.contains(n) && is(n)).or_else(|| begins("Generic ")).or_else(|| begins("Prusament ")).or_else(|| all.iter().find(|n| is(n))).cloned()
}

fn console(exe: &Path) -> PathBuf {
    let beside = exe.with_file_name("prusa-slicer-console.exe");
    if beside.is_file() { beside } else { exe.to_path_buf() }
}

/// What it answers, and its last word of complaint. How it ends says
/// nothing: it reports a failure after a good answer too.
fn run(exe: &Path, settings: &Path, args: &[&str]) -> Result<(String, String), String> {
    let mut command = std::process::Command::new(console(exe));
    command.arg("--datadir").arg(settings).args(args).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    let out = command.output().map_err(|e| format!("PrusaSlicer could not be started: {e}"))?;
    let said = String::from_utf8_lossy(&out.stderr).lines().rfind(|l| !l.trim().is_empty()).map_or_else(|| out.status.to_string(), |l| l.trim().to_string());
    Ok((String::from_utf8_lossy(&out.stdout).into_owned(), said))
}

/// The names in a list of profiles, which are plain or have more to them.
fn names(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(|p| p.as_str().or_else(|| p["name"].as_str()).map(str::to_string)).collect()
}

pub fn write(exe: &Path, base: &Path, job: &Job, out: &Path) -> Result<Written, String> {
    let settings = Some(base.join("PrusaSlicer")).filter(|p| p.join("PrusaSlicer.ini").is_file()).ok_or("PrusaSlicer has not been set up on this computer: start it once and choose your printer")?;
    let last = chosen(&std::fs::read_to_string(settings.join("PrusaSlicer.ini")).map_err(|e| e.to_string())?);
    let word = |key: &str| last.get(key).filter(|s| !s.is_empty()).cloned();
    let printer = word("printer").ok_or("no printer is chosen in PrusaSlicer: start it and choose one")?;
    let process = word("print").ok_or("no print settings are chosen in PrusaSlicer: start it and choose them")?;
    let loaded = loaded(&last);

    let (answer, said) = run(exe, &settings, &["--printer-profile", &printer, "--query-print-filament-profiles"])?;
    let answer: Value = answer.find('{').and_then(|i| serde_json::from_str(&answer[i..]).ok()).ok_or_else(|| format!("PrusaSlicer does not say which filaments go with \"{printer}\": {said}"))?;
    let mine = answer["print_profiles"].as_array().into_iter().flatten().find(|p| p["name"] == process.as_str()).ok_or_else(|| format!("PrusaSlicer does not print \"{process}\" on the printer \"{printer}\""))?;
    let all = [names(&mine["filament_profiles"]), names(&mine["user_filament_profiles"])].concat();

    let parts: Vec<(usize, &(String, &TriMesh))> = job.parts.iter().enumerate().filter(|(_, p)| !p.1.tris.is_empty()).collect();
    if parts.is_empty() {
        return Err(gp_kernel::KernelError::Empty.to_string());
    }
    let own: Vec<(String, &TriMesh)> = parts.iter().map(|(_, p)| (*p).clone()).collect();
    let finishes: Vec<Finish> = parts.iter().map(|(i, _)| job.finishes.get(*i).cloned().unwrap_or_else(|| Finish::new(Finish::GREY, None))).collect();
    let mut slots = slots_of(&own, &finishes);
    let mut wanted = std::mem::take(&mut slots.filaments);
    let many = loaded.len().max(1);
    if wanted.len() > many {
        // One filament cannot be two materials, but it can stand for colours.
        if wanted.iter().any(|f| f.material != wanted[0].material) {
            return Err(format!("the design is printed in {} filaments and the printer \"{printer}\" has room for {many}", wanted.len()));
        }
        wanted.truncate(1);
        slots.of.fill(0);
        slots.painted.fill(None);
    }
    let mut filaments = Vec::new();
    for i in 0..many {
        filaments.push(match wanted.get(i) {
            None => loaded.get(i).filter(|n| all.contains(n)).or(filaments.first()).cloned().unwrap_or_default(),
            Some(Finish { material: None, .. }) => loaded.get(i).filter(|n| all.contains(n)).cloned().or_else(|| filament("PLA", &loaded, &all)).ok_or("PrusaSlicer has no filament for this printer")?,
            Some(Finish { material: Some(m), .. }) => {
                let kind = filament_type(m).ok_or_else(|| format!("{m} is not a filament; PrusaSlicer prints filament only"))?;
                filament(kind, &loaded, &all).ok_or_else(|| format!("PrusaSlicer has no {kind} filament for the printer \"{printer}\""))?
            }
        });
    }

    let saved = std::env::temp_dir().join(format!("mechwright-prusa-{}.ini", std::process::id()));
    let _ = std::fs::remove_file(&saved);
    let (_, said) = run(exe, &settings, &["--printer-profile", &printer, "--print-profile", &process, "--material-profile", &filaments.join(";"), "--save", &saved.to_string_lossy()])?;
    let text = std::fs::read_to_string(&saved).map_err(|_| format!("PrusaSlicer did not write its settings: {said}"));
    let _ = std::fs::remove_file(&saved);
    let mut config = read(&text?);
    let colours: Vec<String> = (0..many).map(|i| wanted.get(i).map_or("\"\"".into(), |f| format!("#{:02X}{:02X}{:02X}", f.color[0], f.color[1], f.color[2]))).collect();
    config.insert("extruder_colour".into(), colours.join(";"));
    config.remove("compatible_printers");
    let own_job = Job { parts: &own, finishes: &finishes, plates: job.plates };
    let found = (wanted.len() > 1).then(|| towers(&own_job, &config)).flatten().unwrap_or_default();
    let bytes = project(&own, &slots, job, &parts.iter().map(|p| p.0).collect::<Vec<_>>(), &config, &found)?;
    gp_kernel::licence::write(out, &bytes).map_err(|e| e.to_string())?;
    filaments.truncate(wanted.len());
    Ok(Written { printer, process, filaments, crowded: found.crowded })
}

/// The corner of the plate and its size.
fn bed(config: &Settings) -> Option<[[f64; 2]; 2]> {
    let corners: Vec<[f64; 2]> = config.get("bed_shape").into_iter().flat_map(|s| s.split(',')).filter_map(|c| c.trim().split_once('x')).filter_map(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?])).collect();
    let r = corners.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, c| [r[0].min(c[0]), r[1].min(c[1]), r[2].max(c[0]), r[3].max(c[1])]);
    (r[2] > r[0] && r[3] > r[1]).then_some([[r[0], r[1]], [r[2] - r[0], r[3] - r[1]]])
}

/// Where the purge towers go.
fn towers(job: &Job, config: &Settings) -> Option<Places> {
    let number = |key: &str| config.get(key).and_then(|v| v.split([',', ';']).next()?.trim().parse::<f64>().ok());
    bed(config).map(|bed| tower::places(job, bed, &Tower::of_prusa(number), &[]))
}

/// A surface can be painted with this many filaments.
const PAINTS: usize = 15;

/// The file: an object for each plate, its parts as pieces of one mesh, and
/// the settings as comments.
fn project(parts: &[(String, &TriMesh)], slots: &Slots, job: &Job, index: &[usize], config: &Settings, towers: &Places) -> Result<Vec<u8>, String> {
    let [least, size] = bed(config).ok_or("PrusaSlicer does not say how large the plate of this printer is")?;
    let gap = (size[0].hypot(size[1]) * 0.3).min(100.0);
    let on = job.on();
    let mut plates = on.clone();
    plates.sort_unstable();
    plates.dedup();
    if plates.is_empty() {
        plates.push(0);
    }
    if plates.len() > PLATES {
        return Err(format!("the design is on {} plates and PrusaSlicer has {PLATES}", plates.len()));
    }
    let slot_of = &slots.of;
    // How painted triangles are written, for those that have any.
    let painted = if slots.painted.iter().any(Option::is_some) { "<metadata name=\"slic3rpe:MmPaintingVersion\">1</metadata>\n" } else { "" };
    let title = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
    let mut model = format!("{title}<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:slic3rpe=\"http://schemas.slic3r.org/3mf/2017/06\">\n<metadata name=\"slic3rpe:Version3mf\">1</metadata>\n{painted}<metadata name=\"Description\">{}</metadata>\n<metadata name=\"Application\">PrusaSlicer-2.9.0</metadata>\n<resources>\n", xml(&gp_kernel::licence::line()));
    let (mut pieces, mut build) = (format!("{title}<config>\n"), String::new());
    for (k, plate) in plates.iter().enumerate() {
        let id = k + 1;
        let members: Vec<usize> = (0..parts.len()).filter(|i| on.is_empty() || on[index[*i]] == *plate).collect();
        let reach = members.iter().flat_map(|i| &parts[*i].1.positions).fold([[f64::MAX; 3], [f64::MIN; 3]], |[a, b], v| [[a[0].min(v[0]), a[1].min(v[1]), a[2].min(v[2])], [b[0].max(v[0]), b[1].max(v[1]), b[2].max(v[2])]]);
        let from = tower::middle(job, &on, *plate, size);
        let name = if on.is_empty() { members.first().filter(|_| members.len() == 1).map(|i| parts[*i].0.clone()).unwrap_or_default() } else { format!("Plate {}", plate + 1) };
        let _ = write!(pieces, "<object id=\"{id}\" instances_count=\"1\">\n<metadata type=\"object\" key=\"name\" value=\"{0}\"/>\n<metadata type=\"object\" key=\"extruder\" value=\"{1}\"/>\n", xml(&name), slot_of[members[0]] + 1);
        let _ = writeln!(model, "<object id=\"{id}\" type=\"model\"><mesh><vertices>");
        let (mut triangles, mut first, mut point) = (String::new(), 0, 0);
        for i in members {
            let (name, mesh) = &parts[i];
            for p in &mesh.positions {
                let _ = writeln!(model, "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", p[0], p[1], p[2]);
            }
            for (k, t) in mesh.tris.iter().enumerate() {
                let [a, b, c] = t.map(|v| v as usize + point);
                let code = slots.of_triangle(i, k).map(|slot| slot + 1).filter(|n| *n <= PAINTS).and_then(paint_code);
                let code = code.map_or_else(String::new, |code| format!(" slic3rpe:mmu_segmentation=\"{code}\""));
                let _ = writeln!(triangles, "<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"{code}/>");
            }
            let last = first + mesh.tris.len() - 1;
            let _ = write!(pieces, "<volume firstid=\"{first}\" lastid=\"{last}\">\n<metadata type=\"volume\" key=\"name\" value=\"{}\"/>\n<metadata type=\"volume\" key=\"volume_type\" value=\"ModelPart\"/>\n<metadata type=\"volume\" key=\"extruder\" value=\"{}\"/>\n</volume>\n", xml(name), slot_of[i] + 1);
            (first, point) = (last + 1, point + mesh.positions.len());
        }
        let _ = writeln!(model, "</vertices><triangles>\n{triangles}</triangles></mesh></object>");
        pieces.push_str("</object>\n");
        let (right, up) = place(k);
        let x = least[0] + size[0] / 2.0 + right as f64 * (size[0] + gap) - from[0];
        let y = least[1] + size[1] / 2.0 + up as f64 * (size[1] + gap) - from[1];
        let _ = writeln!(build, "<item objectid=\"{id}\" transform=\"1 0 0 0 1 0 0 0 1 {x} {y} {}\" printable=\"1\"/>", -reach[0][2]);
    }
    let _ = writeln!(model, "</resources>\n<build>\n{build}</build>\n</model>");
    pieces.push_str("</config>\n");
    let config: String = std::iter::once("; generated by PrusaSlicer, put into this file by Mechwright Studio\n\n".to_string()).chain(config.iter().map(|(k, v)| format!("; {k} = {v}\n"))).collect();
    let mut files = vec![("3D/3dmodel.model", model.as_str()), ("Metadata/Slic3r_PE.config", &config), ("Metadata/Slic3r_PE_model.config", &pieces)];
    let mut stand = title.to_string();
    for (k, at) in towers.at.iter().enumerate() {
        let _ = writeln!(stand, "<wipe_tower_information bed_idx=\"{k}\" position_x=\"{:.2}\" position_y=\"{:.2}\" rotation_deg=\"0\"/>", at[0] + least[0], at[1] + least[1]);
    }
    if !towers.at.is_empty() {
        files.push(("Metadata/Prusa_Slicer_wipe_tower_information.xml", &stand));
    }
    archive(&files).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plates_fill_a_growing_square() {
        assert_eq!((0..9).map(place).collect::<Vec<_>>(), [(0, 0), (1, 0), (0, 1), (1, 1), (2, 0), (2, 1), (0, 2), (1, 2), (2, 2)]);
    }

    #[test]
    fn what_was_chosen_last_is_read() {
        let ini = "version = 2\n\n[filaments]\nfilament = no\n\n[presets]\nfilament = Generic PLA @X\nfilament_1 = Generic PETG @X\nprint = 0.20mm\nprinter = X\n\n[vendor:P]\nprinter = other\n";
        let last = chosen(ini);
        assert_eq!((last["printer"].as_str(), last["print"].as_str()), ("X", "0.20mm"));
        assert_eq!(loaded(&last), ["Generic PLA @X", "Generic PETG @X"]);
    }

    #[test]
    fn the_project_holds_each_plate_and_the_settings() {
        let (a, b) = (crate::slicing::tests::cube(0.0), crate::slicing::tests::cube(120.0));
        let parts = [("A & B".to_string(), &a), ("C".to_string(), &b)];
        let plates = gp_kernel::scene::Plates { count: 2, step: 120.0 };
        let job = Job { parts: &parts, finishes: &[], plates: Some(&plates) };
        let config = read("bed_shape = 0x0,100x0,100x80,0x80\nlayer_height = 0.2\n");
        let slots = Slots { of: vec![0, 1], painted: vec![None, Some([2, 1].repeat(6))], ..Slots::default() };
        let file = project(&parts, &slots, &job, &[0, 1], &config, &towers(&job, &config).unwrap()).unwrap();
        let text = |name: &str| gp_kernel::export::text_in_zip(&file, name).unwrap();
        // The second plate is one plate and 0.3 of its diagonal to the right.
        let model = text("3D/3dmodel.model");
        let places: Vec<f64> = model.split("<item ").skip(1).map(|i| i.split("transform=\"").nth(1).unwrap().split(' ').nth(9).unwrap().parse().unwrap()).collect();
        let gap = 100f64.hypot(80.0) * 0.3;
        assert!((places[0] - 50.0).abs() < 1e-9 && (places[1] - (50.0 + 100.0 + gap - 120.0)).abs() < 1e-9, "{places:?}");
        // Every other triangle of the second has the third filament.
        assert_eq!(model.matches("slic3rpe:mmu_segmentation=\"0C\"/>").count(), 6);
        assert!(model.contains("MmPaintingVersion") && model.matches("mmu_segmentation").count() == 6);
        let pieces = text("Metadata/Slic3r_PE_model.config");
        assert!(pieces.contains("value=\"A &amp; B\"") && pieces.contains("firstid=\"0\" lastid=\"11\"") && pieces.contains("key=\"extruder\" value=\"2\""), "{pieces}");
        assert!(text("Metadata/Slic3r_PE.config").contains("; layer_height = 0.2\n"));
        let stand = text("Metadata/Prusa_Slicer_wipe_tower_information.xml");
        assert!(stand.contains("bed_idx=\"0\" position_x=") && stand.contains("bed_idx=\"1\" position_x="), "{stand}");
    }

    #[test]
    fn a_filament_is_found_by_its_type() {
        let all: Vec<String> = ["Prusament PETG CF @X", "Prusament PETG @X", "Generic PLA Silk @X", "Generic PLA @X", "Generic FLEX @X", "Filamentum PLA-CF @X", "Nylon FX256 @X"].map(String::from).to_vec();
        let pick = |kind: &str, loaded: &[&str]| filament(kind, &loaded.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &all);
        assert_eq!(pick("PETG", &[]).as_deref(), Some("Prusament PETG @X"));
        assert_eq!(pick("PLA", &["Generic PLA @X"]).as_deref(), Some("Generic PLA @X"));
        assert_eq!(pick("TPU", &["Generic PLA @X"]).as_deref(), Some("Generic FLEX @X"));
        assert_eq!(pick("PLA-CF", &[]).as_deref(), Some("Filamentum PLA-CF @X"));
        assert_eq!(pick("PA", &[]).as_deref(), Some("Nylon FX256 @X"));
        assert_eq!(pick("PC", &[]), None);
    }
}
