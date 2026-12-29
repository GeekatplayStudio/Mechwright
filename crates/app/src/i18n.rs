//! Translations. Each language is a plain `key = text` file built into the
//! app; a missing key falls back to English, then to the key itself.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

pub const LANGUAGES: [(&str, &str, &str); 2] = [
    ("en", "English", include_str!("../locales/en.txt")),
    ("ru", "Русский", include_str!("../locales/ru.txt")),
];

struct State {
    code: &'static str,
    current: HashMap<&'static str, &'static str>,
    english: HashMap<&'static str, &'static str>,
}

pub fn parse(src: &'static str) -> HashMap<&'static str, &'static str> {
    src.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect()
}

fn state() -> &'static RwLock<State> {
    static S: OnceLock<RwLock<State>> = OnceLock::new();
    S.get_or_init(|| {
        let english = parse(LANGUAGES[0].2);
        RwLock::new(State { code: "en", current: english.clone(), english })
    })
}

pub fn set_language(code: &str) {
    let Some(found) = LANGUAGES.iter().find(|l| l.0 == code) else { return };
    let mut s = state().write().unwrap_or_else(|e| e.into_inner());
    s.current = parse(found.2);
    s.code = found.0;
}

/// The code of the language in use, such as "en".
pub fn language() -> &'static str {
    state().read().unwrap_or_else(|e| e.into_inner()).code
}


/// The language of the computer, if we have it; English otherwise.
pub fn system_language() -> &'static str {
    let tag = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|v| std::env::var(v).ok())
        .unwrap_or_default()
        .to_lowercase();
    LANGUAGES.iter().map(|l| l.0).find(|code| tag.starts_with(code)).unwrap_or("en")
}

pub fn tr(key: &str) -> String {
    let s = state().read().unwrap_or_else(|e| e.into_inner());
    s.current.get(key).or_else(|| s.english.get(key)).map_or_else(|| key.to_owned(), |v| (*v).to_owned())
}

/// The text of a key in a given language, whatever the window shows.
pub fn tr_in(code: &str, key: &str) -> String {
    static ALL: OnceLock<HashMap<&'static str, HashMap<&'static str, &'static str>>> = OnceLock::new();
    let all = ALL.get_or_init(|| LANGUAGES.iter().map(|l| (l.0, parse(l.2))).collect());
    [code, LANGUAGES[0].0].iter().find_map(|c| all.get(c)?.get(key)).map_or_else(|| key.to_owned(), |v| (*v).to_owned())
}

/// Translation with `{0}`, `{1}`… replaced by `args`.
pub fn trf(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = tr(key);
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), &a.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_every_key() {
        let english = parse(LANGUAGES[0].2);
        for (code, _, src) in LANGUAGES {
            let other = parse(src);
            let mut missing: Vec<_> = english.keys().filter(|k| !other.contains_key(*k)).collect();
            missing.sort();
            assert!(missing.is_empty(), "{code} is missing {missing:?}");
            let mut extra: Vec<_> = other.keys().filter(|k| !english.contains_key(*k)).collect();
            extra.sort();
            assert!(extra.is_empty(), "{code} has unknown keys {extra:?}");
        }
    }

    /// Every `tr("…")` in the source must name a key that exists.
    #[test]
    fn every_key_used_in_code_exists() {
        let english = parse(LANGUAGES[0].2);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
            for marker in ["tr(\"", "trf(\""] {
                for part in text.split(marker).skip(1) {
                    let key = part.split('"').next().unwrap_or("");
                    let plain = !key.is_empty() && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
                    if plain && !english.contains_key(key) {
                        missing.push(key.to_owned());
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "keys used but not translated: {missing:?}");
    }
}
