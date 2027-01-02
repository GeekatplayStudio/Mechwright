//! Files that are written beside the work, so that the window never waits for
//! the disk: the list of open projects and the copies of unsaved ones.
//!
//! One thread writes them in the order they were asked for. Is a file asked
//! for again before its turn came, only the newer content is written.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};

/// What the file will hold, worked out on the thread that writes it. None
/// takes the file away.
type Content = Box<dyn FnOnce() -> Option<Vec<u8>> + Send>;

#[derive(Default)]
struct Queue {
    waiting: VecDeque<(PathBuf, Option<Content>)>,
    /// The file that is being written.
    now: Option<PathBuf>,
    runs: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue { waiting: VecDeque::new(), now: None, runs: false });
static MOVED: Condvar = Condvar::new();

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Write a file soon. When `content` has nothing to say, the file stays.
pub fn write(path: PathBuf, content: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) {
    put(path, Some(Box::new(content)));
}

/// Take a file away, after all that was asked for before.
pub fn remove(path: PathBuf) {
    put(path, None);
}

fn put(path: PathBuf, content: Option<Content>) {
    let mut all = queue();
    all.waiting.retain(|w| w.0 != path);
    all.waiting.push_back((path, content));
    if !all.runs {
        all.runs = std::thread::Builder::new().name("saving".into()).spawn(work).is_ok();
        if !all.runs {
            // No thread to be had: then the window waits after all.
            drop(all);
            work();
        }
    }
}

/// Write until nothing is left. The thread ends then; another one starts
/// with the next file.
fn work() {
    loop {
        let (path, content) = {
            let mut all = queue();
            all.now = None;
            let Some(next) = all.waiting.pop_front() else {
                all.runs = false;
                MOVED.notify_all();
                return;
            };
            all.now = Some(next.0.clone());
            MOVED.notify_all();
            next
        };
        // Whatever goes wrong with one file, the others are written.
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match content {
            None => {
                let _ = std::fs::remove_file(&path);
            }
            Some(content) => {
                if let Some(bytes) = content() {
                    if let Some(folder) = path.parent() {
                        let _ = std::fs::create_dir_all(folder);
                    }
                    if let Err(e) = gp_kernel::export::write_atomic(&path, &bytes) {
                        log::warn!("{} could not be written: {e}", path.display());
                    }
                }
            }
        }));
        if done.is_err() {
            log::warn!("{} could not be written", path.display());
        }
    }
}

/// Wait until everything in this folder, and below it, is as it was asked for.
pub fn finish(folder: &Path) {
    let mut all = queue();
    while all.now.iter().chain(all.waiting.iter().map(|w| &w.0)).any(|p| p.starts_with(folder)) {
        all = MOVED.wait(all).unwrap_or_else(|e| e.into_inner());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn files_end_up_as_they_were_asked_for_last() {
        let folder = std::env::temp_dir().join(format!("mechwright-saving-{}", std::process::id()));
        let file = |n: usize| folder.join("below").join(format!("{n}.txt"));
        for round in 0..20 {
            for n in 0..4 {
                super::write(file(n), move || Some(format!("{round}").into_bytes()));
            }
        }
        super::write(file(0), || panic!("one that fails"));
        super::remove(file(1));
        super::write(file(2), || None);
        super::finish(&folder);
        let read = |n| std::fs::read_to_string(file(n)).ok();
        assert!(read(0).is_some() || read(3).is_some());
        assert_eq!((read(1), read(3).as_deref()), (None, Some("19")));
        let _ = std::fs::remove_dir_all(folder);
    }
}
