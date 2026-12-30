//! Tests that keep the whole window in the user's language and theme:
//! text comes from `locales`, and colours and text sizes from `skin.rs`.

use std::path::{Path, PathBuf};

/// Every source file with what stands before its tests, line by line.
fn sources() -> Vec<(String, Vec<String>)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() { walk(&path, out) } else { out.push(path) }
        }
    }
    let mut files = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
    files
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "rs") && !p.ends_with("house_rules.rs"))
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            let text = text.replace('\r', "").replace("pub mod tests", "mod tests");
            let code = text.split("#[cfg(test)]\nmod tests").next().unwrap();
            let lines = code.lines().map(|l| if l.trim_start().starts_with("//") { String::new() } else { l.to_owned() }).collect();
            (p.file_name().unwrap().to_string_lossy().into_owned(), lines)
        })
        .collect()
}

/// What follows each place `mark` stands in the line.
fn after<'a>(line: &'a str, mark: &'a str) -> impl Iterator<Item = &'a str> {
    line.match_indices(mark).map(move |(at, _)| &line[at + mark.len()..])
}

fn starts_with_digit(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit())
}

/// A colour or a size written here would stay when the theme changes.
fn breaks_theme(line: &str) -> bool {
    let named = after(line, "Color32::").any(|rest| {
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let constant = name.len() > 1 && name.chars().all(|c| c.is_ascii_uppercase() || c == '_');
        (constant && name != "TRANSPARENT") || matches!(name.as_str(), "from_black_alpha" | "from_white_alpha" | "from_gray" | "from_hex")
    });
    let numbers = ["from_rgb(", "from_rgba_unmultiplied(", "from_rgba_premultiplied(", "FontId::proportional(", "FontId::monospace(", ".size("];
    named || numbers.iter().any(|m| after(line, m).any(starts_with_digit))
}

/// Calls whose first text is read by the user.
const SHOWN: [&str; 16] = [
    "label(", "button(", "heading(", "small(", "strong(", "hover_text(", "hint_text(", "RichText::new(", "Button::new(", "Label::new(", "selectable_label(", "checkbox(", "toast(", "fail(", "menu_button(", "set_title(",
];

/// The first piece of text in the line that is shown as it is written.
fn plain_words(line: &str) -> Option<String> {
    let mut found = SHOWN.iter().flat_map(|m| after(line, m)).filter_map(|rest| {
        let rest = rest.trim_start_matches('&');
        let text = rest.strip_prefix("format!(").unwrap_or(rest).strip_prefix('"')?.split('"').next()?;
        // Outside the braces, a word is three letters or more: "mm" and "X" are the same everywhere.
        let mut depth = 0;
        let outside: String = text
            .chars()
            .map(|c| {
                depth += i32::from(c == '{');
                let shown = if depth == 0 { c } else { ' ' };
                depth -= i32::from(c == '}');
                shown
            })
            .collect();
        outside.split(|c: char| !c.is_alphabetic()).any(|w| w.chars().count() > 2).then(|| text.to_owned())
    });
    found.next()
}

#[test]
fn colours_and_sizes_come_from_the_theme() {
    let mut wrong = Vec::new();
    for (file, lines) in sources().into_iter().filter(|(f, _)| f != "skin.rs") {
        wrong.extend(lines.iter().enumerate().filter(|(_, l)| breaks_theme(l)).map(|(n, l)| format!("{file}:{}: {}", n + 1, l.trim())));
    }
    assert!(wrong.is_empty(), "take these from skin.rs:\n{}", wrong.join("\n"));
}

#[test]
fn text_comes_from_the_language_files() {
    let mut wrong = Vec::new();
    for (file, lines) in sources() {
        wrong.extend(lines.iter().enumerate().filter_map(|(n, l)| plain_words(l).map(|t| format!("{file}:{}: {t}", n + 1))));
    }
    assert!(wrong.is_empty(), "put these in locales/*.txt:\n{}", wrong.join("\n"));
}

#[test]
fn the_rules_catch_what_they_are_for() {
    for bad in ["Color32::WHITE", "egui::Color32::from_rgb(12, 0, 0)", "FontId::proportional(12.0)", "text.size(11.0)", "Color32::from_black_alpha(9)"] {
        assert!(breaks_theme(bad), "{bad}");
    }
    for good in ["Color32::TRANSPARENT", "Color32::from_rgb(part.color[0], g, b)", "text.size(skin.sized(11.0))"] {
        assert!(!breaks_theme(good), "{good}");
    }
    for bad in ["ui.label(\"Ready\")", "ui.button(format!(\"{glyph} Save\"))", "app.fail(\"No file\")"] {
        assert!(plain_words(bad).is_some(), "{bad}");
    }
    for good in ["ui.label(tr(\"file-save\"))", "ui.label(format!(\"{width} mm\"))", "ui.label(\"X\")"] {
        assert!(plain_words(good).is_none(), "{good}");
    }
}

/// Text and marks can be read in every theme that comes with the app.
#[test]
fn every_theme_can_be_read() {
    let luminance = |c: eframe::egui::Color32| {
        let part = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
    };
    let contrast = |a, b| {
        let (a, b): (f64, f64) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    };
    let mut wrong = Vec::new();
    for theme in gp_theme::load_all(Path::new("no such folder")).0 {
        let s = crate::skin::Skin::new(&theme);
        let axes = s.axes();
        let chosen = s.visuals().selection;
        // Small text needs 4.5, thin marks 3.
        for (name, top, under, least) in [
            ("text", s.text, s.panel, 4.5),
            ("text on cards", s.text, s.elevated, 4.5),
            ("quiet text", s.muted, s.panel, 4.5),
            ("quiet text on cards", s.muted, s.elevated, 4.5),
            ("active", s.accent_2, s.panel, 4.5),
            ("chosen", chosen.stroke.color, chosen.bg_fill, 4.5),
            ("main button", s.on_accent, s.accent, 4.5),
            ("good", s.success, s.elevated, 4.5),
            ("warning", s.warning, s.elevated, 4.5),
            ("bad", s.danger, s.elevated, 4.5),
            ("X", axes[0], s.background, 3.0),
            ("Y", axes[1], s.background, 3.0),
            ("Z", axes[2], s.background, 3.0),
            // The ring around what has the keys, wherever that is.
            ("ring on a panel", s.focus_ring().color, s.panel, 3.0),
            ("ring on a card", s.focus_ring().color, s.elevated, 3.0),
            ("ring in a view", s.focus_ring().color, s.background, 3.0),
            // What cannot be used now is grey, and still says what it is.
            ("grey text", s.disabled_text(s.panel), s.panel, 3.0),
            ("grey text on cards", s.disabled_text(s.elevated), s.elevated, 3.0),
        ] {
            let c = contrast(top, under);
            if c < least {
                wrong.push(format!("{}: {name} {c:.2}, needs {least}", theme.id));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Sums, inches and the decimal comma work in a number field only when it
/// is made in number.rs, or a slider reads its text with it.
#[test]
fn every_number_field_reads_sums() {
    let mut wrong = Vec::new();
    for (file, lines) in sources() {
        if file == "number.rs" {
            continue;
        }
        for (n, line) in lines.iter().enumerate() {
            if line.contains("DragValue::new(") || (line.contains("Slider::new(") && !line.contains("custom_parser(")) {
                wrong.push(format!("{file}:{}", n + 1));
            }
        }
    }
    assert!(wrong.is_empty(), "use number::mm or number::plain:\n{}", wrong.join("\n"));
}
