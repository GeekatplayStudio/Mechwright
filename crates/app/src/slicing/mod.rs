//! Whole projects for slicers: the printer and the print settings chosen in
//! the slicer, and a filament for each material and colour.

use std::path::{Path, PathBuf};

use gp_kernel::TriMesh;
use gp_kernel::export::Finish;
use gp_kernel::scene::Plates;

pub mod family;
pub mod packed;
pub mod presets;
pub mod prusa;
pub mod tower;

/// What was written, for telling the user.
#[derive(Debug, PartialEq)]
pub struct Written {
    pub printer: String,
    pub process: String,
    /// One preset name for each filament, in filament order.
    pub filaments: Vec<String>,
    /// The plates without room for a purge tower, from 0.
    pub crowded: Vec<usize>,
}

/// What to print: the solids with their names, how each is finished, and the
/// plates they are laid out on.
pub struct Job<'a> {
    pub parts: &'a [(String, &'a TriMesh)],
    pub finishes: &'a [Finish],
    pub plates: Option<&'a Plates>,
}

impl Job<'_> {
    /// The plate of each part, and none when all stand on the same one.
    pub fn on(&self) -> Vec<usize> {
        let on = self.plates.map(|p| gp_kernel::export::plates_of(self.parts, p)).unwrap_or_default();
        if on.iter().any(|p| *p != on[0]) { on } else { Vec::new() }
    }

    pub fn filaments(&self) -> Vec<Finish> {
        gp_kernel::export::filaments(self.parts, self.finishes)
    }
}

/// How a project for a slicer is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bambu,
    Creality,
    Orca,
    Prusa,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Bambu, Kind::Creality, Kind::Orca, Kind::Prusa];

    /// The word that stands for it in the settings and on the command line.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Bambu => "bambu",
            Kind::Creality => "creality",
            Kind::Orca => "orca",
            Kind::Prusa => "prusa",
        }
    }

    pub fn by_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }

    /// The name of the program, as in the list of slicers.
    pub fn program(self) -> &'static str {
        match self {
            Kind::Bambu => "Bambu Studio",
            Kind::Creality => "Creality Print",
            Kind::Orca => "OrcaSlicer",
            Kind::Prusa => "PrusaSlicer",
        }
    }

    pub fn of(program: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.program() == program)
    }

    /// Write a project for the program at `exe`.
    pub fn write(self, exe: &Path, job: &Job, out: &Path) -> Result<Written, String> {
        let base = || settings_base().ok_or_else(|| format!("the settings of {} were not found", self.program()));
        match self {
            Kind::Bambu => crate::bambu::export(job, out),
            Kind::Creality => family::CREALITY.write(exe, &base()?, job, out),
            Kind::Orca => family::ORCA.write(exe, &base()?, job, out),
            Kind::Prusa => prusa::write(exe, &base()?, job, out),
        }
    }
}

/// Where programs keep the settings of this user.
pub fn settings_base() -> Option<PathBuf> {
    if let Some(own) = std::env::var_os("MECHWRIGHT_SLICER_SETTINGS") {
        return Some(PathBuf::from(own));
    }
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library").join("Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| home().map(|h| h.join(".config")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp_kernel::shape::{Fill, Shape, build};
    use gp_kernel::text::NoFonts;

    /// A box of 10 by 20 by 5 mm with its middle at `x`.
    pub fn cube(x: f64) -> TriMesh {
        let mut mesh = build(&Shape::Box { size: [10.0, 20.0, 5.0] }, &Fill::Solid, &NoFonts).unwrap().mesh();
        mesh.positions.iter_mut().for_each(|p| p[0] += x);
        mesh
    }

    #[test]
    fn a_slicer_has_one_word_and_one_name() {
        for kind in Kind::ALL {
            assert_eq!((Kind::by_id(kind.id()), Kind::of(kind.program())), (Some(kind), Some(kind)));
        }
        assert_eq!((Kind::by_id("3mf"), Kind::of("UltiMaker Cura")), (None, None));
    }

    /// The slicers themselves read the projects and slice them, with every
    /// colour. Those installed are asked, and those named in
    /// MECHWRIGHT_SLICERS, separated by `;`. Creality Print has no command
    /// line for it.
    #[test]
    #[ignore = "needs slicers"]
    fn the_slicers_slice_a_sample() {
        use std::process::{Command, Stdio};
        let named = std::env::var("MECHWRIGHT_SLICERS").unwrap_or_default();
        let of_file = |exe: &str| {
            let name = Path::new(exe).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let kind = [("bambu", Kind::Bambu), ("orca", Kind::Orca), ("prusa", Kind::Prusa)].into_iter().find(|(n, _)| name.starts_with(n)).map(|k| k.1);
            (kind.unwrap_or_else(|| panic!("{exe} is no slicer that can be asked")), PathBuf::from(exe))
        };
        let mut slicers: Vec<(Kind, PathBuf)> = named.split(';').filter(|s| !s.is_empty()).map(of_file).collect();
        slicers.extend(crate::slicers::installed().into_iter().filter_map(|s| Some((s.project.filter(|k| *k != Kind::Creality)?, s.exe))));
        assert!(!slicers.is_empty(), "no slicer was found");

        let base = std::env::temp_dir().join(format!("mechwright-slice-{}", std::process::id()));
        let samples: [(&str, usize, &[(&str, serde_json::Value)]); 4] = [
            ("one", 1, &[("add_gear", serde_json::json!({"teeth": 20, "module": 1.5, "width": 8, "position": [0, 0, 4]}))]),
            ("lid", 2, &[("add_box_with_lid", serde_json::json!({"width": 50, "depth": 40, "height": 15}))]),
            ("four", 4, &[("add_box", serde_json::json!({"width": 12, "depth": 12, "height": 6, "position": [-40, 0, 0], "color": "#ff0000"})), ("add_box", serde_json::json!({"width": 12, "depth": 12, "height": 6, "position": [-10, 0, 0], "color": "#00ff00"})), ("add_cylinder", serde_json::json!({"diameter": 12, "height": 6, "position": [20, 0, 0], "color": "#0000ff"})), ("add_cylinder", serde_json::json!({"diameter": 12, "height": 6, "position": [50, 0, 0], "color": "#ffff00"}))]),
            // One part, with two of its surfaces in filaments of their own.
            ("painted", 3, &[("add_box", serde_json::json!({"width": 30, "depth": 30, "height": 8, "color": "#808080"})), ("paint_surface", serde_json::json!({"id": 1, "side": "top", "color": "#ff0000"})), ("paint_surface", serde_json::json!({"id": 1, "side": "left", "color": "#0000ff"}))]),
        ];
        let mut wrong = Vec::new();
        for (sample, colours, steps) in &samples {
            let mut s = gp_kernel::api::Session::new(Box::new(NoFonts), Vec::new());
            for (tool, args) in *steps {
                s.call(tool, args).unwrap_or_else(|e| panic!("{tool}: {e}"));
            }
            let (meshes, finishes) = s.print_parts().unwrap();
            let refs: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
            for (kind, exe) in &slicers {
                let dir = base.join(format!("{sample}-{}", kind.id()));
                let (project, own) = (dir.join("sample.3mf"), dir.join("settings"));
                std::fs::create_dir_all(&own).unwrap();
                let written = kind.write(exe, &Job { parts: &refs, finishes: &finishes, plates: None }, &project).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
                // A printer with one nozzle and nothing to change filaments
                // has one.
                let filaments = written.filaments.len();
                assert!(filaments == *colours || *kind == Kind::Prusa && filaments == 1, "{sample}: {kind:?} {filaments}");
                let mut run = Command::new(exe);
                // With settings of its own, so that those of the user stay.
                match kind {
                    Kind::Prusa => run.arg("--datadir").arg(&own).args(["--no-binary-gcode", "-g", "-o"]).arg(dir.join("plate_1.gcode")).arg(&project),
                    _ => run.arg("--datadir").arg(&own).args(["--slice", "0", "--outputdir"]).arg(&dir).arg(&project),
                };
                let out = run.stdin(Stdio::null()).output().unwrap();
                let code = std::fs::read_to_string(dir.join("plate_1.gcode")).unwrap_or_default();
                // The tools that are called for, apart from numbers that only
                // stand for putting the filament away.
                let tools: std::collections::BTreeSet<usize> = code.lines().filter_map(|l| l.strip_prefix('T')?.split_whitespace().next()?.parse().ok()).filter(|t| *t < 16).collect();
                let lines = code.lines().filter(|l| l.starts_with("G1 ") && l.contains(" E")).count();
                // And the filament that each of them lays down.
                let mut used = vec![0; filaments];
                let mut tool = 0;
                for l in code.lines() {
                    if let Some(t) = l.strip_prefix('T').and_then(|l| l.split_whitespace().next()?.parse::<usize>().ok()).filter(|t| *t < filaments) {
                        tool = t;
                    } else if l.starts_with("G1 ") && l.contains(" E") && !l.contains(" E-") && (l.contains(" X") || l.contains(" Y")) {
                        used[tool] += 1;
                    }
                }
                let whole = filaments == 1 || tools == (0..filaments).collect() && !used.contains(&0);
                println!("{sample} {}: {} {} lines, tools {tools:?}, lines of each {used:?}, {}", kind.program(), out.status, lines, written.printer);
                if !out.status.success() || lines < 200 || !whole {
                    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
                    let end: Vec<&str> = said.lines().rev().take(6).collect();
                    wrong.push(format!("{sample} in {}: {}, {lines} lines, tools {tools:?}: {}", kind.program(), out.status, end.join(" | ")));
                }
            }
        }
        let _ = std::fs::remove_dir_all(&base);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn all_on_one_plate_is_like_having_none() {
        let (a, b) = (cube(0.0), cube(120.0));
        let parts = [("a".to_string(), &a), ("b".to_string(), &b)];
        let plates = Plates { count: 2, step: 120.0 };
        let on = |parts: &[(String, &TriMesh)], plates: Option<&Plates>| Job { parts, finishes: &[], plates }.on();
        assert_eq!(on(&parts, Some(&plates)), [0, 1]);
        assert!(on(&parts, None).is_empty() && on(&parts[..1], Some(&plates)).is_empty());
    }
}
