//! What the kernel says, in the language of the window.
//!
//! The kernel speaks English, and so do scripts, the API and assistants.
//! Where the window shows a sentence of the kernel, it is looked up here: a
//! language has a file of lines `English ⇒ translation`, with `{0}`, `{1}`
//! where names and numbers stand.

use std::collections::HashMap;
use std::sync::OnceLock;

use gp_kernel::scene::Document;

/// The languages that have such a file; English needs none.
const FILES: [(&str, &str); 1] = [("ru", include_str!("../locales/messages.ru.txt"))];
/// What new parts are called.
const NAMES: [(&str, &str); 1] = [("ru", include_str!("../locales/names.ru.txt"))];
/// Between the two texts of a line.
const TO: &str = " ⇒ ";
/// A sentence with fewer letters of its own would fit nearly everything.
const LETTERS: usize = 4;

struct Sentence {
    /// The text around the holes.
    pieces: Vec<String>,
    say: String,
}

impl Sentence {
    fn letters(&self) -> usize {
        self.pieces.iter().map(|p| p.chars().filter(|c| c.is_alphabetic()).count()).sum()
    }

    /// What stands in the holes of a text that is this sentence.
    fn holes<'a>(&self, text: &'a str) -> Option<Vec<&'a str>> {
        let (first, rest) = self.pieces.split_first()?;
        let (last, middle) = rest.split_last()?;
        let mut left = text.strip_prefix(first.as_str())?;
        let mut found = Vec::with_capacity(rest.len());
        for piece in middle {
            let (hole, after) = left.split_once(piece.as_str())?;
            found.push(hole);
            left = after;
        }
        found.push(left.strip_suffix(last.as_str())?);
        Some(found)
    }
}

struct Book {
    plain: HashMap<String, String>,
    /// With holes, the most telling first.
    open: Vec<Sentence>,
}

/// A text of the file as it is meant: `\n` is a new line.
fn lines_of(file: &'static str) -> impl Iterator<Item = (String, String)> {
    let whole = |s: &str| s.trim().replace("\\n", "\n");
    file.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(TO)).map(move |(a, b)| (whole(a), whole(b)))
}

/// The text around `{0}`, `{1}`…, which stand in this order in English.
fn pieces(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut left = text;
    for n in 0.. {
        let Some((before, after)) = left.split_once(&format!("{{{n}}}")) else { break };
        out.push(before.to_owned());
        left = after;
    }
    out.push(left.to_owned());
    out
}

type Books = OnceLock<HashMap<&'static str, Book>>;

fn book(books: &'static Books, files: &[(&'static str, &'static str)]) -> Option<&'static Book> {
    let books = books.get_or_init(|| {
        files
            .iter()
            .map(|(code, file)| {
                let (mut plain, mut open) = (HashMap::new(), Vec::new());
                for (english, say) in lines_of(file) {
                    let pieces = pieces(&english);
                    if pieces.len() == 1 {
                        plain.insert(english, say);
                    } else {
                        open.push(Sentence { pieces, say });
                    }
                }
                open.retain(|s: &Sentence| s.letters() >= LETTERS);
                open.sort_by_key(|s| std::cmp::Reverse(s.letters()));
                (*code, Book { plain, open })
            })
            .collect()
    });
    books.get(crate::i18n::language())
}

fn sentences() -> Option<&'static Book> {
    static BOOKS: Books = OnceLock::new();
    book(&BOOKS, &FILES)
}

impl Book {
    fn find(&self, text: &str, hole: &dyn Fn(&str) -> String) -> Option<String> {
        if let Some(say) = self.plain.get(text) {
            return Some(say.clone());
        }
        let (s, holes) = self.open.iter().find_map(|s| Some((s, s.holes(text)?)))?;
        Some(crate::i18n::fill(s.say.clone(), &holes.into_iter().map(hole).collect::<Vec<_>>()))
    }
}

/// What stands in a hole: a sentence, a word the kernel chose, or several
/// (`round, hex or square`).
fn hole(text: &str) -> String {
    let Some(book) = sentences() else { return text.to_owned() };
    for between in [", ", " or "] {
        if text.contains(between) && !text.contains(": ") {
            return text.split(between).map(hole).collect::<Vec<_>>().join(if between == ", " { between } else { " / " });
        }
    }
    book.plain.get(text).cloned().unwrap_or_else(|| said(text))
}

/// A sentence of the kernel in the language of the window. Anything else,
/// such as the name of a part, stays as it is.
pub fn said(text: &str) -> String {
    let english = || text.to_owned();
    // Numbers, units and single words come here all the time.
    if text.len() < LETTERS || !text.contains(' ') {
        return english();
    }
    let Some(book) = sentences() else { return english() };
    if let Some(say) = book.find(text, &hole) {
        return say;
    }
    // `Lid: the wall is too thick`
    text.split_once(": ").map_or_else(english, |(who, what)| format!("{who}: {}", said(what)))
}

/// The name of a new part or group in the language of the window, or none
/// when it is not one of the kernel's.
fn named(text: &str) -> Option<String> {
    static BOOKS: Books = OnceLock::new();
    let book = book(&BOOKS, &NAMES)?;
    let as_it_is = |t: &str| t.to_owned();
    book.find(text, &as_it_is).or_else(|| {
        // `box 3`
        let (name, number) = text.rsplit_once(' ')?;
        let counted = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
        counted.then(|| book.find(name, &as_it_is)).flatten().map(|name| format!("{name} {number}"))
    })
}

/// Give what was made since `before` names in the language of the window.
pub fn name_new(doc: &mut Document, before: &Document) {
    for part in doc.parts.iter_mut().filter(|p| before.part(p.id).is_none()) {
        if let Some(name) = named(&part.name) {
            part.name = name;
        }
    }
    for group in doc.groups.iter_mut().filter(|g| before.groups.iter().all(|b| b.id != g.id)) {
        if let Some(name) = named(&group.name) {
            group.name = name;
        }
    }
}

/// Whether every language has a word for what a new part is called.
#[cfg(test)]
pub fn knows_name(name: &str) -> bool {
    let was = crate::i18n::language();
    let all = NAMES.iter().all(|(code, _)| {
        crate::i18n::set_language(code);
        named(name).is_some()
    });
    crate::i18n::set_language(was);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::set_language;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    fn sources(folder: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()) {
            if entry.is_dir() {
                sources(&entry, out);
            } else if entry.extension().is_some_and(|e| e == "rs") {
                out.push(entry);
            }
        }
    }

    /// Where a text in quotes ends, and the text.
    fn quoted(code: &str) -> Option<(usize, String)> {
        let (mut out, mut escaped) = (String::new(), false);
        for (i, c) in code.char_indices().skip(1) {
            match (escaped, c) {
                (false, '\\') => escaped = true,
                (false, '"') => return Some((i + 1, out)),
                (false, c) => out.push(c),
                (true, 'n') => (out.push('\n'), escaped = false).1,
                // A line that goes on in the next one.
                (true, '\n') => out.push('\u{0}'),
                (true, ' ') if out.ends_with('\u{0}') => {}
                (true, c) => {
                    if out.ends_with('\u{0}') {
                        out.pop();
                    }
                    (out.push(c), escaped = false).1
                }
            }
        }
        None
    }

    /// The texts in quotes of a call, from its bracket on. Holes are bare.
    fn texts(code: &str) -> Vec<String> {
        let (mut depth, mut at, mut out) = (0, 0, Vec::new());
        while at < code.len() {
            let c = code[at..].chars().next().unwrap();
            match c {
                '"' => {
                    let Some((end, text)) = quoted(&code[at..]) else { break };
                    out.push(text);
                    at += end;
                    continue;
                }
                '\'' => {
                    // A letter in quotes may be one of the signs here.
                    let letter: Vec<(usize, char)> = code[at..].char_indices().take(4).collect();
                    if letter.len() > 2 && letter[1].1 != '\\' && letter[2].1 == '\'' {
                        at += letter[2].0;
                    } else if letter.len() > 3 && letter[1].1 == '\\' && letter[3].1 == '\'' {
                        at += letter[3].0;
                    }
                }
                '/' if code[at..].starts_with("//") => {
                    at += code[at..].find('\n').unwrap_or(code.len() - at);
                    continue;
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            at += code[at..].chars().next().unwrap().len_utf8();
        }
        out.into_iter().map(|t| bare(&t)).collect()
    }

    /// `{x:.1}` and `{}` of a text become `{0}`, `{1}`…
    fn bare(text: &str) -> String {
        let (mut out, mut left, mut n) = (String::new(), text, 0);
        while let Some(open) = left.find('{') {
            out.push_str(&left[..open]);
            left = &left[open + 1..];
            if let Some(rest) = left.strip_prefix('{') {
                out.push('{');
                left = rest;
                continue;
            }
            let Some(close) = left.find('}') else { break };
            out.push_str(&format!("{{{n}}}"));
            n += 1;
            left = &left[close + 1..];
        }
        out.push_str(left);
        out.replace("}}", "}")
    }

    /// Every sentence the kernel refuses or warns with, and what is said
    /// about the slicers.
    fn in_the_sources() -> BTreeSet<String> {
        const KERNEL: &[&str] = &["bad(", "KernelError::InvalidDimension(", "KernelError::Io(", "KernelError::Font(", "KernelError::Internal(", "warnings.push(", "problems.push("];
        const SLICERS: &[&str] = &["Err(", "ok_or(", "ok_or_else("];
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let (mut kernel, mut slicers) = (Vec::new(), vec![here.join("src/bambu.rs"), here.join("src/plugins.rs"), here.join("src/slicers.rs")]);
        sources(&here.join("../kernel/src"), &mut kernel);
        sources(&here.join("src/slicing"), &mut slicers);
        let mut out = BTreeSet::new();
        for (file, calls) in kernel.iter().map(|f| (f, KERNEL)).chain(slicers.iter().map(|f| (f, SLICERS))) {
            let code = std::fs::read_to_string(file).unwrap().replace("\r\n", "\n");
            let code = code.split("\n#[cfg(test)]\nmod ").next().unwrap();
            for call in calls {
                for (at, _) in code.match_indices(call) {
                    let before = code[..at].chars().next_back();
                    if before.is_some_and(|c| c.is_alphanumeric() || c == '_') || code[..at].ends_with("fn ") {
                        continue;
                    }
                    // Fewer words are pieces of a sentence, or a name.
                    out.extend(texts(&code[at + call.len() - 1..]).into_iter().filter(|t| t.split_whitespace().filter(|w| w.chars().filter(|c| c.is_ascii_alphabetic()).count() > 1).count() > 2));
                }
            }
        }
        out
    }

    #[test]
    fn every_sentence_of_the_kernel_is_translated() {
        let wanted = in_the_sources();
        assert!(wanted.len() > 500, "only {} sentences were found", wanted.len());
        for (code, file) in FILES {
            let there: BTreeSet<String> = lines_of(file).map(|l| l.0).collect();
            let missing: Vec<&String> = wanted.iter().filter(|w| !there.contains(*w)).collect();
            assert!(missing.is_empty(), "{} sentences are missing in messages.{code}.txt:\n{}", missing.len(), missing.iter().map(|m| format!("{}{TO}", m.replace('\n', "\\n"))).collect::<Vec<_>>().join("\n"));
        }
    }

    #[test]
    fn a_translation_keeps_every_name_and_number() {
        for (code, file) in FILES.into_iter().chain(NAMES) {
            let mut seen = BTreeSet::new();
            for line in file.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
                assert_eq!(line.matches(TO).count(), 1, "{code}: {line}");
            }
            for (english, say) in lines_of(file) {
                assert!(seen.insert(english.clone()), "{code}: twice: {english}");
                let holes = pieces(&english).len() - 1;
                for n in 0..12 {
                    assert_eq!(say.contains(&format!("{{{n}}}")), n < holes, "{code}: {english}{TO}{say}");
                }
                for piece in say.split('{').skip(1) {
                    let (hole, _) = piece.split_once('}').unwrap_or_else(|| panic!("{code}: {say}"));
                    let words: Vec<&str> = hole.split('|').collect();
                    assert!(words[0].parse::<usize>().is_ok_and(|n| n < holes) && [1, 4].contains(&words.len()), "{code}: {say}");
                }
            }
        }
    }

    #[test]
    fn sentences_are_found_with_what_stands_in_them() {
        set_language("ru");
        let all: Vec<(String, String)> = lines_of(FILES[0].1).collect();
        let mut wrong = Vec::new();
        for (english, say) in all.iter().filter(|(a, b)| a != b && a.contains(' ')) {
            let holes = pieces(english).len() - 1;
            if holes > 0 && pieces(english).concat().chars().filter(|c| c.is_alphabetic()).count() < LETTERS {
                continue;
            }
            let args: Vec<String> = (0..holes).map(|n| (7 * n + 3).to_string()).collect();
            let (text, want) = (crate::i18n::fill(english.clone(), &args), crate::i18n::fill(say.clone(), &args));
            if said(&text) != want {
                wrong.push(format!("{text}\n  gives {}\n  wants {want}", said(&text)));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert_eq!(said("My own part 3"), "My own part 3");
        assert_eq!(said("the box cannot be hollow"), "the box cannot be hollow");
        assert_eq!(said("a box cannot be hollow"), "эту деталь нельзя сделать полой: короб");
        assert_eq!(crate::i18n::trf("form-refused", &[&"there is no part 7"]), "Так не получится: детали 7 нет");
        set_language("en");
        assert_eq!(said(&all[0].0), all[0].0);
    }

    #[test]
    fn what_is_made_gets_a_name_in_the_language_of_the_window() {
        let (mut app, ctx) = crate::command::tests::app("names");
        set_language("ru");
        app.run_command("add_box", serde_json::json!({"width": 20, "depth": 20, "height": 20})).unwrap();
        app.run_command("add_container", serde_json::json!({"width": 60, "depth": 40, "height": 30, "lid": "slide"})).unwrap();
        app.run_command("add_box", serde_json::json!({"width": 20, "depth": 20, "height": 20, "name": "Lid of mine"})).unwrap();
        app.end_frame(&ctx);
        let names = |app: &crate::app::App| app.doc.parts.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&app), ["Короб 1", "Контейнер", "Крышка", "Lid of mine"]);
        assert_eq!(app.doc.groups[0].name, "Контейнер");
        // Made again, a part keeps the name it has.
        let id = app.doc.parts[2].id;
        app.run_command("change_made", serde_json::json!({"id": id, "args": {"width": 80}})).unwrap();
        app.end_frame(&ctx);
        assert_eq!(names(&app), ["Короб 1", "Контейнер", "Крышка", "Lid of mine"]);
        set_language("en");
    }
}
