//! New versions: asking GitHub whether there is one, and taking it when the
//! user says so.
//!
//! The question goes to the releases of the project, once a day at most when
//! the program starts, and whenever Help → Check for updates is chosen.
//! Nothing is sent but the request itself. Nothing is fetched or changed
//! until the user has pressed Update: then the program for this system is
//! taken from the release, put in the place of the running one, and starts
//! the next time. The old program is kept beside it until then.
//!
//! The asking is done by `curl`, which Windows, macOS and nearly every Linux
//! bring along, on a thread of its own: the window never waits for the net.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, RichText};

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};

/// Where releases are asked for, and the only place a program is taken from.
const LATEST: &str = "https://api.github.com/repos/GeekatplayStudio/Mechwright/releases/latest";
const FROM: &str = "https://github.com/GeekatplayStudio/Mechwright/releases/";
/// Seconds between two questions asked without being told to.
const DAY: u64 = 24 * 3600;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// As numbers and dots: 1.4.0.
    pub version: String,
    /// The page that tells about it.
    pub page: String,
    /// The program for this system, when the release has one.
    pub program: Option<String>,
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Asking,
    Newer(Release),
    Fetching(Release),
    /// Put in place: it starts next time.
    Ready(String),
}

enum Answer {
    Latest(Result<Option<Release>, String>),
    Fetched(Result<String, String>),
}

#[derive(Default)]
pub struct Updates {
    state: State,
    answers: Option<Receiver<Answer>>,
    /// Asked for by hand: then "nothing new" is said too.
    by_hand: bool,
    /// The question at the start has had its turn.
    started: bool,
}

impl Updates {
    /// Whether its window lies over the work.
    pub fn open(&self) -> bool {
        matches!(self.state, State::Newer(_) | State::Fetching(_) | State::Ready(_))
    }
}

/// The numbers of a version, without a leading v and anything after them.
fn numbers(version: &str) -> Vec<u64> {
    version.trim().trim_start_matches(['v', 'V']).split(['.', '-', '+']).map_while(|p| p.parse().ok()).collect()
}

/// Whether `a` is a later version than `b`.
pub fn newer(a: &str, b: &str) -> bool {
    let (a, b) = (numbers(a), numbers(b));
    !a.is_empty() && (0..a.len().max(b.len())).map(|i| (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0))).find(|(x, y)| x != y).is_some_and(|(x, y)| x > y)
}

/// The name a release gives the program for this system.
fn wanted() -> String {
    let system = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let chip = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
    format!("mechwright-{system}-{chip}{}", if cfg!(windows) { ".exe" } else { "" })
}

/// What GitHub says about the latest release. None when it is a draft or
/// has no version in its name.
pub fn read(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v["draft"] == true || v["prerelease"] == true {
        return None;
    }
    let version = numbers(v["tag_name"].as_str()?).iter().map(u64::to_string).collect::<Vec<_>>().join(".");
    if version.is_empty() {
        return None;
    }
    let want = wanted();
    // Only from the project's own releases, whatever the answer names.
    let program = v["assets"].as_array().into_iter().flatten().find(|a| a["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&want))).and_then(|a| a["browser_download_url"].as_str()).filter(|u| u.starts_with(FROM)).map(str::to_owned);
    let page = v["html_url"].as_str().filter(|u| u.starts_with(FROM)).map_or_else(|| FROM.to_owned(), str::to_owned);
    Some(Release { version, page, program })
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    curl_with(args, "")
}

/// The same with something to send. It goes in by the back door: what is on
/// a command line can be read by every other program.
pub fn curl_with(args: &[&str], body: &str) -> Result<Vec<u8>, String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut c = Command::new("curl");
    c.args(["--silent", "--show-error", "--location", "--proto", "=https", "--user-agent", "Mechwright"]).args(args);
    #[cfg(windows)]
    {
        // No black window for a moment.
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    if let Some(mut way) = child.stdin.take() {
        // One that does not want it has closed the door.
        let _ = way.write_all(body.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}

fn ask() -> Result<Option<Release>, String> {
    let body = curl(&["--max-time", "15", "--header", "Accept: application/vnd.github+json", LATEST])?;
    let text = String::from_utf8_lossy(&body);
    // A project without releases answers with a message, not a release.
    Ok(read(&text).filter(|r| newer(&r.version, env!("CARGO_PKG_VERSION"))))
}

/// A file that is a program for this system, by how it begins.
fn is_program(head: &[u8]) -> bool {
    if cfg!(windows) {
        head.starts_with(b"MZ")
    } else if cfg!(target_os = "macos") {
        [[0xcf, 0xfa, 0xed, 0xfe], [0xca, 0xfe, 0xba, 0xbe]].iter().any(|m| head.starts_with(m))
    } else {
        head.starts_with(b"\x7fELF")
    }
}

/// Put `new` where the running program is. The running one is set aside
/// under another name: Windows lets a running program be renamed, not
/// written over.
fn put(new: &Path, exe: &Path) -> Result<(), String> {
    let old = exe.with_extension("old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(new, exe).or_else(|_| std::fs::copy(new, exe).map(|_| ())) {
        // Back as it was: a program that is gone would be worse.
        let _ = std::fs::rename(&old, exe);
        return Err(e.to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(exe, std::fs::Permissions::from_mode(0o755));
    }
    Ok(())
}

fn fetch(url: &str, version: &str, folder: PathBuf) -> Result<String, String> {
    if !url.starts_with(FROM) {
        return Err("not from the project's releases".into());
    }
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let part = folder.join(format!("{}.part", wanted()));
    curl(&["--max-time", "600", "--fail", "--output", &part.to_string_lossy(), url])?;
    let data = std::fs::read(&part).map_err(|e| e.to_string())?;
    if data.len() < 1_000_000 || !is_program(&data) {
        let _ = std::fs::remove_file(&part);
        return Err("what came is not the program".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Beside the program first, so that the last step is one rename.
    let beside = exe.with_extension("new");
    std::fs::copy(&part, &beside).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&part);
    put(&beside, &exe).inspect_err(|_| {
        let _ = std::fs::remove_file(&beside);
    })?;
    Ok(version.to_owned())
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Ask whether there is a newer version. `by_hand` says the answer aloud
/// also when there is none.
pub fn check(app: &mut App, by_hand: bool) {
    if matches!(app.updates.state, State::Asking | State::Fetching(_)) {
        return;
    }
    let (send, answers) = channel();
    std::thread::spawn(move || {
        let _ = send.send(Answer::Latest(ask()));
    });
    app.updates = Updates { state: State::Asking, answers: Some(answers), by_hand, started: true };
    app.settings.updates_asked = now();
}

/// When the program starts: once a day, and never while it is being played
/// by a script or kept in a folder of its own for a test.
fn at_start(app: &mut App) {
    let quiet = std::env::var_os("MECHWRIGHT_PLAY").is_some() || std::env::var_os("MECHWRIGHT_HOME").is_some() || cfg!(test);
    if app.settings.check_updates && !quiet && now().saturating_sub(app.settings.updates_asked) >= DAY {
        check(app, false);
    }
}

fn take(app: &mut App, release: &Release) {
    let Some(url) = release.program.clone() else { return };
    let (send, answers) = channel();
    let (version, folder) = (release.version.clone(), crate::app::data_dir().join("updates"));
    std::thread::spawn(move || {
        let _ = send.send(Answer::Fetched(fetch(&url, &version, folder)));
    });
    app.updates.answers = Some(answers);
    app.updates.state = State::Fetching(release.clone());
}

/// For pictures of the manual and for trying the window: the question as it
/// would be asked for this version.
pub fn pretend(app: &mut App, version: &str, with_program: bool) {
    let page = format!("{FROM}tag/v{version}");
    app.updates.state = State::Newer(Release { version: version.to_owned(), program: with_program.then(|| format!("{FROM}download/v{version}/{}", wanted())), page });
}

/// Take what the threads have brought, and show the question.
pub fn show(app: &mut App, ctx: &egui::Context, frame: egui::Frame) {
    if !app.updates.started {
        app.updates.started = true;
        // The new program runs, so the one it replaced has done its duty.
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::remove_file(exe.with_extension("old"));
        }
        at_start(app);
    }
    if let Some(answer) = app.updates.answers.as_ref().and_then(|a| a.try_recv().ok()) {
        app.updates.answers = None;
        match answer {
            Answer::Latest(Ok(Some(r))) if app.updates.by_hand || r.version != app.settings.skip_version => app.updates.state = State::Newer(r),
            Answer::Latest(found) => {
                app.updates.state = State::Idle;
                if app.updates.by_hand {
                    match found {
                        Ok(_) => app.toast(trf("update-none", &[&env!("CARGO_PKG_VERSION")]), ToastKind::Good),
                        Err(why) => app.toast(trf("update-failed", &[&why]), ToastKind::Bad),
                    }
                }
            }
            Answer::Fetched(Ok(version)) => app.updates.state = State::Ready(version),
            Answer::Fetched(Err(why)) => {
                // The question comes back, with the page as the way left.
                if let State::Fetching(r) = std::mem::take(&mut app.updates.state) {
                    app.updates.state = State::Newer(Release { program: None, ..r });
                }
                app.toast(trf("update-not-taken", &[&why]), ToastKind::Bad);
            }
        }
    }
    if matches!(app.updates.state, State::Asking | State::Fetching(_)) {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    if !app.updates.open() {
        return;
    }
    let skin = app.skin.clone();
    let mut next: Option<State> = None;
    let mut fetch_now: Option<Release> = None;
    egui::Window::new(tr("update-title")).frame(frame).collapsible(false).resizable(false).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).show(ctx, |ui| {
        ui.set_max_width(skin.sized(380.0));
        crate::access::kept(ui, "update", |ui| match &app.updates.state {
            State::Newer(r) => {
                ui.label(crate::fonts::strong(trf("update-there", &[&r.version]), skin.sized(15.0)));
                ui.label(RichText::new(trf("update-have", &[&env!("CARGO_PKG_VERSION")])).weak());
                ui.add_space(6.0);
                ui.add(egui::Label::new(tr(if r.program.is_some() { "update-how" } else { "update-how-page" })).wrap());
                if ui.link(tr("update-news")).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(&r.page));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if r.program.is_some() {
                        if crate::ui::primary_button(ui, &skin, &tr("update-now")).clicked() {
                            fetch_now = Some(r.clone());
                        }
                    } else if crate::ui::primary_button(ui, &skin, &tr("update-open-page")).clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(&r.page));
                        next = Some(State::Idle);
                    }
                    if ui.button(tr("update-later")).clicked() {
                        next = Some(State::Idle);
                    }
                    if ui.button(tr("update-skip")).clicked() {
                        app.settings.skip_version = r.version.clone();
                        next = Some(State::Idle);
                    }
                });
            }
            State::Fetching(r) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(trf("update-fetching", &[&r.version]));
                });
            }
            State::Ready(version) => {
                ui.label(crate::fonts::strong(trf("update-ready", &[version]), skin.sized(15.0)));
                ui.add(egui::Label::new(tr("update-ready-how")).wrap());
                ui.add_space(8.0);
                if crate::ui::primary_button(ui, &skin, &tr("update-ok")).clicked() {
                    next = Some(State::Idle);
                }
            }
            _ => {}
        });
    });
    if let Some(r) = fetch_now {
        take(app, &r);
    }
    if let Some(state) = next {
        app.updates.state = state;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_version_is_told_from_an_earlier_one() {
        assert!(newer("v0.2.0", "0.1.0"));
        assert!(newer("0.1.1", "0.1.0"));
        assert!(newer("1.0", "0.9.9"));
        assert!(newer("0.10.0", "0.9.0"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("v0.1", "0.1.0"));
        assert!(!newer("0.0.9", "0.1.0"));
        assert!(!newer("nightly", "0.1.0"));
        assert!(!newer("", "0.1.0"));
    }

    #[test]
    fn a_release_is_read_and_only_its_own_program_is_taken() {
        let name = wanted();
        let json = format!(
            r#"{{"tag_name":"v1.4.0","html_url":"{FROM}tag/v1.4.0","draft":false,"prerelease":false,"assets":[
            {{"name":"other.zip","browser_download_url":"{FROM}download/v1.4.0/other.zip"}},
            {{"name":"{name}","browser_download_url":"{FROM}download/v1.4.0/{name}"}}]}}"#
        );
        let r = read(&json).unwrap();
        assert_eq!(r.version, "1.4.0");
        assert_eq!(r.program, Some(format!("{FROM}download/v1.4.0/{name}")));
        // A program from somewhere else is not one of ours.
        let r = read(&json.replace(&format!("{FROM}download"), "https://example.com/download")).unwrap();
        assert_eq!(r.program, None);
        // No release yet, a draft, or words instead of a release.
        assert_eq!(read(r#"{"message":"Not Found"}"#), None);
        assert_eq!(read(&json.replace(r#""draft":false"#, r#""draft":true"#)), None);
        assert_eq!(read("<html>"), None);
    }

    #[test]
    fn the_new_program_takes_the_place_of_the_old_and_the_old_is_kept() {
        let dir = std::env::temp_dir().join(format!("mechwright-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (exe, new) = (dir.join("program.exe"), dir.join("program.new"));
        std::fs::write(&exe, b"old").unwrap();
        std::fs::write(&new, b"new").unwrap();
        put(&new, &exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(dir.join("program.old")).unwrap(), b"old");
        // With nothing to put there, the old one stays.
        assert!(put(&dir.join("missing"), &exe).is_err());
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
