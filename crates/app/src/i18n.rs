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

fn new_state() -> RwLock<State> {
    let english = parse(LANGUAGES[0].2);
    RwLock::new(State { code: "en", current: english.clone(), english })
}

#[cfg(not(test))]
fn state() -> &'static RwLock<State> {
    static S: OnceLock<RwLock<State>> = OnceLock::new();
    S.get_or_init(new_state)
}

/// Tests run side by side, some in Russian: each has a language of its own.
#[cfg(test)]
fn state() -> &'static RwLock<State> {
    thread_local!(static S: &'static RwLock<State> = Box::leak(Box::new(new_state())));
    S.with(|s| *s)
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
#[cfg(windows)]
pub fn system_language() -> &'static str {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: the call takes nothing and gives back a number.
    let id = unsafe { GetUserDefaultUILanguage() };
    // The low ten bits name the language, the rest the country.
    if id & 0x3ff == 0x19 { "ru" } else { "en" }
}

/// The language of the computer, if we have it; English otherwise.
#[cfg(not(windows))]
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

/// Which word goes with a count. Two forms are one and many, as in
/// English; three are one, few and many, as in Russian.
fn form(n: u64, forms: usize) -> usize {
    match forms {
        3 => match (n % 10, n % 100) {
            (_, 11..=14) => 2,
            (1, _) => 0,
            (2..=4, _) => 1,
            _ => 2,
        },
        _ => usize::from(n != 1).min(forms.saturating_sub(1)),
    }
}

/// Translation with `{0}`, `{1}`… replaced by `args`, and `{0|part|parts}`
/// by the word that goes with the count in `{0}`. A sentence of the kernel
/// among them comes in the language of the window.
pub fn trf(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    let args: Vec<String> = args.iter().map(|a| crate::messages::said(&a.to_string())).collect();
    fill(tr(key), &args)
}

/// Units of measure, as they stand behind a number.
const UNITS: [(&str, &[(&str, &str)]); 1] = [("ru", &[("mm²", "мм²"), ("mm³", "мм³"), ("cm³", "см³"), ("mm", "мм"), ("cm", "см"), ("MPa", "МПа"), ("GPa", "ГПа"), ("kg", "кг"), ("g", "г"), ("g/m", "г/м"), ("N·mm", "Н·мм"), ("N", "Н")])];

/// A text with a measure in it (`40 × 30 mm`), or a unit alone (` mm`), with
/// the units of the language of the window.
pub fn units(text: &str) -> String {
    let code = language();
    let Some((_, known)) = UNITS.iter().find(|u| u.0 == code) else { return text.to_owned() };
    text.split_inclusive(char::is_whitespace)
        .map(|word| {
            // `N/mm` is two of them.
            if let Some((a, b)) = word.split_once('/').filter(|(a, b)| !a.is_empty() && !b.trim().is_empty() && !word.trim().ends_with("/m")) {
                return format!("{}/{}", units(a), units(b));
            }
            let plain = word.trim_end_matches([' ', ',', ';', '.', ')', '\n']);
            known.iter().find(|u| u.0 == plain).map_or_else(|| word.to_owned(), |u| word.replacen(u.0, u.1, 1))
        })
        .collect()
}

/// `format!` for a text with a measure in it.
#[macro_export]
macro_rules! measure {
    ($($all:tt)*) => { $crate::i18n::units(&format!($($all)*)) };
}

/// A text with its `{0}`, `{1}`… filled in.
pub fn fill(mut out: String, args: &[String]) -> String {
    for (i, text) in args.iter().enumerate() {
        let start = format!("{{{i}|");
        while let Some(from) = out.find(&start) {
            let Some(length) = out[from..].find('}') else { break };
            let words: Vec<&str> = out[from + start.len()..from + length].split('|').collect();
            // Anything but a whole number, such as 1.5, counts as many.
            let word = words[form(text.parse().unwrap_or(0), words.len())].to_owned();
            out.replace_range(from..=from + length, &word);
        }
        out = out.replace(&format!("{{{i}}}"), text);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_have_the_units_of_the_language() {
        assert_eq!(units("40 × 30.5 mm"), "40 × 30.5 mm");
        set_language("ru");
        assert_eq!(units("40 × 30.5 mm"), "40 × 30.5 мм");
        assert_eq!(units(" mm"), " мм");
        assert_eq!(units("12 N/mm, 3 g\n5 MPa · 1.2 g/m"), "12 Н/мм, 3 г\n5 МПа · 1.2 г/м");
        assert_eq!(crate::number::length("12 мм"), Some(12.0));
        set_language("en");
    }

    #[test]
    fn counted_words_agree_with_their_number() {
        let word = |n: u64, words: &[&str]| words[form(n, words.len())].to_owned();
        for (n, english, russian) in [(0, "parts", "деталей"), (1, "part", "деталь"), (2, "parts", "детали"), (5, "parts", "деталей"), (11, "parts", "деталей"), (12, "parts", "деталей"), (21, "parts", "деталь"), (24, "parts", "детали"), (111, "parts", "деталей")] {
            assert_eq!(word(n, &["part", "parts"]), english, "{n}");
            assert_eq!(word(n, &["деталь", "детали", "деталей"]), russian, "{n}");
        }
        // Not a translation: a key that is missing is used as it is.
        assert_eq!(trf("{0} {0|part|parts}, {1} {1|edge|edges}", &[&1, &3]), "1 part, 3 edges");
    }

    /// Of two lines with one key only the last would be seen.
    #[test]
    fn no_key_is_there_twice() {
        for (code, _, src) in LANGUAGES {
            let mut seen = std::collections::HashSet::new();
            let twice: Vec<&str> = src.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(|l| l.split_once('=')).map(|(k, _)| k.trim()).filter(|k| !seen.insert(*k)).collect();
            assert!(twice.is_empty(), "{code}: {twice:?}");
        }
    }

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
