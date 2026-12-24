//! User skins. Each file is laid over a complete theme, so it only needs what it changes.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};

use crate::{Shape, Theme, ThemeError, built_in};

/// A skin is a few hundred bytes; anything far bigger is the wrong file.
pub const MAX_SKIN_BYTES: u64 = 64 * 1024;

const EXAMPLE_FILE: &str = "example-skin.json";

/// Built-in themes plus valid skins in `folder`, and a readable error for each skin that failed.
pub fn load_all(folder: &Path) -> (Vec<Theme>, Vec<ThemeError>) {
    let mut themes = built_in();
    let mut errors = Vec::new();
    let fail = |file: &Path, reason: String| ThemeError::Invalid {
        file: file.file_name().unwrap_or(file.as_os_str()).to_string_lossy().into_owned(),
        reason,
    };
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                errors.push(fail(folder, format!("could not open the skins folder: {e}")));
            }
            return (themes, errors);
        }
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")) && p.is_file())
        .collect();
    files.sort();

    // Which file supplied each id, to report clashes between two skins.
    let mut owners = BTreeMap::new();
    for file in files {
        match load_skin(&file, &themes) {
            Ok(theme) => {
                if let Some(first) = owners.get(&theme.id) {
                    let reason = format!("uses the same id as {first}; give it another \"id\"");
                    errors.push(fail(&file, reason));
                    continue;
                }
                let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                owners.insert(theme.id.clone(), name);
                match themes.iter_mut().find(|t| t.id == theme.id) {
                    Some(existing) => *existing = theme,
                    None => themes.push(theme),
                }
            }
            Err(reason) => errors.push(fail(&file, reason)),
        }
    }
    (themes, errors)
}

fn load_skin(file: &Path, themes: &[Theme]) -> Result<Theme, String> {
    let mut bytes = Vec::new();
    fs::File::open(file)
        .and_then(|f| f.take(MAX_SKIN_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("could not be read: {e}"))?;
    if bytes.len() as u64 > MAX_SKIN_BYTES {
        return Err("is too large to be a skin (the limit is 64 KB)".into());
    }
    // Some Windows editors start files with a byte order mark.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let mut skin: Map<String, Value> =
        serde_json::from_slice(bytes).map_err(|e| format!("is not a valid skin file: {e}"))?;

    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let id = skin.entry("id").or_insert_with(|| stem.into()).clone();
    let id = id.as_str().filter(|id| !id.trim().is_empty()).ok_or("\"id\" must be some text")?;
    skin.entry("name").or_insert_with(|| id.into());

    // Start from the theme being replaced, otherwise the default light or dark one.
    let dark = skin.get("dark").and_then(Value::as_bool);
    let fallback = if dark == Some(false) { "geekatplay-light" } else { "geekatplay-dark" };
    let base = themes
        .iter()
        .find(|t| t.id == id)
        .or_else(|| themes.iter().find(|t| t.id == fallback))
        .ok_or("no base theme")?;
    let mut merged = serde_json::to_value(base).map_err(|e| e.to_string())?;
    // The author of the base theme did not write this skin.
    merged["author"] = "".into();
    // A second accent made for another accent would clash with the skin's own.
    let colors = skin.get("colors").and_then(Value::as_object);
    if colors.is_some_and(|c| c.contains_key("accent")) {
        merged["colors"]["accent_2"] = Value::Null;
    }
    for (key, value) in skin {
        match (merged.get_mut(&key), value) {
            (Some(Value::Object(under)), Value::Object(over)) => under.extend(over),
            (_, value) => merged[key.as_str()] = value,
        }
    }
    let mut theme: Theme = serde_json::from_value(merged).map_err(|e| e.to_string())?;
    theme.shape = clamped(&theme.shape);
    Ok(theme)
}

pub(crate) fn clamped(shape: &Shape) -> Shape {
    let fit = |value: f32, low: f32, high: f32| value.clamp(low, high);
    Shape {
        corner_radius: fit(shape.corner_radius, 0.0, 20.0),
        spacing: fit(shape.spacing, 2.0, 24.0),
        border_width: fit(shape.border_width, 0.0, 4.0),
        text_size: fit(shape.text_size, 10.0, 24.0),
        panel_radius: fit(shape.panel_radius, 0.0, 20.0),
        shadow: fit(shape.shadow, 0.0, 2.0),
    }
}

/// Puts a complete skin in `folder` for the user to edit. An existing one is left alone.
pub fn write_example_skin(folder: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let path = folder.join(EXAMPLE_FILE);
    let theme = Theme {
        id: "example-skin".into(),
        name: "My skin".into(),
        author: String::new(),
        dark: true,
        colors: crate::Colors::default(),
        shape: Shape::default(),
    };
    if !path.exists() {
        fs::write(&path, serde_json::to_vec_pretty(&theme)?)?;
    }
    Ok(path)
}
