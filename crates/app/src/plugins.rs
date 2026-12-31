//! Plugins: folders that add commands to the Plugins menu.
//!
//! A plugin is a folder in the plugins folder with a `plugin.json`:
//!
//! ```json
//! {
//!   "name": "Hole grid",
//!   "version": "1.0",
//!   "description": "Plates with rows of holes",
//!   "commands": [
//!     { "title": "Add a plate", "script": "plate.mws" },
//!     { "title": "Thicken", "run": ["python", "thicken.py"], "send": "stl" }
//!   ]
//! }
//! ```
//!
//! A `script` command runs a build script on the open project. A `run`
//! command starts a program in the plugin's folder and afterwards takes in
//! every project, mesh, script or board file the program left in the
//! folder named by `MECHWRIGHT_OUT`.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use serde::Deserialize;

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Command {
    pub title: String,
    pub description: String,
    /// A build script, relative to the plugin's folder.
    pub script: Option<String>,
    /// A program and its arguments, started in the plugin's folder.
    pub run: Option<Vec<String>>,
    /// Hand the program the selection (or everything shown) as a mesh in
    /// this format: stl, 3mf, obj, glb or ply. Empty for none.
    pub send: String,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Plugin {
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub commands: Vec<Command>,
    #[serde(skip)]
    pub dir: PathBuf,
    /// Why the plugin could not be read, if it could not.
    #[serde(skip)]
    pub problem: Option<String>,
}

/// A program of a plugin that is still running.
pub struct Running {
    title: String,
    out: PathBuf,
    done: Receiver<Result<String, String>>,
}

pub fn dir() -> PathBuf {
    crate::app::data_dir().join("plugins")
}

/// Read every plugin in the plugins folder, by name.
pub fn scan(dir: &Path) -> Vec<Plugin> {
    let mut list: Vec<Plugin> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("plugin.json").is_file())
        .map(|folder| {
            let read = std::fs::read_to_string(folder.join("plugin.json")).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Plugin>(t.trim_start_matches('\u{feff}')).map_err(|e| e.to_string()));
            let fallback = folder.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let mut plugin = match read {
                Ok(p) => p,
                Err(e) => Plugin { problem: Some(e), ..Plugin::default() },
            };
            if plugin.name.trim().is_empty() {
                plugin.name = fallback;
            }
            plugin.commands.retain(|c| !c.title.trim().is_empty() && (c.script.is_some() || c.run.as_ref().is_some_and(|r| !r.is_empty())));
            plugin.dir = folder;
            plugin
        })
        .collect();
    list.sort_by_key(|p| p.name.to_lowercase());
    list
}

/// Copy a plugin folder into the plugins folder. Returns its name.
pub fn install(from: &Path, plugins: &Path) -> Result<String, String> {
    if !from.join("plugin.json").is_file() {
        return Err(tr("plugins-not-a-plugin"));
    }
    let name = from.file_name().ok_or_else(|| tr("plugins-not-a-plugin"))?;
    let to = plugins.join(name);
    if to == from {
        return Ok(name.to_string_lossy().into_owned());
    }
    copy_folder(from, &to, 0).map_err(|e| e.to_string())?;
    Ok(name.to_string_lossy().into_owned())
}

fn copy_folder(from: &Path, to: &Path, depth: usize) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type()?.is_dir() {
            if depth < 8 {
                copy_folder(&source, &target, depth + 1)?;
            }
        } else {
            std::fs::copy(&source, &target)?;
        }
    }
    Ok(())
}

/// A path inside the plugin's folder, or nothing if it points outside it.
fn inside(plugin: &Path, relative: &str) -> Option<PathBuf> {
    let rel = Path::new(relative);
    let plain = rel.components().all(|c| matches!(c, std::path::Component::Normal(_)));
    plain.then(|| plugin.join(rel))
}

/// Run a program to its end. What it writes appears in the terminal line by
/// line; the last line is what it has to say in the end.
fn watched(mut process: std::process::Command, wake: &eframe::egui::Context) -> std::io::Result<Result<String, String>> {
    use crate::terminal::Level;
    fn read(from: Option<impl std::io::Read>, wake: &eframe::egui::Context) -> String {
        let mut last = String::new();
        let mut lines = std::io::BufReader::new(from.into_iter().next().map_or_else(|| Box::new(std::io::empty()) as Box<dyn std::io::Read>, |f| Box::new(f)));
        let mut line = Vec::new();
        // Not every program writes UTF-8.
        while std::io::BufRead::read_until(&mut lines, b'\n', &mut line).is_ok_and(|n| n > 0) {
            let text = String::from_utf8_lossy(&line).trim_end().to_owned();
            line.clear();
            if !text.trim().is_empty() {
                crate::terminal::post(Level::Detail, "log-plugin", text.as_str());
                wake.request_repaint();
                last = text.trim().to_owned();
            }
        }
        last
    }
    let mut child = process.spawn()?;
    let errors = child.stderr.take();
    let other = wake.clone();
    let complaints = std::thread::spawn(move || read(errors, &other));
    let said = read(child.stdout.take(), wake);
    let status = child.wait()?;
    let complaint = complaints.join().unwrap_or_default();
    Ok(if status.success() {
        Ok(said)
    } else {
        Err(if complaint.is_empty() { "it stopped with an error".to_owned() } else { complaint })
    })
}

impl App {
    pub fn reload_plugins(&mut self) {
        self.plugins = scan(&dir());
    }

    pub fn install_plugin(&mut self) {
        let Some(folder) = rfd::FileDialog::new().set_title(tr("plugins-install")).pick_folder() else { return };
        let plugins = dir();
        let _ = std::fs::create_dir_all(&plugins);
        match install(&folder, &plugins) {
            Ok(name) => {
                self.reload_plugins();
                self.toast(trf("plugins-installed", &[&name]), ToastKind::Good);
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn open_plugins_folder(&mut self) {
        let plugins = dir();
        let _ = std::fs::create_dir_all(&plugins);
        let opener = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        if let Err(e) = std::process::Command::new(opener).arg(&plugins).spawn() {
            self.fail(e);
        }
    }

    /// Run command `index` of plugin `plugin`.
    pub fn run_plugin(&mut self, plugin: usize, index: usize) {
        let Some(p) = self.plugins.get(plugin) else { return };
        let Some(command) = p.commands.get(index).cloned() else { return };
        let folder = p.dir.clone();
        if let Some(script) = &command.script {
            match inside(&folder, script).filter(|s| s.is_file()) {
                Some(path) => self.run_script_file(&path),
                None => self.fail(trf("plugins-missing-file", &[script])),
            }
            return;
        }
        let Some(run) = command.run.filter(|r| !r.is_empty()) else { return };
        if self.plugin_running.is_some() {
            self.toast(tr("plugins-busy"), ToastKind::Info);
            return;
        }
        // What the program is given: the project as it is now, optionally
        // the model as a mesh, and an empty folder for what it makes.
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let work = self.data_dir.join("plugin-work").join(stamp.to_string());
        let out = work.join("out");
        if let Err(e) = std::fs::create_dir_all(&out) {
            self.fail(e);
            return;
        }
        let project = work.join("project.gpb");
        if let Err(e) = self.doc.to_json().map_err(|e| e.to_string()).and_then(|json| std::fs::write(&project, json).map_err(|e| e.to_string())) {
            self.fail(e);
            return;
        }
        let mut model = None;
        if !command.send.is_empty() {
            let Some(format) = gp_kernel::export::Format::from_extension(&command.send) else {
                self.fail(trf("plugins-bad-format", &[&command.send]));
                return;
            };
            let path = work.join(format!("model.{}", format.extension()));
            if let Err(e) = self.write_model(&path) {
                self.toast(e, ToastKind::Info);
                return;
            }
            model = Some(path);
        }
        // A program that ships with the plugin is started from its folder.
        let program = inside(&folder, &run[0]).filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(&run[0]));
        let mut process = std::process::Command::new(program);
        process
            .args(&run[1..])
            .current_dir(&folder)
            .env("MECHWRIGHT_EXE", std::env::current_exe().unwrap_or_default())
            .env("MECHWRIGHT_PROJECT", &project)
            .env("MECHWRIGHT_OUT", &out)
            .env("MECHWRIGHT_SELECTION", self.selection.iter().map(ToString::to_string).collect::<Vec<_>>().join(","))
            .stdin(std::process::Stdio::null());
        if let Some(model) = &model {
            process.env("MECHWRIGHT_MODEL", model);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            process.creation_flags(0x0800_0000); // no console window
        }
        let (tx, done) = channel();
        let wake = self.wake.clone();
        let name = run[0].clone();
        process.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        std::thread::spawn(move || {
            let result = watched(process, &wake).unwrap_or_else(|e| Err(format!("{name}: {e}")));
            let _ = tx.send(result);
            wake.request_repaint();
        });
        self.toast(trf("plugins-started", &[&command.title]), ToastKind::Info);
        self.plugin_running = Some(Running { title: command.title, out, done });
    }

    /// Take in what a finished plugin program made. Call once a frame.
    pub fn poll_plugins(&mut self, ctx: &eframe::egui::Context) {
        let Some(result) = self.plugin_running.as_ref().and_then(|r| r.done.try_recv().ok()) else { return };
        let Some(running) = self.plugin_running.take() else { return };
        match result {
            Ok(said) => {
                let mut made: Vec<PathBuf> = std::fs::read_dir(&running.out).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| crate::link::accepted(p)).collect();
                made.sort();
                for path in made {
                    self.open_any(path, ctx);
                }
                self.toast(if said.is_empty() { trf("plugins-done", &[&running.title]) } else { said }, ToastKind::Good);
            }
            Err(e) => self.fail(trf("plugins-failed", &[&running.title, &e])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugins_are_read_and_bad_ones_say_why() {
        let dir = std::env::temp_dir().join(format!("mechwright-plugins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("good")).unwrap();
        std::fs::create_dir_all(dir.join("broken")).unwrap();
        std::fs::create_dir_all(dir.join("not-a-plugin")).unwrap();
        std::fs::write(
            dir.join("good/plugin.json"),
            r#"{"name": "Good", "commands": [{"title": "A", "script": "a.mws"}, {"title": "B", "run": ["python", "b.py"], "send": "stl"}, {"title": "does nothing"}]}"#,
        )
        .unwrap();
        std::fs::write(dir.join("broken/plugin.json"), "{ not json").unwrap();
        let found = scan(&dir);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "broken");
        assert!(found[0].problem.is_some() && found[0].commands.is_empty());
        assert_eq!((found[1].name.as_str(), found[1].commands.len()), ("Good", 2), "a command with nothing to run is dropped");
        assert_eq!(found[1].commands[1].send, "stl");

        let plugins = dir.join("installed");
        assert_eq!(install(&dir.join("good"), &plugins).as_deref(), Ok("good"));
        assert_eq!(scan(&plugins).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_plugin_cannot_name_files_outside_its_folder() {
        let folder = Path::new("plugins").join("p");
        assert_eq!(inside(&folder, "make.mws"), Some(folder.join("make.mws")));
        assert_eq!(inside(&folder, "sub/make.mws"), Some(folder.join("sub/make.mws")));
        assert_eq!(inside(&folder, "../other/make.mws"), None);
        assert_eq!(inside(&folder, "/etc/passwd"), None);
    }
}
