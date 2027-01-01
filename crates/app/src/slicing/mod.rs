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
