//! Interface fonts: the system's own where known, Inter built in elsewhere,
//! plus the Phosphor icon font. Also finds font files for 3D text.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily, FontId, RichText};
use gp_kernel::text::FontProvider;

pub const STRONG: &str = "strong";
const REGULAR: &str = "inter";

const BUILT_IN: [(&str, &[u8]); 2] = [
    (REGULAR, include_bytes!("../assets/fonts/Inter-Regular.ttf")),
    (STRONG, include_bytes!("../assets/fonts/Inter-SemiBold.ttf")),
];

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if cfg!(windows) {
        let root = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        dirs.push(root.join("Fonts"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"));
        }
    } else if cfg!(target_os = "macos") {
        dirs.push("/System/Library/Fonts/Supplemental".into());
        dirs.push("/Library/Fonts".into());
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Library/Fonts"));
        }
    } else {
        dirs.push("/usr/share/fonts".into());
        dirs.push("/usr/local/share/fonts".into());
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".fonts"));
        }
    }
    dirs
}

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, bytes) in BUILT_IN {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    // Both weights of the system family, or neither: half-measures look wrong.
    let system = if cfg!(windows) {
        let dir = &font_dirs()[0];
        let regular = std::fs::read(dir.join("segoeui.ttf")).ok();
        let strong = std::fs::read(dir.join("seguisb.ttf")).or_else(|_| std::fs::read(dir.join("segoeuib.ttf"))).ok();
        regular.zip(strong)
    } else {
        None
    };
    let (mut regular, mut strong) = (Vec::new(), Vec::new());
    if let Some((r, s)) = system {
        fonts.font_data.insert("system-regular".into(), Arc::new(FontData::from_owned(r)));
        fonts.font_data.insert("system-strong".into(), Arc::new(FontData::from_owned(s)));
        regular.push("system-regular".to_owned());
        strong.push("system-strong".to_owned());
    }
    regular.push(REGULAR.into());
    strong.push(STRONG.into());
    regular.extend(fallback.iter().cloned());
    strong.extend(fallback.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name(STRONG.into()), strong);
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    // Icons are also wanted inside headings.
    if let Some(list) = fonts.families.get_mut(&FontFamily::Name(STRONG.into())) {
        list.push("phosphor".into());
    }
    ctx.set_fonts(fonts);
}

pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name(STRONG.into())))
}

/// Font files on this computer, for text parts. A font is known by its file
/// name without the extension, e.g. `arial`.
pub struct SystemFonts {
    files: Vec<(String, PathBuf)>,
    loaded: Mutex<HashMap<String, Option<Arc<Vec<u8>>>>>,
}

impl SystemFonts {
    pub fn scan() -> Self {
        let mut files = Vec::new();
        let mut stack = font_dirs();
        let mut visited = 0;
        while let Some(dir) = stack.pop() {
            visited += 1;
            if visited > 400 {
                break;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf")) {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        files.push((stem.to_lowercase(), p));
                    }
                }
            }
        }
        files.sort();
        files.dedup_by(|a, b| a.0 == b.0);
        Self { files, loaded: Mutex::new(HashMap::new()) }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|f| f.0.as_str())
    }

    /// A sensible font to start with.
    pub fn default_name(&self) -> String {
        ["arialbd", "arial", "dejavusans-bold", "dejavusans", "helvetica"]
            .iter()
            .find(|n| self.files.iter().any(|f| f.0 == **n))
            .map(|n| (*n).to_owned())
            .or_else(|| self.files.first().map(|f| f.0.clone()))
            .unwrap_or_default()
    }
}

impl FontProvider for SystemFonts {
    fn font(&self, family: &str) -> Option<Arc<Vec<u8>>> {
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        loaded
            .entry(family.to_owned())
            .or_insert_with(|| {
                let path = &self.files.iter().find(|f| f.0 == family)?.1;
                std::fs::read(path).ok().map(Arc::new)
            })
            .clone()
    }
}
