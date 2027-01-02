//! The Export window: which format, which parts, in how many files. The
//! last choice is kept, and Ctrl+E writes the same files again.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui::{self, RichText, Ui};
use egui_phosphor::regular as icon;
use gp_kernel::{TriMesh, licence};
use gp_kernel::blender::Written;
use gp_kernel::export::{self, FORMATS, Format};
use gp_kernel::scene::Plates;
use gp_kernel::step::Exact;
use serde::{Deserialize, Serialize};

use crate::app::{App, ToastKind};
use crate::i18n::{tr, trf};
use crate::slicing::Kind;
use crate::terminal::Level;

/// A script that builds the design again in Blender, not a mesh.
pub const BLENDER: &str = "blender";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Files {
    One,
    PerPart,
    PerColour,
    PerPlate,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// A file extension, the word for a slicer's project, or `BLENDER`.
    pub format: String,
    /// Only the selected parts.
    pub selected: bool,
    pub files: Files,
    /// Several files together in one archive instead of a folder.
    pub zip: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self { format: "3mf".into(), selected: false, files: Files::One, zip: false }
    }
}

impl Choice {
    fn format(&self) -> Format {
        Format::from_extension(&self.format).unwrap_or(Format::ThreeMf)
    }

    /// The slicer a whole project is written for.
    fn project(&self) -> Option<Kind> {
        Kind::by_id(&self.format)
    }

    /// A project or a script holds all the parts, so it is always one file.
    fn single(&self) -> bool {
        self.project().is_some() || self.format == BLENDER
    }

    fn files(&self) -> Files {
        if self.single() { Files::One } else { self.files }
    }

    /// The ending of the one file, and the name offered for it.
    fn one_file(&self, stem: &str) -> (&'static str, String) {
        if let Some(kind) = self.project() {
            return ("3mf", format!("{stem} - {}.3mf", kind.program()));
        }
        match self.format.as_str() {
            BLENDER => ("py", format!("{stem} - Blender.py")),
            _ => (self.format().extension(), format!("{stem}.{}", self.format().extension())),
        }
    }
}

/// Open the window with the last choice.
pub fn open(app: &mut App) {
    let mut choice = app.settings.export.clone();
    choice.selected &= !app.selection.is_empty();
    app.export_form = Some(choice);
}

/// Open it with something already chosen, as the command search does.
pub fn open_with(app: &mut App, format: &str, files: Files, zip: bool) {
    open(app);
    if let Some(choice) = &mut app.export_form {
        (choice.format, choice.files, choice.zip) = (format.to_owned(), files, zip);
    }
}

/// Write the last export of this project again, or ask when there is none.
pub fn again(app: &mut App) {
    // The choice that was made for this project: another project may have
    // been exported another way since, and its format does not suit this file.
    match app.exported_to.clone() {
        Some((target, choice)) if !(choice.selected && app.selection.is_empty()) => write(app, &choice, &target),
        _ => open(app),
    }
}

/// Ask where to, and write.
fn ask(app: &mut App, choice: &Choice) {
    let stem = app.stem();
    let picked = match (choice.files(), choice.zip) {
        (Files::One, _) => {
            let (ext, name) = choice.one_file(&stem);
            rfd::FileDialog::new().add_filter(ext.to_uppercase(), &[ext]).set_file_name(name).save_file()
        }
        (_, true) => rfd::FileDialog::new().add_filter("ZIP", &["zip"]).set_file_name(format!("{stem}_{}.zip", choice.format().extension())).save_file(),
        (_, false) => rfd::FileDialog::new().pick_folder(),
    };
    if let Some(target) = picked {
        write(app, choice, &target);
    }
}

/// Write the files and say what was written and where.
pub fn write(app: &mut App, choice: &Choice, target: &Path) {
    crate::coffee::walk(app);
    let ids = choice.selected.then(|| app.selection.clone());
    if choice.format == BLENDER {
        return script(app, choice, ids, target);
    }
    let Some((meshes, finishes, broken)) = app.export_ready(ids) else { return };
    let refs: Vec<(String, &TriMesh)> = meshes.iter().map(|(n, m)| (n.clone(), m)).collect();
    if let Some(kind) = choice.project() {
        let program = kind.program();
        let Some(exe) = app.slicers.iter().find(|s| s.project == Some(kind)).map(|s| s.exe.clone()) else {
            return app.fail(trf("toast-project-failed", &[&program, &tr("why-no-project")]));
        };
        match kind.write(&exe, &crate::slicing::Job { parts: &refs, finishes: &finishes, plates: app.doc.laid_on().as_ref() }, target) {
            Ok(written) => {
                keep(app, choice, target);
                let mut names = written.filaments.clone();
                names.dedup();
                app.toast(trf("toast-project-done", &[&written.printer, &written.filaments.len(), &names.join(", "), &program]), ToastKind::Good);
                if let Some(first) = written.crowded.first() {
                    app.toast(trf(if app.doc.laid_on().is_some() { "toast-tower-plates" } else { "toast-tower" }, &[&(first + 1), &tr("print-tower-room")]), ToastKind::Bad);
                }
            }
            Err(e) => app.fail(trf("toast-project-failed", &[&program, &e])),
        }
        return;
    }
    let exacts = exacts(app, choice.selected);
    let result = make(choice, &refs, &finishes, &exacts, app.doc.laid_on(), &app.stem(), target);
    match result {
        Ok(files) => {
            keep(app, choice, target);
            if broken.is_empty() {
                app.toast(trf("toast-exported", &[&meshes.len(), &files, &target.display()]), ToastKind::Good);
            } else {
                app.toast(trf("toast-exported-with-problems", &[&broken.join(", ")]), ToastKind::Bad);
            }
        }
        Err(e) => app.fail(trf("toast-save-failed", &[&e])),
    }
}

/// A script for Blender being written: cut and joined parts are measured
/// again for it, which takes seconds in a large design.
pub struct Writing {
    target: PathBuf,
    done: Receiver<gp_kernel::Result<Written>>,
}

/// Write the design as a script for Blender, while the window goes on.
fn script(app: &mut App, choice: &Choice, only: Option<Vec<gp_kernel::scene::Id>>, target: &Path) {
    if app.writing.is_some() {
        return app.toast(tr("blender-still-writing"), ToastKind::Info);
    }
    let (done, answer) = channel();
    let (doc, stem, file) = (app.doc.clone(), app.stem(), target.to_owned());
    std::thread::spawn(move || {
        let made = gp_kernel::blender::script(&doc, &stem, only.as_deref(), &crate::forms::Fonts);
        let _ = done.send(made.and_then(|made| licence::write(&file, made.text.as_bytes()).map(|()| made)));
    });
    // Now, not when it is done: another project may be in front by then.
    keep(app, choice, target);
    app.writing = Some(Writing { target: target.to_owned(), done: answer });
    app.toast(tr("blender-writing"), ToastKind::Info);
}

/// See whether a script is finished, and say what is in it.
pub fn tick(app: &mut App, ctx: &egui::Context) {
    let Some(writing) = &app.writing else { return };
    let made = match writing.done.try_recv() {
        Ok(made) => made.map_err(|e| e.to_string()),
        Err(TryRecvError::Disconnected) => Err(tr("blender-stopped")),
        Err(TryRecvError::Empty) => return ctx.request_repaint_after(std::time::Duration::from_millis(100)),
    };
    let Some(Writing { target, .. }) = app.writing.take() else { return };
    match made {
        Ok(made) => {
            app.log(Level::Info, "log-files", trf("blender-made-how", &[&made.from_steps, &made.as_surface, &made.joints]));
            if made.left_out.is_empty() {
                app.toast(trf("toast-blender-script", &[&made.parts, &target.display()]), ToastKind::Good);
            } else {
                app.toast(trf("toast-blender-left-out", &[&made.left_out.join(", ")]), ToastKind::Bad);
            }
        }
        Err(e) => app.fail(trf("toast-save-failed", &[&e])),
    }
}

fn keep(app: &mut App, choice: &Choice, target: &Path) {
    app.settings.export = choice.clone();
    app.exported_to = Some((target.to_owned(), choice.clone()));
}

/// Which of the exported parts are still plain round shapes, in the order of
/// the meshes: a part that could not be built has none.
pub fn exacts(app: &App, selected: bool) -> Vec<Option<Exact>> {
    let ids: Vec<_> = if selected { app.selection.clone() } else { app.doc.parts.iter().filter(|p| crate::print::is_printed(p)).map(|p| p.id).collect() };
    let built = ids.iter().filter(|id| app.scene.built(**id).is_some_and(|b| b.is_whole()));
    built.filter_map(|id| app.doc.part(*id)).filter(|p| !p.shape.is_line()).map(|p| gp_kernel::step::exact(p, app.doc.pose(p))).collect()
}

/// Write to `target`, a file or a folder. Returns how many files there are.
fn make(choice: &Choice, parts: &[(String, &TriMesh)], finishes: &[export::Finish], exacts: &[Option<Exact>], plates: Option<Plates>, stem: &str, target: &Path) -> gp_kernel::Result<usize> {
    let format = choice.format();
    let files = match choice.files() {
        Files::One => {
            licence::write(target, &export::bytes_exact(format, parts, finishes, exacts)?)?;
            return Ok(1);
        }
        Files::PerPlate => export::plate_files(format, parts, finishes, exacts, &plates.unwrap_or(Plates { count: 1, step: 1.0 }))?,
        Files::PerPart => export::part_files(format, parts, finishes, exacts)?,
        Files::PerColour => export::colour_files(format, parts, finishes, &export::colour_groups(parts, finishes), exacts)?,
    };
    if choice.zip {
        licence::write(target, &export::pack_bytes(&files)?)?;
    } else {
        for (name, bytes) in &files {
            let file: PathBuf = target.join(format!("{}_{name}", export::safe_name(stem)));
            licence::write(&file, bytes)?;
        }
    }
    Ok(files.len())
}

/// What a format is called and what it is good for.
fn format_name(id: &str) -> (String, String) {
    if let Some(kind) = Kind::by_id(id) {
        return (trf("format-project-name", &[&kind.program()]), tr("format-project"));
    }
    match id {
        BLENDER => (tr("format-blender-name"), tr("format-blender")),
        _ => (id.to_uppercase(), tr(&format!("format-{id}"))),
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let Some(mut choice) = app.export_form.clone() else { return };
    let skin = app.skin.clone();
    let printed = app.doc.parts.iter().filter(|p| crate::print::is_printed(p)).count();
    let picked = app.selection.len();
    choice.selected &= picked > 0;
    let (mut open, mut go, mut cancel, mut terms) = (true, false, false, false);
    egui::Window::new(format!("{}  {}", icon::EXPORT, tr("export-title"))).id(egui::Id::unique("export-window")).default_pos(app.dialog_pos()).frame(skin.window()).collapsible(false).resizable(false).open(&mut open).show(ui.ctx(), |ui| crate::access::kept(ui, "export", |ui| {
        ui.set_width(360.0f32.min(ui.ctx().content_rect().width() - 60.0));
        // The buttons stay under what scrolls.
        let foot = ui.spacing().interact_size.y + 3.0 * ui.spacing().item_spacing.y + 8.0;
        crate::access::tall_over(ui, foot, |ui| {
            let head = |ui: &mut Ui, key: &str| ui.label(RichText::new(tr(key)).color(skin.muted));
            let label = ui
                .horizontal(|ui| {
                    let label = head(ui, "export-format").id;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| crate::ui::help_button(ui, "exporting", &tr("export-title")));
                    label
                })
                .inner;
            crate::access::start(ui);
            let list = egui::ComboBox::from_id_salt("export-format")
                .width(ui.available_width() - 8.0)
                .selected_text(format_name(&choice.format).0)
                .show_ui(ui, |ui| {
                    let list = FORMATS.iter().map(|f| f.1).take(1).chain(app.slicers.iter().filter_map(|s| s.project).map(Kind::id)).chain(FORMATS.iter().map(|f| f.1).skip(1)).chain([BLENDER]);
                    for id in list {
                        let (name, about) = format_name(id);
                        ui.selectable_value(&mut choice.format, id.to_owned(), name).on_hover_text(about);
                    }
                })
                .response
                .labelled_by(label);
            crate::start::seen(list, "file-formats");
            ui.add(egui::Label::new(RichText::new(format_name(&choice.format).1).color(skin.muted).small()).wrap());
            if matches!(choice.format.as_str(), "stl" | "obj" | "ply" | "step") && app.doc.parts.iter().any(|p| !p.surfaces.is_empty()) {
                ui.add(egui::Label::new(RichText::new(format!("{}  {}", icon::WARNING, tr("surfaces-not-in-file"))).color(skin.warning)).wrap());
            }
            ui.add_space(6.0);
            head(ui, "export-what");
            // A script carries the whole design, what is not printed too.
            let (all, about) = if choice.format == BLENDER { (trf("export-whole", &[&app.doc.parts.len()]), tr("export-whole-hint")) } else { (trf("export-all", &[&printed]), tr("export-all-hint")) };
            ui.radio_value(&mut choice.selected, false, all).on_hover_text(about);
            ui.add_enabled_ui(picked > 0, |ui| {
                ui.radio_value(&mut choice.selected, true, trf("export-selected", &[&picked])).on_disabled_hover_text(tr("why-select-any"));
            });
            ui.add_space(6.0);
            head(ui, "export-files");
            let single = choice.single();
            let why = tr(if choice.format == BLENDER { "why-one-script" } else { "why-one-project" });
            ui.radio_value(&mut choice.files, Files::One, tr("export-one"));
            for (files, key) in [(Files::PerPart, "export-per-part"), (Files::PerColour, "export-per-colour")] {
                ui.add_enabled_ui(!single, |ui| {
                    ui.radio_value(&mut choice.files, files, tr(key)).on_hover_text(tr(&format!("{key}-hint"))).on_disabled_hover_text(why.as_str());
                });
            }
            let plates = app.doc.laid_on().is_some();
            ui.add_enabled_ui(!single && plates, |ui| {
                ui.radio_value(&mut choice.files, Files::PerPlate, tr("export-per-plate")).on_hover_text(tr("export-per-plate-hint")).on_disabled_hover_text(if single { why.clone() } else { tr("why-one-plate") });
            });
            if choice.files == Files::PerPlate && !plates {
                choice.files = Files::One;
            }
            if choice.files() != Files::One {
                ui.indent("export-into", |ui| {
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut choice.zip, false, tr("export-folder"));
                        ui.radio_value(&mut choice.zip, true, tr("export-zip"));
                    });
                });
            }
            ui.add_space(8.0);
            ui.add(egui::Label::new(RichText::new(tr("export-again-note")).color(skin.muted).small()).wrap());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(crate::licence::short(&app.licence)).color(skin.muted).small());
                terms = ui.link(RichText::new(tr("help-licence")).small()).clicked();
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let why = ((if choice.format == BLENDER { app.doc.parts.len() } else { printed }) == 0 && !choice.selected).then(|| tr("why-no-parts"));
            ui.add_enabled_ui(why.is_none(), |ui| {
                go = crate::ui::primary_button(ui, &skin, &tr("file-export")).on_disabled_hover_text(why.unwrap_or_default()).clicked();
            });
            cancel = ui.button(tr("action-cancel")).clicked();
        });
    }));
    if terms {
        app.export_form = None;
        crate::licence::open(app);
        return;
    }
    if escaped(ui) || cancel || !open {
        app.export_form = None;
        return;
    }
    app.export_form = Some(choice.clone());
    if go {
        app.export_form = None;
        ask(app, &choice);
    }
}

fn escaped(ui: &Ui) -> bool {
    ui.input(|i| i.key_pressed(egui::Key::Escape)) && !egui::Popup::is_any_open(ui.ctx())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> (App, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mechwright-export-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("out")).unwrap();
        let ctx = egui::Context::default();
        let mut app = App::build(&ctx, false, dir.clone(), crate::app::Settings { language: "en".into(), autosave: false, ..Default::default() });
        for (i, color) in ["#ff0000", "#00ff00", "#ff0000"].iter().enumerate() {
            app.run_command("add_box", serde_json::json!({"width": 10, "depth": 10, "height": 10, "position": [i * 20, 0, 0], "color": color, "name": format!("Box {i}")})).unwrap();
        }
        app.selection.clear();
        app.build_parts();
        (app, dir.join("out"))
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
        all.sort();
        all
    }

    #[test]
    fn every_way_of_exporting_writes_its_files() {
        let (mut app, out) = app("ways");
        for (_, ext, _) in FORMATS {
            let one = out.join(format!("one.{ext}"));
            write(&mut app, &Choice { format: ext.into(), ..Default::default() }, &one);
            assert!(one.metadata().unwrap().len() > 100, "{ext}");
        }
        for (name, kind, count) in [("parts", Files::PerPart, 3), ("colours", Files::PerColour, 3)] {
            let dir = out.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let choice = Choice { format: "stl".into(), files: kind, ..Default::default() };
            write(&mut app, &choice, &dir);
            assert_eq!(files(&dir).len(), count, "{:?}", files(&dir));
            let zip = out.join(format!("{name}.zip"));
            write(&mut app, &Choice { zip: true, ..choice }, &zip);
            assert!(std::fs::read(&zip).unwrap().starts_with(b"PK"));
        }
        app.run_command("add_cylinder", serde_json::json!({"diameter": 10, "height": 5, "position": [0, 40, 0]})).unwrap();
        app.build_parts();
        let step = out.join("round.step");
        write(&mut app, &Choice { format: "step".into(), ..Default::default() }, &step);
        assert!(std::fs::read_to_string(step).unwrap().contains("CYLINDRICAL_SURFACE"), "a plain cylinder is written as one");
        assert!(files(&out.join("colours")).iter().any(|f| f.ends_with("colours.txt")));
    }

    fn finish(app: &mut App) {
        while app.writing.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            tick(app, &egui::Context::default());
        }
    }

    #[test]
    fn a_script_for_blender_holds_the_whole_design() {
        let (mut app, out) = app("blender");
        app.doc.parts[1].visible = false;
        let file = out.join("model.py");
        write(&mut app, &Choice { format: BLENDER.into(), files: Files::PerPart, ..Default::default() }, &file);
        finish(&mut app);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!((0..3).all(|i| text.contains(&format!("Box {i}"))) && text.contains("import bpy"));
        app.selection = vec![app.doc.parts[0].id];
        write(&mut app, &Choice { format: BLENDER.into(), selected: true, ..Default::default() }, &file);
        finish(&mut app);
        std::fs::remove_file(&file).unwrap();
        again(&mut app);
        finish(&mut app);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("Box 0") && !text.contains("Box 2"));
    }

    #[test]
    fn the_last_export_is_repeated_without_asking() {
        let (mut app, out) = app("again");
        again(&mut app);
        assert!(app.export_form.take().is_some(), "the first time it asks");
        let file = out.join("model.stl");
        app.selection = vec![app.doc.parts[0].id];
        write(&mut app, &Choice { format: "stl".into(), selected: true, ..Default::default() }, &file);
        let small = file.metadata().unwrap().len();
        std::fs::remove_file(&file).unwrap();
        again(&mut app);
        assert!(app.export_form.is_none());
        assert_eq!(file.metadata().unwrap().len(), small);
        // Nothing is selected any more: it asks instead of writing something else.
        app.selection.clear();
        again(&mut app);
        assert!(app.export_form.is_some());
    }
}
