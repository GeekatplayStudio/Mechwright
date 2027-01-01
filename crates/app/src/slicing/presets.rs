//! The presets of Bambu Studio and the slicers that grew from it: a file for
//! each printer, print setting and filament, each saying only how it differs
//! from the one it inherits.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

pub type Preset = Map<String, Value>;

pub const KINDS: [&str; 3] = ["machine", "process", "filament"];

enum Source {
    File(PathBuf),
    Ready(Preset),
}

/// Presets by kind and name. One that is added later takes the place of one
/// with the same name.
#[derive(Default)]
pub struct Presets {
    all: HashMap<(&'static str, String), Source>,
    read: HashMap<PathBuf, Option<Preset>>,
}

/// A settings file. Those of the programs end in a checksum line after the
/// JSON.
pub fn read_json(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    let end = text.rfind('}')?;
    serde_json::from_str(&text[..=end]).ok()
}

/// The words in a value: a list as it is, one word as a list of one. A word
/// on its own can stand in quotes, with what is special in it escaped.
pub fn words(v: &Value) -> Vec<String> {
    match v {
        Value::Array(all) => all.iter().filter_map(|w| w.as_str().map(str::to_string)).collect(),
        Value::String(s) => vec![s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).map_or_else(|| s.clone(), |s| {
            let (mut out, mut rest) = (String::with_capacity(s.len()), s.chars());
            while let Some(c) = rest.next() {
                out.push(match c {
                    '\\' => match rest.next() {
                        Some('n') => '\n',
                        Some('r') => '\r',
                        Some(c) => c,
                        None => '\\',
                    },
                    c => c,
                });
            }
            out
        })],
        _ => Vec::new(),
    }
}

/// The filament type ("PLA", "PETG") of one of our material names.
pub fn filament_type(material: &str) -> Option<&'static str> {
    let name = material.to_ascii_uppercase();
    if name.contains("RESIN") || name.contains("SLS") || name.contains("MJF") {
        return None;
    }
    const TYPES: [(&str, &str); 16] = [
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
    TYPES.iter().find(|(word, _)| name.contains(word)).map(|k| k.1)
}

/// The least corner and the size of the printer's plate.
pub fn bed(machine: &Preset) -> Option<[[f64; 2]; 2]> {
    let area = machine.get("printable_area")?;
    let corners: Vec<[f64; 2]> = words(area).iter().flat_map(|w| w.split(',')).filter_map(|c| {
        let (x, y) = c.trim().split_once('x')?;
        Some([x.parse().ok()?, y.parse().ok()?])
    }).collect();
    let reach = |i: usize| corners.iter().fold((f64::MAX, f64::MIN), |(a, b), c| (a.min(c[i]), b.max(c[i])));
    let (x, y) = (reach(0), reach(1));
    (x.1 > x.0 && y.1 > y.0).then_some([[x.0, y.0], [x.1 - x.0, y.1 - y.0]])
}

/// The parts of the plate where nothing may be printed with every nozzle:
/// those the printer needs for itself, and those one nozzle cannot reach.
pub fn shut(all: &Preset, [least, size]: [[f64; 2]; 2]) -> Vec<[[f64; 2]; 2]> {
    let reach = |area: &str| {
        let corners: Vec<[f64; 2]> = area.split(',').filter_map(|c| c.trim().split_once('x')).filter_map(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?])).collect();
        let r = corners.iter().fold([[f64::MAX; 2], [f64::MIN; 2]], |[a, b], c| [[a[0].min(c[0]), a[1].min(c[1])], [b[0].max(c[0]), b[1].max(c[1])]]);
        (r[1][0] > r[0][0] && r[1][1] > r[0][1]).then_some(r)
    };
    let most = [least[0] + size[0], least[1] + size[1]];
    let listed = |key: &str| all.get(key).map(words).unwrap_or_default();
    let mut out: Vec<_> = reach(&listed("bed_exclude_area").join(",")).into_iter().collect();
    for [lo, hi] in listed("extruder_printable_area").iter().filter_map(|a| reach(a)) {
        out.extend([[least, [lo[0], most[1]]], [[hi[0], least[1]], most], [least, [most[0], lo[1]]], [[least[0], hi[1]], most]].into_iter().filter(|[a, b]| b[0] > a[0] && b[1] > a[1]));
    }
    out
}

/// What a filament has to fit.
pub struct Want<'a> {
    /// The printer, and the one its preset was made from.
    pub printers: &'a [String],
    /// The filaments the user has loaded now.
    pub loaded: &'a [String],
    /// How the names of those to prefer begin, `{}` for the type.
    pub order: &'a [&'a str],
    /// Whether one that names no printers goes with all of them.
    pub open: bool,
}

impl Presets {
    /// Read the names in `root/machine`, `root/process` and `root/filament`.
    pub fn add_folder(&mut self, root: &Path) {
        fn walk(dir: &Path, kind: &'static str, all: &mut HashMap<(&'static str, String), Source>, depth: usize) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if depth < 4 {
                        walk(&path, kind, all, depth + 1);
                    }
                } else if path.extension().is_some_and(|e| e == "json")
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                {
                    all.insert((kind, stem.to_string()), Source::File(path.clone()));
                }
            }
        }
        for kind in KINDS {
            walk(&root.join(kind), kind, &mut self.all, 0);
        }
    }

    /// Everybody's own presets, in a folder for each account.
    pub fn add_users(&mut self, users: &Path) {
        for account in std::fs::read_dir(users).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            self.add_folder(&account);
        }
    }

    pub fn add(&mut self, kind: &'static str, name: String, preset: Preset) {
        self.all.insert((kind, name), Source::Ready(preset));
    }

    pub fn has(&self, kind: &'static str, name: &str) -> bool {
        self.all.contains_key(&(kind, name.to_string()))
    }

    pub fn raw(&mut self, kind: &'static str, name: &str) -> Option<Preset> {
        match self.all.get(&(kind, name.to_string()))? {
            Source::Ready(preset) => Some(preset.clone()),
            Source::File(path) => self.read.entry(path.clone()).or_insert_with(|| read_json(path).and_then(|v| v.as_object().cloned())).clone(),
        }
    }

    /// The preset this one is a change of.
    pub fn parent(&mut self, kind: &'static str, name: &str) -> Option<String> {
        self.raw(kind, name)?.get("inherits").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
    }

    /// A preset with everything it inherits filled in.
    pub fn flat(&mut self, kind: &'static str, name: &str) -> Option<Preset> {
        self.deep(kind, name, 0)
    }

    fn deep(&mut self, kind: &'static str, name: &str, depth: usize) -> Option<Preset> {
        let own = self.raw(kind, name)?;
        let mut out = match own.get("inherits").and_then(Value::as_str).filter(|s| !s.is_empty() && depth < 12) {
            Some(parent) => self.deep(kind, parent, depth + 1).unwrap_or_default(),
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

    fn fits(&mut self, name: &str, kind: Option<&str>, want: &Want) -> Option<Preset> {
        let preset = self.flat("filament", name)?;
        let first = preset.get("filament_type").map(words).and_then(|w| w.into_iter().next());
        let usable = preset.get("instantiation").and_then(Value::as_str) != Some("false");
        let printers = preset.get("compatible_printers").map(words).unwrap_or_default();
        let goes = if printers.is_empty() { want.open } else { printers.iter().any(|p| want.printers.contains(p)) };
        (usable && goes && kind.is_none_or(|k| first.as_deref() == Some(k))).then_some(preset)
    }

    /// The filament preset for a printer and a filament type: one the user
    /// has loaded now if there is one, else one of those to prefer, else any.
    pub fn filament_for(&mut self, kind: Option<&str>, want: &Want) -> Option<(String, Preset)> {
        for name in want.loaded {
            if let Some(preset) = self.fits(name, kind, want) {
                return Some((name.clone(), preset));
            }
        }
        let wanted = kind.unwrap_or("PLA");
        let order: Vec<String> = want.order.iter().map(|o| o.replace("{}", wanted)).collect();
        let mut names: Vec<String> = self.all.keys().filter(|k| k.0 == "filament" && k.1.contains(" @")).map(|k| k.1.clone()).collect();
        // Those for every printer come after those for this one.
        names.sort_by_cached_key(|n| (order.iter().position(|start| n.starts_with(start.as_str())).unwrap_or(order.len()), n.ends_with("@System"), n.len(), n.clone()));
        names.into_iter().find_map(|name| self.fits(&name, Some(wanted), want).map(|preset| (name, preset)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn materials_map_to_filament_types() {
        for (name, kind) in [("PLA", "PLA"), ("PLA+ / tough PLA", "PLA"), ("PETG", "PETG"), ("PETG-CF (carbon fibre)", "PETG-CF"), ("Nylon PA6-CF (carbon fibre)", "PA-CF"), ("Nylon PA12", "PA"), ("TPU 95A", "TPU"), ("Polycarbonate (PC)", "PC"), ("PC-ABS", "PC"), ("ASA", "ASA")] {
            assert_eq!(filament_type(name), Some(kind), "{name}");
        }
        assert_eq!(filament_type("Standard resin"), None);
        assert_eq!(filament_type("SLS Nylon PA12"), None);
    }

    #[test]
    fn a_word_alone_can_stand_in_quotes() {
        assert_eq!(words(&json!("220")), ["220"]);
        assert_eq!(words(&json!("\"\"")), [""]);
        assert_eq!(words(&json!("\"a\\nb \\\"c\\\"\"")), ["a\nb \"c\""]);
        assert_eq!(words(&json!(["a", "b"])), ["a", "b"]);
    }

    #[test]
    fn the_filament_is_the_loaded_one_or_the_best_for_the_printer() {
        let mut all = Presets::default();
        let mut add = |name: &str, kind: &str, printers: Value| {
            let Value::Object(p) = json!({"filament_type": [kind], "compatible_printers": printers, "instantiation": "true"}) else { panic!() };
            all.add("filament", name.into(), p);
        };
        add("Shiny PLA @K1", "PLA", json!(["K1"]));
        add("Generic PLA @K1", "PLA", json!(["K1"]));
        add("Generic PLA @K2", "PLA", json!(["K2"]));
        add("Generic PETG @System", "PETG", json!([]));
        let printers = ["My K1".to_string(), "K1".to_string()];
        let mut ask = |kind: Option<&str>, loaded: &[String], open: bool| all.filament_for(kind, &Want { printers: &printers, loaded, order: &["Generic {} "], open }).map(|f| f.0);
        assert_eq!(ask(Some("PLA"), &[], true).as_deref(), Some("Generic PLA @K1"));
        assert_eq!(ask(Some("PLA"), &["Shiny PLA @K1".into()], true).as_deref(), Some("Shiny PLA @K1"));
        assert_eq!(ask(None, &["Generic PLA @K2".into()], true).as_deref(), Some("Generic PLA @K1"));
        assert_eq!(ask(Some("PETG"), &[], true).as_deref(), Some("Generic PETG @System"));
        assert_eq!(ask(Some("PETG"), &[], false), None);
    }
}
