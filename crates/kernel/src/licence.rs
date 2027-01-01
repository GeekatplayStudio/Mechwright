//! Under which licence the program is used, and what is made under it.
//!
//! The program is free for personal, noncommercial use. With a commercial
//! licence its number goes into every file that is written, and the files
//! are kept in a list on this computer, so that the owner can show later
//! which of them were made under it. Nothing here goes over the net, and
//! nothing is refused without a licence: see `licence.rs` of the app for
//! how one is checked.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::export::write_atomic;
use crate::scene::Document;
use crate::{KernelError, Result};

/// One file made under a commercial licence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub file: PathBuf,
    /// The number of the licence: that of the order.
    pub licence: String,
    /// Seconds since 1970: when it was written first and last.
    pub first: u64,
    pub last: u64,
    pub times: u32,
}

/// The licence in force and the file its list is kept in.
struct Held {
    number: String,
    list: Option<PathBuf>,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

fn held() -> std::sync::MutexGuard<'static, Option<Held>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// From now on files are made under this licence; none is personal use.
pub fn set(number: Option<&str>, list: Option<PathBuf>) {
    *held() = number.map(|n| Held { number: n.to_owned(), list });
}

/// The number of the licence in force.
pub fn number() -> Option<String> {
    held().as_ref().map(|h| h.number.clone())
}

/// What files say about how they were made.
pub fn line() -> String {
    line_for(number().as_deref())
}

fn line_for(number: Option<&str>) -> String {
    match number {
        Some(n) => format!("Made with Mechwright Studio, commercial licence {n}"),
        None => "Made with Mechwright Studio for personal, noncommercial use".to_owned(),
    }
}

/// The text of a project file. It names every licence the project was
/// worked on under.
pub fn project_text(doc: &Document) -> Result<String> {
    match number() {
        Some(n) if !doc.made_under.contains(&n) => {
            let mut doc = doc.clone();
            doc.made_under.push(n);
            doc.to_json()
        }
        _ => doc.to_json(),
    }
}

/// Write something that was made, and note it in the list.
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic(path, bytes)?;
    note(path);
    Ok(())
}

/// Note a file that something else has written. A list that cannot be
/// written does not stop the work.
pub fn note(path: &Path) {
    let held = held();
    let Some(Held { number, list: Some(list) }) = held.as_ref() else { return };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // A list that cannot be read is left alone, not begun again.
    if let Ok(mut items) = read(list) {
        add(&mut items, &std::path::absolute(path).unwrap_or_else(|_| path.to_owned()), number, now);
        if let Ok(text) = serde_json::to_string_pretty(&items) {
            let _ = write_atomic(list, text.as_bytes());
        }
    }
}

/// The same file again is the same item.
fn add(items: &mut Vec<Item>, file: &Path, number: &str, now: u64) {
    match items.iter_mut().find(|i| i.file == file && i.licence == number) {
        Some(i) => (i.last, i.times) = (now, i.times + 1),
        None => items.push(Item { file: file.to_owned(), licence: number.to_owned(), first: now, last: now, times: 1 }),
    }
}

/// What a list holds. One that is not there is empty.
pub fn read(list: &Path) -> Result<Vec<Item>> {
    match std::fs::read_to_string(list) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| KernelError::Io(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(KernelError::Io(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // `set` is for the whole program, and tests run side by side: they
    // look at the parts below it.

    #[test]
    fn the_same_file_is_listed_once_for_each_licence() {
        let mut items = Vec::new();
        add(&mut items, Path::new("a.stl"), "1", 10);
        add(&mut items, Path::new("a.stl"), "1", 20);
        add(&mut items, Path::new("b.stl"), "1", 30);
        add(&mut items, Path::new("a.stl"), "2", 40);
        assert_eq!(items.len(), 3);
        assert_eq!((items[0].first, items[0].last, items[0].times), (10, 20, 2));
    }

    #[test]
    fn files_say_what_they_were_made_under() {
        assert!(line_for(None).contains("noncommercial"));
        assert!(line_for(Some("524459935")).ends_with("commercial licence 524459935"));
    }

    #[test]
    fn a_list_that_is_not_there_is_empty_and_a_broken_one_is_an_error() {
        let file = std::env::temp_dir().join(format!("mechwright-items-{}.json", std::process::id()));
        assert!(read(&file).unwrap().is_empty());
        std::fs::write(&file, "[{").unwrap();
        assert!(read(&file).is_err());
        std::fs::remove_file(file).unwrap();
    }
}
