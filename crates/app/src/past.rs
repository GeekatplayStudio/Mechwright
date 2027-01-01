//! The steps of a project, kept from one start of the program to the next.
//!
//! They are not in the project file: whoever gets that file would also get
//! everything that was tried and given up. They lie in the program's own
//! folder, under a number made from what the project file holds, and so they
//! are found again after the file was moved or given another name, and not
//! when another program has changed it.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::JoinHandle;

use gp_kernel::scene::Document;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most that is kept of one project, in bytes before packing. The oldest
/// steps go first.
const MOST: usize = 48 << 20;
/// The most files, and bytes in all of them.
const FILES: usize = 60;
const BYTES: u64 = 400 << 20;
const ENDING: &str = "steps";

/// A project as it was, in the memory as it is used or as it is kept.
pub struct Past {
    doc: OnceLock<Document>,
    packed: OnceLock<Packed>,
}

/// The fields of a project as text. Steps mostly leave most parts alone, so
/// each part is a piece of its own that many steps share.
type Packed = Vec<(String, Piece)>;

enum Piece {
    One(Arc<str>),
    Many(Vec<Arc<str>>),
}

/// A step: the project before it, or after it when it was taken back, and
/// what it did.
#[derive(Clone)]
pub struct Step {
    pub past: Arc<Past>,
    pub said: String,
}

impl Step {
    pub fn of(doc: Document, said: String) -> Self {
        Step { past: Past::of(doc), said }
    }
}

impl Past {
    pub fn of(doc: Document) -> Arc<Self> {
        Arc::new(Past { doc: OnceLock::from(doc), packed: OnceLock::new() })
    }

    /// None when what was kept cannot be read.
    pub fn doc(&self) -> Option<&Document> {
        if self.doc.get().is_none() {
            let _ = self.doc.set(unpack(self.packed.get()?)?);
        }
        self.doc.get()
    }

    fn packed(&self) -> Option<&Packed> {
        if self.packed.get().is_none() {
            let _ = self.packed.set(pack(self.doc.get()?)?);
        }
        self.packed.get()
    }
}

/// A number for a text that no other text has.
pub fn number(text: &str) -> u128 {
    text.bytes().fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d, |n: u128, b| (n ^ u128::from(b)).wrapping_mul(0x0100_0000_0000_0000_0000_013b))
}

/// One copy in the memory of each piece of text, however many steps have it.
fn shared(text: String) -> Arc<str> {
    static ALL: Mutex<Option<HashMap<u128, Weak<str>>>> = Mutex::new(None);
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(HashMap::new);
    let n = number(&text);
    if let Some(known) = all.get(&n).and_then(Weak::upgrade) {
        return known;
    }
    if all.len() % 1024 == 1023 {
        all.retain(|_, t| t.strong_count() > 0);
    }
    let text: Arc<str> = text.into();
    all.insert(n, Arc::downgrade(&text));
    text
}

fn pack(doc: &Document) -> Option<Packed> {
    let Value::Object(fields) = serde_json::to_value(doc).ok()? else { return None };
    Some(fields.into_iter().map(|(name, v)| {
        let piece = match v {
            Value::Array(list) => Piece::Many(list.into_iter().map(|v| shared(v.to_string())).collect()),
            v => Piece::One(shared(v.to_string())),
        };
        (name, piece)
    }).collect())
}

fn unpack(packed: &Packed) -> Option<Document> {
    let fields: Vec<String> = packed.iter().map(|(name, piece)| {
        let text = match piece {
            Piece::One(t) => t.to_string(),
            Piece::Many(list) => format!("[{}]", list.join(",")),
        };
        format!("{}:{text}", Value::from(name.as_str()))
    }).collect();
    Document::from_json(&format!("{{{}}}", fields.join(","))).ok()
}

/// What stands before the pieces in a file.
#[derive(Serialize, Deserialize)]
struct Head {
    /// Which version of the program wrote it.
    program: String,
    /// How many of the steps stand; the others were taken back.
    stand: usize,
    steps: Vec<Kept>,
    /// How long each piece is, in bytes.
    sizes: Vec<usize>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    said: String,
    fields: Vec<(String, Places)>,
}

/// Which of the pieces.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Places {
    One(usize),
    Many(Vec<usize>),
}

fn write(file: &Path, undo: &[Step], redo: &[Step]) -> std::io::Result<()> {
    // The nearest to now come first; the list ends where it gets too much.
    let mut pieces: Vec<Arc<str>> = Vec::new();
    let mut known: HashMap<*const u8, usize> = HashMap::new();
    let mut size = 0;
    let mut take = |steps: &[Step]| {
        let mut kept = Vec::new();
        for step in steps.iter().rev() {
            let Some(packed) = step.past.packed() else { break };
            let mut place = |t: &Arc<str>| *known.entry(t.as_ptr()).or_insert_with(|| {
                size += t.len();
                pieces.push(t.clone());
                pieces.len() - 1
            });
            let fields = packed.iter().map(|(name, piece)| (name.clone(), match piece {
                Piece::One(t) => Places::One(place(t)),
                Piece::Many(list) => Places::Many(list.iter().map(&mut place).collect()),
            })).collect();
            if size > MOST {
                break;
            }
            kept.push(Kept { said: step.said.clone(), fields });
        }
        kept
    };
    let mut steps = take(undo);
    steps.reverse();
    let stand = steps.len();
    steps.extend(take(redo));
    let head = Head { program: env!("CARGO_PKG_VERSION").into(), stand, steps, sizes: pieces.iter().map(|p| p.len()).collect() };
    let mut out = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    serde_json::to_writer(&mut out, &head)?;
    out.write_all(b"\n")?;
    for piece in &pieces {
        out.write_all(piece.as_bytes())?;
    }
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    gp_kernel::export::write_atomic(file, &out.finish()?).map_err(|e| std::io::Error::other(e.to_string()))
}

fn file(folder: &Path, number: u128) -> PathBuf {
    folder.join(format!("{number:032x}.{ENDING}"))
}

/// The steps that were kept for a project whose file holds this text: those
/// that stand, and those that were taken back.
pub fn read(folder: &Path, number: u128) -> Option<(Vec<Step>, Vec<Step>)> {
    finish();
    let packed = std::fs::read(file(folder, number)).ok()?;
    let mut text = String::new();
    flate2::read::ZlibDecoder::new(&packed[..]).take(8 * MOST as u64).read_to_string(&mut text).ok()?;
    let (head, mut rest) = text.split_once('\n')?;
    let head: Head = serde_json::from_str(head).ok()?;
    let mut pieces = Vec::new();
    for size in &head.sizes {
        let (piece, after) = rest.split_at_checked(*size)?;
        pieces.push(shared(piece.to_owned()));
        rest = after;
    }
    let mut steps = Vec::new();
    for kept in head.steps {
        let fields = kept.fields.into_iter().map(|(name, places)| Some((name, match places {
            Places::One(i) => Piece::One(pieces.get(i)?.clone()),
            Places::Many(list) => Piece::Many(list.into_iter().map(|i| pieces.get(i).cloned()).collect::<Option<_>>()?),
        }))).collect::<Option<Packed>>()?;
        steps.push(Step { past: Arc::new(Past { doc: OnceLock::new(), packed: OnceLock::from(fields) }), said: kept.said });
    }
    let mut redo = steps.split_off(head.stand.min(steps.len()));
    redo.reverse();
    let mut undo = steps;
    // Another version may have written what this one cannot read.
    if head.program != env!("CARGO_PKG_VERSION") {
        for list in [&mut undo, &mut redo] {
            let bad = list.iter().rposition(|s| s.past.doc().is_none()).map_or(0, |i| i + 1);
            list.drain(..bad);
        }
    }
    Some((undo, redo))
}

static WRITING: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Keep the steps of a project that was written to its file, beside the work.
/// Those kept for the file as it was `before` are not needed any more.
pub fn keep(folder: PathBuf, number: u128, before: Option<u128>, undo: Vec<Step>, redo: Vec<Step>) {
    let work = std::thread::spawn(move || {
        if !(undo.is_empty() && redo.is_empty()) {
            if let Err(e) = write(&file(&folder, number), &undo, &redo) {
                log::warn!("the steps could not be kept: {e}");
                return;
            }
        }
        if let Some(before) = before.filter(|b| *b != number) {
            let _ = std::fs::remove_file(file(&folder, before));
        }
        tidy(&folder);
    });
    let mut all = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|w| !w.is_finished());
    all.push(work);
}

/// Wait until everything is written.
pub fn finish() {
    let all = std::mem::take(&mut *WRITING.lock().unwrap_or_else(|e| e.into_inner()));
    for work in all {
        let _ = work.join();
    }
}

fn kept(folder: &Path) -> Vec<(PathBuf, std::fs::Metadata)> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == ENDING)).filter_map(|f| Some((f.path(), f.metadata().ok()?))).collect()
}

/// Forget the projects that were not worked on for the longest time.
fn tidy(folder: &Path) {
    let mut all = kept(folder);
    all.sort_by_key(|(_, m)| std::cmp::Reverse(m.modified().ok()));
    let mut bytes = 0;
    for (i, (path, m)) in all.iter().enumerate() {
        bytes += m.len();
        if i >= FILES || i > 0 && bytes > BYTES {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Delete the steps of all projects.
pub fn forget(folder: &Path) {
    finish();
    for (path, _) in kept(folder) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp_kernel::shape::{Fill, Shape, Transform};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mechwright-past-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn steps(count: usize, size: f64) -> Vec<Step> {
        let mut doc = Document::default();
        (0..count).map(|i| {
            doc.add(Shape::Box { size: [size + i as f64 / 3.0, 20.0, 0.1] }, Fill::Solid, Transform::default());
            Step::of(doc.clone(), format!("step {i}\nand \"more\" 🔩"))
        }).collect()
    }

    #[test]
    fn steps_come_back_as_they_were_and_share_what_they_have_in_common() {
        let dir = folder("back");
        let (undo, redo) = (steps(40, 10.0), steps(3, 77.7));
        keep(dir.clone(), 7, None, undo.clone(), redo.clone());
        let (a, b) = read(&dir, 7).unwrap();
        for (now, was) in [(&a, &undo), (&b, &redo)] {
            assert_eq!(now.len(), was.len());
            for (n, w) in now.iter().zip(was) {
                assert_eq!((n.past.doc(), &n.said), (w.past.doc(), &w.said));
            }
        }
        // 40 steps with up to 40 parts are 820 parts, of which 40 differ.
        let size = std::fs::metadata(file(&dir, 7)).unwrap().len();
        assert!(size < 20_000, "{size} bytes");
        // Saved again: the old file goes. Without steps there is none.
        keep(dir.clone(), 8, Some(7), a, b);
        finish();
        assert!(!file(&dir, 7).exists() && file(&dir, 8).exists());
        keep(dir.clone(), 9, Some(8), Vec::new(), Vec::new());
        finish();
        assert!(kept(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_cannot_be_read_is_left_out() {
        let dir = folder("broken");
        assert!(read(&dir, 1).is_none());
        keep(dir.clone(), 1, None, steps(4, 10.0), Vec::new());
        finish();
        let whole = std::fs::read(file(&dir, 1)).unwrap();
        for cut in [0, 1, whole.len() / 2, whole.len() - 1] {
            std::fs::write(file(&dir, 1), &whole[..cut]).unwrap();
            assert!(read(&dir, 1).is_none(), "{cut}");
        }
        forget(&dir);
        assert!(kept(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
